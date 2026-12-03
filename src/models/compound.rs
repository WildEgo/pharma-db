use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::PaginationMeta;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CompoundSummary {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub category: String,
    pub formulations_count: i64,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FormulationBrief {
    pub id: i64,
    pub name: Option<String>,
    pub half_life_days: Option<f64>,
    pub cmax: Option<f64>,
    pub tmax: Option<f64>,
    pub bioavailability: Option<f64>,
    pub model_name: Option<String>,
    pub data_quality: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CompoundDetail {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub category: String,
    pub aliases: Vec<String>,
    pub formulations: Vec<FormulationBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PaginatedCompounds {
    pub data: Vec<CompoundSummary>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CompoundQueryParams {
    pub search: Option<String>,
    pub category: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
    pub sort: Option<CompoundSortField>,
    pub order: Option<SortOrder>,
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum CompoundSortField {
    Id,
    Name,
    Category,
    Formulations,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    #[default]
    Asc,
    Desc,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CompoundCreateRequest {
    /// URL-friendly unique identifier, e.g. `testosterone-cypionate`.
    pub slug: String,
    /// Category id from `GET /categories`.
    pub category_id: i64,
    /// Name stored as the `en` locale.
    pub name: String,
    /// Additional localized names, e.g. `{"pt": "Testosterona"}`.
    pub locales: Option<HashMap<String, String>>,
    /// Trade names and synonyms; the full list is searchable.
    pub aliases: Option<Vec<String>>,
}

/// All fields are optional; omitted fields keep their current value. `locales`
/// entries are added or updated, while `aliases` replaces its previous set.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CompoundUpdateRequest {
    pub slug: Option<String>,
    pub category_id: Option<i64>,
    /// Updates the `en` locale name.
    pub name: Option<String>,
    pub locales: Option<HashMap<String, String>>,
    pub aliases: Option<Vec<String>>,
}
