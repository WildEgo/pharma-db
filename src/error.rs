//! Maps service failures onto the shared [`ApiError`] envelope.
//!
//! The technical messages travel as log-only details; the client only sees the
//! translated, generic message for the error kind.

use db_common::error::ApiError;

use crate::services::MutationError;

impl From<MutationError> for ApiError {
    fn from(err: MutationError) -> Self {
        match err {
            MutationError::NotFound(msg) => ApiError::not_found().with_detail(msg),
            MutationError::Invalid(msg) => ApiError::bad_request().with_detail(msg),
            MutationError::Conflict(msg) => ApiError::conflict().with_detail(msg),
            MutationError::Db(err) => err.into(),
        }
    }
}
