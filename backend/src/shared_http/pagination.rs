//! How a paged list travels over HTTP: `?limit=20` in, and the page out with
//! the whole addresses of the pages one can go to. A list that stays short
//! comes whole, in the same `items`.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use utoipa::IntoParams;
use utoipa::ToSchema;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use axum::extract::{FromRequestParts, OriginalUri, Query};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;
use validator::Validate;

use super::problem::{Problem, StatusProblem};
use super::public_url::PublicUrl;
use crate::shared_kernel::pagination::{Cursor, MAX_PAGE_SIZE, PageRequest, PageResult};

const DEFAULT_LIMIT: u32 = 20;
const PREFER: &str = "prefer";
const PREFERENCE_APPLIED: &str = "preference-applied";
const TOTAL_COUNT: &str = "return=total-count";
const CURSOR: &str = "cursor";
const LIMIT: &str = "limit";
const NONCE_BYTES: usize = 12;

/// The AES key that seals the cursors, read as 32 bytes in Base64.
#[derive(Clone, Copy)]
pub struct CursorKey([u8; 32]);

impl CursorKey {
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl fmt::Debug for CursorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CursorKey([REDACTED])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a cursor key is 32 bytes in Base64")]
pub struct InvalidCursorKey;

impl FromStr for CursorKey {
    type Err = InvalidCursorKey;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes = STANDARD.decode(text).map_err(|_| InvalidCursorKey)?;
        bytes.try_into().map(Self).map_err(|_| InvalidCursorKey)
    }
}

/// Writes the links between the pages of a list and reads the cursors in
/// them. A cursor is encrypted, so a client cannot build on what is inside,
/// and bound to the list it was given for: with another path or filter it no
/// longer opens. The router carries it as an extension.
#[derive(Clone)]
pub struct Paging(Arc<Sealing>);

struct Sealing {
    cipher: Aes256Gcm,
    public_url: PublicUrl,
}

impl Paging {
    #[must_use]
    pub fn new(key: CursorKey, public_url: PublicUrl) -> Self {
        Self(Arc::new(Sealing {
            cipher: Aes256Gcm::new(&Key::<Aes256Gcm>::from(key.0)),
            public_url,
        }))
    }

    fn seal<K: Serialize>(&self, cursor: &Cursor<K>, list: &str) -> String {
        let nonce: [u8; NONCE_BYTES] = rand::random();
        let place = rmp_serde::to_vec(cursor).expect("a cursor is plain data and always serializes");
        let payload = Payload {
            msg: &place,
            aad: list.as_bytes(),
        };
        let sealed = self
            .0
            .cipher
            .encrypt(&Nonce::from(nonce), payload)
            .expect("a cursor is far shorter than what the cipher takes");
        URL_SAFE_NO_PAD.encode([nonce.as_slice(), &sealed].concat())
    }

    fn open<K: DeserializeOwned>(&self, text: &str, list: &str) -> Option<Cursor<K>> {
        let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
        let (nonce, sealed) = bytes.split_first_chunk::<NONCE_BYTES>()?;
        let payload = Payload {
            msg: sealed,
            aad: list.as_bytes(),
        };
        let place = self.0.cipher.decrypt(&Nonce::from(*nonce), payload).ok()?;
        rmp_serde::from_slice(&place).ok()
    }
}

#[derive(Debug, Deserialize, Validate, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct PageQuery {
    /// Taken from a link of another page.
    cursor: Option<String>,
    #[serde(default = "default_limit")]
    #[validate(range(min = 1, max = MAX_PAGE_SIZE, message = "pagination.validators.size.range"))]
    #[param(minimum = 1, maximum = 100, default = 20)]
    limit: u32,
}

fn default_limit() -> u32 {
    DEFAULT_LIMIT
}

/// The page of a list a request asks for, sorted by `K`: `?cursor=`, taken
/// from a link of another page, and `?limit=`. With the header
/// `Prefer: return=total-count` (RFC 7240) the answer has the total too.
pub struct PagedList<K> {
    page: PageRequest<K>,
    paging: Paging,
    address: Uri,
}

impl<K: Clone + Serialize> PagedList<K> {
    #[must_use]
    pub fn page(&self) -> PageRequest<K> {
        self.page.clone()
    }

