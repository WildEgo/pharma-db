use std::{sync::Arc, time::Duration};

use anyhow::Result;
use axum::{
    Json, Router,
    extract::{FromRequest, FromRequestParts, Path, Query, Request, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use pharma_db::{
    database, logging,
    middlewares::{
        auth::require_admin,
        cache::cache_headers,
        locale::{Locale, locale_middleware},
    },
    models::{
        PaginationMeta,
        category::CategoryResponse,
        compound::{
            CompoundCreateRequest, CompoundDetail, CompoundQueryParams, CompoundSortField,
            CompoundSummary, CompoundUpdateRequest, FormulationBrief, PaginatedCompounds,
            SortOrder,
        },
        formulation::{
            CompoundReference, FormulationCreateRequest, FormulationDetails,
            FormulationQueryParams, FormulationResponse, FormulationSortField,
            FormulationUpdateRequest, ModelReference, PaginatedFormulations, ValueWithUnit,
        },
        model::ModelResponse,
        plot::{
            CyclePlotPoint, CyclePlotRequest, CyclePlotResponse, CycleRegimenItem, CycleSummary,
            DoseEvent, PharmacokineticOverrides, PlotPoint, PlotQueryParams, PlotResponse,
            PlotSummary, RegimenSeriesInfo,
        },
        source::{PaginatedSources, SourceQueryParams, SourceResponse},
    },
    services::{MutationError, categories, compounds, formulations, models, plot, sources},
};
use scalar_api_reference::axum::router;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use tower_http::{
    compression::CompressionLayer,
    trace::{DefaultMakeSpan, DefaultOnFailure, TraceLayer},
};
use tracing::{Level, Span, debug, error, info, warn};
use utoipa::OpenApi;

struct AppState {
    db: DatabaseConnection,
}

#[derive(Debug)]
enum AppError {
    NotFound(String),
    BadRequest(String),
    Conflict(String),
    Internal(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AppError::NotFound(msg) => (StatusCode::NOT_FOUND, msg),
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg),
            AppError::Conflict(msg) => (StatusCode::CONFLICT, msg),
            AppError::Internal(msg) => {
                error!(error = %msg, "internal error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong".into(),
                )
            }
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}

impl From<sea_orm::error::DbErr> for AppError {
    fn from(err: sea_orm::error::DbErr) -> Self {
        match err {
            sea_orm::error::DbErr::RecordNotFound(_e) => {
                AppError::NotFound("Resource not found".into())
            }
            sea_orm::error::DbErr::Custom(msg) => AppError::BadRequest(msg),
            other => {
                let message = other.to_string();
                if message.contains("UNIQUE constraint failed") {
                    AppError::Conflict("Resource already exists".into())
                } else if message.contains("FOREIGN KEY constraint failed") {
                    AppError::BadRequest("Referenced resource does not exist".into())
                } else {
                    AppError::Internal(message)
                }
            }
        }
    }
}

impl From<MutationError> for AppError {
    fn from(err: MutationError) -> Self {
        match err {
            MutationError::NotFound(msg) => AppError::NotFound(msg),
            MutationError::Invalid(msg) => AppError::BadRequest(msg),
            MutationError::Conflict(msg) => AppError::Conflict(msg),
            MutationError::Db(err) => AppError::from(err),
        }
    }
}

const SLOW_REQUEST: Duration = Duration::from_millis(100);

/// `Query<T>` that rejects with the API's JSON error envelope instead of
/// axum's plain-text body, so invalid parameters look like every other error.
struct ApiQuery<T>(T);

impl<T, S> FromRequestParts<S> for ApiQuery<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(value) = Query::<T>::from_request_parts(parts, state)
            .await
            .map_err(|err| AppError::BadRequest(err.body_text()))?;

        Ok(ApiQuery(value))
    }
}

/// `Json<T>` that rejects with the API's JSON error envelope instead of
/// axum's plain-text body.
struct ApiJson<T>(T);

impl<T, S> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value) = Json::<T>::from_request(req, state)
            .await
            .map_err(|err| AppError::BadRequest(err.body_text()))?;

        Ok(ApiJson(value))
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct HealthResponse {
    status: &'static str,
    database: &'static str,
}

