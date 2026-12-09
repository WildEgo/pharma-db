//! Guards the batched read paths against N+1 regressions. SQLx logs one event
//! per executed statement; the counter records them for a single request.

use std::sync::{
    LazyLock,
    atomic::{AtomicUsize, Ordering},
};

use pharma_db::database;
use reqwest::{RequestBuilder, StatusCode};
use sea_orm::DatabaseConnection;
use tracing_subscriber::{Layer, layer::SubscriberExt, util::SubscriberInitExt};

static QUERIES: LazyLock<AtomicUsize> = LazyLock::new(|| AtomicUsize::new(0));

struct QueryCounter;

impl<S: tracing::Subscriber> Layer<S> for QueryCounter {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if event.metadata().target() == "sqlx::query" {
            QUERIES.fetch_add(1, Ordering::SeqCst);
        }
    }
}

async fn spawn_test_server() -> (String, DatabaseConnection) {
    let db = database::connect_with_url_logging("sqlite::memory:")
        .await
        .unwrap();
    let app = pharma_db::app::router(std::sync::Arc::new(pharma_db::app::AppState::new(
        db.clone(),
    )));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{addr}"), db)
}

async fn measured(request: RequestBuilder) -> (reqwest::Response, usize) {
    QUERIES.store(0, Ordering::SeqCst);
    let response = request.send().await.unwrap();
    (response, QUERIES.load(Ordering::SeqCst))
}

fn assert_bounded(endpoint: &str, queries: usize, max: usize) {
    assert!(
        queries > 0,
        "{endpoint} executed no logged statements; SQLx logging is not being captured"
    );
    assert!(
        queries <= max,
        "{endpoint} executed {queries} statements, expected at most {max}"
    );
}

#[tokio::test]
async fn batched_reads_do_not_scale_with_rows() {
    let _ = tracing_subscriber::registry()
        .with(tracing_subscriber::filter::LevelFilter::INFO)
        .with(QueryCounter)
        .try_init();

    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let (res, queries) = measured(client.get(format!(
        "{base_url}/formulations?include_sources=true&limit=100"
    )))
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_bounded("/formulations?include_sources=true", queries, 5);

    let (res, queries) = measured(client.get(format!("{base_url}/formulations/1"))).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_bounded("/formulations/1", queries, 5);

    // Eight regimens share one formulation; a per-regimen lookup would show up
    // as eight statements here.
    let regimens = (0..8)
        .map(|index| {
            serde_json::json!({
                "formulation_id": 1,
                "label": format!("Series {index}"),
                "dose_mg": 100 + index * 10,
                "interval_days": 7
            })
        })
        .collect::<Vec<_>>();
    let (res, queries) = measured(client.post(format!("{base_url}/plot")).json(
        &serde_json::json!({
            "duration_days": 14,
            "step_hours": 12,
            "regimens": regimens
        }),
    ))
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_bounded("POST /plot", queries, 3);
}
