//! Lists shown a page at a time: the first, previous,
//! next and last page, the number of items per page, where the reader is and
//! how many items there are. The number of the page, the cursor it starts from
//! and its size are signals a shard reads, so changing one re-renders only that
//! shard.

use topcoat::Result;
use topcoat::context::Cx;
use topcoat::runtime::{Event, Signal};
use topcoat::view::{View, component, view};

use super::dropdown::{DROPDOWN_ITEM, DROPDOWN_ITEM_ACTIVE, dropdown};
use super::icon::{Icon, IconSize, icon};
use crate::backend::{BackendError, Page, PageRequest};
use crate::i18n::texts;

pub const PAGE_SIZES: [usize; 5] = [5, 10, 25, 50, 100];
pub const DEFAULT_PAGE_SIZE: usize = 10;
/// The largest page the back-end gives, for a short list read whole, such as
/// the roles to choose from.
pub const MAX_PAGE_SIZE: u32 = 100;

/// The request for the page the reader turned to. Both values come from the
/// browser: a size not offered falls back to the default, and a cursor that is
/// none asks for the first page.
#[must_use]
pub fn page_request(cursor: &str, size: usize) -> PageRequest {
    let size = if PAGE_SIZES.contains(&size) {
        size
    } else {
        DEFAULT_PAGE_SIZE
    };
    PageRequest {
        cursor: (!cursor.is_empty()).then(|| cursor.to_owned()),
        limit: u32::try_from(size).expect("the page sizes offered are small"),
    }
}

/// Reads the page asked for, or the one before when all that was on it is
/// gone since the reader turned to it.
pub async fn load_page<T, F, Fut>(request: PageRequest, fetch: F) -> Result<Page<T>, BackendError>
where
    F: Fn(PageRequest) -> Fut,
    Fut: Future<Output = Result<Page<T>, BackendError>>,
{
    let limit = request.limit;
    let page = fetch(request).await?;
    match page.prev {
        Some(cursor) if page.items.is_empty() => {
            fetch(PageRequest {
                cursor: Some(cursor),
                limit,
            })
            .await
        }
        _ => Ok(page),
    }
}

/// Where the page shown stands, and the cursors of those around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageInfo {
    /// The page shown, from 1.
    pub current: usize,
    pub pages: usize,
    pub size: usize,
    pub total: usize,
    pub previous: String,
    pub next: String,
    pub last: String,
}

impl PageInfo {
    /// `asked` is the number the reader turned to. The list may have changed
    /// since it was counted, but its first and its last page are known by
    /// having none before and none after them.
    #[must_use]
    pub fn new<T>(page: &Page<T>, asked: usize, request: &PageRequest) -> Self {
        let count = |value: u64| usize::try_from(value).unwrap_or(usize::MAX);
        let pages = count(page.total.div_ceil(u64::from(request.limit))).max(1);
        let current = match (&page.prev, &page.next) {
            (None, _) => 1,
            (_, None) => pages,
            _ => asked.clamp(1, pages),
        };
        let cursor = |cursor: &Option<String>| cursor.clone().unwrap_or_default();
        Self {
            current,
            pages,
            size: request.limit as usize,
            total: count(page.total),
            previous: cursor(&page.prev),
            next: cursor(&page.next),
            last: cursor(&page.last),
        }
    }
}

const STEP: &str = "inline-flex size-8 items-center justify-center rounded-md border border-border bg-background \
                    transition-colors hover:bg-foreground/5 disabled:pointer-events-none disabled:opacity-50 md:size-9";