/// Liveness probe that also proves the database answers a query.
#[utoipa::path(
    get,
    path = "/health",
    operation_id = "health.check",
    description = "Liveness and database readiness probe.",
    tag = "Health",
    responses(
        (status = 200, description = "The API is up and the database answers", body = HealthResponse),
        (status = 503, description = "The database is unavailable", body = HealthResponse),
    ),
)]
async fn health(State(state): State<Arc<AppState>>) -> Response {
    let statement = Statement::from_string(DatabaseBackend::Sqlite, "SELECT 1".to_owned());

    match state.db.query_one_raw(statement).await {
        Ok(_) => (
            StatusCode::OK,
            Json(HealthResponse {
                status: "ok",
                database: "ok",
            }),
        )
            .into_response(),
        Err(err) => {
            error!(error = %err, "health check failed");

            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(HealthResponse {
                    status: "degraded",
                    database: "down",
                }),
            )
                .into_response()
        }
    }
}

/// List all pharmaceutical categories with localized names and compound counts.
#[utoipa::path(
    get,
    path = "/categories",
    operation_id = "categories.list",
    description = "List all compound categories (e.g. Steroids, Peptides, SARMs, Pharmaceuticals). Localized with Accept-Language header.",
    tag = "Categories",
    params(
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "List of categories", body = Vec<CategoryResponse>),
    ),
)]
async fn list_categories(
    State(state): State<Arc<AppState>>,
    locale: Locale,
) -> Result<Json<Vec<CategoryResponse>>, AppError> {
    Ok(Json(categories::list(&state.db, locale.as_str()).await?))
}

/// Search and list compounds with filtering and pagination.
#[utoipa::path(
    get,
    path = "/compounds",
    operation_id = "compounds.list",
    description = "Search and list compounds. Supports full-text search across names and aliases, filtering by category, and sorting.",
    tag = "Compounds",
    params(
        ("search" = Option<String>, Query, description = "Search query matching compound names or trade aliases (e.g. 'testo', 'deca', 'ozempic')"),
        ("category" = Option<String>, Query, description = "Filter by category slug or id (e.g. 'steroids', 'peptides')"),
        ("page" = Option<i64>, Query, description = "Page number (1-based, default 1)"),
        ("limit" = Option<i64>, Query, description = "Page size (default 20, max 100)"),
        ("sort" = Option<CompoundSortField>, Query, description = "Field to sort by: id, name, category, formulations"),
        ("order" = Option<SortOrder>, Query, description = "Sort direction: asc or desc"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "Paginated list of compounds", body = PaginatedCompounds),
    ),
)]
async fn list_compounds(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    ApiQuery(params): ApiQuery<CompoundQueryParams>,
) -> Result<Json<PaginatedCompounds>, AppError> {
    Ok(Json(
        compounds::list(&state.db, locale.as_str(), params).await?,
    ))
}

/// Get detailed compound information by id or slug.
#[utoipa::path(
    get,
    path = "/compounds/{id}",
    operation_id = "compounds.get",
    description = "Get detailed compound info by numeric id or slug (e.g. 1 or 'testosterone'), including aliases and formulation summaries.",
    tag = "Compounds",
    params(
        ("id" = String, Path, description = "Compound ID or slug"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "Detailed compound info", body = CompoundDetail),
        (status = 404, description = "Compound not found"),
    ),
)]
async fn get_compound(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    Path(id): Path<String>,
) -> Result<Json<CompoundDetail>, AppError> {
    compounds::get_by_id(&state.db, locale.as_str(), &id)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::NotFound(format!("Compound '{id}' not found")))
}

/// Create a compound with its category, localized names and aliases.
#[utoipa::path(
    post,
    path = "/compounds",
    operation_id = "compounds.create",
    description = "Create a compound. The slug must be unique and the category must exist.",
    tag = "Compounds",
    request_body = CompoundCreateRequest,
    params(
        ("Remote-Groups" = Option<String>, Header, description = "Forward-auth groups injected by the reverse proxy; must contain `pharma-admin`"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale for the response: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 201, description = "The compound was created", body = CompoundDetail),
        (status = 400, description = "Invalid payload or unknown category"),
        (status = 403, description = "The `Remote-Groups` header does not contain `pharma-admin`"),
        (status = 409, description = "The slug is already in use"),
    ),
)]
async fn create_compound(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    ApiJson(payload): ApiJson<CompoundCreateRequest>,
) -> Result<(StatusCode, Json<CompoundDetail>), AppError> {
    let compound = compounds::create(&state.db, locale.as_str(), payload).await?;
    Ok((StatusCode::CREATED, Json(compound)))
}