    #[must_use]
    pub fn answer<D, T: From<D>>(&self, page: PageResult<D, K>) -> PageResponse<T> {
        PageResponse {
            total: page.total,
            this: self.link(&page.from),
            first: self.link(&Cursor::First),
            prev: page.prev.map(|cursor| self.link(&cursor)),
            next: page.next.map(|cursor| self.link(&cursor)),
            last: self.link(&Cursor::Last),
            items: page.items.into_iter().map(T::from).collect(),
        }
    }

    fn link(&self, cursor: &Cursor<K>) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.extend_pairs(parameters(&self.address).filter(|(name, _)| name != CURSOR));
        if !matches!(cursor, Cursor::First) {
            query.append_pair(CURSOR, &self.paging.seal(cursor, &name_of(&self.address)));
        }
        let query = query.finish();
        let separator = if query.is_empty() { "" } else { "?" };
        self.paging
            .0
            .public_url
            .of(&format!("{}{separator}{query}", self.address.path()))
    }
}

impl<S: Send + Sync, K: Clone + DeserializeOwned> FromRequestParts<S> for PagedList<K> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(query) = Query::<PageQuery>::from_request_parts(parts, state).await?;
        query.validate().map_err(|errors| Problem::validation(&errors))?;
        let Extension(paging) = Extension::<Paging>::from_request_parts(parts, state)
            .await
            .expect("the router carries the paging");
        let Ok(OriginalUri(address)) = OriginalUri::from_request_parts(parts, state).await;
        let from = match query.cursor.as_deref() {
            None | Some("") => Cursor::First,
            Some(text) => paging
                .open(text, &name_of(&address))
                .ok_or_else(|| Problem::of_status(axum::http::StatusCode::BAD_REQUEST, StatusProblem::BadRequest))?,
        };
        Ok(Self {
            page: PageRequest::new(from, query.limit)
                .expect("the query was validated")
                .counted(asks_for_the_total(&parts.headers)),
            paging,
            address,
        })
    }
}

/// Whether one of the preferences is for the total; each may have parameters
/// after `;`.
fn asks_for_the_total(headers: &HeaderMap) -> bool {
    headers
        .get_all(PREFER)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|preference| preference.split(';').next())
        .any(|preference| preference.replace([' ', '"'], "").eq_ignore_ascii_case(TOTAL_COUNT))
}

fn parameters(address: &Uri) -> impl Iterator<Item = (String, String)> {
    form_urlencoded::parse(address.query().unwrap_or_default().as_bytes()).into_owned()
}

