use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const DEFAULT_LEFT_DOCK_WIDTH: f32 = 250.0;
pub const MIN_LEFT_DOCK_WIDTH: f32 = 140.0;
pub const MAX_LEFT_DOCK_WIDTH: f32 = 800.0;

pub const DEFAULT_BOTTOM_DOCK_HEIGHT: f32 = 240.0;
pub const MIN_BOTTOM_DOCK_HEIGHT: f32 = 120.0;
pub const MAX_BOTTOM_DOCK_HEIGHT: f32 = 800.0;

pub const DEFAULT_RIGHT_DOCK_WIDTH: f32 = 340.0;
pub const MIN_RIGHT_DOCK_WIDTH: f32 = 180.0;
pub const MAX_RIGHT_DOCK_WIDTH: f32 = 1600.0;

/// Orientation hint for panels docked in a particular area.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelOrientation {
    Vertical,
    Horizontal,
}

/// Dockable workspace edge region.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockArea {
    Left,
    Bottom,
    Right,
}

impl DockArea {
    pub const ALL: [DockArea; 3] = [Self::Left, Self::Bottom, Self::Right];

    pub fn orientation(self) -> PanelOrientation {
        match self {
            Self::Left | Self::Right => PanelOrientation::Vertical,
            Self::Bottom => PanelOrientation::Horizontal,
        }
    }

    /// Returns `(default, min, max)` logical pixel size bounds for this dock area.
    pub fn size_bounds(self) -> (f32, f32, f32) {
        match self {
            Self::Left => (DEFAULT_LEFT_DOCK_WIDTH, MIN_LEFT_DOCK_WIDTH, MAX_LEFT_DOCK_WIDTH),
            Self::Bottom => (DEFAULT_BOTTOM_DOCK_HEIGHT, MIN_BOTTOM_DOCK_HEIGHT, MAX_BOTTOM_DOCK_HEIGHT),
            Self::Right => (DEFAULT_RIGHT_DOCK_WIDTH, MIN_RIGHT_DOCK_WIDTH, MAX_RIGHT_DOCK_WIDTH),
        }
    }
}

/// Unique identifier for every dockable workspace tool panel.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelId {
    Files,
    Search,
    Strings,
    Compression,
    Yara,
    Structure,
    Inspector,
    Map,
    Checksum,
    Bookmarks,
    Patterns,
    Scratchpad,
}

impl PanelId {
    pub const ALL: [PanelId; 12] = [
        Self::Files,
        Self::Search,
        Self::Strings,
        Self::Compression,
        Self::Yara,
        Self::Structure,
        Self::Inspector,
        Self::Map,
        Self::Checksum,
        Self::Bookmarks,
        Self::Patterns,
        Self::Scratchpad,
    ];

    pub fn default_dock(self) -> DockArea {
        match self {
            Self::Scratchpad => DockArea::Right,
            _ => DockArea::Left,
        }
    }
}

/// Outcome of toggling a specific panel from a rail icon or action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelToggleResult {
    Closed(DockArea),
    Opened { area: DockArea, panel: PanelId },
}

/// Outcome of moving or reordering a panel within/across docks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MovePanelResult {
    pub changed: bool,
    pub source_area: DockArea,
    pub target_area: DockArea,
    pub opened_target: bool,
}

/// Persistent layout state for a single dock area.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockState {
    pub panels: Vec<PanelId>,
    pub active: Option<PanelId>,
    pub visible: bool,
    pub size: f32,
    #[serde(skip)]
    pub maximized: bool,
}

impl Default for DockState {
    fn default() -> Self {
        Self {
            panels: Vec::new(),
            active: None,
            visible: false,
            size: DEFAULT_LEFT_DOCK_WIDTH,
            maximized: false,
        }
    }
}

/// Complete 3-dock panel layout configuration persisted in user settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelLayoutSettings {
    pub left: DockState,
    pub bottom: DockState,
    pub right: DockState,
}

