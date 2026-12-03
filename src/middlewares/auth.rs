//! Forward-auth guard for mutating endpoints.
//!
//! The API sits behind a reverse proxy that authenticates the user (Traefik,
//! Caddy, nginx with `auth_request`, Authelia, ...) and forwards the result as
//! `Remote-User` / `Remote-Groups` headers. Every create, update and delete
//! request must come from a user in the `pharma-admin` group; reads stay open.

use axum::{
    Json,
    extract::Request,
    http::{HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;

/// Group a forward-auth user must belong to in order to mutate data.
pub const ADMIN_GROUP: &str = "pharma-admin";

/// Header the reverse proxy injects with the authenticated user's groups.
const GROUPS_HEADER: &str = "remote-groups";

/// `POST` endpoints that only compute a result and never touch stored data;
/// they stay public even though they use a mutating HTTP method.
const READ_ONLY_POST_PATHS: &[&str] = &["/plot", "/plot/cycle"];

/// Middleware: rejects mutating requests unless `Remote-Groups` lists
/// [`ADMIN_GROUP`]. The proxy must strip these headers from incoming client
/// requests, otherwise a caller could set them itself.
pub async fn require_admin(req: Request, next: Next) -> Response {
    if !is_mutation(req.method())
        || is_read_only_post(req.uri().path())
        || has_admin_group(req.headers())
    {
        return next.run(req).await;
    }

    forbidden()
}

fn is_mutation(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

fn is_read_only_post(path: &str) -> bool {
    READ_ONLY_POST_PATHS.contains(&path)
}

/// `Remote-Groups` is a comma-separated list, e.g. `admins,pharma-admin`.
fn has_admin_group(headers: &HeaderMap) -> bool {
    headers
        .get_all(GROUPS_HEADER)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|group| group.trim() == ADMIN_GROUP)
}

fn forbidden() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({
            "error": format!("Missing required group: {ADMIN_GROUP}"),
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(value: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(GROUPS_HEADER, HeaderValue::from_static(value));
        headers
    }

    #[test]
    fn accepts_group_in_comma_separated_list() {
        assert!(has_admin_group(&headers("admins, pharma-admin")));
        assert!(has_admin_group(&headers("pharma-admin")));
    }

    #[test]
    fn rejects_missing_or_unrelated_groups() {
        assert!(!has_admin_group(&HeaderMap::new()));
        assert!(!has_admin_group(&headers("admins,food-admin")));
        assert!(!has_admin_group(&headers("pharma-admin-reader")));
    }
}
