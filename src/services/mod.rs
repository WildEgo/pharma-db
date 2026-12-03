pub mod categories;
pub mod compounds;
pub mod formulations;
pub mod models;
pub mod plot;
pub mod sources;

use sea_orm::DbErr;
use thiserror::Error;

/// Failure modes of a create, update or delete operation. Handlers map these
/// onto `400`, `403`, `404` and `409` responses.
#[derive(Debug, Error)]
pub enum MutationError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    #[error(transparent)]
    Db(#[from] DbErr),
}
