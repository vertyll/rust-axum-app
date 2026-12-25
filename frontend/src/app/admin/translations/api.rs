use reqwest::multipart::{Form, Part};
use reqwest::{Body, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use topcoat::context::Cx;

use crate::backend::{self, BackendError, Page, PageRequest, Problem, segment};
use crate::i18n::Lang;

#[derive(Debug, Clone, Deserialize)]
pub struct Translation {
    pub key: String,
    /// One for each language of the application.
    pub translations: Vec<KeyTranslation>,
    /// Whether it changes only with the code, and nobody may edit it.
    pub locked: bool,
}

/// What a key says in one language.
#[derive(Debug, Clone, Deserialize)]
pub struct KeyTranslation {
    pub language: String,
    pub text: String,
    pub default_text: String,
    /// Whether an administrator has worded it differently from the default.
    pub customized: bool,
    /// The default it was written against, once there is another one; it may
    /// have been empty.
    pub overridden_default: Option<String>,
}

impl Translation {
    fn of(&self, lang: Lang) -> Option<&KeyTranslation> {
        self.translations.iter().find(|each| each.language == lang.code())
    }

    /// Empty where there is none.
    #[must_use]
    pub fn text(&self, lang: Lang) -> &str {
        self.of(lang).map_or("", |each| &each.text)
    }

    #[must_use]
    pub fn has_text(&self, lang: Lang) -> bool {
        !self.text(lang).trim().is_empty()
    }

    /// Empty where there is none.
    #[must_use]
    pub fn default_text(&self, lang: Lang) -> &str {
        self.of(lang).map_or("", |each| &each.default_text)
    }

    #[must_use]
    pub fn has_default(&self, lang: Lang) -> bool {
        !self.default_text(lang).trim().is_empty()
    }

    #[must_use]
    pub fn is_customized(&self, lang: Lang) -> bool {
        self.of(lang).is_some_and(|each| each.customized)
    }

    /// The default the text was written against, once there is another one.
    #[must_use]
    pub fn outdated_default(&self, lang: Lang) -> Option<&str> {
        self.of(lang)?.overridden_default.as_deref()
    }
}

#[derive(Debug, Serialize)]
struct TextChange<'a> {
    text: &'a str,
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

/// The messages that hold `filter`; `status`, when not empty, leaves those
/// with a language that is `missing`, `customized` or `outdated`.
pub async fn list(
    cx: &Cx,
    filter: &str,
    status: &str,
    request: PageRequest,
) -> Result<Page<Translation>, BackendError> {
    let query = backend::request(cx, Method::GET, "/api/admin/translations")
        .query(&request)
        .query(&[("q", filter)])
        .query(&(!status.is_empty()).then_some([("status", status)]));
    backend::json(cx, query).await
}

pub async fn update(cx: &Cx, key: &str, lang: Lang, text: &str) -> Result<Translation, BackendError> {
    let request = backend::request(cx, Method::PUT, &path(key, lang)).json(&TextChange { text });
    backend::json(cx, request).await
}

pub async fn reset(cx: &Cx, key: &str, lang: Lang) -> Result<Translation, BackendError> {
    backend::json(cx, backend::request(cx, Method::DELETE, &path(key, lang))).await
}

/// One language of a message, worded and given back its default on its own.
fn path(key: &str, lang: Lang) -> String {
    format!("/api/admin/translations/{}/{}", segment(key), lang.code())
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