impl Default for PanelLayoutSettings {
    fn default() -> Self {
        Self {
            left: DockState {
                panels: vec![
                    PanelId::Files,
                    PanelId::Search,
                    PanelId::Strings,
                    PanelId::Compression,
                    PanelId::Yara,
                    PanelId::Structure,
                    PanelId::Inspector,
                    PanelId::Map,
                    PanelId::Checksum,
                    PanelId::Bookmarks,
                    PanelId::Patterns,
                ],
                active: Some(PanelId::Files),
                visible: true,
                size: DEFAULT_LEFT_DOCK_WIDTH,
                maximized: false,
            },
            bottom: DockState {
                panels: Vec::new(),
                active: None,
                visible: false,
                size: DEFAULT_BOTTOM_DOCK_HEIGHT,
                maximized: false,
            },
            right: DockState {
                panels: vec![PanelId::Scratchpad],
                active: Some(PanelId::Scratchpad),
                visible: false,
                size: DEFAULT_RIGHT_DOCK_WIDTH,
                maximized: false,
            },
        }
    }
}

impl PanelLayoutSettings {
    /// Ensures every `PanelId` appears exactly once, sizes are valid, and empty docks are closed.
    pub fn sanitized(mut self) -> Self {
        let mut seen = HashSet::with_capacity(PanelId::ALL.len());

        for area in DockArea::ALL {
            self.dock_mut(area).panels.retain(|panel| seen.insert(*panel));
        }

        for panel in PanelId::ALL {
            if seen.insert(panel) {
                self.dock_mut(panel.default_dock()).panels.push(panel);
            }
        }

        for area in DockArea::ALL {
            let (default_size, min_size, max_size) = area.size_bounds();
            let dock = self.dock_mut(area);
            if !dock.size.is_finite() || !(min_size..=max_size).contains(&dock.size) {
                dock.size = default_size;
            }
            if dock.panels.is_empty() {
                dock.active = None;
                dock.visible = false;
                dock.maximized = false;
            } else if dock.active.is_none_or(|active| !dock.panels.contains(&active)) {
                dock.active = dock.panels.first().copied();
            }
        }

        self
    }

    pub fn dock(&self, area: DockArea) -> &DockState {
        match area {
            DockArea::Left => &self.left,
            DockArea::Bottom => &self.bottom,
            DockArea::Right => &self.right,
        }
    }

    pub fn dock_mut(&mut self, area: DockArea) -> &mut DockState {
        match area {
            DockArea::Left => &mut self.left,
            DockArea::Bottom => &mut self.bottom,
            DockArea::Right => &mut self.right,
        }
    }

    pub fn dock_of(&self, panel: PanelId) -> DockArea {
        if self.left.panels.contains(&panel) {
            DockArea::Left
        } else if self.bottom.panels.contains(&panel) {
            DockArea::Bottom
        } else if self.right.panels.contains(&panel) {
            DockArea::Right
        } else {
            panel.default_dock()
        }
    }

    pub fn index_of(&self, panel: PanelId) -> Option<(DockArea, usize)> {
        for area in DockArea::ALL {
            if let Some(idx) = self.dock(area).panels.iter().position(|p| *p == panel) {
                return Some((area, idx));
            }
        }
        None
    }

    pub fn is_panel_visible(&self, panel: PanelId) -> bool {
        let area = self.dock_of(panel);
        let dock = self.dock(area);
        dock.visible && dock.active == Some(panel)
    }

    pub fn visible_panel(&self, area: DockArea) -> Option<PanelId> {
        let dock = self.dock(area);
        if dock.visible { dock.active } else { None }
    }

    pub fn can_move_up(&self, panel: PanelId) -> bool {
        self.index_of(panel).is_some_and(|(_, idx)| idx > 0)
    }

    pub fn can_move_down(&self, panel: PanelId) -> bool {
        self.index_of(panel).is_some_and(|(area, idx)| idx + 1 < self.dock(area).panels.len())
    }

    pub fn toggle_panel(&mut self, panel: PanelId) -> PanelToggleResult {
        let area = self.dock_of(panel);
        let dock = self.dock_mut(area);
        if dock.visible && dock.active == Some(panel) {
            dock.visible = false;
            dock.maximized = false;
            PanelToggleResult::Closed(area)
        } else {
            if !dock.panels.contains(&panel) {
                dock.panels.push(panel);
            }
            dock.active = Some(panel);
            dock.visible = true;
            PanelToggleResult::Opened { area, panel }
        }
    }

    pub fn activate_panel(&mut self, panel: PanelId) -> DockArea {
        let area = self.dock_of(panel);
        let dock = self.dock_mut(area);
        if !dock.panels.contains(&panel) {
            dock.panels.push(panel);
        }
        dock.active = Some(panel);
        dock.visible = true;
        area
    }

