pub(crate) mod api;
pub(crate) mod import;
pub(crate) mod translation_key;

use topcoat::Result;
use topcoat::context::Cx;
use topcoat::router::{href, page, query_params};
use topcoat::runtime::{Event, Signal, shard, signal};
use topcoat::view::{View, attributes, component, view};

use self::api::{self as catalog, Rejection, Translation};
use crate::auth::{Permission, require_permission};
use crate::backend::{BackendError, proxy};
use crate::components::alert::{alert, alert_description};
use crate::components::badge::{BadgeVariant, badge};
use crate::components::button::{ButtonSize, ButtonVariant, button, button_variants};
use crate::components::data_table::data_table;
use crate::components::feedback::problem_alert;
use crate::components::field::{field_description, field_label};
use crate::components::icon::{Icon, IconSize, icon};
use crate::components::input::input;
use crate::components::page_header::page_header;
use crate::components::pagination::{DEFAULT_PAGE_SIZE, PageInfo, list_total, load_page, page_request, pagination};
use crate::components::row_actions::{icon_link, icon_note};
use crate::components::select::select;
use crate::components::table::{table_body, table_cell, table_head, table_header, table_row};
use crate::forms::form_failure;
use crate::i18n::{Lang, texts};

/// What an import that has just been taken changed.
#[query_params(error = bad_request)]
struct ImportedQuery {
    updated: Option<u32>,
    unchanged: Option<u32>,
}

#[page]
pub(crate) async fn translations(cx: &Cx) -> Result<impl View> {
    let current = require_permission(cx, Permission::TranslationsView).await?;
    let texts = texts(cx).await?;
    let summary = import_summary(cx).await?;
    let rejections = form_failure(cx).map_or_default(|failure| catalog::rejections(&failure.problem));
    let query = signal(cx, String::new);
    let status = signal(cx, String::new);
    let page = signal(cx, || 1_usize);
    let cursor = signal(cx, String::new);
    let start = String::new();
    let page_size = signal(cx, || DEFAULT_PAGE_SIZE);

    Ok(view! {
        page_header(
            title: texts.t("admin.translations.title"),
            description: Some(texts.t("admin.translations.description")),
            <a
                href=(href!(
                    proxy::api,
                    proxy::rest: ["admin", "translations", "export"],
                ))
                class=(button_variants(ButtonVariant::Outline, ButtonSize::Md))
            >
                icon(name: Icon::ArrowDownTray, size: IconSize::Sm)
                (texts.t("admin.translations.spreadsheet.export"))
            </a>
        )
        problem_alert()
        if !rejections.is_empty() {
            rejection_table(rejections: rejections)
        }
        if let Some(summary) = summary {
            alert(
                attrs: attributes! { role="status" class="mb-6" },
                icon(name: Icon::Check, size: IconSize::Sm)
                alert_description((summary))
            )
        }
        if current.may(Permission::TranslationsEdit) {
            import_form()
        }
        <div class="mb-6 rounded-lg border border-border bg-card px-4 py-3">
            <label for="filter" class="mb-2 block text-sm font-medium">
                (texts.t("admin.translations.filter"))
            </label>
            <div class="relative max-w-md">
                <span
                    class="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted-foreground"
                >
                    icon(name: Icon::MagnifyingGlass, size: IconSize::Sm)
                </span>
                input(
                    attrs: attributes! {
                        id="filter"
                        type="search"
                        autocomplete="off"
                        class="pl-9"
                        @input=$(|e: Event| {
                            query.set(e.target.value);
                            page.set(1);
                            cursor.set(start);
                        })
                    }
                )
            </div>
            <label for="status" class="mt-3 mb-2 block text-sm font-medium">
                (texts.t("admin.translations.status.label"))
            </label>
            select(
                attrs: attributes! {
                    id="status"
                    autocomplete="off"
                    class="max-w-md"
                    @change=$(|e: Event| {
                        status.set(e.target.value);
                        page.set(1);
                        cursor.set(start);
                    })
                },
                <option value="">(texts.t("admin.translations.status.any"))</option>
                <option value="MISSING">(texts.t("admin.translations.missing"))</option>
                <option value="OUTDATED">
                    (texts.t("admin.translations.outdated.label"))
                </option>
                <option value="OVERRIDDEN">
                    (texts.t("admin.translations.customized"))
                </option>
            )
        </div>
        message_list(
            query: $(query.get()),
            status: $(status.get()),
            page: page,
            cursor: cursor,
            page_size: page_size
        )
    })
}

/// What the import just taken changed, when there was one.
async fn import_summary(cx: &Cx) -> Result<Option<String>> {
    let texts = texts(cx).await?;
    let imported = topcoat::router::query_params::<ImportedQuery>(cx)?;
    Ok(imported.updated.zip(imported.unchanged).map(|(updated, unchanged)| {
        texts.t_with(
            "admin.translations.spreadsheet.summary",
            vec![
                ("updated", i64::from(updated).into()),
                ("unchanged", i64::from(unchanged).into()),
            ],
        )
    }))
}

#[component]
async fn import_form(cx: &Cx) -> Result<impl View> {
    let texts = texts(cx).await?;
    Ok(view! {
        <form
            method="post"
            action=(href!(import::import_translations))
            enctype="multipart/form-data"
            class="mb-6 flex flex-col gap-2 rounded-lg border border-border bg-card p-4"
        >
            field_label(
                attrs: attributes! { for="file" },
                (texts.t("admin.translations.spreadsheet.file"))
            )
            <div class="flex flex-col gap-3 sm:flex-row sm:items-center">
                input(
                    attrs: attributes! {
                        id="file"
                        name="file"
                        type="file"
                        accept=".xlsx"
                        required=""
                        class="sm:flex-1"
                    }
                )
                button(
                    attrs: attributes! { type="submit" class="shrink-0" },
                    icon(name: Icon::ArrowUpTray, size: IconSize::Sm)
                    (texts.t("admin.translations.spreadsheet.import"))
                )
            </div>
            field_description((texts.t("admin.translations.spreadsheet.hint")))
        </form>
    })
}