/// Update a compound; omitted fields keep their current value.
#[utoipa::path(
    patch,
    path = "/compounds/{id}",
    operation_id = "compounds.update",
    description = "Update a compound by id or slug. Omitted fields keep their value; `locales` entries are added or updated, while `aliases` replaces its previous set.",
    tag = "Compounds",
    request_body = CompoundUpdateRequest,
    params(
        ("id" = String, Path, description = "Compound ID or slug"),
        ("Remote-Groups" = Option<String>, Header, description = "Forward-auth groups injected by the reverse proxy; must contain `pharma-admin`"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale for the response: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "The updated compound", body = CompoundDetail),
        (status = 400, description = "Invalid payload or unknown category"),
        (status = 403, description = "The `Remote-Groups` header does not contain `pharma-admin`"),
        (status = 404, description = "Compound not found"),
        (status = 409, description = "The slug is already in use"),
    ),
)]
async fn update_compound(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    Path(id): Path<String>,
    ApiJson(payload): ApiJson<CompoundUpdateRequest>,
) -> Result<Json<CompoundDetail>, AppError> {
    Ok(Json(
        compounds::update(&state.db, locale.as_str(), &id, payload).await?,
    ))
}

/// Delete a compound and everything that belongs to it.
#[utoipa::path(
    delete,
    path = "/compounds/{id}",
    operation_id = "compounds.delete",
    description = "Delete a compound by id or slug. Its formulations, locales and aliases are removed with it.",
    tag = "Compounds",
    params(
        ("id" = String, Path, description = "Compound ID or slug"),
        ("Remote-Groups" = Option<String>, Header, description = "Forward-auth groups injected by the reverse proxy; must contain `pharma-admin`"),
    ),
    responses(
        (status = 204, description = "The compound was deleted"),
        (status = 403, description = "The `Remote-Groups` header does not contain `pharma-admin`"),
        (status = 404, description = "Compound not found"),
    ),
)]
async fn delete_compound(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    compounds::delete(&state.db, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// List all formulations belonging to a compound.
#[utoipa::path(
    get,
    path = "/compounds/{id}/formulations",
    operation_id = "compounds.listFormulations",
    description = "List all formulations associated with a specific compound ID.",
    tag = "Compounds",
    params(
        ("id" = i64, Path, description = "Compound ID"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "List of formulation responses", body = Vec<FormulationResponse>),
        (status = 404, description = "Compound not found"),
    ),
)]
async fn list_compound_formulations(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    Path(id): Path<i64>,
) -> Result<Json<Vec<FormulationResponse>>, AppError> {
    compounds::get_by_id(&state.db, locale.as_str(), &id.to_string())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Compound {id} not found")))?;

    Ok(Json(
        formulations::list_for_compound(&state.db, locale.as_str(), id).await?,
    ))
}

/// List and search formulations across all compounds.
#[utoipa::path(
    get,
    path = "/formulations",
    operation_id = "formulations.list",
    description = "Search and list formulations with half-life bounds and model filtering.",
    tag = "Formulations",
    params(
        ("search" = Option<String>, Query, description = "Search query across formulation names or compound names"),
        ("compound_id" = Option<i64>, Query, description = "Filter by compound ID"),
        ("category" = Option<String>, Query, description = "Filter by category slug"),
        ("model" = Option<String>, Query, description = "Filter by model name (e.g. 'Advanced', 'Basic')"),
        ("half_life[gte]" = Option<f64>, Query, description = "Minimum half-life in days"),
        ("half_life[lte]" = Option<f64>, Query, description = "Maximum half-life in days"),
        ("bioavailability[gte]" = Option<f64>, Query, description = "Minimum bioavailability (0.0 to 1.0)"),
        ("bioavailability[lte]" = Option<f64>, Query, description = "Maximum bioavailability (0.0 to 1.0)"),
        ("include_sources" = Option<bool>, Query, description = "Whether to include nested scientific sources array (default false)"),
        ("page" = Option<i64>, Query, description = "Page number (1-based, default 1)"),
        ("limit" = Option<i64>, Query, description = "Page size (default 20, max 100)"),
        ("sort" = Option<FormulationSortField>, Query, description = "Sort field"),
        ("order" = Option<SortOrder>, Query, description = "Sort order: asc or desc"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "Paginated list of formulations", body = PaginatedFormulations),
    ),
)]
async fn list_formulations(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    ApiQuery(params): ApiQuery<FormulationQueryParams>,
) -> Result<Json<PaginatedFormulations>, AppError> {
    Ok(Json(
        formulations::list(&state.db, locale.as_str(), params).await?,
    ))
}

