use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::{href, route};

use super::super::api as catalog;
use super::translation_key;
use crate::auth::{Permission, require_permission};
use crate::forms::{done, refused};

#[route(POST)]
pub(crate) async fn reset_translation(cx: &Cx) -> Result<()> {
    require_permission(cx, Permission::TranslationsEdit).await?;
    let key = translation_key(cx).to_owned();
    let page = href!(super::translation, translation_key: &key).resolve(cx);
    match catalog::reset(cx, &key).await {
        Ok(_) => done(page),
        Err(err) => Err(refused(cx, page, err)),
    }
}
