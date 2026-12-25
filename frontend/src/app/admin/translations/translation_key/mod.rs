pub(crate) mod language;

use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::error::not_found;
use topcoat::router::{href, module_param, page, query_params};
use topcoat::view::{View, attributes, component, view};

use super::api::{self as catalog, Translation};
use crate::auth::{Permission, require_permission};
use crate::backend::{BackendError, PageRequest};
use crate::components::alert::{alert, alert_description, alert_title};
use crate::components::back_link::back_link;
use crate::components::button::{ButtonSize, ButtonVariant, button};
use crate::components::card::{card, card_content, card_description, card_header, card_title};
use crate::components::dropdown::{DROPDOWN_ITEM, DropdownAlign, dropdown};
use crate::components::feedback::{field_errors, problem_alert};
use crate::components::field::{field, field_description, field_label};
use crate::components::icon::{Icon, IconSize, icon};
use crate::components::page_header::page_header;
use crate::components::pagination::MAX_PAGE_SIZE;
use crate::components::textarea::textarea;
use crate::forms::form_failure;
use crate::i18n::{Lang, texts};

module_param!(pub translation_key);

/// The language whose text is to be added, one the message lacks so far.
#[query_params(error = bad_request)]
struct AddedQuery {
    add: Option<String>,
}

#[page]
pub(crate) async fn translation(cx: &Cx) -> Result<impl View> {
    let current = require_permission(cx, Permission::TranslationsView).await?;
    let texts = texts(cx).await?;
    let key = translation_key(cx).to_owned();
    let added = topcoat::router::query_params::<AddedQuery>(cx)?.add.clone();
    let message = catalog::list(
        cx,
        &key,
        "",
        PageRequest {
            page: 0,
            size: MAX_PAGE_SIZE,
        },
    )
    .await
    .map_err(BackendError::into_page_error)?
    .content
    .into_iter()
    .find(|message| message.key == key)
    .ok_or_else(not_found)?;
    let may_edit = current.may(Permission::TranslationsEdit) && !message.locked;
    let is_added = |lang: Lang| may_edit && (added.as_deref() == Some(lang.code()) || refused_text(cx, lang).is_some());
    let (shown, missing): (Vec<Lang>, Vec<Lang>) = Lang::ALL
        .into_iter()
        .partition(|lang| message.message.has(*lang) || is_added(*lang));

    Ok(view! {
        page_header(
            title: texts.t("admin.translations.edit.title"),
            back_link(
                href: href!(super::translations).resolve(cx),
                label: texts.t("admin.translations.back")
            )
        )
        problem_alert()
        card(
            card_header(
                card_title(<h2 class="font-mono break-all">(message.key.as_str())</h2>)
                card_description(
                    (texts.t(
                        if message.locked {
                            "admin.translations.locked"
                        } else {
                            "admin.translations.edit.description"
                        },
                    ))
                )
            )
            card_content(
                <div class="flex flex-col gap-6">
                    for lang in shown {
                        message_text(message: &message, lang: lang, may_edit: may_edit)
                    }
                    if may_edit && !missing.is_empty() {
                        add_language(message_key: &message.key, missing: missing)
                    }
                </div>
            )
        )
    })
}

/// The languages the application speaks and the message lacks.
#[component]
async fn add_language(cx: &Cx, message_key: &str, missing: Vec<Lang>) -> Result<impl View> {
    let texts = texts(cx).await?;
    let page = href!(translation, translation_key: message_key).resolve(cx);
    let label = texts.t("admin.translations.edit.add_language");
    Ok(view! {
        dropdown(
            label: label.clone(),
            align: DropdownAlign::Start,
            class: Some("w-fit rounded-lg border border-border"),
            trigger: view! {
                icon(name: Icon::Plus, size: IconSize::Sm)
                (label)
            }.into(

            ),
            for lang in missing {
                <a href=(format!("{page}?add={}", lang.code())) class=(DROPDOWN_ITEM)>
                    (texts.t(name_of(lang)))
                </a>
            }
        )
    })
}