/// Get a formulation by ID.
#[utoipa::path(
    get,
    path = "/formulations/{id}",
    operation_id = "formulations.get",
    description = "Get detailed formulation parameters (half_life, cmax, tmax, bioavailability, model, data quality). Matches SteroidPlotter schema.",
    tag = "Formulations",
    params(
        ("id" = i64, Path, description = "Formulation ID"),
        ("include_sources" = Option<bool>, Query, description = "Whether to populate sources array (default false)"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "Formulation details", body = FormulationResponse),
        (status = 404, description = "Formulation not found"),
    ),
)]
async fn get_formulation(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    Path(id): Path<i64>,
    Query(query): Query<IncludeSourcesQuery>,
) -> Result<Json<FormulationResponse>, AppError> {
    formulations::get_by_id(
        &state.db,
        locale.as_str(),
        id,
        query.include_sources.unwrap_or(false),
    )
    .await?
    .map(Json)
    .ok_or_else(|| AppError::NotFound(format!("Formulation {id} not found")))
}

/// Create a formulation for a compound.
#[utoipa::path(
    post,
    path = "/formulations",
    operation_id = "formulations.create",
    description = "Create a pharmacokinetic formulation. The compound must exist; `half_life_days` must be positive and `bioavailability` between 0 and 1.",
    tag = "Formulations",
    request_body = FormulationCreateRequest,
    params(
        ("Remote-Groups" = Option<String>, Header, description = "Forward-auth groups injected by the reverse proxy; must contain `pharma-admin`"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale for the response: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 201, description = "The formulation was created", body = FormulationResponse),
        (status = 400, description = "Invalid payload or unknown compound"),
        (status = 403, description = "The `Remote-Groups` header does not contain `pharma-admin`"),
    ),
)]
async fn create_formulation(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    ApiJson(payload): ApiJson<FormulationCreateRequest>,
) -> Result<(StatusCode, Json<FormulationResponse>), AppError> {
    let formulation = formulations::create(&state.db, locale.as_str(), payload).await?;
    Ok((StatusCode::CREATED, Json(formulation)))
}

/// Update a formulation; omitted fields keep their value, `null` clears.
#[utoipa::path(
    patch,
    path = "/formulations/{id}",
    operation_id = "formulations.update",
    description = "Update a formulation. Omitted fields keep their value; an explicit `null` clears a nullable column.",
    tag = "Formulations",
    request_body = FormulationUpdateRequest,
    params(
        ("id" = i64, Path, description = "Formulation ID"),
        ("Remote-Groups" = Option<String>, Header, description = "Forward-auth groups injected by the reverse proxy; must contain `pharma-admin`"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale for the response: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "The updated formulation", body = FormulationResponse),
        (status = 400, description = "Invalid payload or unknown compound"),
        (status = 403, description = "The `Remote-Groups` header does not contain `pharma-admin`"),
        (status = 404, description = "Formulation not found"),
    ),
)]
async fn update_formulation(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<FormulationUpdateRequest>,
) -> Result<Json<FormulationResponse>, AppError> {
    Ok(Json(
        formulations::update(&state.db, locale.as_str(), id, payload).await?,
    ))
}

