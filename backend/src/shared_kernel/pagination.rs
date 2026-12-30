//! A list read a page at a time, by a cursor: a page starts next to an entry
//! rather than after a number of them, so nothing repeats and nothing is left
//! out while others change the list.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

pub const MAX_PAGE_SIZE: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a page holds 1 to {MAX_PAGE_SIZE} items")]
pub struct InvalidPageSize;

/// Where a page of a list starts. `K` is what the list is sorted by, which
/// belongs to one item only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cursor<K> {
    First,
    After(K),
    Before(K),
    Last,
}

impl<K> Cursor<K> {
    /// Whether the page ends at the place rather than starts there, so that
    /// the items are looked for against the order of the list.
    #[must_use]
    pub fn is_backward(&self) -> bool {
        matches!(self, Self::Before(_) | Self::Last)
    }
}

/// Which part of a list to read: from where, how many items to give, 1 to
/// [`MAX_PAGE_SIZE`], and whether to say how many the whole list holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRequest<K> {
    from: Cursor<K>,
    limit: u32,
    counted: bool,
}

impl<K: Clone> PageRequest<K> {
    pub fn new(from: Cursor<K>, limit: u32) -> Result<Self, InvalidPageSize> {
        if (1..=MAX_PAGE_SIZE).contains(&limit) {
            Ok(Self {
                from,
                limit,
                counted: false,
            })
        } else {
            Err(InvalidPageSize)
        }
    }

    /// Asks for the number of all the items too, which takes reading the
    /// whole list.
    #[must_use]
    pub fn counted(self, counted: bool) -> Self {
        Self { counted, ..self }
    }

    /// Reads the page of a list that holds `total` items, awaited only when
    /// it is asked for or the last page is looked for.
    ///
    /// `fetch` gives the items nearest to a place, so many at the most, in
    /// the order of the list; `key_of` is what the list is sorted by.
    pub async fn read<T, E, F, Fut>(
        self,
        total: impl Future<Output = Result<u64, E>>,
        key_of: impl Fn(&T) -> K,
        fetch: F,
    ) -> Result<PageResult<T, K>, E>
    where
        F: Fn(Cursor<K>, usize) -> Fut,
        Fut: Future<Output = Result<Vec<T>, E>>,
    {
        let total = if self.counted || matches!(self.from, Cursor::Last) {
            Some(total.await?)
        } else {
            None
        };
        let items = fetch(self.from.clone(), self.fetched(total)).await?;
        if self.is_filled_from_the_start(&items) {
            let first = self.first();
            let items = fetch(Cursor::First, first.fetched(total)).await?;
            return Ok(first.page(items, total, key_of));
        }
        Ok(self.page(items, total, key_of))
    }

    /// The page of a collection already in memory, for one bounded by the
    /// code rather than by its data, such as the message catalog. The
    /// collection is put in the order `compare` gives the keys.
    #[must_use]
    pub fn slice<T>(
        self,
        mut items: Vec<T>,
        key_of: impl Fn(&T) -> K,
        compare: impl Fn(&K, &K) -> Ordering,
    ) -> PageResult<T, K> {
        items.sort_by(|one, other| compare(&key_of(one), &key_of(other)));
        let total = Some(items.len() as u64);
        let reach = |from: &Cursor<K>, limit: usize| match from {
            Cursor::First => 0..limit.min(items.len()),
            Cursor::Last => items.len().saturating_sub(limit)..items.len(),
            Cursor::After(key) => {
                let start = items.partition_point(|item| compare(&key_of(item), key).is_le());
                start..(start + limit).min(items.len())
            }
            Cursor::Before(key) => {
                let end = items.partition_point(|item| compare(&key_of(item), key).is_lt());
                end.saturating_sub(limit)..end
            }
        };
        let range = reach(&self.from, self.fetched(total));
        let (request, range) = if self.is_filled_from_the_start(&items[range.clone()]) {
            let first = self.first();
            let range = reach(&Cursor::First, first.fetched(total));
            (first, range)
        } else {
            (self, range)
        };
        let taken = items.drain(range).collect();
        request.page(taken, total, key_of)
    }

    /// How many items the page shows. The last one holds as many as remain
    /// after the pages before it, so that the number of pages is right.
    fn shown(&self, total: Option<u64>) -> usize {
        let limit = u64::from(self.limit);
        let shown = match (&self.from, total) {
            (Cursor::Last, Some(total)) if total % limit > 0 => total % limit,
            _ => limit,
        };
        usize::try_from(shown).expect("a page is small")
    }

    /// One more than the page shows, which says whether the list goes on.
    fn fetched(&self, total: Option<u64>) -> usize {
        self.shown(total) + 1
    }

    /// Whether fewer items than fit are left before the place, so that the
    /// page is filled from the start of the list.
    fn is_filled_from_the_start<T>(&self, fetched: &[T]) -> bool {
        matches!(self.from, Cursor::Before(_)) && fetched.len() < self.limit as usize
    }

    fn first(&self) -> Self {
        Self {
            from: Cursor::First,
            limit: self.limit,
            counted: self.counted,
        }
    }