/// What the message says in one language, saved and given back its default on
/// its own.
#[component]
async fn message_text(cx: &Cx, message: &Translation, lang: Lang, may_edit: bool) -> Result<impl View> {
    let texts = texts(cx).await?;
    let id = format!("text-{}", lang.code());
    let current = message.message.get(lang);
    let default = message.default.get(lang);
    let has_default = message.default.has(lang);
    let refused = refused_text(cx, lang);
    let is_refused = refused.is_some();
    let value = refused.unwrap_or_else(|| current.to_owned());
    let save = href!(
        language::update_translation,
        translation_key: &message.key,
        language::language: lang.code(),
    )
    .resolve(cx);
    let reset = href!(
        language::reset::reset_translation,
        translation_key: &message.key,
        language::language: lang.code(),
    )
    .resolve(cx);
    let give_up = texts.t(if has_default {
        "admin.translations.edit.reset"
    } else {
        "admin.translations.edit.remove"
    });
    let is_outdated = may_edit && message.outdated_default(lang).is_some();
    Ok(view! {
        <section
            class="flex flex-col gap-3 not-last:border-b not-last:border-border not-last:pb-6"
        >
            <form id=(format!("form-{id}")) method="post" action=(save.clone())>
                <fieldset disabled=(!may_edit)>
                    field(
                        field_label(
                            attrs: attributes! { for=(id.clone()) },
                            (texts.t(name_of(lang)))
                        )
                        textarea(
                            attrs: attributes! {
                                id=(id.clone())
                                name="text"
                                lang=(lang.code())
                                rows="3"
                                required=""
                                maxlength="2000"
                                autofocus=(current.is_empty())
                            },
                            (value)
                        )
                        field_description(
                            (if has_default {
                                texts.t_with(
                                    "admin.translations.edit.default",
                                    vec![("text", default.to_owned().into())],
                                )
                            } else {
                                texts.t("admin.translations.edit.no_default")
                            })
                        )
                        if is_refused {
                            field_errors(name: "text")
                        }
                    )
                </fieldset>
            </form>
            if is_outdated {
                outdated_text(message: message, lang: lang, save: &save, reset: &reset)
            }
            if may_edit {
                <div class="flex flex-wrap gap-2">
                    button(
                        attrs: attributes! { type="submit" form=(format!("form-{id}")) },
                        icon(name: Icon::Check, size: IconSize::Sm)
                        (texts.t("common.save"))
                    )
                    if message.is_customized(lang) && !is_outdated {
                        <form method="post" action=(reset.clone())>
                            button(
                                variant: ButtonVariant::Outline,
                                attrs: attributes! { type="submit" },
                                icon(name: Icon::ArrowPath, size: IconSize::Sm)
                                (give_up.clone())
                            )
                        </form>
                    }
                </div>
            }
        </section>
    })
}

/// The default an override was written against beside the one it has now, and
/// the choice between keeping the override and giving it up.
#[component]
async fn outdated_text(cx: &Cx, message: &Translation, lang: Lang, save: &str, reset: &str) -> Result<impl View> {
    let texts = texts(cx).await?;
    let current = message.message.get(lang);
    let default = message.default.get(lang);
    let described = |text: &str| {
        if text.trim().is_empty() {
            texts.t("admin.translations.outdated.no_text")
        } else {
            text.to_owned()
        }
    };
    Ok(view! {
        alert(
            alert_title((texts.t("admin.translations.outdated.heading")))
            alert_description(
                <p>
                    (texts.t_with(
                        "admin.translations.outdated.was",
                        vec![
                            (
                                "text",
                                described(
                                    message.outdated_default(lang).unwrap_or_default(),
                                ).into(),
                            ),
                        ],
                    ))
                </p>
                <p>
                    (texts.t_with(
                        "admin.translations.outdated.now",
                        vec![("text", described(default).into())],
                    ))
                </p>
                <div class="mt-3 flex flex-wrap gap-2">
                    <form method="post" action=(save.to_owned())>
                        <input type="hidden" name="text" value=(current)>
                        button(
                            variant: ButtonVariant::Outline,
                            size: ButtonSize::Sm,
                            attrs: attributes! { type="submit" },
                            (texts.t("admin.translations.outdated.keep"))
                        )
                    </form>
                    <form method="post" action=(reset.to_owned())>
                        button(
                            variant: ButtonVariant::Outline,
                            size: ButtonSize::Sm,
                            attrs: attributes! { type="submit" },
                            (texts.t(
                                if message.default.has(lang) {
                                    "admin.translations.outdated.take"
                                } else {
                                    "admin.translations.edit.remove"
                                },
                            ))
                        )
                    </form>
                </div>
            )
        )
    })
}

const fn name_of(lang: Lang) -> &'static str {
    match lang {
        Lang::Pl => "layout.language.pl",
        Lang::En => "layout.language.en",
    }
}

/// What the reader typed in a language, when the back-end has just refused it.
fn refused_text(cx: &Cx, lang: Lang) -> Option<String> {
    form_failure(cx)?.value(lang.code()).map(str::to_owned)
}
