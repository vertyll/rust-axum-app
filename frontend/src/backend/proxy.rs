//! Passes `/api` and `/uploads` on to the back-end, so the browser reaches the
//! back-end through this application's address: the session cookie is set
//! here, every API call is same-origin, and Keycloak returns to
//! `/api/auth/callback` on this address.
//!
//! The API stands at the root of the back-end; the prefix `/api`, which only
//! tells it apart from the pages, ends here. Otherwise the request goes on as
//! the browser sent it, its `Sec-Fetch-Site` and
//! `X-XSRF-TOKEN` included and no token added, so the back-end's own
//! cross-site checks still apply; only the hop-by-hop headers are dropped.
//! Redirects come back to the browser unfollowed.

use reqwest::header::{CONTENT_DISPOSITION, CONTENT_SECURITY_POLICY, HOST, X_CONTENT_TYPE_OPTIONS};
use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::error::not_found;
use topcoat::router::header::{HeaderMap, HeaderName, HeaderValue};
use topcoat::router::request::{headers, method, uri};
use topcoat::router::response::Response;
use topcoat::router::{Body, StatusCode, path_param, route};

use super::backend;
use crate::flow_id::{self, flow_id};

path_param!(pub *rest);

/// The headers that describe one connection, not the message, and so are
/// not passed on by a proxy (RFC 9110, 7.6.1).
const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// The API, without its prefix. The files under `/uploads` are not of the API,
/// and only [`uploads`] adds the headers that keep a browser from rendering one.
#[route(* "/api/{*rest}")]
pub async fn api(cx: &Cx, body: Body) -> Result<Response> {
    if leads_to_uploads(uri(cx).path()) {
        return Err(not_found().into());
    }
    forward(cx, body).await
}

/// The local disk's signed links: the browser sends the bytes of an upload here
/// and downloads files from here. An uploaded file comes from a reader, not from
/// this application, so it is only ever downloaded: no browser renders it on this
/// origin, where a script in it would act with the reader's session.
#[route([GET, HEAD, PUT] "/uploads/{*rest}")]
pub async fn uploads(cx: &Cx, body: Body) -> Result<Response> {
    let mut response = forward(cx, body).await?;
    let response_headers = response.headers_mut();
    response_headers
        .entry(CONTENT_DISPOSITION)
        .or_insert(HeaderValue::from_static("attachment"));
    response_headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response_headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    Ok(response)
}

async fn forward(cx: &Cx, body: Body) -> Result<Response> {
    forward_changed(cx, body, |_, _| {}).await
}

/// Passes the request on as [`forward`] does, after `change` has adjusted
/// its path and query and the headers that go on.
pub async fn forward_changed(
    cx: &Cx,
    body: Body,
    change: impl FnOnce(&mut String, &mut HeaderMap),
) -> Result<Response> {
    // The URL parser would resolve `..`, reaching paths outside the prefix.
    if has_dot_segment(uri(cx).path()) {
        return Err(not_found().into());
    }
    let sent = uri(cx).path_and_query().map_or("/", |path| path.as_str());
    let mut path_and_query = without_prefix(sent).to_owned();
    let mut request_headers = passed_on(headers(cx));
    request_headers.insert(flow_id::HEADER, flow_id(cx).clone());
    change(&mut path_and_query, &mut request_headers);

    let backend = backend(cx);
    let sent = backend
        .proxy
        .request(method(cx).clone(), backend.url(&path_and_query))
        .headers(request_headers)
        .body(reqwest::Body::wrap_stream(body.into_data_stream()))
        .send()
        .await;
    let response = match sent {
        Ok(response) => response,
        Err(err) => {
            tracing::error!("the back-end did not answer the proxy: {err}");
            let status = if err.is_timeout() {
                StatusCode::GATEWAY_TIMEOUT
            } else {
                StatusCode::BAD_GATEWAY
            };
            return Ok(Response::builder()
                .status(status)
                .body(Body::empty())
                .expect("a status and an empty body make a response"));
        }
    };

    let mut response: Response<reqwest::Body> = response.into();
    let response_headers = passed_on(response.headers());
    *response.headers_mut() = response_headers;
    Ok(response.map(Body::new))
}

/// The path as the back-end knows it.
fn without_prefix(path_and_query: &str) -> &str {
    match path_and_query.strip_prefix("/api") {
        Some(rest) if rest.starts_with('/') => rest,
        _ => path_and_query,
    }
}

fn leads_to_uploads(path: &str) -> bool {
    without_prefix(path)
        .split('/')
        .find(|segment| !segment.is_empty())
        .is_some_and(|first| first == "uploads" || first.contains('%'))
}

fn has_dot_segment(path: &str) -> bool {
    path.split('/').any(|segment| {
        let segment = segment.to_ascii_lowercase().replace("%2e", ".");
        segment == "." || segment == ".."
    })
}

/// The headers a proxy passes on: all but the hop-by-hop ones, those the
/// `Connection` header names, and `Host`, which belongs to the next hop.
fn passed_on(headers: &HeaderMap) -> HeaderMap {
    let named_by_connection: Vec<String> = headers
        .get_all("connection")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            name != HOST.as_str()
                && !HOP_BY_HOP.contains(&name)
                && !named_by_connection.iter().any(|named| named == name)
        })
        .map(|(name, value)| (HeaderName::clone(name), HeaderValue::clone(value)))
        .collect()
}

#[cfg(test)]
mod tests {
    use topcoat::router::header::{HeaderMap, HeaderValue};

    use super::{has_dot_segment, leads_to_uploads, passed_on, without_prefix};

    #[test]
    fn drops_hop_by_hop_headers_and_those_connection_names() {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("localhost:3000"));
        headers.insert("connection", HeaderValue::from_static("keep-alive, x-trace"));
        headers.insert("keep-alive", HeaderValue::from_static("timeout=5"));
        headers.insert("x-trace", HeaderValue::from_static("1"));
        headers.insert("cookie", HeaderValue::from_static("__Host-RUST_AXUM_APP_SESSION=abc"));
        headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));

        let passed = passed_on(&headers);

        assert_eq!(passed.len(), 2);
        assert_eq!(passed["cookie"], "__Host-RUST_AXUM_APP_SESSION=abc");
        assert_eq!(passed["sec-fetch-site"], "same-origin");
    }

    #[test]
    fn the_prefix_of_the_api_ends_here() {
        assert_eq!(without_prefix("/api/files?limit=5"), "/files?limit=5");
        assert_eq!(without_prefix("/uploads/key?sig=1"), "/uploads/key?sig=1");
        assert_eq!(without_prefix("/apiary"), "/apiary");
    }

    #[test]
    fn an_uploaded_file_is_not_reached_through_the_api() {
        assert!(leads_to_uploads("/api/uploads/key"));
        assert!(leads_to_uploads("/api//uploads/key"));
        assert!(leads_to_uploads("/api/%75ploads/key"));
        assert!(!leads_to_uploads("/api/files/7"));
    }

    #[test]
    fn a_dot_segment_cannot_leave_the_prefix() {
        assert!(has_dot_segment("/api/../health"));
        assert!(has_dot_segment("/api/%2E%2e/health"));
        assert!(has_dot_segment("/api/./files"));
        assert!(!has_dot_segment("/api/admin/translations/home.welcome"));
    }
}
