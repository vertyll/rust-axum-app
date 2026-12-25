use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::content::multipart::Multipart;
use topcoat::router::error::bad_request;
use topcoat::router::{href, route};

use super::api as catalog;
use crate::auth::{Permission, require_permission};
use crate::forms::{done, refused};

/// Passes the sheet on to the back-end, which takes all of it or nothing.
#[route(POST)]
pub(crate) async fn import_translations(cx: &Cx, mut form: Multipart) -> Result<()> {
    require_permission(cx, Permission::TranslationsEdit).await?;
    let page = href!(super::translations).resolve(cx);
    while let Some(field) = form.next_field().await? {
        if field.name() == Some("file") {
            return match catalog::import(cx, field.bytes().await?).await {
                Ok(result) => done(format!(
                    "{page}?updated={}&unchanged={}",
                    result.updated, result.unchanged
                )),
                Err(err) => Err(refused(cx, page, err)),
            };
        }
    }
    Err(bad_request("the form has no field `file`").into())
}