    pub fn toggle_dock(&mut self, area: DockArea) -> Option<bool> {
        let dock = self.dock_mut(area);
        if dock.panels.is_empty() {
            dock.active = None;
            dock.visible = false;
            dock.maximized = false;
            return None;
        }
        if dock.visible {
            dock.visible = false;
            dock.maximized = false;
            Some(false)
        } else {
            if dock.active.is_none_or(|active| !dock.panels.contains(&active)) {
                dock.active = dock.panels.first().copied();
            }
            dock.visible = true;
            Some(true)
        }
    }

    pub fn set_dock_visible(&mut self, area: DockArea, visible: bool) -> bool {
        let dock = self.dock_mut(area);
        if visible && dock.panels.is_empty() {
            return false;
        }
        if dock.visible == visible {
            return false;
        }
        dock.visible = visible;
        if visible {
            if dock.active.is_none_or(|active| !dock.panels.contains(&active)) {
                dock.active = dock.panels.first().copied();
            }
        } else {
            dock.maximized = false;
        }
        true
    }

    pub fn move_panel(&mut self, panel: PanelId, target_area: DockArea, target_index: Option<usize>) -> MovePanelResult {
        let Some((src_area, old_idx)) = self.index_of(panel) else {
            let dst = self.dock_mut(target_area);
            let insert_idx = target_index.unwrap_or(dst.panels.len()).min(dst.panels.len());
            dst.panels.insert(insert_idx, panel);
            if dst.active.is_none() {
                dst.active = Some(panel);
            }
            return MovePanelResult {
                changed: true,
                source_area: target_area,
                target_area,
                opened_target: false,
            };
        };

        let was_visible_active = {
            let src = self.dock(src_area);
            src.visible && src.active == Some(panel)
        };

        if src_area == target_area {
            let src = self.dock_mut(src_area);
            let len_before = src.panels.len();
            let raw_target = target_index.unwrap_or(len_before).min(len_before);
            let mut insert_idx = raw_target;
            if target_index.is_some() && old_idx < raw_target {
                insert_idx = insert_idx.saturating_sub(1);
            }
            src.panels.remove(old_idx);
            insert_idx = insert_idx.min(src.panels.len());
            src.panels.insert(insert_idx, panel);
            return MovePanelResult {
                changed: insert_idx != old_idx,
                source_area: src_area,
                target_area,
                opened_target: false,
            };
        }

        // Remove from source dock and update source active/visibility.
        {
            let src = self.dock_mut(src_area);
            src.panels.remove(old_idx);
            if src.active == Some(panel) {
                src.active = if src.panels.is_empty() {
                    None
                } else {
                    let fallback = old_idx.min(src.panels.len().saturating_sub(1));
                    src.panels.get(fallback).copied()
                };
            }
            if was_visible_active || src.panels.is_empty() {
                src.visible = false;
                src.maximized = false;
            }
        }

        // Insert into target dock.
        {
            let dst = self.dock_mut(target_area);
            let insert_idx = target_index.unwrap_or(dst.panels.len()).min(dst.panels.len());
            dst.panels.insert(insert_idx, panel);
            if was_visible_active {
                dst.active = Some(panel);
                dst.visible = true;
            } else if dst.active.is_none() {
                dst.active = Some(panel);
            }
        }

        MovePanelResult {
            changed: true,
            source_area: src_area,
            target_area,
            opened_target: was_visible_active,
        }
    }

    pub fn reorder_panel(&mut self, panel: PanelId, delta: isize) -> bool {
        let Some((area, idx)) = self.index_of(panel) else {
            return false;
        };
        let len = self.dock(area).panels.len();
        let target = idx as isize + delta;
        if target < 0 || target >= len as isize {
            return false;
        }
        let target_idx = target as usize;
        let dock = self.dock_mut(area);
        dock.panels.swap(idx, target_idx);
        true
    }

    pub fn set_dock_size(&mut self, area: DockArea, size: f32) -> bool {
        if !size.is_finite() {
            return false;
        }
        let (_, min_size, max_size) = area.size_bounds();
        let clamped = size.clamp(min_size, max_size);
        let dock = self.dock_mut(area);
        if (dock.size - clamped).abs() > 1.0 {
            dock.size = clamped;
            true
        } else {
            false
        }
    }

    pub fn toggle_dock_maximized(&mut self, area: DockArea) -> bool {
        let dock = self.dock_mut(area);
        if !dock.visible {
            return false;
        }
        dock.maximized = !dock.maximized;
        true
    }