    fn page<T>(self, mut items: Vec<T>, total: Option<u64>, key_of: impl Fn(&T) -> K) -> PageResult<T, K> {
        let shown = self.shown(total);
        let more = items.len() > shown;
        if more && self.from.is_backward() {
            items.remove(0);
        } else {
            items.truncate(shown);
        }
        let before = items.first().map(|item| Cursor::Before(key_of(item)));
        let after = items.last().map(|item| Cursor::After(key_of(item)));
        let (prev, next) = match self.from {
            Cursor::First => (None, after.filter(|_| more)),
            // All the items after that place may be gone by now; the page before is then the last there is.
            Cursor::After(_) => (Some(before.unwrap_or(Cursor::Last)), after.filter(|_| more)),
            Cursor::Before(_) => (before.filter(|_| more), after),
            Cursor::Last => (before.filter(|_| more), None),
        };
        PageResult {
            items,
            total: total.filter(|_| self.counted),
            from: self.from,
            prev,
            next,
        }
    }
}

/// One page of a list, how many items the whole holds if that was asked for,
/// and where the pages around it start: none before the first page and none
/// after the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageResult<T, K> {
    pub items: Vec<T>,
    pub total: Option<u64>,
    pub from: Cursor<K>,
    pub prev: Option<Cursor<K>>,
    pub next: Option<Cursor<K>>,
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::{Cursor, InvalidPageSize, PageRequest, PageResult};

    fn page(items: &[i32], from: Cursor<i32>) -> PageResult<i32, i32> {
        PageRequest::new(from, 3)
            .unwrap()
            .counted(true)
            .slice(items.to_vec(), |item| *item, Ord::cmp)
    }

    #[test]
    fn a_page_holds_one_to_a_hundred_items() {
        assert_eq!(PageRequest::new(Cursor::<i32>::First, 0), Err(InvalidPageSize));
        assert_eq!(PageRequest::new(Cursor::<i32>::First, 101), Err(InvalidPageSize));
        assert!(PageRequest::new(Cursor::<i32>::First, 100).is_ok());
    }

    #[test]
    fn the_pages_lead_to_the_end_and_back() {
        let list = [1, 2, 3, 4, 5, 6, 7];
        let first = page(&list, Cursor::First);
        let second = page(&list, first.next.clone().unwrap());
        let third = page(&list, second.next.clone().unwrap());

        assert_eq!((first.items.as_slice(), first.total), ([1, 2, 3].as_slice(), Some(7)));
        assert_eq!(first.prev, None);
        assert_eq!(second.items, [4, 5, 6]);
        assert_eq!((third.items.as_slice(), &third.next), ([7].as_slice(), &None));
        assert_eq!(page(&list, third.prev.unwrap()).items, [4, 5, 6]);
        let back = page(&list, second.prev.unwrap());
        assert_eq!((back.items.as_slice(), back.prev), ([1, 2, 3].as_slice(), None));
    }

    #[test]
    fn the_last_page_holds_what_remains() {
        let last = page(&[1, 2, 3, 4, 5, 6, 7], Cursor::Last);

        assert_eq!((last.items.as_slice(), &last.next), ([7].as_slice(), &None));
        assert_eq!(last.prev, Some(Cursor::Before(7)));
        assert_eq!(page(&[1, 2, 3, 4, 5, 6], Cursor::Last).items, [4, 5, 6]);
    }

    #[test]
    fn a_page_before_with_too_few_items_is_filled_from_the_start() {
        let filled = page(&[2, 3, 4, 5], Cursor::Before(4));

        assert_eq!((filled.items.as_slice(), filled.prev), ([2, 3, 4].as_slice(), None));
    }

    #[test]
    fn a_page_whose_items_are_gone_leads_back_to_the_last() {
        let empty = page(&[1, 2, 3], Cursor::After(6));

        assert_eq!(empty.items, Vec::<i32>::new());
        assert_eq!((empty.prev, empty.next), (Some(Cursor::Last), None));
    }

    #[test]
    fn an_empty_list_has_one_page() {
        for end in [Cursor::First, Cursor::Last] {
            let only = page(&[], end);
            assert_eq!((only.items.len(), only.prev, only.next), (0, None, None));
        }
    }

    #[tokio::test]
    async fn a_page_is_read_as_a_collection_in_memory_is_cut() {
        let list = [1, 2, 3, 4, 5, 6, 7];
        for from in [
            Cursor::First,
            Cursor::After(3),
            Cursor::Before(3),
            Cursor::Before(6),
            Cursor::Last,
        ] {
            let read = PageRequest::new(from.clone(), 3)
                .unwrap()
                .counted(true)
                .read(
                    async { Ok(7) },
                    |item| *item,
                    async |from, limit| {
                        let mut found: Vec<i32> = list
                            .into_iter()
                            .filter(|item| match from {
                                Cursor::After(key) => *item > key,
                                Cursor::Before(key) => *item < key,
                                Cursor::First | Cursor::Last => true,
                            })
                            .collect();
                        let skipped = if from.is_backward() {
                            found.len().saturating_sub(limit)
                        } else {
                            0
                        };
                        Ok::<_, InvalidPageSize>(found.drain(skipped..).take(limit).collect())
                    },
                )
                .await
                .unwrap();
            assert_eq!(read, page(&list, from));
        }
    }

    #[tokio::test]
    async fn the_items_are_counted_only_when_asked_or_for_the_last_page() {
        let counts = Cell::new(0);
        let read = async |from| {
            let count = async {
                counts.set(counts.get() + 1);
                Ok::<_, InvalidPageSize>(7)
            };
            PageRequest::new(from, 3)
                .unwrap()
                .read(
                    count,
                    |item| *item,
                    async |_, limit| Ok((1..=7).rev().take(limit).collect()),
                )
                .await
                .unwrap()
        };

        assert_eq!((read(Cursor::First).await.total, counts.get()), (None, 0));
        assert_eq!((read(Cursor::Last).await.total, counts.get()), (None, 1));
    }
}
