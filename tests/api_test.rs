use std::sync::Arc;

use db_common::{auth::AuthConfig, cache::CacheConfig};
use pharma_db::{
    database,
    middlewares::{
        cache::cache_headers,
        locale::{Locale, locale_middleware},
    },
    models::{
        category::CategoryResponse,
        compound::{CompoundDetail, CompoundQueryParams, PaginatedCompounds},
        formulation::{FormulationQueryParams, FormulationResponse, PaginatedFormulations},
        model::ModelResponse,
        plot::{PlotQueryParams, PlotResponse},
        source::{PaginatedSources, SourceQueryParams, SourceResponse},
    },
    services::{categories, compounds, formulations, models, plot, sources},
};
use reqwest::StatusCode;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use serde::{Deserialize, Serialize};
use serde_json::Value;

struct AppState {
    db: DatabaseConnection,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    database: &'static str,
}

async fn health_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let statement = Statement::from_string(DatabaseBackend::Sqlite, "SELECT 1".to_owned());
    match state.db.query_one_raw(statement).await {
        Ok(_) => (
            StatusCode::OK,
            axum::Json(HealthResponse {
                status: "ok",
                database: "ok",
            }),
        )
            .into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(HealthResponse {
                status: "degraded",
                database: "down",
            }),
        )
            .into_response(),
    }
}

async fn categories_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    locale: Locale,
) -> Result<axum::Json<Vec<CategoryResponse>>, (StatusCode, String)> {
    categories::list(&state.db, locale.as_str())
        .await
        .map(axum::Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn compounds_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    locale: Locale,
    axum::extract::Query(params): axum::extract::Query<CompoundQueryParams>,
) -> Result<axum::Json<PaginatedCompounds>, (StatusCode, String)> {
    compounds::list(&state.db, locale.as_str(), params)
        .await
        .map(axum::Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn compound_get_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    locale: Locale,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<axum::Json<CompoundDetail>, (StatusCode, String)> {
    compounds::get_by_id(&state.db, locale.as_str(), &id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(axum::Json)
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Not found".into()))
}

async fn compound_formulations_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    locale: Locale,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<Vec<FormulationResponse>>, (StatusCode, String)> {
    formulations::list_for_compound(&state.db, locale.as_str(), id)
        .await
        .map(axum::Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn formulations_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    locale: Locale,
    axum::extract::Query(params): axum::extract::Query<FormulationQueryParams>,
) -> Result<axum::Json<PaginatedFormulations>, (StatusCode, String)> {
    formulations::list(&state.db, locale.as_str(), params)
        .await
        .map(axum::Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct IncQuery {
    include_sources: Option<bool>,
}

async fn formulation_get_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    locale: Locale,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::extract::Query(q): axum::extract::Query<IncQuery>,
) -> Result<axum::Json<FormulationResponse>, (StatusCode, String)> {
    formulations::get_by_id(
        &state.db,
        locale.as_str(),
        id,
        q.include_sources.unwrap_or(false),
    )
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map(axum::Json)
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Not found".into()))
}

async fn formulation_sources_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<Vec<SourceResponse>>, (StatusCode, String)> {
    sources::list_for_formulation(&state.db, id)
        .await
        .map(axum::Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn plot_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    locale: Locale,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::extract::Query(params): axum::extract::Query<PlotQueryParams>,
) -> Result<axum::Json<PlotResponse>, (StatusCode, String)> {
    plot::simulate_plot(&state.db, locale.as_str(), id, params)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(axum::Json)
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Not found".into()))
}

async fn models_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Result<axum::Json<Vec<ModelResponse>>, (StatusCode, String)> {
    models::list(&state.db)
        .await
        .map(axum::Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn sources_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::Query(params): axum::extract::Query<SourceQueryParams>,
) -> Result<axum::Json<PaginatedSources>, (StatusCode, String)> {
    sources::list(&state.db, params)
        .await
        .map(axum::Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn spawn_test_server() -> (String, DatabaseConnection) {
    let db = database::connect_with_url("sqlite::memory:").await.unwrap();
    let state = Arc::new(AppState { db: db.clone() });

    let app = axum::Router::new()
        .route("/health", axum::routing::get(health_handler))
        .route("/categories", axum::routing::get(categories_handler))
        .route("/compounds", axum::routing::get(compounds_handler))
        .route("/compounds/{id}", axum::routing::get(compound_get_handler))
        .route(
            "/compounds/{id}/formulations",
            axum::routing::get(compound_formulations_handler),
        )
        .route("/formulations", axum::routing::get(formulations_handler))
        .route(
            "/formulations/{id}",
            axum::routing::get(formulation_get_handler),
        )
        .route(
            "/formulations/{id}/sources",
            axum::routing::get(formulation_sources_handler),
        )
        .route("/formulations/{id}/plot", axum::routing::get(plot_handler))
        .route("/models", axum::routing::get(models_handler))
        .route("/sources", axum::routing::get(sources_handler))
        .layer(axum::middleware::from_fn(locale_middleware))
        .layer(axum::middleware::from_fn(cache_headers(CacheConfig::all())))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{addr}"), db)
}

#[tokio::test]
async fn test_forward_auth_guards_mutations() {
    async fn ok() -> &'static str {
        "ok"
    }

    let app = axum::Router::new()
        .route("/mutate", axum::routing::post(ok))
        .route("/read", axum::routing::get(ok))
        .route("/plot", axum::routing::post(ok))
        .layer(axum::middleware::from_fn(
            pharma_db::middlewares::auth::require_admin(
                AuthConfig::new("pharma-admin").allow_public_post(&["/plot", "/plot/cycle"]),
            ),
        ))
        .layer(axum::middleware::from_fn(locale_middleware));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();

    // Mutations need the admin group.
    let res = client
        .post(format!("{base_url}/mutate"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // The rejection is generic: it must not reveal the required group name.
    let body = res.text().await.unwrap();
    assert!(body.contains("\"error\""));
    assert!(!body.contains("pharma-admin"));
    assert!(!body.contains("group"));

    // ...and it is translated with the request locale.
    let res = client
        .post(format!("{base_url}/mutate"))
        .header("Accept-Language", "pt")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(res.text().await.unwrap().contains("Não tem acesso"));

    let res = client
        .post(format!("{base_url}/mutate"))
        .header("Remote-Groups", "admins,food-admin")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = client
        .post(format!("{base_url}/mutate"))
        .header("Remote-Groups", "admins, pharma-admin")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Reads and read-only simulations stay public.
    let res = client.get(format!("{base_url}/read")).send().await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = client
        .post(format!("{base_url}/plot"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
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
