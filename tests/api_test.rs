use std::sync::Arc;

use pharma_db::{
    database,
    models::{
        category::CategoryResponse,
        compound::{CompoundDetail, PaginatedCompounds},
        formulation::{FormulationResponse, PaginatedFormulations},
        model::ModelResponse,
        plot::PlotResponse,
        source::{PaginatedSources, SourceResponse},
    },
};
use reqwest::StatusCode;
use sea_orm::DatabaseConnection;
use serde_json::Value;

async fn spawn_test_server() -> (String, DatabaseConnection) {
    let db = database::connect_with_url("sqlite::memory:").await.unwrap();
    let app = pharma_db::app::router(Arc::new(pharma_db::app::AppState::new(db.clone())));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{addr}"), db)
}

#[tokio::test]
async fn test_forward_auth_guards_mutations() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();
    let payload = serde_json::json!({
        "slug": "auth-probe",
        "category_id": 1,
        "name": "Auth Probe",
        "aliases": []
    });

    let res = client
        .post(format!("{base_url}/compounds"))
        .json(&payload)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // The rejection is generic: it must not reveal the required group name.
    let body = res.text().await.unwrap();
    assert!(body.contains("\"error\""));
    assert!(!body.contains("pharma-admin"));

    let res = client
        .post(format!("{base_url}/compounds"))
        .header("Accept-Language", "pt")
        .json(&payload)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(res.text().await.unwrap().contains("Não tem acesso"));

    let res = client
        .post(format!("{base_url}/compounds"))
        .header("Remote-Groups", "admins,food-admin")
        .json(&payload)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = client
        .post(format!("{base_url}/compounds"))
        .header("Remote-Groups", "admins, pharma-admin")
        .json(&payload)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created: CompoundDetail = res.json().await.unwrap();
    assert_eq!(created.name, "Auth Probe");

    // Reads and read-only simulations stay public.
    let res = client
        .get(format!("{base_url}/categories"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = client
        .post(format!("{base_url}/plot"))
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap();
    assert_ne!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_health() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .get(format!("{base_url}/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let json: Value = res.json().await.unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["database"], "ok");
}

#[tokio::test]
async fn test_categories_localized() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    // English
    let res = client
        .get(format!("{base_url}/categories"))
        .header("Accept-Language", "en")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cats: Vec<CategoryResponse> = res.json().await.unwrap();
    assert_eq!(cats.len(), 4);
    assert_eq!(cats[0].name, "Steroids");

    // Portuguese
    let res_pt = client
        .get(format!("{base_url}/categories"))
        .header("Accept-Language", "pt")
        .send()
        .await
        .unwrap();
    assert_eq!(res_pt.status(), StatusCode::OK);
    let cats_pt: Vec<CategoryResponse> = res_pt.json().await.unwrap();
    assert_eq!(cats_pt[0].name, "Esteroides");

    // French
    let res_fr = client
        .get(format!("{base_url}/categories"))
        .header("Accept-Language", "fr")
        .send()
        .await
        .unwrap();
    assert_eq!(res_fr.status(), StatusCode::OK);
    let cats_fr: Vec<CategoryResponse> = res_fr.json().await.unwrap();
    assert_eq!(cats_fr[0].name, "Stéroïdes");
}

#[tokio::test]
async fn test_formulation_1_response_format() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .get(format!("{base_url}/formulations/1"))
        .header("Accept-Language", "en")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let json: Value = res.json().await.unwrap();

    // Verify formulation matches exact format requested:
    assert_eq!(json["id"], 1);
    assert_eq!(json["compound"]["id"], 1);
    assert_eq!(json["compound"]["name"], "Testosterone");
    assert_eq!(json["compound"]["category"], "Steroids");

    assert_eq!(json["formulation"]["name"], "Enanthate");
    assert_eq!(json["formulation"]["half_life"]["value"], 7.19);
    assert_eq!(json["formulation"]["half_life"]["unit"], "days");

    assert_eq!(json["formulation"]["cmax"]["value"], 11.3095);
    assert!(json["formulation"]["cmax"]["unit"].is_null());

    assert_eq!(json["formulation"]["tmax"]["value"], 1.3875);
    assert!(json["formulation"]["tmax"]["unit"].is_null());

    assert_eq!(json["formulation"]["bioavailability"], 0.72);

    assert_eq!(json["model"]["name"], "Advanced + Linear Regression");
    assert!(json["model"]["version"].is_null());

    assert_eq!(json["data_quality"], "unverified");
    assert_eq!(json["sources"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn test_compounds_search_and_get() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    // Search for "testo"
    let res = client
        .get(format!("{base_url}/compounds?search=testo"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let data: PaginatedCompounds = res.json().await.unwrap();
    assert!(!data.data.is_empty());
    assert_eq!(data.data[0].slug, "testosterone");

    // Get compound by slug
    let res = client
        .get(format!("{base_url}/compounds/testosterone"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let detail: CompoundDetail = res.json().await.unwrap();
    assert_eq!(detail.name, "Testosterone");
    assert_eq!(detail.category, "Steroids");
    assert!(!detail.formulations.is_empty());

    // List formulations for compound
    let res = client
        .get(format!("{base_url}/compounds/{}/formulations", detail.id))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let forms: Vec<FormulationResponse> = res.json().await.unwrap();
    assert!(!forms.is_empty());
    assert_eq!(forms[0].formulation.name.as_deref(), Some("Enanthate"));
}

#[tokio::test]
async fn test_formulation_sources() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .get(format!("{base_url}/formulations/1/sources"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let sources: Vec<SourceResponse> = res.json().await.unwrap();
    assert_eq!(sources.len(), 2);
    assert!(
        sources[0]
            .url
            .as_deref()
            .unwrap()
            .contains("ncbi.nlm.nih.gov/pmc")
    );

    // Global sources endpoint
    let res = client
        .get(format!("{base_url}/sources?limit=5"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let data: PaginatedSources = res.json().await.unwrap();
    assert_eq!(data.data.len(), 5);
}

#[tokio::test]
async fn test_models() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .get(format!("{base_url}/models"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let m_list: Vec<ModelResponse> = res.json().await.unwrap();
    assert_eq!(m_list.len(), 3);
    let ids: Vec<&str> = m_list.iter().map(|m| m.id.as_str()).collect();
    assert!(ids.contains(&"basic"));
    assert!(ids.contains(&"advanced"));
    assert!(ids.contains(&"advanced_linear_regression"));
}

#[tokio::test]
async fn test_plot_endpoint() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .get(format!(
            "{base_url}/formulations/1/plot?dose=250&interval=7&days=28&step_hours=6"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let plot: PlotResponse = res.json().await.unwrap();

    assert_eq!(plot.formulation_id, 1);
    assert_eq!(plot.compound_name, "Testosterone");
    assert_eq!(plot.dose_mg, 250.0);
    assert_eq!(plot.interval_days, 7.0);
    assert_eq!(plot.duration_days, 28.0);
    assert!(!plot.points.is_empty());
    assert!(plot.summary.peak_concentration > 0.0);
    assert!(plot.summary.average_concentration > 0.0);
}

#[tokio::test]
async fn test_cache_headers_and_vary() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .get(format!("{base_url}/compounds"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    assert!(res.headers().contains_key("etag"));
    assert_eq!(
        res.headers().get("cache-control").unwrap(),
        "public, max-age=60"
    );
    assert_eq!(res.headers().get("vary").unwrap(), "Accept-Language");

    let etag = res
        .headers()
        .get("etag")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    // Conditional GET with If-None-Match
    let res_cached = client
        .get(format!("{base_url}/compounds"))
        .header("If-None-Match", etag)
        .send()
        .await
        .unwrap();
    assert_eq!(res_cached.status(), StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn test_formulations_list_batches_sources() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .get(format!(
            "{base_url}/formulations?include_sources=true&limit=100"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let page: PaginatedFormulations = res.json().await.unwrap();
    let formulation = page.data.iter().find(|row| row.id == 1).unwrap();
    assert_eq!(formulation.sources.len(), 2);

    // Without the flag the same row carries no sources.
    let res = client
        .get(format!("{base_url}/formulations/1"))
        .send()
        .await
        .unwrap();
    let detail: FormulationResponse = res.json().await.unwrap();
    assert!(detail.sources.is_empty());
}

#[tokio::test]
async fn test_cycle_plot_reuses_repeated_formulations() {
    let (base_url, _db) = spawn_test_server().await;
    let client = reqwest::Client::new();

    let res = client
        .post(format!("{base_url}/plot"))
        .json(&serde_json::json!({
            "duration_days": 14,
            "step_hours": 12,
            "regimens": [
                {
                    "formulation_id": 1,
                    "dose_mg": 250,
                    "interval_days": 7
                },
                {
                    "formulation_id": 1,
                    "label": "Second series",
                    "dose_mg": 100,
                    "interval_days": 3.5
                }
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let plot: pharma_db::models::plot::CyclePlotResponse = res.json().await.unwrap();
    assert_eq!(plot.series.len(), 2);
    assert!(!plot.timeline.is_empty());
}
