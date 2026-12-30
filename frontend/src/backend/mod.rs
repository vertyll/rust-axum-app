//! The back-end's REST API, as this server calls it on the reader's behalf.
//! Each feature keeps its own calls in its `api` module; this one holds what
//! they share.
//!
//! Every call carries the browser's session cookie and its CSRF token cookie,
//! so the back-end authorizes it exactly as it would a call from the browser,
//! and every `Set-Cookie` the back-end answers with is passed on to the
//! browser. A change also sends the token back in `X-XSRF-TOKEN`, as a script
//! of the browser would. Every call goes on under the flow id
//! of the request it is made for. The back-end never sees a `Sec-Fetch-Site` header
//! from here; the origin of the browser's own request was already checked by
//! the router's origin policy, before any route could echo the token.

mod problem;
pub mod proxy;

use std::time::Duration;

use reqwest::header::{COOKIE, SET_COOKIE};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url, redirect};
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};
use topcoat::context::{Cx, context};
use topcoat::cookie::{Cookie, Cookies, cookies};
use topcoat::router::error::{forbidden, internal_server_error, not_found, unauthorized};

pub use problem::Problem;

use crate::flow_id::{self, flow_id};

const CSRF_COOKIE: &str = "XSRF-TOKEN";
const CSRF_HEADER: &str = "x-xsrf-token";

#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("the back-end could not be reached: {0}")]
    Unreachable(#[source] reqwest::Error),
    #[error("the back-end's answer could not be read: {0}")]
    Malformed(#[source] reqwest::Error),
    #[error("the back-end refused the request with {}: {}", .0.status, .0.code)]
    Refused(Problem),
    #[error("the back-end answered {0} without a problem document")]
    Unexpected(StatusCode),
}

impl BackendError {
    /// The response a page gives when the data it shows cannot be read: the
    /// router's own error for a status it knows, and `500` for the rest.
    pub fn into_page_error(self) -> topcoat::Error {
        match self.status() {
            Some(StatusCode::UNAUTHORIZED) => unauthorized().into(),
            Some(StatusCode::FORBIDDEN) => forbidden().into(),
            Some(StatusCode::NOT_FOUND) => not_found().into(),
            _ => internal_server_error(self).into(),
        }
    }

    #[must_use]
    pub fn status(&self) -> Option<StatusCode> {
        match self {
            BackendError::Unreachable(_) | BackendError::Malformed(_) => None,
            BackendError::Refused(problem) => Some(problem.status),
            BackendError::Unexpected(status) => Some(*status),
        }
    }
}

/// Which page of a list to ask for: the one a cursor from a link leads to, or
/// the first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    pub limit: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// How many items the whole list has.
    pub total: u64,
    /// None on the first page.
    #[serde(default, deserialize_with = "cursor_of_link")]
    pub prev: Option<String>,
    /// None on the last page.
    #[serde(default, deserialize_with = "cursor_of_link")]
    pub next: Option<String>,
    #[serde(deserialize_with = "cursor_of_link")]
    pub last: Option<String>,
}

/// The cursor in a link to a page. The link names the address browsers reach
/// the back-end at, and this server calls it at another.
fn cursor_of_link<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let link = String::deserialize(deserializer)?;
    let link = Url::parse(&link).map_err(D::Error::custom)?;
    let cursor = link.query_pairs().find(|(name, _)| name == "cursor");
    Ok(cursor.map(|(_, value)| value.into_owned()))
}

/// A collection the back end sends whole.
#[derive(Debug, Deserialize)]
pub struct Listing<T> {
    pub items: Vec<T>,
}

#[derive(Debug)]
pub struct Backend {
    /// For API calls: each must finish within the configured time.
    api: reqwest::Client,
    /// For the proxy: a transfer may take long, but must not stall.
    proxy: reqwest::Client,
    base_url: String,
    /// The name of the back-end's session cookie, which every call carries.
    session_cookie: &'static str,
}

