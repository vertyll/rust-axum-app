use std::collections::BTreeMap;
use std::sync::Arc;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use axum::Json;
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use validator::Validate;

use super::error::ApiError;
use super::requests::{StatusFilter, TranslationRequest};
use super::responses::{CatalogueResponse, ImportResponse, TranslationResponse};
use crate::identity::guards::Permitted;
use crate::shared_http::description::Bytes;
use crate::shared_http::pagination::{PageQuery, PageResponse, PagedList};
use crate::shared_http::problem::{JsonBody, PathParam, QueryParams};
use crate::translations::application::TranslationsService;
use crate::translations::application::permissions::{TranslationsEdit, TranslationsView};
use crate::translations::domain::{Language, TranslationRepository, TranslationsError};
use crate::translations::infrastructure::spreadsheet;

type Translations<R> = State<Arc<TranslationsService<R>>>;

/// `GET /{language}` — the whole catalogue of one language, open to anyone. A
/// client asks each time whether the texts have changed, so that a changed one
/// is not shown as it was.
pub fn translations_public_router<R: TranslationRepository>(
    translations: Arc<TranslationsService<R>>,
) -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(catalogue)).with_state(translations)
}

/// Catalogue management; the composition root puts it behind the auth layer.
pub fn translations_admin_router<R: TranslationRepository>(translations: Arc<TranslationsService<R>>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(export))
        .routes(routes!(import))
        .routes(routes!(customize, reset))
        .with_state(translations)
}

#[utoipa::path(
    get,
    path = "/{language}",
    tag = "Translations",
    summary = "Get every text in one language",
    params(("language" = String, Path)),
    security(()),
    responses((status = 200, description = "The texts of the language.", body = CatalogueResponse, headers(("ETag" = String, description = "Changes with the texts."), ("Cache-Control" = String, description = "Always no-cache: ask each time, with If-None-Match."))), (status = 304, description = "The texts are as the client has them.")),
)]
async fn catalogue<R: TranslationRepository>(
    State(translations): Translations<R>,
    PathParam(language): PathParam<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let language: Language = language.parse()?;
    let catalogue = translations.catalogue(language).await?;
    let etag = etag_of(&catalogue);
    let unchanged = headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|tags| names(tags, &etag));
    let caching = [(header::ETAG, etag), (header::CACHE_CONTROL, "no-cache".to_owned())];
    Ok(if unchanged {
        (StatusCode::NOT_MODIFIED, caching).into_response()
    } else {
        (caching, Json(CatalogueResponse::new(language, catalogue))).into_response()
    })
}

fn etag_of(catalogue: &BTreeMap<String, String>) -> String {
    let mut digest = Sha256::new();
    for text in catalogue.iter().flat_map(|(key, message)| [key, message]) {
        // The length first, so that no text can pass for the end of another.
        digest.update(text.len().to_be_bytes());
        digest.update(text);
    }
    format!("\"{}\"", URL_SAFE_NO_PAD.encode(digest.finalize()))
}

/// Whether an `If-None-Match` value names the tag. A proxy that compresses the
/// answer makes the tag weak, which is compared the same way.
fn names(tags: &str, etag: &str) -> bool {
    tags.split(',')
        .map(str::trim)
        .any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == etag)
}

#[utoipa::path(
    get,
    path = "/",
    tag = "Translation administration",
    summary = "Get the translations by pages",
    params(
        ListQuery, PageQuery,
        ("Prefer" = Option<String>, Header, description = "With return=total-count the page says how many entries the list has."),
    ),
    security(("bearerAuth" = ["TRANSLATIONS_VIEW"])),
    responses((status = 200, description = "A page of the translations.", body = PageResponse<TranslationResponse>)),
)]
async fn list<R: TranslationRepository>(
    State(translations): Translations<R>,
    Permitted(_caller, _): Permitted<TranslationsView>,
    QueryParams(query): QueryParams<ListQuery>,
    list: PagedList<String>,
) -> Result<PageResponse<TranslationResponse>, ApiError> {
    let matching = translations
        .list(query.q.as_deref().unwrap_or_default(), query.status.map(Into::into))
        .await?;
    Ok(list.answer(list.page().slice(matching, |message| message.key.clone(), Ord::cmp)))
}

/// `?q=` keeps the messages whose key or text, in either language, holds it;
/// `?status=` those with a language that is `MISSING`, `OVERRIDDEN` or
/// `OUTDATED`.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct ListQuery {
    q: Option<String>,
    #[param(inline)]
    status: Option<StatusFilter>,
}

#[utoipa::path(
    get,
    path = "/export",
    tag = "Translation administration",
    summary = "Export the translations as a spreadsheet",
    security(("bearerAuth" = ["TRANSLATIONS_VIEW"])),
    responses((status = 200, description = "The spreadsheet.", body = Bytes, content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")),
)]
async fn export<R: TranslationRepository>(
    State(translations): Translations<R>,
    Permitted(_caller, _): Permitted<TranslationsView>,
) -> Result<impl IntoResponse, ApiError> {
    let sheet = spreadsheet::write(&translations.list("", None).await?)?;
    Ok((
        [
            (header::CONTENT_TYPE, spreadsheet::CONTENT_TYPE),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"translations.xlsx\"",
            ),
        ],
        sheet,
    ))
}

