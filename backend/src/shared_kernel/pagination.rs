pub const MAX_PAGE_SIZE: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a page holds 1 to {MAX_PAGE_SIZE} items")]
pub struct InvalidPageSize;

/// Which part of a list to read: how many items to skip, and how many to give,
/// 1 to [`MAX_PAGE_SIZE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    offset: u32,
    limit: u32,
}

impl PageRequest {
    pub fn new(offset: u32, limit: u32) -> Result<Self, InvalidPageSize> {
        if (1..=MAX_PAGE_SIZE).contains(&limit) {
            Ok(Self { offset, limit })
        } else {
            Err(InvalidPageSize)
        }
    }

    #[must_use]
    pub fn offset(self) -> usize {
        self.offset as usize
    }

    #[must_use]
    pub fn limit(self) -> usize {
        self.limit as usize
    }

    /// The page of a collection already in memory, for one bounded by the
    /// code rather than by its data, such as the message catalog.
    #[must_use]
    pub fn slice<T>(self, items: Vec<T>) -> PageResult<T> {
        let total = items.len() as u64;
        let items = items.into_iter().skip(self.offset()).take(self.limit()).collect();
        PageResult::new(items, self, total)
    }
}

/// One page of a collection, and how many items the whole holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageResult<T> {
    pub items: Vec<T>,
    pub offset: u32,
    pub limit: u32,
    pub total: u64,
}

impl<T> PageResult<T> {
    #[must_use]
    pub fn new(items: Vec<T>, request: PageRequest, total: u64) -> Self {
        Self {
            items,
            offset: request.offset,
            limit: request.limit,
            total,
        }
    }

    #[must_use]
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> PageResult<U> {
        PageResult {
            items: self.items.into_iter().map(f).collect(),
            offset: self.offset,
            limit: self.limit,
            total: self.total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InvalidPageSize, PageRequest};

    #[test]
    fn a_page_holds_one_to_a_hundred_items() {
        assert_eq!(PageRequest::new(0, 0), Err(InvalidPageSize));
        assert_eq!(PageRequest::new(0, 101), Err(InvalidPageSize));
        assert!(PageRequest::new(3, 100).is_ok());
    }

    #[test]
    fn slices_the_requested_page_and_counts_the_whole() {
        let page = PageRequest::new(20, 10).unwrap().slice((1..=23).collect::<Vec<_>>());

        assert_eq!(page.items, [21, 22, 23]);
        assert_eq!((page.offset, page.limit, page.total), (20, 10, 23));
    }

    #[test]
    fn a_page_past_the_end_is_empty_but_still_counts_the_whole() {
        let page = PageRequest::new(90, 10).unwrap().slice((1..=23).collect::<Vec<_>>());

        assert_eq!(page.items, Vec::<i32>::new());
        assert_eq!(page.total, 23);
    }
}
