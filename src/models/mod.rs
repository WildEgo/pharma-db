pub mod category;
pub mod compound;
pub mod formulation;
pub mod model;
pub mod plot;
pub mod source;

pub use db_common::i18n::{KeyedTranslation, LocalizedText};

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

/// Deserializer for tri-state `Option<Option<T>>` fields: absent means "keep",
/// `null` means "clear", and a value means "set".
pub fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// `?translations=all` on list endpoints embeds every stored translation.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TranslationMode {
    All,
}

/// Locale key -> text, used when a response embeds every stored name.
pub type NameTranslations = BTreeMap<String, String>;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PaginationMeta {
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub total_pages: i64,
}

impl PaginationMeta {
    pub fn new(total: i64, page: i64, per_page: i64) -> Self {
        let per_page = per_page.max(1);
        let total_pages = (total + per_page - 1) / per_page;
        Self {
            total,
            page,
            per_page,
            total_pages,
        }
    }
}
