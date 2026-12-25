pub(crate) mod reset;

use serde::Deserialize;
use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::content::Form;
use topcoat::router::error::not_found;
use topcoat::router::{href, module_param, route};

use super::super::api as catalog;
use super::{translation, translation_key};
use crate::auth::{Permission, require_permission};
use crate::forms::{done, refused_with};
use crate::i18n::Lang;

module_param!(pub language);

#[derive(Deserialize)]
struct MessageForm {
    text: String,
}

#[route(POST)]
pub(crate) async fn update_translation(cx: &Cx, Form(form): Form<MessageForm>) -> Result<()> {
    require_permission(cx, Permission::TranslationsEdit).await?;
    let key = translation_key(cx).to_owned();
    let lang = lang_of_path(cx)?;
    let page = href!(translation, translation_key: &key).resolve(cx);
    match catalog::update(cx, &key, lang, &form.text).await {
        Ok(_) => done(page),
        Err(err) => Err(refused_with(cx, page, err, [(lang.code(), form.text)])),
    }
}

fn lang_of_path(cx: &Cx) -> Result<Lang> {
    Lang::ALL
        .into_iter()
        .find(|lang| lang.code() == language(cx))
        .ok_or_else(|| not_found().into())
}