/// Everything wrong with the sheet just refused, so it is corrected once.
#[component]
async fn rejection_table(cx: &Cx, rejections: Vec<Rejection>) -> Result<impl View> {
    let texts = texts(cx).await?;
    Ok(view! {
        <section class="mb-6 flex flex-col gap-3">
            <p class="text-sm text-muted-foreground">
                (texts.t("admin.translations.spreadsheet.rejected_hint"))
            </p>
            data_table(
                table_header(
                    table_row(
                        table_head(
                            (texts.t("admin.translations.spreadsheet.column.row"))
                        )
                        table_head(
                            (texts.t("admin.translations.spreadsheet.column.key"))
                        )
                        table_head(
                            (texts.t("admin.translations.spreadsheet.column.language"))
                        )
                        table_head(
                            (texts.t("admin.translations.spreadsheet.column.reason"))
                        )
                    )
                )
                table_body(
                    for rejection in rejections {
                        table_row(
                            table_cell((rejection.row))
                            table_cell(
                                attrs: attributes! { class="font-mono" },
                                (rejection.key.as_str())
                            )
                            table_cell((rejection.language.as_deref().unwrap_or("-")))
                            table_cell(
                                (texts.message(&rejection.code, &rejection.args))
                            )
                        )
                    }
                )
            )
        </section>
    })
}

/// The messages that match `query`, one page at a time. It is an endpoint of
/// its own, so it checks the reader's permission and takes its arguments as
/// they come: any text, and a page number kept within the pages there are.
#[shard]
pub(crate) async fn message_list(
    cx: &Cx,
    query: String,
    status: String,
    page: Signal<usize>,
    cursor: Signal<String>,
    page_size: Signal<usize>,
) -> Result<impl View> {
    let current = require_permission(cx, Permission::TranslationsView).await?;
    let texts = texts(cx).await?;
    let may_edit = current.may(Permission::TranslationsEdit);
    let request = page_request(&cursor.get(), page_size.get());
    let paged = load_page(request.clone(), |request| catalog::list(cx, &query, &status, request))
        .await
        .map_err(BackendError::into_page_error)?;

    Ok(view! {
        list_total(total: paged.total)
        if paged.total == 0 {
            <p
                class="rounded-lg border border-dashed border-border px-4 py-12 text-center text-sm text-muted-foreground"
            >
                (texts.t("admin.translations.empty"))
            </p>
        }
        <ul class="flex flex-col gap-3">
            #[key(message.key.clone())]
            for message in paged.items.clone() {
                message_card(message: message, may_edit: may_edit)
            }
        </ul>
        pagination(
            page: &page,
            cursor: &cursor,
            page_size: &page_size,
            shown: PageInfo::new(&paged, page.get(), &request)
        )
    })
}

#[component]
async fn message_card(cx: &Cx, message: Translation, may_edit: bool) -> Result<impl View> {
    let texts = texts(cx).await?;
    let may_edit = may_edit && !message.locked;
    let edit = href!(
        translation_key::translation,
        translation_key::translation_key: &message.key,
    )
    .resolve(cx);
    Ok(view! {
        <li
            id=(format!("message-{}", message.key))
            class="rounded-lg border border-border bg-card p-4"
        >
            <div class="mb-3 flex items-center justify-between gap-2">
                <span class="min-w-0 font-mono text-sm break-all">
                    (message.key.as_str())
                </span>
                <div class="flex shrink-0 items-center gap-1">
                    if message.locked {
                        icon_note(
                            name: Icon::LockClosed,
                            label: texts.t("admin.translations.locked")
                        )
                    }
                    if may_edit {
                        icon_link(
                            href: edit,
                            name: Icon::Pencil,
                            label: texts.t("common.edit")
                        )
                    } else {
                        icon_link(
                            href: edit,
                            name: Icon::Eye,
                            label: texts.t("common.details")
                        )
                    }
                </div>
            </div>
            <dl
                class="grid grid-cols-[2.5rem_1fr] items-baseline gap-x-3 gap-y-2 text-sm"
            >
                for lang in Lang::ALL {
                    <dt class="text-xs font-semibold text-muted-foreground uppercase">
                        (lang.code())
                    </dt>
                    message_text(message: &message, lang: lang)
                }
            </dl>
        </li>
    })
}

/// What the message says in one language, and how that stands to its default.
#[component]
async fn message_text(cx: &Cx, message: &Translation, lang: Lang) -> Result<impl View> {
    let texts = texts(cx).await?;
    Ok(view! {
        <dd class="flex min-w-0 flex-wrap items-baseline gap-2">
            if message.has_text(lang) {
                <span lang=(lang.code()) class="min-w-0 break-words">
                    (message.text(lang))
                </span>
            } else {
                badge(
                    variant: BadgeVariant::Outline,
                    (texts.t("admin.translations.missing"))
                )
            }
            if message.outdated_default(lang).is_some() {
                badge((texts.t("admin.translations.outdated.label")))
            } else if message.is_customized(lang) {
                badge(
                    variant: BadgeVariant::Secondary,
                    (texts.t("admin.translations.customized"))
                )
            }
        </dd>
    })
}
