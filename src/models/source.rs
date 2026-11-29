use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::PaginationMeta;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SourceResponse {
    pub id: i64,
    pub url: Option<String>,
    pub title: String,
    pub notes: Option<String>,
    pub source_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PaginatedSources {
    pub data: Vec<SourceResponse>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SourceQueryParams {
    pub search: Option<String>,
    pub formulation_id: Option<i64>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}
