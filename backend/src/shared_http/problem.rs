//! RFC 9457 problem documents, the one error body every module answers with;
//! its fields are described in `docs/mechanisms/error-responses.md`.

use std::any::Any;
use std::borrow::Cow;
use std::collections::BTreeMap;
use utoipa::ToSchema;

use axum::extract::FromRequest;
use axum::extract::FromRequestParts;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::{Map, Value};
use validator::ValidationErrors;

pub const PROBLEM_JSON: &str = "application/problem+json";

pub const VALIDATION_FAILED: &str = "errors.validation";
pub const BAD_REQUEST: &str = "errors.bad_request";
pub const NOT_FOUND: &str = "errors.not_found";
pub const INTERNAL: &str = "errors.internal";
pub const TIMEOUT: &str = "errors.timeout";
pub const AUTHENTICATION_REQUIRED: &str = "auth.errors.authentication_required";
pub const PERMISSION_DENIED: &str = "auth.errors.permission_denied";
/// The codes that say no more than the status they come with.
const CODES_OF_STATUSES: [&str; 6] = [
    BAD_REQUEST,
    NOT_FOUND,
    INTERNAL,
    TIMEOUT,
    AUTHENTICATION_REQUIRED,
    PERMISSION_DENIED,
];
const DESCRIPTIONS: &str = "https://github.com/vertyll/rust-axum-app/blob/main/docs/problems.md";
const INVALID_VALUE: &str = "validation.invalid";

#[derive(Debug, Serialize, ToSchema)]
pub struct Problem {
    #[serde(rename = "type")]
    #[schema(format = "uri")]
    type_uri: Cow<'static, str>,
    title: Cow<'static, str>,
    #[serde(serialize_with = "status_code")]
    #[schema(value_type = u16)]
    status: StatusCode,
    code: String,
    #[serde(skip_serializing_if = "Map::is_empty")]
    #[schema(value_type = Object, required = false)]
    args: Map<String, Value>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schema(required = false)]
    errors: BTreeMap<String, Vec<String>>,
}

impl Problem {
    /// The type is the address of the problem's description and the title its
    /// heading, both made from the code; one that says no more than the status
    /// has the type `about:blank`.
    pub fn new(status: StatusCode, code: impl Into<String>) -> Self {
        let code = code.into();
        let (type_uri, title) = if CODES_OF_STATUSES.contains(&code.as_str()) {
            (
                "about:blank".into(),
                status.canonical_reason().unwrap_or_default().into(),
            )
        } else {
            let title = heading(&code);
            let anchor = title.to_lowercase().replace(' ', "-");
            (format!("{DESCRIPTIONS}#{anchor}").into(), title.into())
        };
        Self {
            type_uri,
            title,
            status,
            code,
            args: Map::new(),
            errors: BTreeMap::new(),
        }
    }

    /// A `400` naming one rejected field — for rules only the domain can check.
    #[must_use]
    pub fn field(field: &str, key: &str) -> Self {
        let mut problem = Self::new(StatusCode::BAD_REQUEST, VALIDATION_FAILED);
        problem.errors.insert(field.to_string(), vec![key.to_string()]);
        problem
    }

    #[must_use]
    pub fn with_arg(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.args.insert(name.to_string(), value.into());
        self
    }

    #[must_use]
    pub fn with_field_arg(mut self, field: &str, name: &str, value: impl Into<Value>) -> Self {
        self.field_args(field).insert(name.to_string(), value.into());
        self
    }

    /// A `400` listing every rejected field. A validator's message is the
    /// catalogue key; its parameters (never the submitted `value`) become the
    /// field's ICU arguments.
    #[must_use]
    pub fn validation(errors: &ValidationErrors) -> Self {
        let mut problem = Self::new(StatusCode::BAD_REQUEST, VALIDATION_FAILED);
        for (field, field_errors) in errors.field_errors() {
            let keys = field_errors
                .iter()
                .map(|error| error.message.as_deref().unwrap_or(INVALID_VALUE).to_string())
                .collect();
            problem.errors.insert(field.to_string(), keys);
            let params: Vec<(String, Value)> = field_errors
                .iter()
                .flat_map(|error| &error.params)
                .filter(|(name, _)| *name != "value")
                .map(|(name, value)| (name.to_string(), value.clone()))
                .collect();
            if !params.is_empty() {
                problem.field_args(&field).extend(params);
            }
        }
        problem
    }

    fn field_args(&mut self, field: &str) -> &mut Map<String, Value> {
        let entry = self
            .args
            .entry(field.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        entry.as_object_mut().expect("field arguments are an object")
    }
}

/// The words of a code: `Roles not found` for `roles.errors.not_found`.
fn heading(code: &str) -> String {
    let words = code
        .trim_start_matches("errors.")
        .replace(".errors.", " ")
        .replace(['.', '_'], " ");
    let (first, rest) = words.split_at(1);
    first.to_uppercase() + rest
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let body = serde_json::to_vec(&self).expect("a problem document is plain data and always serializes");
        (self.status, [(header::CONTENT_TYPE, PROBLEM_JSON)], body).into_response()
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "`serialize_with` passes the field by reference"
)]
fn status_code<S: serde::Serializer>(status: &StatusCode, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u16(status.as_u16())
}

