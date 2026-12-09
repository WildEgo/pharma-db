use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{
    LocalizedText, NameTranslations, PaginationMeta, TranslationMode, compound::SortOrder,
    double_option, source::SourceResponse,
};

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
    /// Every stored name by locale, present only with `?translations=all`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translations: Option<NameTranslations>,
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
    /// Set to `all` to embed every stored name in each formulation.
    pub translations: Option<TranslationMode>,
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

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct FormulationCreateRequest {
    /// Compound the formulation belongs to.
    pub compound_id: i64,
    /// Localized name, e.g. `Enanthate`. A plain string is stored in the
    /// request language; the object form targets `i18n_key`.
    pub name: Option<LocalizedText>,
    /// Elimination half-life in days; controls the simulated curve.
    pub half_life_days: Option<f64>,
    pub cmax: Option<f64>,
    pub tmax: Option<f64>,
    /// Fraction of the dose absorbed, between 0 and 1.
    pub bioavailability: Option<f64>,
    /// Pharmacokinetic model name, e.g. `Advanced + Linear Regression`.
    pub model_name: Option<String>,
    pub model_version: Option<String>,
    pub multiplier_used: Option<String>,
    /// `verified`, `estimated`, `unverified` or `low_confidence`.
    pub data_quality: Option<String>,
    pub notes: Option<String>,
}

/// All fields are optional; omitted fields keep their current value, while an
/// explicit `null` clears nullable columns.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct FormulationUpdateRequest {
    pub compound_id: Option<i64>,
    /// Updates the name in the request language, or in `i18n_key` when the
    /// object form is used.
    #[serde(default)]
    pub name: Option<LocalizedText>,
    #[serde(default, deserialize_with = "double_option")]
    pub half_life_days: Option<Option<f64>>,
    #[serde(default, deserialize_with = "double_option")]
    pub cmax: Option<Option<f64>>,
    #[serde(default, deserialize_with = "double_option")]
    pub tmax: Option<Option<f64>>,
    #[serde(default, deserialize_with = "double_option")]
    pub bioavailability: Option<Option<f64>>,
    #[serde(default, deserialize_with = "double_option")]
    pub model_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub model_version: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub multiplier_used: Option<Option<String>>,
    pub data_quality: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub notes: Option<Option<String>>,
}
