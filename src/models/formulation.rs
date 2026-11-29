use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{PaginationMeta, compound::SortOrder, source::SourceResponse};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CompoundReference {
    pub id: i64,
    pub name: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ValueWithUnit {
    pub value: Option<f64>,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FormulationDetails {
    pub name: Option<String>,
    pub half_life: ValueWithUnit,
    pub cmax: ValueWithUnit,
    pub tmax: ValueWithUnit,
    pub bioavailability: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ModelReference {
    pub name: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FormulationResponse {
    pub id: i64,
    pub compound: CompoundReference,
    pub formulation: FormulationDetails,
    pub model: ModelReference,
    pub data_quality: String,
    pub sources: Vec<SourceResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PaginatedFormulations {
    pub data: Vec<FormulationResponse>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct FormulationQueryParams {
    pub search: Option<String>,
    pub compound_id: Option<i64>,
    pub category: Option<String>,
    pub model: Option<String>,
    #[serde(rename = "half_life[gte]")]
    pub half_life_gte: Option<f64>,
    #[serde(rename = "half_life[lte]")]
    pub half_life_lte: Option<f64>,
    #[serde(rename = "bioavailability[gte]")]
    pub bioavailability_gte: Option<f64>,
    #[serde(rename = "bioavailability[lte]")]
    pub bioavailability_lte: Option<f64>,
    pub include_sources: Option<bool>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
    pub sort: Option<FormulationSortField>,
    pub order: Option<SortOrder>,
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum FormulationSortField {
    Id,
    Name,
    Compound,
    HalfLife,
    Cmax,
    Tmax,
    Bioavailability,
}