/// The form an import takes, as the description of the API shows it.
#[derive(ToSchema)]
#[expect(dead_code, reason = "the form is read field by field")]
struct SpreadsheetForm {
    file: Bytes,
}

/// Takes the sheet in the field `file` of a multipart form.
#[utoipa::path(
    post,
    path = "/imports",
    tag = "Translation administration",
    summary = "Import the translations of a spreadsheet",
    request_body(content = SpreadsheetForm, content_type = "multipart/form-data"),
    security(("bearerAuth" = ["TRANSLATIONS_EDIT"])),
    responses((status = 200, description = "What the import changed.", body = ImportResponse)),
)]
async fn import<R: TranslationRepository>(
    State(translations): Translations<R>,
    Permitted(_caller, _): Permitted<TranslationsEdit>,
    mut form: Multipart,
) -> Result<Json<ImportResponse>, ApiError> {
    while let Some(field) = form.next_field().await? {
        if field.name() == Some("file") {
            let rows = spreadsheet::read(&field.bytes().await?)?;
            return Ok(Json(translations.import(rows).await?.into()));
        }
    }
    Err(TranslationsError::ImportInvalidFile.into())
}

#[utoipa::path(
    put,
    path = "/{key}/{language}",
    tag = "Translation administration",
    summary = "Replace the text of a key in one language",
    params(("key" = String, Path), ("language" = String, Path)),
    request_body = TranslationRequest,
    security(("bearerAuth" = ["TRANSLATIONS_EDIT"])),
    responses((status = 200, description = "The translation.", body = TranslationResponse)),
)]
async fn customize<R: TranslationRepository>(
    State(translations): Translations<R>,
    Permitted(_caller, _): Permitted<TranslationsEdit>,
    PathParam((key, language)): PathParam<(String, String)>,
    JsonBody(request): JsonBody<TranslationRequest>,
) -> Result<Json<TranslationResponse>, ApiError> {
    request.validate()?;
    Ok(Json(
        translations
            .customize(&key, language.parse()?, request.text.trim())
            .await?
            .into(),
    ))
}

#[utoipa::path(
    delete,
    path = "/{key}/{language}",
    tag = "Translation administration",
    summary = "Restore the default text of a key in one language",
    params(("key" = String, Path), ("language" = String, Path)),
    security(("bearerAuth" = ["TRANSLATIONS_EDIT"])),
    responses((status = 200, description = "The translation.", body = TranslationResponse)),
)]
async fn reset<R: TranslationRepository>(
    State(translations): Translations<R>,
    Permitted(_caller, _): Permitted<TranslationsEdit>,
    PathParam((key, language)): PathParam<(String, String)>,
) -> Result<Json<TranslationResponse>, ApiError> {
    Ok(Json(translations.reset(&key, language.parse()?).await?.into()))
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use axum::response::Response;
    use jiff::Timestamp;
    use tower::ServiceExt as _;

    use super::{names, translations_public_router};
    use crate::translations::application::TranslationsService;
    use crate::translations::application::testing::InMemoryTranslations;
    use crate::translations::domain::{LocalizedText, Translation, TranslationRepository as _};

    async fn catalogue(repository: &InMemoryTranslations, etag: Option<&str>) -> Response {
        let service = Arc::new(TranslationsService::new(repository.clone(), BTreeMap::new()));
        let mut request = Request::get("/pl");
        if let Some(etag) = etag {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        Router::from(translations_public_router(service))
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    async fn store(repository: &InMemoryTranslations, pl: &str) {
        let text = LocalizedText {
            pl: pl.to_owned(),
            en: "Save".to_owned(),
        };
        repository
            .create(&Translation::new("common.save".to_owned(), text, Timestamp::UNIX_EPOCH))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn the_texts_are_sent_again_only_once_they_have_changed() {
        let repository = InMemoryTranslations::default();
        store(&repository, "Zapisz").await;
        let first = catalogue(&repository, None).await;
        assert_eq!(first.headers()[header::CACHE_CONTROL], "no-cache");
        let etag = first.headers()[header::ETAG].to_str().unwrap();

        assert_eq!(
            catalogue(&repository, Some(etag)).await.status(),
            StatusCode::NOT_MODIFIED
        );
        store(&repository, "Zachowaj").await;
        assert_eq!(catalogue(&repository, Some(etag)).await.status(), StatusCode::OK);
    }

    #[test]
    fn a_tag_is_found_among_others_weak_or_not() {
        assert!(names(r#""a", W/"b""#, r#""b""#));
        assert!(names("*", r#""b""#));
        assert!(!names(r#""a""#, r#""b""#));
    }
}
