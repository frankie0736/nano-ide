use ratatui::layout::Rect;

use crate::app::SidebarTab;

/// Pane-level areas for scroll dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Sidebar,
    Preview,
}

/// What a mouse click/scroll can hit.
#[derive(Clone, Debug)]
pub enum HitTarget {
    Pane(Pane),
    SidebarTab(SidebarTab),
    TreeEntry(usize),
    GitEntry(usize),
}

/// Produced by each render pass. Maps screen regions to semantic targets.
/// Mouse events are resolved by scanning this list (last writer wins for overlaps).
#[derive(Clone, Debug, Default)]
pub struct HitMap {
    entries: Vec<(Rect, HitTarget)>,
}

impl HitMap {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn push(&mut self, rect: Rect, target: HitTarget) {
        self.entries.push((rect, target));
    }

    /// Find the first target whose rect contains (col, row).
    /// Iterates in reverse so later-drawn (topmost) elements win.
    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.entries.iter().rev().find_map(|(r, t)| {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                Some(t)
            } else {
                None
            }
        })
    }

    /// Find which pane the coordinate falls in (ignoring specific targets).
    pub fn hit_pane(&self, col: u16, row: u16) -> Option<Pane> {
        self.entries.iter().find_map(|(r, t)| {
            if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                if let HitTarget::Pane(pane) = t {
                    Some(*pane)
                } else {
                    None
                }
            } else {
                None
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_finds_correct_target() {
        let mut map = HitMap::default();
        map.push(
            Rect::new(0, 0, 10, 2),
            HitTarget::SidebarTab(SidebarTab::Explorer),
        );
        map.push(
            Rect::new(10, 0, 10, 2),
            HitTarget::SidebarTab(SidebarTab::Git),
        );

        assert!(matches!(
            map.hit_test(5, 1),
            Some(HitTarget::SidebarTab(SidebarTab::Explorer))
        ));
        assert!(matches!(
            map.hit_test(15, 1),
            Some(HitTarget::SidebarTab(SidebarTab::Git))
        ));
        assert!(map.hit_test(25, 5).is_none());
    }

    #[test]
    fn later_entries_win_on_overlap() {
        let mut map = HitMap::default();
        map.push(Rect::new(0, 0, 20, 10), HitTarget::Pane(Pane::Sidebar));
        map.push(Rect::new(5, 5, 10, 5), HitTarget::TreeEntry(3));

        // Overlap region: TreeEntry wins (last writer)
        assert!(matches!(map.hit_test(10, 7), Some(HitTarget::TreeEntry(3))));
        // But pane detection still finds Sidebar
        assert_eq!(map.hit_pane(10, 7), Some(Pane::Sidebar));
    }

    #[test]
    fn pane_scroll_covers_empty_sidebar_space() {
        let mut map = HitMap::default();
        // Pane registered first
        map.push(Rect::new(0, 0, 30, 40), HitTarget::Pane(Pane::Sidebar));
        // Only 5 tree rows
        for i in 0..5 {
            map.push(Rect::new(0, 2 + i, 30, 1), HitTarget::TreeEntry(i as usize));
        }

        // Below the last tree entry: hit_test returns Pane, hit_pane returns Sidebar
        assert!(matches!(
            map.hit_test(10, 20),
            Some(HitTarget::Pane(Pane::Sidebar))
        ));
        assert_eq!(map.hit_pane(10, 20), Some(Pane::Sidebar));
    }

    #[test]
    fn hit_pane_distinguishes_sidebar_and_preview() {
        let mut map = HitMap::default();
        map.push(Rect::new(0, 0, 30, 40), HitTarget::Pane(Pane::Sidebar));
        map.push(Rect::new(30, 0, 50, 40), HitTarget::Pane(Pane::Preview));

        assert_eq!(map.hit_pane(10, 10), Some(Pane::Sidebar));
        assert_eq!(map.hit_pane(50, 10), Some(Pane::Preview));
        assert_eq!(map.hit_pane(90, 10), None); // outside both
    }

    #[test]
    fn git_entry_hit_target() {
        let mut map = HitMap::default();
        map.push(Rect::new(0, 0, 30, 40), HitTarget::Pane(Pane::Sidebar));
        map.push(Rect::new(0, 5, 30, 1), HitTarget::GitEntry(0));
        map.push(Rect::new(0, 6, 30, 1), HitTarget::GitEntry(1));

        // Specific entry wins over pane
        assert!(matches!(map.hit_test(10, 5), Some(HitTarget::GitEntry(0))));
        assert!(matches!(map.hit_test(10, 6), Some(HitTarget::GitEntry(1))));
        // Empty area falls back to pane
        assert!(matches!(
            map.hit_test(10, 10),
            Some(HitTarget::Pane(Pane::Sidebar))
        ));
    }
}
