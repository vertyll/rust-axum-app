use reqwest::multipart::{Form, Part};
use reqwest::{Body, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use topcoat::context::Cx;

use crate::backend::{self, BackendError, Page, PageRequest, Problem, segment};

#[derive(Debug, Clone, Deserialize)]
pub struct Translation {
    pub key: String,
    pub message: LocalizedText,
    pub default: LocalizedText,
    /// Whether an administrator's text replaces the default.
    pub customized: bool,
    /// Whether it changes only with the code, and nobody may edit it.
    pub locked: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LocalizedText {
    pub pl: String,
    pub en: String,
}

#[derive(Debug, Serialize)]
pub struct TextChanges<'a> {
    pub pl: &'a str,
    pub en: &'a str,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct ImportResult {
    pub updated: u32,
    pub unchanged: u32,
}

/// What is wrong with one row of a refused sheet.
#[derive(Debug, Clone, Deserialize)]
pub struct Rejection {
    pub row: u32,
    pub key: String,
    /// `None` when it concerns the whole row.
    pub language: Option<String>,
    /// A key of the message catalog.
    pub code: String,
    pub args: Map<String, Value>,
}

/// Everything wrong with a refused sheet; nothing when the back-end refused it
/// for another reason, such as a missing column.
#[must_use]
pub fn rejections(problem: &Problem) -> Vec<Rejection> {
    problem
        .args
        .get("rejections")
        .and_then(|listed| Vec::deserialize(listed).ok())
        .unwrap_or_default()
}

pub async fn list(
    cx: &Cx,
    filter: &str,
    only_missing: bool,
    request: PageRequest,
) -> Result<Page<Translation>, BackendError> {
    let query = backend::request(cx, Method::GET, "/api/admin/translations")
        .query(&request)
        .query(&[("q", filter)])
        .query(&[("missing", only_missing)]);
    backend::json(cx, query).await
}

pub async fn update(cx: &Cx, key: &str, text: &TextChanges<'_>) -> Result<Translation, BackendError> {
    let request = backend::request(cx, Method::PUT, &format!("/api/admin/translations/{}", segment(key))).json(text);
    backend::json(cx, request).await
}

pub async fn reset(cx: &Cx, key: &str) -> Result<Translation, BackendError> {
    let path = format!("/api/admin/translations/{}/customization", segment(key));
    backend::json(cx, backend::request(cx, Method::DELETE, &path)).await
}

pub async fn import(cx: &Cx, sheet: impl Into<Body>) -> Result<ImportResult, BackendError> {
    let form = Form::new().part("file", Part::stream(sheet));
    let request = backend::request(cx, Method::POST, "/api/admin/translations/import").multipart(form);
    backend::json(cx, request).await
}

#[cfg(test)]
mod tests {
    use super::rejections;
    use crate::backend::Problem;

    #[test]
    fn reads_the_rows_a_refused_import_names() {
        let problem: Problem = serde_json::from_str(
            r#"{
                "status": 400,
                "code": "translations.errors.import_rejected",
                "args": {
                    "count": 1,
                    "rejections": [{
                        "row": 7,
                        "key": "greeting",
                        "language": null,
                        "code": "translations.errors.import_unknown_key",
                        "args": {}
                    }]
                }
            }"#,
        )
        .unwrap();

        let listed = rejections(&problem);

        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].row, listed[0].language.as_deref()), (7, None));
    }

    #[test]
    fn another_refusal_names_no_rows() {
        let problem: Problem =
            serde_json::from_str(r#"{"status": 400, "code": "translations.errors.import_invalid_file"}"#).unwrap();

        assert!(rejections(&problem).is_empty());
    }
}