#[component]
pub async fn pagination(
    cx: &Cx,
    page: &Signal<usize>,
    cursor: &Signal<String>,
    page_size: &Signal<usize>,
    shown: PageInfo,
) -> Result<impl View> {
    let texts = texts(cx).await?;
    let PageInfo {
        current,
        pages,
        size,
        total,
        previous: previous_cursor,
        next: next_cursor,
        last: last_cursor,
    } = shown;
    let start = String::new();
    let number = |value: usize| i64::try_from(value).expect("a page number or count is small");
    let position = texts.t_with(
        "common.pagination.position",
        vec![("page", number(current).into()), ("pages", number(pages).into())],
    );
    let total_label = texts.t_with("common.pagination.total", vec![("count", number(total).into())]);
    let previous = current.saturating_sub(1).max(1);
    let next = (current + 1).min(pages);
    let at_start = current <= 1;
    let at_end = current >= pages;

    Ok(view! {
        <nav
            class="mt-6 flex flex-col items-start gap-3 md:flex-row md:flex-wrap md:items-center"
            aria-label=(texts.t("common.pagination.label"))
        >
            <div class="flex items-center gap-1.5 md:gap-2">
                <button
                    type="button"
                    class=(STEP)
                    disabled=(at_start)
                    title=(texts.t("common.pagination.first"))
                    aria-label=(texts.t("common.pagination.first"))
                    @click=$(|_e: Event| {
                        page.set(1);
                        cursor.set(start);
                    })
                >
                    icon(name: Icon::ChevronDoubleLeft, size: IconSize::Sm)
                </button>
                <button
                    type="button"
                    class=(STEP)
                    disabled=(at_start)
                    title=(texts.t("common.pagination.previous"))
                    aria-label=(texts.t("common.pagination.previous"))
                    @click=$(|_e: Event| {
                        page.set(previous);
                        cursor.set(previous_cursor);
                    })
                >
                    icon(name: Icon::ChevronLeft, size: IconSize::Sm)
                </button>
                <button
                    type="button"
                    class=(STEP)
                    disabled=(at_end)
                    title=(texts.t("common.pagination.next"))
                    aria-label=(texts.t("common.pagination.next"))
                    @click=$(|_e: Event| {
                        page.set(next);
                        cursor.set(next_cursor);
                    })
                >
                    icon(name: Icon::ChevronRight, size: IconSize::Sm)
                </button>
                <button
                    type="button"
                    class=(STEP)
                    disabled=(at_end)
                    title=(texts.t("common.pagination.last"))
                    aria-label=(texts.t("common.pagination.last"))
                    @click=$(|_e: Event| {
                        page.set(pages);
                        cursor.set(last_cursor);
                    })
                >
                    icon(name: Icon::ChevronDoubleRight, size: IconSize::Sm)
                </button>
            </div>
            <div
                class="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-muted-foreground"
            >
                size_choice(
                    page: page,
                    cursor: cursor,
                    page_size: page_size,
                    size: size
                )
                <span class="whitespace-nowrap">(position)</span>
                <span class="whitespace-nowrap">(total_label)</span>
            </div>
        </nav>
    })
}

/// How many items the whole list has, over it.
#[component]
pub async fn list_total(cx: &Cx, total: u64) -> Result<impl View> {
    let count = i64::try_from(total).expect("a count is small");
    let label = texts(cx)
        .await?
        .t_with("common.pagination.total", vec![("count", count.into())]);
    Ok(view! { <p role="status" class="mb-3 text-sm text-muted-foreground">(label)</p> })
}

/// How many items a page has; another number starts from the first page.
#[component]
async fn size_choice(
    cx: &Cx,
    page: &Signal<usize>,
    cursor: &Signal<String>,
    page_size: &Signal<usize>,
    size: usize,
) -> Result<impl View> {
    let texts = texts(cx).await?;
    let start = String::new();

    Ok(view! {
        <div class="flex items-center gap-2">
            <span>(texts.t("common.pagination.per_page"))</span>
            dropdown(
                label: texts.t("common.pagination.per_page"),
                trigger: view! { <span class="text-foreground">(size)</span> }.into(),
                align: super::dropdown::DropdownAlign::Start,
                for option in PAGE_SIZES {
                    <button
                        type="button"
                        class=(if option == size {
                            DROPDOWN_ITEM_ACTIVE
                        } else {
                            DROPDOWN_ITEM
                        })
                        @click=$(|_e: Event| {
                            page_size.set(option);
                            page.set(1);
                            cursor.set(start);
                        })
                    >
                        (option)
                    </button>
                }
            )
        </div>
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{DEFAULT_PAGE_SIZE, PageInfo, page_request};
    use crate::backend::Page;

    fn page(prev: Option<&str>, next: Option<&str>) -> Page<u32> {
        let link = |cursor: &str| format!("https://app.example/api/users?limit=10&cursor={cursor}");
        let mut body = json!({ "items": [1], "total": 48, "last": link("end") });
        for (name, cursor) in [("prev", prev), ("next", next)] {
            if let Some(cursor) = cursor {
                body[name] = json!(link(cursor));
            }
        }
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn a_page_is_asked_for_by_its_cursor_and_the_first_without_one() {
        assert_eq!(page_request("second", 25).cursor.as_deref(), Some("second"));
        assert_eq!(page_request("", 25).cursor, None);
    }

    #[test]
    fn a_size_not_offered_falls_back_to_the_default() {
        assert_eq!(page_request("", 7).limit as usize, DEFAULT_PAGE_SIZE);
    }

    #[test]
    fn a_page_is_numbered_by_the_links_it_has() {
        let numbered = |page: &Page<u32>, asked| PageInfo::new(page, asked, &page_request("", 10)).current;

        assert_eq!(numbered(&page(None, Some("b")), 3), 1);
        assert_eq!(numbered(&page(Some("a"), Some("b")), 3), 3);
        assert_eq!(numbered(&page(Some("a"), Some("b")), 9), 5);
        assert_eq!(numbered(&page(Some("a"), None), 4), 5);
    }

    #[test]
    fn the_cursors_come_out_of_the_links() {
        let shown = PageInfo::new(&page(Some("a"), Some("b")), 2, &page_request("", 10));

        assert_eq!(
            (shown.previous.as_str(), shown.next.as_str(), shown.last.as_str()),
            ("a", "b", "end")
        );
        assert_eq!((shown.pages, shown.total), (5, 48));
    }
}
