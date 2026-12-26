//! How a paged collection travels over HTTP: `?offset=0&limit=20` in, and
//! the page with its totals out. A collection that stays short comes whole, in the
//! same `items`.

use serde::{Deserialize, Serialize};
use validator::Validate;

use crate::shared_kernel::pagination::{MAX_PAGE_SIZE, PageRequest, PageResult};

const DEFAULT_LIMIT: u32 = 20;

#[derive(Debug, Deserialize, Validate)]
pub struct PageQuery {
    #[serde(default)]
    pub offset: u32,
    #[serde(default = "default_limit")]
    #[validate(range(min = 1, max = MAX_PAGE_SIZE, message = "pagination.validators.size.range"))]
    pub limit: u32,
}

fn default_limit() -> u32 {
    DEFAULT_LIMIT
}

impl PageQuery {
    /// The query of an endpoint that also takes other parameters, which
    /// cannot be flattened into it from a query string.
    #[must_use]
    pub fn new(offset: Option<u32>, limit: Option<u32>) -> Self {
        Self {
            offset: offset.unwrap_or_default(),
            limit: limit.unwrap_or(DEFAULT_LIMIT),
        }
    }

    /// The request, once [`Validate::validate`] has accepted the query.
    ///
    /// # Panics
    ///
    /// If the query was not validated first and its limit is out of range.
    #[must_use]
    pub fn request(&self) -> PageRequest {
        PageRequest::new(self.offset, self.limit).expect("the query was validated")
    }
}

#[derive(Debug, Serialize)]
pub struct PageResponse<T> {
    pub items: Vec<T>,
    pub pagination: Pagination,
}

/// Where a page stands in the whole collection.
#[derive(Debug, Serialize)]
pub struct Pagination {
    pub total: u64,
    pub offset: u32,
    pub limit: u32,
}

impl<D, T: From<D>> From<PageResult<D>> for PageResponse<T> {
    fn from(page: PageResult<D>) -> Self {
        Self {
            pagination: Pagination {
                total: page.total,
                offset: page.offset,
                limit: page.limit,
            },
            items: page.items.into_iter().map(T::from).collect(),
        }
    }
}

/// A whole collection, in an object so that a page or a total can be added
/// without breaking a client.
#[derive(Debug, Serialize)]
pub struct ListResponse<T> {
    pub items: Vec<T>,
}

#[cfg(test)]
mod tests {
    use validator::Validate;

    use super::{ListResponse, PageQuery, PageResponse};
    use crate::shared_kernel::pagination::PageRequest;

    #[test]
    fn a_missing_offset_and_limit_mean_the_first_twenty() {
        let query: PageQuery = serde_json::from_str("{}").unwrap();

        assert!(query.validate().is_ok());
        assert_eq!((query.offset, query.limit), (0, 20));
    }

    #[test]
    fn a_limit_over_a_hundred_is_refused() {
        let query = PageQuery { offset: 0, limit: 500 };

        assert!(query.validate().is_err());
    }

    #[test]
    fn a_page_says_where_it_stands_in_the_whole() {
        let page = PageRequest::new(0, 2).unwrap().slice(vec![1, 2, 3]);

        assert_eq!(
            serde_json::to_string(&PageResponse::<i32>::from(page)).unwrap(),
            r#"{"items":[1,2],"pagination":{"total":3,"offset":0,"limit":2}}"#
        );
    }

    #[test]
    fn a_whole_collection_travels_in_an_object() {
        let list = ListResponse { items: vec![1, 2] };

        assert_eq!(serde_json::to_string(&list).unwrap(), r#"{"items":[1,2]}"#);
    }
}