/// Delete a formulation and its localized names and source links.
#[utoipa::path(
    delete,
    path = "/formulations/{id}",
    operation_id = "formulations.delete",
    description = "Delete a formulation and its localized names and source links.",
    tag = "Formulations",
    params(
        ("id" = i64, Path, description = "Formulation ID"),
        ("Remote-Groups" = Option<String>, Header, description = "Forward-auth groups injected by the reverse proxy; must contain `pharma-admin`"),
    ),
    responses(
        (status = 204, description = "The formulation was deleted"),
        (status = 403, description = "The `Remote-Groups` header does not contain `pharma-admin`"),
        (status = 404, description = "Formulation not found"),
    ),
)]
async fn delete_formulation(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    formulations::delete(&state.db, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct IncludeSourcesQuery {
    include_sources: Option<bool>,
}

/// Get scientific references and clinical literature for a formulation.
#[utoipa::path(
    get,
    path = "/formulations/{id}/sources",
    operation_id = "formulations.getSources",
    description = "Get scientific papers, PMC/PubMed references, and clinical notes for this formulation.",
    tag = "Formulations",
    params(
        ("id" = i64, Path, description = "Formulation ID"),
    ),
    responses(
        (status = 200, description = "List of scientific references", body = Vec<SourceResponse>),
        (status = 404, description = "Formulation not found"),
    ),
)]
async fn get_formulation_sources(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<SourceResponse>>, AppError> {
    formulations::get_by_id(&state.db, "en", id, false)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Formulation {id} not found")))?;

    Ok(Json(sources::list_for_formulation(&state.db, id).await?))
}

/// Simulate and generate pharmacokinetic concentration curve points for plotting a single formulation.
#[utoipa::path(
    get,
    path = "/formulations/{id}/plot",
    operation_id = "formulations.plot",
    description = "Calculate concentration-time points (t, C(t)) and summary metrics (peak, trough, accumulation) for visualization.",
    tag = "Formulations",
    params(
        ("id" = i64, Path, description = "Formulation ID"),
        ("dose" = Option<f64>, Query, description = "Dose in milligrams (default 100.0)"),
        ("interval" = Option<f64>, Query, description = "Dosing interval in days (default 7.0 for weekly, 0.0 for single dose)"),
        ("days" = Option<f64>, Query, description = "Simulation duration in days (default 28.0)"),
        ("step_hours" = Option<f64>, Query, description = "Simulation step in hours (default 4.0)"),
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "Concentration curve points and summary", body = PlotResponse),
        (status = 404, description = "Formulation not found"),
    ),
)]
async fn plot_formulation(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    Path(id): Path<i64>,
    ApiQuery(params): ApiQuery<PlotQueryParams>,
) -> Result<Json<PlotResponse>, AppError> {
    plot::simulate_plot(&state.db, locale.as_str(), id, params)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::NotFound(format!("Formulation {id} not found")))
}

/// Simulate a multi-compound cycle or custom dosing regimen on a synchronized timeline.
#[utoipa::path(
    post,
    path = "/plot",
    operation_id = "plot.simulateCycle",
    description = "Simulate multi-compound steroid stacks or custom dosing schedules (Option B). Generates synchronized concentration curves per compound and aggregate totals, with front-loading and kickstart support.",
    tag = "Plotting",
    request_body = CyclePlotRequest,
    params(
        ("Accept-Language" = Option<String>, Header, description = "Preferred locale: en, pt, es, fr (default en)"),
    ),
    responses(
        (status = 200, description = "Synchronized timeline and summary metrics across all compounds", body = CyclePlotResponse),
        (status = 400, description = "Invalid regimen payload"),
        (status = 404, description = "A referenced formulation ID was not found"),
    ),
)]
async fn simulate_cycle_plot(
    State(state): State<Arc<AppState>>,
    locale: Locale,
    ApiJson(payload): ApiJson<CyclePlotRequest>,
) -> Result<Json<CyclePlotResponse>, AppError> {
    Ok(Json(
        plot::simulate_cycle(&state.db, locale.as_str(), payload).await?,
    ))
}