    pub fn reset_to_default(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_preserves_original_panel_positions() {
        let layout = PanelLayoutSettings::default();
        assert_eq!(layout.left.panels.len(), 11);
        assert!(layout.left.visible);
        assert_eq!(layout.left.active, Some(PanelId::Files));
        assert_eq!(layout.left.size, DEFAULT_LEFT_DOCK_WIDTH);

        assert!(layout.bottom.panels.is_empty());
        assert!(!layout.bottom.visible);
        assert_eq!(layout.bottom.active, None);
        assert_eq!(layout.bottom.size, DEFAULT_BOTTOM_DOCK_HEIGHT);

        assert_eq!(layout.right.panels, vec![PanelId::Scratchpad]);
        assert!(!layout.right.visible);
        assert_eq!(layout.right.active, Some(PanelId::Scratchpad));
        assert_eq!(layout.right.size, DEFAULT_RIGHT_DOCK_WIDTH);

        assert_eq!(layout.clone().sanitized(), layout);
    }

    #[test]
    fn sanitize_deduplicates_restores_missing_and_fixes_empty_docks() {
        let layout = PanelLayoutSettings {
            left: DockState {
                panels: vec![PanelId::Files, PanelId::Files, PanelId::Search],
                active: Some(PanelId::Scratchpad),
                visible: true,
                size: -10.0,
                maximized: false,
            },
            bottom: DockState {
                panels: vec![PanelId::Search],
                active: Some(PanelId::Search),
                visible: true,
                size: f32::NAN,
                maximized: true,
            },
            right: DockState {
                panels: vec![],
                active: Some(PanelId::Scratchpad),
                visible: true,
                size: 99999.0,
                maximized: true,
            },
        }
        .sanitized();

        assert_eq!(layout.dock_of(PanelId::Search), DockArea::Left);
        assert!(layout.bottom.panels.is_empty());
        assert!(!layout.bottom.visible);
        assert!(!layout.bottom.maximized);
        assert_eq!(layout.bottom.active, None);
        assert_eq!(layout.bottom.size, DEFAULT_BOTTOM_DOCK_HEIGHT);

        assert_eq!(layout.left.size, DEFAULT_LEFT_DOCK_WIDTH);
        assert_eq!(layout.left.active, Some(PanelId::Files));
        assert_eq!(layout.right.panels, vec![PanelId::Scratchpad]);
        assert_eq!(layout.right.size, DEFAULT_RIGHT_DOCK_WIDTH);

        // Every panel appears exactly once.
        let total: usize = DockArea::ALL.iter().map(|a| layout.dock(*a).panels.len()).sum();
        assert_eq!(total, PanelId::ALL.len());
    }

    #[test]
    fn toggle_and_activate_panel() {
        let mut layout = PanelLayoutSettings::default();
        assert_eq!(layout.toggle_panel(PanelId::Files), PanelToggleResult::Closed(DockArea::Left));
        assert!(!layout.left.visible);

        assert_eq!(
            layout.toggle_panel(PanelId::Search),
            PanelToggleResult::Opened {
                area: DockArea::Left,
                panel: PanelId::Search,
            }
        );
        assert!(layout.left.visible);
        assert_eq!(layout.left.active, Some(PanelId::Search));

        assert_eq!(layout.activate_panel(PanelId::Scratchpad), DockArea::Right);
        assert!(layout.right.visible);
        assert_eq!(layout.right.active, Some(PanelId::Scratchpad));
    }

    #[test]
    fn toggle_dock_refuses_empty_dock() {
        let mut layout = PanelLayoutSettings::default();
        assert_eq!(layout.toggle_dock(DockArea::Bottom), None);
        assert!(!layout.set_dock_visible(DockArea::Bottom, true));
        assert!(!layout.bottom.visible);

        assert_eq!(layout.toggle_dock(DockArea::Right), Some(true));
        assert!(layout.right.visible);
        assert_eq!(layout.toggle_dock(DockArea::Right), Some(false));
        assert!(!layout.right.visible);
    }

    #[test]
    fn move_active_panel_across_docks_opens_target_and_closes_source() {
        let mut layout = PanelLayoutSettings::default();
        let res = layout.move_panel(PanelId::Files, DockArea::Bottom, None);
        assert!(res.changed);
        assert_eq!(res.source_area, DockArea::Left);
        assert_eq!(res.target_area, DockArea::Bottom);
        assert!(res.opened_target);

        assert!(!layout.left.visible);
        assert_eq!(layout.left.active, Some(PanelId::Search));
        assert!(layout.bottom.visible);
        assert_eq!(layout.bottom.active, Some(PanelId::Files));
        assert_eq!(layout.bottom.panels, vec![PanelId::Files]);
    }

    #[test]
    fn move_inactive_panel_does_not_change_visibility() {
        let mut layout = PanelLayoutSettings::default();
        let res = layout.move_panel(PanelId::Strings, DockArea::Bottom, None);
        assert!(res.changed);
        assert!(!res.opened_target);

        assert!(layout.left.visible);
        assert_eq!(layout.left.active, Some(PanelId::Files));
        assert!(!layout.bottom.visible);
        assert_eq!(layout.bottom.active, Some(PanelId::Strings));
        assert_eq!(layout.bottom.panels, vec![PanelId::Strings]);
    }

    #[test]
    fn move_last_panel_out_of_right_closes_it_and_clears_active() {
        let mut layout = PanelLayoutSettings::default();
        layout.activate_panel(PanelId::Scratchpad);
        let res = layout.move_panel(PanelId::Scratchpad, DockArea::Bottom, Some(0));
        assert!(res.changed);
        assert!(res.opened_target);
        assert!(layout.right.panels.is_empty());
        assert!(!layout.right.visible);
        assert_eq!(layout.right.active, None);
        assert_eq!(layout.bottom.panels, vec![PanelId::Scratchpad]);
        assert!(layout.bottom.visible);
        assert_eq!(layout.bottom.active, Some(PanelId::Scratchpad));
    }

    #[test]
    fn reorder_within_dock_and_boundaries() {
        let mut layout = PanelLayoutSettings::default();
        assert!(!layout.can_move_up(PanelId::Files));
        assert!(layout.can_move_down(PanelId::Files));
        assert!(!layout.reorder_panel(PanelId::Files, -1));

        assert!(layout.reorder_panel(PanelId::Files, 1));
        assert_eq!(layout.left.panels[0], PanelId::Search);
        assert_eq!(layout.left.panels[1], PanelId::Files);

        // Move via move_panel to same dock.
        let res = layout.move_panel(PanelId::Search, DockArea::Left, Some(3));
        assert!(res.changed);
        assert_eq!(layout.left.panels[0], PanelId::Files);
        assert_eq!(layout.left.panels[2], PanelId::Search);

        // No-op move.
        let res_noop = layout.move_panel(PanelId::Files, DockArea::Left, Some(0));
        assert!(!res_noop.changed);
    }

    #[test]
    fn set_dock_size_and_maximize_and_reset() {
        let mut layout = PanelLayoutSettings::default();
        assert!(layout.set_dock_size(DockArea::Bottom, 50.0));
        assert_eq!(layout.bottom.size, MIN_BOTTOM_DOCK_HEIGHT);
        assert!(!layout.set_dock_size(DockArea::Bottom, 120.5));

        assert!(!layout.toggle_dock_maximized(DockArea::Bottom));
        layout.move_panel(PanelId::Search, DockArea::Bottom, None);
        layout.activate_panel(PanelId::Search);
        assert!(layout.toggle_dock_maximized(DockArea::Bottom));
        assert!(layout.bottom.maximized);
        layout.set_dock_visible(DockArea::Bottom, false);
        assert!(!layout.bottom.maximized);

        layout.reset_to_default();
        assert_eq!(layout, PanelLayoutSettings::default());
    }

    #[test]
    fn toml_round_trip() {
        let mut layout = PanelLayoutSettings::default();
        layout.move_panel(PanelId::Search, DockArea::Bottom, None);
        layout.move_panel(PanelId::Inspector, DockArea::Right, Some(0));
        layout.activate_panel(PanelId::Search);
        layout.bottom.maximized = true;
        layout.set_dock_size(DockArea::Bottom, 300.0);

        let serialized = toml::to_string_pretty(&layout).expect("serialize panel layout");
        let mut deserialized: PanelLayoutSettings = toml::from_str(&serialized).expect("deserialize panel layout");
        deserialized = deserialized.sanitized();

        // maximized is transient and skipped during serialization.
        assert!(!deserialized.bottom.maximized);
        deserialized.bottom.maximized = true;
        assert_eq!(deserialized, layout);
    }
}