/// A body whose fields are wrong is a `400`, as every other wrong field is,
/// and not axum's `422`.
impl From<JsonRejection> for Problem {
    fn from(rejection: JsonRejection) -> Self {
        tracing::debug!("rejected request body: {rejection}");
        let status = match &rejection {
            JsonRejection::JsonDataError(_) => StatusCode::BAD_REQUEST,
            other => other.status(),
        };
        Self::new(status, BAD_REQUEST)
    }
}

/// A path whose identifier is none leads to nothing, as one of an entry that
/// does not exist.
impl From<PathRejection> for Problem {
    fn from(rejection: PathRejection) -> Self {
        tracing::debug!("rejected path: {rejection}");
        Self::new(StatusCode::NOT_FOUND, NOT_FOUND)
    }
}

impl From<QueryRejection> for Problem {
    fn from(rejection: QueryRejection) -> Self {
        tracing::debug!("rejected query: {rejection}");
        Self::new(StatusCode::BAD_REQUEST, BAD_REQUEST)
    }
}

/// `axum::Json` whose rejection is a problem document instead of plain text.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(Problem))]
pub struct JsonBody<T>(pub T);

/// `axum::extract::Path` whose rejection is a problem document.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(Problem))]
pub struct PathParam<T>(pub T);

/// `axum::extract::Query` whose rejection is a problem document.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(Problem))]
pub struct QueryParams<T>(pub T);

/// Router fallback: an unknown path answers in the same shape as everything else.
pub async fn not_found() -> Problem {
    Problem::new(StatusCode::NOT_FOUND, NOT_FOUND)
}

/// The answer to a handler that panicked, for `CatchPanicLayer`: a panic is a
/// bug, so the client gets a `500` problem document rather than a dropped
/// connection, and what the panic said goes to the log only.
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "`CatchPanicLayer` hands the panic over by value"
)]
pub fn panicked(panic: Box<dyn Any + Send + 'static>) -> Response {
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("no message");
    tracing::error!("a handler panicked: {message}");
    Problem::new(StatusCode::INTERNAL_SERVER_ERROR, INTERNAL).into_response()
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::fs;
    use std::path::Path;

    use axum::body::Body;
    use axum::extract::FromRequest;
    use axum::http::{Request, StatusCode};
    use serde_json::json;
    use validator::{ValidationError, ValidationErrors};

    use super::{CODES_OF_STATUSES, JsonBody, Problem, VALIDATION_FAILED, panicked};

    #[tokio::test]
    async fn a_field_the_api_does_not_know_is_a_bad_request() {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Named {
            #[expect(dead_code, reason = "only read from the body")]
            name: String,
        }
        let request = Request::post("/")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name": "a", "nmae": "b"}"#))
            .unwrap();

        let refusal = JsonBody::<Named>::from_request(request, &()).await.err().unwrap();

        assert_eq!(refusal.status, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn validation_lists_keys_and_never_echoes_the_submitted_value() {
        let mut error = ValidationError::new("length");
        error.message = Some(Cow::Borrowed("users.validators.password.too_short"));
        error.add_param(Cow::Borrowed("min"), &8);
        error.add_param(Cow::Borrowed("value"), &"hunter2");
        let mut errors = ValidationErrors::new();
        errors.add("password", error);

        let body = serde_json::to_value(Problem::validation(&errors)).unwrap();

        assert_eq!(body["status"], 400);
        assert_eq!(body["code"], "errors.validation");
        assert_eq!(
            body["errors"],
            json!({ "password": ["users.validators.password.too_short"] })
        );
        assert_eq!(body["args"], json!({ "password": { "min": 8 } }));
        assert!(!body.to_string().contains("hunter2"));
    }

    #[test]
    fn a_problem_of_its_own_kind_leads_to_its_description() {
        let body = serde_json::to_value(Problem::new(StatusCode::CONFLICT, "roles.errors.still_assigned")).unwrap();

        assert_eq!(
            body["type"],
            "https://github.com/vertyll/rust-axum-app/blob/main/docs/problems.md#roles-still-assigned"
        );
        assert_eq!(body["title"], "Roles still assigned");
    }

    /// Each module names its refusals in `infrastructure/http/error.rs`; what
    /// it says of one field belongs to the validation problem.
    #[test]
    fn every_kind_of_problem_is_described() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let described = fs::read_to_string(root.join("../docs/problems.md")).unwrap();
        let mut codes = vec![VALIDATION_FAILED.to_owned()];
        for module in fs::read_dir(root.join("src")).unwrap() {
            let Ok(source) = fs::read_to_string(module.unwrap().path().join("infrastructure/http/error.rs")) else {
                continue;
            };
            codes.extend(
                source
                    .lines()
                    .filter(|line| !line.contains("Problem::field"))
                    .flat_map(|line| line.split('"').skip(1).step_by(2))
                    .filter(|text| text.contains(".errors.") && !CODES_OF_STATUSES.contains(text))
                    .map(str::to_owned),
            );
        }

        assert!(codes.len() > 10, "{codes:?}");
        for code in codes {
            assert!(described.contains(&format!("code `{code}`")), "{code}");
        }
    }

    #[test]
    fn plain_problem_omits_empty_members() {
        let body = serde_json::to_value(Problem::new(StatusCode::NOT_FOUND, "errors.not_found")).unwrap();

        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Not Found",
                "status": 404,
                "code": "errors.not_found",
            })
        );
    }

    #[tokio::test]
    async fn a_panic_is_answered_with_an_internal_error_document() {
        let response = panicked(Box::new("handler bug"));

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["code"], "errors.internal");
        assert!(!body.to_string().contains("handler bug"));
    }
}
