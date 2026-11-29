//! Response caching headers for the JSON API.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::Response,
};

const MAX_AGE_SECS: u32 = 60;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

pub async fn cache_headers(req: Request, next: Next) -> Response {
    if !matches!(*req.method(), Method::GET | Method::HEAD) {
        return next.run(req).await;
    }

    let path = req.uri().path();
    if path == "/health" || path == "/openapi.json" || path.starts_with("/docs") {
        return next.run(req).await;
    }

    let if_none_match = req.headers().get(header::IF_NONE_MATCH).cloned();
    let response = next.run(req).await;

    if response.status() != StatusCode::OK {
        return response;
    }

    let (mut parts, body) = response.into_parts();

    let Ok(bytes) = to_bytes(body, MAX_BODY_BYTES).await else {
        parts.status = StatusCode::INTERNAL_SERVER_ERROR;
        return Response::from_parts(parts, Body::from("response too large to cache"));
    };

    let etag = format!("\"{:016x}\"", hash(&bytes));

    let Ok(etag_value) = HeaderValue::from_str(&etag) else {
        return Response::from_parts(parts, Body::from(bytes));
    };

    parts.headers.insert(header::ETAG, etag_value);

    if let Ok(cache_control) = HeaderValue::from_str(&format!("public, max-age={MAX_AGE_SECS}")) {
        parts.headers.insert(header::CACHE_CONTROL, cache_control);
    }
    parts
        .headers
        .append(header::VARY, HeaderValue::from_static("Accept-Language"));

    if is_fresh(if_none_match.as_ref(), &etag) {
        parts.status = StatusCode::NOT_MODIFIED;
        parts.headers.remove(header::CONTENT_TYPE);
        parts.headers.remove(header::CONTENT_LENGTH);

        return Response::from_parts(parts, Body::empty());
    }

    if let Ok(length) = HeaderValue::from_str(&bytes.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, length);
    }

    Response::from_parts(parts, Body::from(bytes))
}

fn is_fresh(if_none_match: Option<&HeaderValue>, etag: &str) -> bool {
    let Some(value) = if_none_match.and_then(|value| value.to_str().ok()) else {
        return false;
    };

    value.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == etag || candidate.strip_prefix("W/") == Some(etag)
    })
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}