impl Backend {
    pub fn new(base_url: &str, timeout: Duration, session_cookie: &'static str) -> Result<Self, reqwest::Error> {
        let api = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(redirect::Policy::none())
            .build()?;
        let proxy = reqwest::Client::builder()
            .connect_timeout(timeout)
            .read_timeout(timeout)
            .redirect(redirect::Policy::none())
            .build()?;
        Ok(Self {
            api,
            proxy,
            base_url: base_url.trim_end_matches('/').to_owned(),
            session_cookie,
        })
    }

    fn url(&self, path_and_query: &str) -> String {
        format!("{}{path_and_query}", self.base_url)
    }
}

fn backend(cx: &Cx) -> &Backend {
    context::<Backend>(cx)
}

pub fn request(cx: &Cx, method: Method, path: &str) -> RequestBuilder {
    let jar = cookies(cx);
    let session = jar.get(backend(cx).session_cookie);
    let csrf_token = jar.get(CSRF_COOKIE);
    let builder = match csrf_token.as_ref().filter(|_| !method.is_safe()) {
        Some(token) => public_request(cx, method, path).header(CSRF_HEADER, token.value()),
        None => public_request(cx, method, path),
    };
    match cookie_header(session.iter().chain(csrf_token.iter())) {
        Some(sent) => builder.header(COOKIE, sent),
        None => builder,
    }
}

fn cookie_header<'a>(sent: impl Iterator<Item = &'a Cookie<'static>>) -> Option<String> {
    let header = sent
        .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
        .collect::<Vec<_>>()
        .join("; ");
    (!header.is_empty()).then_some(header)
}

pub fn public_request(cx: &Cx, method: Method, path: &str) -> RequestBuilder {
    let backend = backend(cx);
    backend
        .api
        .request(method, backend.url(path))
        .header(flow_id::HEADER, flow_id(cx))
}

pub async fn send(cx: &Cx, request: RequestBuilder) -> Result<Response, BackendError> {
    let response = request.send().await.map_err(BackendError::Unreachable)?;
    relay_cookies(cx, &response);
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    match response.json::<Problem>().await {
        Ok(problem) => Err(BackendError::Refused(problem)),
        Err(_) => Err(BackendError::Unexpected(status)),
    }
}

/// The page of a list, with how many items the whole list has, which the back
/// end counts only for who asks (RFC 7240).
pub async fn page<T: DeserializeOwned>(
    cx: &Cx,
    path: &str,
    page: &PageRequest,
    filters: &impl Serialize,
) -> Result<Page<T>, BackendError> {
    let request = request(cx, Method::GET, path)
        .header("prefer", "return=total-count")
        .query(page)
        .query(filters);
    json(cx, request).await
}

pub async fn json<T: DeserializeOwned>(cx: &Cx, request: RequestBuilder) -> Result<T, BackendError> {
    send(cx, request).await?.json().await.map_err(BackendError::Malformed)
}

pub fn segment(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Passes each `Set-Cookie` of the back-end on to the browser, such as the
/// session cookie's renewed expiry or its removal at sign-out.
fn relay_cookies(cx: &Cx, response: &Response) {
    let jar = cookies(cx);
    response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|value| Cookie::parse(value.to_owned()).ok())
        .for_each(|cookie| jar.add(cookie));
}

#[cfg(test)]
mod tests {
    use topcoat::cookie::Cookie;

    use super::{cookie_header, segment};

    #[test]
    fn passes_on_the_session_and_its_csrf_token_in_one_header() {
        let session = Cookie::new("RUST_AXUM_APP_SESSION", "abc");
        let token = Cookie::new("XSRF-TOKEN", "t0k3n");
        assert_eq!(
            cookie_header([&session, &token].into_iter()).as_deref(),
            Some("RUST_AXUM_APP_SESSION=abc; XSRF-TOKEN=t0k3n")
        );
        assert_eq!(cookie_header(std::iter::empty()), None);
    }

    #[test]
    fn a_segment_cannot_reach_another_path() {
        assert_eq!(segment("editor"), "editor");
        assert_eq!(segment("../users"), "..%2Fusers");
        assert_eq!(segment("a b?c"), "a%20b%3Fc");
    }
}