/// List available pharmacokinetic models.
#[utoipa::path(
    get,
    path = "/models",
    operation_id = "models.list",
    description = "List available pharmacokinetic calculation models (Basic 1-compartment, Advanced Bateman, Advanced + Linear Regression).",
    tag = "Models",
    responses(
        (status = 200, description = "List of pharmacokinetic models", body = Vec<ModelResponse>),
    ),
)]
async fn list_models(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ModelResponse>>, AppError> {
    Ok(Json(models::list(&state.db).await?))
}

/// List scientific references across the entire pharmaceutical catalog.
#[utoipa::path(
    get,
    path = "/sources",
    operation_id = "sources.list",
    description = "Search and list all scientific references, PubMed studies, and journal articles.",
    tag = "Sources",
    params(
        ("search" = Option<String>, Query, description = "Search query for studies and references"),
        ("formulation_id" = Option<i64>, Query, description = "Filter by formulation ID"),
        ("page" = Option<i64>, Query, description = "Page number (1-based, default 1)"),
        ("limit" = Option<i64>, Query, description = "Page size (default 20, max 100)"),
    ),
    responses(
        (status = 200, description = "Paginated scientific references", body = PaginatedSources),
    ),
)]
async fn list_sources(
    State(state): State<Arc<AppState>>,
    ApiQuery(params): ApiQuery<SourceQueryParams>,
) -> Result<Json<PaginatedSources>, AppError> {
    Ok(Json(sources::list(&state.db, params).await?))
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Pharma DB API",
        version = env!("CARGO_PKG_VERSION"),
        description = "Pharmacokinetics and pharmaceutical database API for steroid plotting, search, cycle simulation, and clinical references with multi-locale support."
    ),
    paths(
        health,
        list_categories,
        list_compounds,
        get_compound,
        create_compound,
        update_compound,
        delete_compound,
        list_compound_formulations,
        list_formulations,
        create_formulation,
        update_formulation,
        delete_formulation,
        get_formulation,
        get_formulation_sources,
        plot_formulation,
        simulate_cycle_plot,
        list_models,
        list_sources,
    ),
    components(schemas(
        HealthResponse,
        CategoryResponse,
        CompoundSummary,
        CompoundDetail,
        CompoundCreateRequest,
        CompoundUpdateRequest,
        FormulationCreateRequest,
        FormulationUpdateRequest,
        FormulationBrief,
        PaginatedCompounds,
        CompoundSortField,
        SortOrder,
        CompoundReference,
        ValueWithUnit,
        FormulationDetails,
        ModelReference,
        FormulationResponse,
        PaginatedFormulations,
        FormulationSortField,
        ModelResponse,
        SourceResponse,
        PaginatedSources,
        PlotPoint,
        PlotSummary,
        PlotResponse,
        CyclePlotRequest,
        CycleRegimenItem,
        DoseEvent,
        PharmacokineticOverrides,
        CyclePlotResponse,
        CyclePlotPoint,
        RegimenSeriesInfo,
        CycleSummary,
        PaginationMeta,
    )),
)]
struct ApiDoc;

async fn openapi() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

async fn docs_redirect() -> Redirect {
    Redirect::permanent("/docs")
}

#[tokio::main]
async fn main() -> Result<()> {
    // `pharma-db --openapi` prints the schema and exits before any database or
    // network setup. The release workflow uses this to publish openapi.json.
    if std::env::args().skip(1).any(|arg| arg == "--openapi") {
        println!("{}", ApiDoc::openapi().to_pretty_json()?);
        return Ok(());
    }

    logging::init();

    let db = database::connect().await?;
    let state = Arc::new(AppState { db });

    let app = Router::new()
        .route("/", get(docs_redirect))
        .route("/health", get(health))
        .route("/openapi.json", get(openapi))
        .route("/categories", get(list_categories))
        .route("/compounds", get(list_compounds).post(create_compound))
        .route(
            "/compounds/{id}",
            get(get_compound)
                .patch(update_compound)
                .delete(delete_compound),
        )
        .route(
            "/compounds/{id}/formulations",
            get(list_compound_formulations),
        )
        .route(
            "/formulations",
            get(list_formulations).post(create_formulation),
        )
        .route(
            "/formulations/{id}",
            get(get_formulation)
                .patch(update_formulation)
                .delete(delete_formulation),
        )
        .route("/formulations/{id}/sources", get(get_formulation_sources))
        .route("/formulations/{id}/plot", get(plot_formulation))
        .route("/plot", post(simulate_cycle_plot))
        .route("/plot/cycle", post(simulate_cycle_plot))
        .route("/models", get(list_models))
        .route("/sources", get(list_sources))
        .layer(axum::middleware::from_fn(locale_middleware))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().include_headers(false))
                .on_response(|response: &Response, latency: Duration, _span: &Span| {
                    let status = response.status();
                    let latency_ms = latency.as_millis();

                    if latency >= SLOW_REQUEST {
                        warn!(%status, latency_ms, "slow request");
                    } else {
                        debug!(%status, latency_ms, "request finished");
                    }
                })
                .on_failure(DefaultOnFailure::new().level(Level::WARN)),
        )
        .layer(axum::middleware::from_fn(cache_headers))
        .layer(axum::middleware::from_fn(require_admin))
        .layer(CompressionLayer::new())
        .with_state(state)
        .merge(router(
            "/docs",
            &json!({
                "url": "/openapi.json",
                "theme": "purple",
                "showOperationId": true,
                "telemetry": false,
                "expandAllModelSections": true,
                "defaultOpenAllTags": true,
                "showDeveloperTools": "never"
            }),
        ));

    let port = std::env::var("PORT").unwrap_or_else(|_| "8083".to_string());
    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!(address = %format!("http://{addr}"), "listening");
    axum::serve(listener, app).await?;

    Ok(())
}