/// The path with the filters, which together say what the list holds.
fn name_of(address: &Uri) -> String {
    let mut filters: Vec<_> = parameters(address)
        .filter(|(name, _)| name != CURSOR && name != LIMIT)
        .collect();
    filters.sort();
    format!("{}?{filters:?}", address.path())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PageResponse<T> {
    pub items: Vec<T>,
    /// How many entries the list has, for a request that prefers to know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(rename = "self")]
    pub this: String,
    pub first: String,
    /// None on the first page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev: Option<String>,
    /// None on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    pub last: String,
}

/// Says that the answer depends on the preference, so that no cache gives a
/// page with the total for one without, and whether the preference was
/// honored.
impl<T: Serialize> IntoResponse for PageResponse<T> {
    fn into_response(self) -> Response {
        let applied = self.total.map(|_| [(PREFERENCE_APPLIED, TOTAL_COUNT)]);
        ([(header::VARY, PREFER)], applied, Json(self)).into_response()
    }
}

/// A whole collection, in an object so that a page or a total can be added
/// without breaking a client.
#[derive(Debug, Serialize, ToSchema)]
pub struct ListResponse<T> {
    pub items: Vec<T>,
}

#[cfg(test)]
mod tests {
    use axum::extract::FromRequestParts;
    use axum::http::{Request, StatusCode};
    use axum::response::IntoResponse;
    use serde_json::Value;

    use super::{CursorKey, ListResponse, PagedList, Paging};
    use crate::shared_http::public_url::PublicUrl;

    const PUBLIC_URL: &str = "https://app.example/api";

    /// Asks for `address` as a client does: the page of the numbers 1 to 7
    /// that it gets, or the status of the refusal.
    async fn ask(address: &str) -> Result<Value, StatusCode> {
        ask_preferring(address, "return=total-count").await
    }

    async fn ask_preferring(address: &str, preference: &str) -> Result<Value, StatusCode> {
        let paging = Paging::new(CursorKey::new([7; 32]), PublicUrl::new(PUBLIC_URL));
        let request = Request::get(address)
            .header("Prefer", preference)
            .extension(paging)
            .body(())
            .unwrap();
        let (mut parts, ()) = request.into_parts();
        let list = PagedList::<i64>::from_request_parts(&mut parts, &())
            .await
            .map_err(|refusal| refusal.into_response().status())?;
        let page = list.page().slice((1..=7).collect(), |item| *item, Ord::cmp);
        Ok(serde_json::to_value(list.answer::<i64, i64>(page)).unwrap())
    }

    fn follow<'a>(page: &'a Value, link: &str) -> &'a str {
        page[link].as_str().unwrap().strip_prefix(PUBLIC_URL).unwrap()
    }

    #[tokio::test]
    async fn the_links_are_whole_addresses_that_keep_the_filters() {
        let first = ask("/numbers?q=a%20b&limit=3").await.unwrap();

        assert_eq!(first["items"], serde_json::json!([1, 2, 3]));
        assert_eq!(first["total"], 7);
        assert_eq!(first["self"], "https://app.example/api/numbers?q=a+b&limit=3");
        assert!(first.get("prev").is_none());

        let second = ask(follow(&first, "next")).await.unwrap();
        assert_eq!(second["items"], serde_json::json!([4, 5, 6]));
        assert_eq!(ask(follow(&second, "prev")).await.unwrap()["items"], first["items"]);

        let last = ask(follow(&second, "last")).await.unwrap();
        assert_eq!(last["items"], serde_json::json!([7]));
        assert!(last.get("next").is_none());
    }

    #[tokio::test]
    async fn the_total_is_given_to_who_prefers_it() {
        let asked = ask_preferring("/numbers", "respond-async, Return=\"total-count\"; wait=5").await;
        assert_eq!(asked.unwrap()["total"], 7);
        assert!(
            ask_preferring("/numbers", "return=minimal")
                .await
                .unwrap()
                .get("total")
                .is_none()
        );
    }

    #[test]
    fn the_answer_says_whether_the_total_was_counted() {
        let page = |total| super::PageResponse::<u8> {
            items: Vec::new(),
            total,
            this: String::new(),
            first: String::new(),
            prev: None,
            next: None,
            last: String::new(),
        };

        let counted = page(Some(7)).into_response();
        assert_eq!(counted.headers()["preference-applied"], "return=total-count");
        let uncounted = page(None).into_response();
        assert!(!uncounted.headers().contains_key("preference-applied"));
        assert_eq!(uncounted.headers()["vary"], "prefer");
    }

    #[tokio::test]
    async fn a_cursor_opens_only_for_its_own_list() {
        let first = ask("/numbers?q=a&limit=3").await.unwrap();
        let next = follow(&first, "next");

        assert!(ask(&next.replace("limit=3", "limit=5")).await.is_ok());
        for other in [
            next.replace("q=a", "q=b"),
            next.replace("/numbers", "/letters"),
            "/numbers?cursor=nonsense".to_owned(),
        ] {
            assert_eq!(ask(&other).await, Err(StatusCode::BAD_REQUEST), "{other}");
        }
    }

    #[tokio::test]
    async fn a_page_holds_twenty_items_unless_asked_and_a_hundred_at_the_most() {
        assert!(ask("/numbers").await.is_ok());
        assert_eq!(ask("/numbers?limit=101").await, Err(StatusCode::BAD_REQUEST));
        assert_eq!(ask("/numbers?limit=0").await, Err(StatusCode::BAD_REQUEST));
    }

    #[test]
    fn a_key_is_thirty_two_bytes_in_base64_and_never_printed() {
        let key: CursorKey = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=".parse().unwrap();

        assert_eq!(format!("{key:?}"), "CursorKey([REDACTED])");
        assert!("c2hvcnQ=".parse::<CursorKey>().is_err());
    }

    #[test]
    fn a_whole_collection_travels_in_an_object() {
        let list = ListResponse { items: vec![1, 2] };

        assert_eq!(serde_json::to_string(&list).unwrap(), r#"{"items":[1,2]}"#);
    }
}
