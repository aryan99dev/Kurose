use crate::error::MediaError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderMode {
    /// Continuous vertical strip.
    Webtoon,
    LeftToRight,
    RightToLeft,
    DoublePage,
}

impl ReaderMode {
    pub fn is_paged(self) -> bool {
        !matches!(self, ReaderMode::Webtoon)
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, ReaderMode::RightToLeft | ReaderMode::DoublePage)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagePair {
    pub first: u32,
    pub second: Option<u32>,
}

impl PagePair {
    pub fn pages(&self) -> impl Iterator<Item = u32> {
        std::iter::once(self.first).chain(self.second)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReaderPrefs {
    pub mode: ReaderMode,
    /// 3 pages ahead is the project default; current ±1 is always included.
    pub prefetch_ahead: u32,
    /// Spreads pair pages as (1,2), (3,4)... with the cover alone.
    pub cover_alone: bool,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self {
            mode: ReaderMode::Webtoon,
            prefetch_ahead: 3,
            cover_alone: true,
        }
    }
}

impl ReaderPrefs {
    /// Pages to keep decoded around `page` (0-based), inclusive of current ±1 and
    /// up to `prefetch_ahead` forward. Deduplicated, clamped, sorted ascending.
    pub fn prefetch(&self, page: u32, total: u32) -> Vec<u32> {
        if total == 0 {
            return Vec::new();
        }
        let last = total - 1;
        let mut pages = Vec::new();
        let start = page.saturating_sub(1);
        let end = page
            .saturating_add(1)
            .saturating_add(self.prefetch_ahead)
            .min(last);
        for p in start..=end {
            if p <= last && !pages.contains(&p) {
                pages.push(p);
            }
        }
        pages
    }

    /// Pair for a paged spread. Page numbering is 0-based.
    pub fn spread(&self, page: u32, total: u32) -> Result<PagePair, MediaError> {
        if total == 0 || page >= total {
            return Err(MediaError::PageOutOfRange(page));
        }
        let offset = u32::from(self.cover_alone);
        if self.cover_alone && page == 0 {
            return Ok(PagePair {
                first: 0,
                second: None,
            });
        }
        let index = page.saturating_sub(offset);
        let pair_start = offset + (index / 2) * 2;
        if pair_start >= total {
            return Err(MediaError::PageOutOfRange(page));
        }
        let second = (pair_start + 1 < total).then_some(pair_start + 1);
        // RTL shows the higher page number on the left, so expose the visual order.
        if self.mode.is_rtl() {
            Ok(PagePair {
                first: second.unwrap_or(pair_start),
                second: second.map(|_| pair_start),
            })
        } else {
            Ok(PagePair {
                first: pair_start,
                second,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefetch_includes_neighbours_and_clamps() {
        let prefs = ReaderPrefs::default();
        assert_eq!(prefs.prefetch(5, 20), vec![4, 5, 6, 7, 8, 9]);
        assert_eq!(prefs.prefetch(0, 20), vec![0, 1, 2, 3, 4]);
        assert_eq!(prefs.prefetch(19, 20), vec![18, 19]);
        assert!(prefs.prefetch(0, 0).is_empty());
    }

    #[test]
    fn cover_is_alone_then_pairs() {
        let prefs = ReaderPrefs {
            mode: ReaderMode::LeftToRight,
            ..Default::default()
        };
        assert_eq!(
            prefs.spread(0, 10).unwrap(),
            PagePair {
                first: 0,
                second: None
            }
        );
        let pair = prefs.spread(1, 10).unwrap();
        assert_eq!(pair.pages().collect::<Vec<_>>(), vec![1, 2]);
        let pair = prefs.spread(2, 10).unwrap();
        assert_eq!(pair.pages().collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn rtl_reverses_visual_order() {
        let prefs = ReaderPrefs {
            mode: ReaderMode::RightToLeft,
            ..Default::default()
        };
        let pair = prefs.spread(1, 10).unwrap();
        assert_eq!(pair.first, 2);
        assert_eq!(pair.second, Some(1));
    }

    #[test]
    fn out_of_range_rejected() {
        assert!(ReaderPrefs::default().spread(10, 10).is_err());
        assert!(ReaderPrefs::default().spread(0, 0).is_err());
    }

    #[test]
    fn modes_report_ordering() {
        assert!(!ReaderMode::Webtoon.is_paged());
        assert!(ReaderMode::LeftToRight.is_paged());
        assert!(ReaderMode::RightToLeft.is_rtl());
        assert!(ReaderMode::DoublePage.is_rtl());
    }
}
