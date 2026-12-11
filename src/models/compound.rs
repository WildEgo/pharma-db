use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{LocalizedText, NameTranslations, PaginationMeta, TranslationMode, double_option};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CompoundSummary {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub category: String,
    pub formulations_count: i64,
    pub aliases: Vec<String>,
    /// Unit the dose is displayed in, e.g. `IU`. Doses are stored in milligrams.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_unit: Option<String>,
    /// How many display units make one milligram, e.g. `3.0` when 3 IU = 1 mg.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_unit_ratio: Option<f64>,
    /// Every stored name by locale, present only with `?translations=all`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translations: Option<NameTranslations>,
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
    /// Unit the dose is displayed in, e.g. `IU`. Doses are stored in milligrams.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_unit: Option<String>,
    /// How many display units make one milligram, e.g. `3.0` when 3 IU = 1 mg.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_unit_ratio: Option<f64>,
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
    /// Set to `all` to embed every stored name in each compound.
    pub translations: Option<TranslationMode>,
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
    /// Localized name. A plain string is stored in the request language; use
    /// `{"i18n_key": "pt", "translation": "Testosterona"}` for another locale.
    pub name: LocalizedText,
    /// Trade names and synonyms; the full list is searchable.
    pub aliases: Option<Vec<String>>,
    /// Unit the dose is displayed in, e.g. `IU`. Defaults to milligrams when omitted.
    pub display_unit: Option<String>,
    /// How many display units make one milligram, e.g. `3.0` when 3 IU = 1 mg.
    pub display_unit_ratio: Option<f64>,
}

/// All fields are optional; omitted fields keep their current value, while
/// `aliases` replaces its previous set.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CompoundUpdateRequest {
    pub slug: Option<String>,
    pub category_id: Option<i64>,
    /// Updates the name in the request language, or in `i18n_key` when the
    /// object form is used.
    pub name: Option<LocalizedText>,
    pub aliases: Option<Vec<String>>,
    /// Unit the dose is displayed in. Send an empty string to go back to milligrams.
    #[serde(default, deserialize_with = "double_option")]
    pub display_unit: Option<Option<String>>,
    /// How many display units make one milligram.
    #[serde(default, deserialize_with = "double_option")]
    pub display_unit_ratio: Option<Option<f64>>,
    /// Set to `true` to clear the display unit and its ratio.
    #[serde(default)]
    pub clear_display_unit: Option<bool>,
}
