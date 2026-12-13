//! Core domain model for pattern matching rules, groups, colors, and line-break policies.

use crate::core::color::RgbaColor;
use crate::core::encoding::Encoding;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::atomic::{AtomicU64, Ordering};

static PATTERN_RULE_ID_COUNTER: AtomicU64 = AtomicU64::new(1);
static PATTERN_GROUP_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn generate_rule_id() -> String {
    let id = PATTERN_RULE_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("pat-{id}")
}

pub fn generate_group_id() -> String {
    let id = PATTERN_GROUP_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("grp-{id}")
}

/// Advances the rule ID counter past any persisted `pat-<N>` identifier to prevent post-restart collisions.
pub fn sync_rule_id_counter(id: &str) {
    if let Some(num) = id.strip_prefix("pat-").and_then(|s| s.parse::<u64>().ok()) {
        PATTERN_RULE_ID_COUNTER.fetch_max(num.saturating_add(1), Ordering::Relaxed);
    }
}

/// Advances the group ID counter past any persisted `grp-<N>` identifier to prevent post-restart collisions.
pub fn sync_group_id_counter(id: &str) {
    if let Some(num) = id.strip_prefix("grp-").and_then(|s| s.parse::<u64>().ok()) {
        PATTERN_GROUP_ID_COUNTER.fetch_max(num.saturating_add(1), Ordering::Relaxed);
    }
}

/// Matching mode for a pattern rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PatternMode {
    #[default]
    Hex,
    Text,
    Regex,
}

/// Logical line-break policy applied when a pattern matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PatternLineBreak {
    #[default]
    None,
    Before,
    After,
    Both,
}

impl PatternLineBreak {
    pub const ALL: &'static [PatternLineBreak] = &[
        PatternLineBreak::None,
        PatternLineBreak::Before,
        PatternLineBreak::After,
        PatternLineBreak::Both,
    ];

    #[inline]
    pub fn is_enabled(self) -> bool {
        !matches!(self, Self::None)
    }

    #[inline]
    pub fn breaks_before(self) -> bool {
        matches!(self, Self::Before | Self::Both)
    }

    #[inline]
    pub fn breaks_after(self) -> bool {
        matches!(self, Self::After | Self::Both)
    }
}

/// Curated color palette presets for pattern highlights and foreground text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PatternPaletteColor {
    Red,
    Orange,
    Amber,
    Yellow,
    Green,
    Teal,
    Cyan,
    Blue,
    Indigo,
    Purple,
    Pink,
    Gray,
    White,
    Black,
}

impl PatternPaletteColor {
    pub const ALL_PRESETS: &'static [PatternPaletteColor] = &[
        PatternPaletteColor::Red,
        PatternPaletteColor::Orange,
        PatternPaletteColor::Amber,
        PatternPaletteColor::Yellow,
        PatternPaletteColor::Green,
        PatternPaletteColor::Teal,
        PatternPaletteColor::Cyan,
        PatternPaletteColor::Blue,
        PatternPaletteColor::Indigo,
        PatternPaletteColor::Purple,
        PatternPaletteColor::Pink,
        PatternPaletteColor::Gray,
        PatternPaletteColor::White,
        PatternPaletteColor::Black,
    ];

    /// Stable lowercase identifier for serialization.
    pub fn key(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Amber => "amber",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Cyan => "cyan",
            Self::Blue => "blue",
            Self::Indigo => "indigo",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Gray => "gray",
            Self::White => "white",
            Self::Black => "black",
        }
    }

    /// Parses a preset color from its lowercase/case-insensitive key.
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "red" => Some(Self::Red),
            "orange" => Some(Self::Orange),
            "amber" => Some(Self::Amber),
            "yellow" => Some(Self::Yellow),
            "green" => Some(Self::Green),
            "teal" => Some(Self::Teal),
            "cyan" => Some(Self::Cyan),
            "blue" => Some(Self::Blue),
            "indigo" => Some(Self::Indigo),
            "purple" => Some(Self::Purple),
            "pink" => Some(Self::Pink),
            "gray" | "grey" => Some(Self::Gray),
            "white" => Some(Self::White),
            "black" => Some(Self::Black),
            _ => None,
        }
    }

    /// Translucent background RGBA suited for hex/ASCII cell fills while keeping selection/cursor legible.
    pub fn to_bg_rgba(self) -> RgbaColor {
        match self {
            Self::Red => RgbaColor::from_hsla_f32(0.0 / 360.0, 0.78, 0.54, 0.40),
            Self::Orange => RgbaColor::from_hsla_f32(25.0 / 360.0, 0.88, 0.54, 0.40),
            Self::Amber => RgbaColor::from_hsla_f32(42.0 / 360.0, 0.90, 0.50, 0.40),
            Self::Yellow => RgbaColor::from_hsla_f32(55.0 / 360.0, 0.88, 0.50, 0.38),
            Self::Green => RgbaColor::from_hsla_f32(130.0 / 360.0, 0.65, 0.44, 0.40),
            Self::Teal => RgbaColor::from_hsla_f32(170.0 / 360.0, 0.72, 0.42, 0.40),
            Self::Cyan => RgbaColor::from_hsla_f32(195.0 / 360.0, 0.80, 0.48, 0.40),
            Self::Blue => RgbaColor::from_hsla_f32(218.0 / 360.0, 0.80, 0.55, 0.40),
            Self::Indigo => RgbaColor::from_hsla_f32(245.0 / 360.0, 0.72, 0.58, 0.40),
            Self::Purple => RgbaColor::from_hsla_f32(280.0 / 360.0, 0.72, 0.56, 0.40),
            Self::Pink => RgbaColor::from_hsla_f32(330.0 / 360.0, 0.78, 0.56, 0.40),
            Self::Gray => RgbaColor::new(130, 136, 148, 110),
            Self::White => RgbaColor::new(245, 245, 245, 195),
            Self::Black => RgbaColor::new(20, 22, 26, 200),
        }
    }

    /// Opaque foreground RGBA suited for hex/ASCII glyph text coloring.
    pub fn to_fg_rgba(self) -> RgbaColor {
        match self {
            Self::Red => RgbaColor::rgb(239, 68, 68),
            Self::Orange => RgbaColor::rgb(249, 115, 22),
            Self::Amber => RgbaColor::rgb(245, 158, 11),
            Self::Yellow => RgbaColor::rgb(234, 179, 8),
            Self::Green => RgbaColor::rgb(34, 197, 94),
            Self::Teal => RgbaColor::rgb(20, 184, 166),
            Self::Cyan => RgbaColor::rgb(6, 182, 212),
            Self::Blue => RgbaColor::rgb(59, 130, 246),
            Self::Indigo => RgbaColor::rgb(99, 102, 241),
            Self::Purple => RgbaColor::rgb(168, 85, 247),
            Self::Pink => RgbaColor::rgb(236, 72, 153),
            Self::Gray => RgbaColor::rgb(148, 163, 184),
            Self::White => RgbaColor::rgb(248, 250, 252),
            Self::Black => RgbaColor::rgb(15, 23, 42),
        }
    }

    /// Opaque swatch RGBA for displaying the preset tile in the palette picker UI.
    pub fn to_swatch_rgba(self) -> RgbaColor {
        self.to_fg_rgba()
    }
}

/// Optional color choice for a pattern rule's background or text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum PatternColor {
    /// Unspecified: transparent background or theme/auto-contrast text color.
    #[default]
    None,
    Preset(PatternPaletteColor),
    Custom(RgbaColor),
}

impl PatternColor {
    #[inline]
    pub fn is_none(self) -> bool {
        matches!(self, Self::None)
    }

    /// Resolves this color for use as a cell background fill.
    pub fn resolve_bg(self) -> Option<RgbaColor> {
        match self {
            Self::None => None,
            Self::Preset(preset) => Some(preset.to_bg_rgba()),
            Self::Custom(rgba) => {
                if rgba.a == 0 {
                    None
                } else {
                    Some(rgba)
                }
            }
        }
    }

    /// Resolves this color for use as a cell foreground glyph color.
    pub fn resolve_fg(self) -> Option<RgbaColor> {
        match self {
            Self::None => None,
            Self::Preset(preset) => Some(preset.to_fg_rgba()),
            Self::Custom(rgba) => {
                if rgba.a == 0 {
                    None
                } else {
                    Some(RgbaColor::rgb(rgba.r, rgba.g, rgba.b))
                }
            }
        }
    }

    /// Resolves an opaque swatch preview color for UI badges/tiles.
    pub fn swatch_rgba(self) -> Option<RgbaColor> {
        match self {
            Self::None => None,
            Self::Preset(preset) => Some(preset.to_swatch_rgba()),
            Self::Custom(rgba) => Some(RgbaColor::rgb(rgba.r, rgba.g, rgba.b)),
        }
    }

    /// Parses a user-entered hex string (`#RRGGBB` or `#RRGGBBAA`) into `PatternColor::Custom`.
    /// When `default_bg_alpha` is `true` and a 6-digit hex string is given, applies a translucent
    /// background alpha (`0x73` ~= 45%) so text and cursor remain comfortable to read.
    pub fn parse_custom_hex(input: &str, default_bg_alpha: bool) -> Option<Self> {
        let trimmed = input.trim();
        let raw = trimmed.strip_prefix('#').unwrap_or(trimmed);
        let mut rgba = RgbaColor::from_hex(raw)?;
        if default_bg_alpha && raw.len() == 6 {
            rgba.a = 0x73;
        }
        Some(Self::Custom(rgba))
    }

    /// Formats a custom or preset color into a compact hex string for editing.
    pub fn to_hex_input(self) -> String {
        match self {
            Self::None => String::new(),
            Self::Preset(p) => {
                let c = p.to_swatch_rgba();
                format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
            }
            Self::Custom(c) => {
                if c.a == 255 {
                    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
                } else {
                    format!("#{:02X}{:02X}{:02X}{:02X}", c.r, c.g, c.b, c.a)
                }
            }
        }
    }
}

impl Serialize for PatternColor {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match *self {
            PatternColor::None => serializer.serialize_str("none"),
            PatternColor::Preset(preset) => serializer.serialize_str(preset.key()),
            PatternColor::Custom(rgba) => serializer.serialize_str(&rgba.to_hex()),
        }
    }
}

impl<'de> Deserialize<'de> for PatternColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            return Ok(PatternColor::None);
        }
        if let Some(preset) = PatternPaletteColor::from_key(trimmed) {
            return Ok(PatternColor::Preset(preset));
        }
        if let Some(rgba) = RgbaColor::from_hex(trimmed) {
            return Ok(PatternColor::Custom(rgba));
        }
        Ok(PatternColor::None)
    }
}

/// A single user-defined pattern matching rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PatternRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub mode: PatternMode,
    pub query: String,
    pub case_insensitive: bool,
    pub encoding: Option<Encoding>,
    pub bg_color: PatternColor,
    pub fg_color: PatternColor,
    pub line_break: PatternLineBreak,
}

impl Default for PatternRule {
    fn default() -> Self {
        Self {
            id: generate_rule_id(),
            name: String::new(),
            enabled: true,
            mode: PatternMode::Hex,
            query: String::new(),
            case_insensitive: false,
            encoding: None,
            bg_color: PatternColor::Preset(PatternPaletteColor::Blue),
            fg_color: PatternColor::None,
            line_break: PatternLineBreak::None,
        }
    }
}

impl PatternRule {
    #[cfg(test)]
    pub fn new(name: impl Into<String>, mode: PatternMode, query: impl Into<String>) -> Self {
        Self {
            id: generate_rule_id(),
            name: name.into(),
            mode,
            query: query.into(),
            ..Self::default()
        }
    }

    #[inline]
    pub fn has_visual_style(&self) -> bool {
        !self.bg_color.is_none() || !self.fg_color.is_none()
    }

    #[inline]
    pub fn has_line_break(&self) -> bool {
        self.line_break.is_enabled()
    }

    /// Creates a copy of this rule with a fresh unique ID and a suffixed name.
    pub fn duplicated(&self, copy_suffix: &str) -> Self {
        let mut clone = self.clone();
        clone.id = generate_rule_id();
        if clone.name.trim().is_empty() {
            clone.name = copy_suffix.trim().to_string();
        } else {
            clone.name = format!("{}{}", clone.name, copy_suffix);
        }
        clone
    }

    /// Formats the rule's display title, falling back to the query if the name is empty.
    pub fn display_name(&self) -> &str {
        if !self.name.trim().is_empty() {
            self.name.trim()
        } else if !self.query.trim().is_empty() {
            self.query.trim()
        } else {
            "(Unnamed)"
        }
    }
}

/// A named, toggleable group (profile/set) of pattern rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PatternGroup {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub collapsed: bool,
    pub rules: Vec<PatternRule>,
}

impl Default for PatternGroup {
    fn default() -> Self {
        Self {
            id: generate_group_id(),
            name: "Default".to_string(),
            enabled: true,
            collapsed: false,
            rules: Vec::new(),
        }
    }
}

impl PatternGroup {
    pub fn with_id(id: String, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            enabled: true,
            collapsed: false,
            rules: Vec::new(),
        }
    }
}

/// Complete collection of pattern groups with an application-wide master toggle.
/// There is intentionally no upper limit on the number of groups or rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PatternCollection {
    pub master_enabled: bool,
    pub groups: Vec<PatternGroup>,
}

impl Default for PatternCollection {
    fn default() -> Self {
        Self {
            master_enabled: true,
            groups: vec![PatternGroup::default()],
        }
    }
}

impl PatternCollection {
    fn contains_group_id(&self, group_id: &str) -> bool {
        self.groups.iter().any(|g| g.id == group_id)
    }

    fn contains_rule_id(&self, rule_id: &str) -> bool {
        self.groups.iter().flat_map(|g| g.rules.iter()).any(|r| r.id == rule_id)
    }

    fn next_unique_group_id(&self) -> String {
        loop {
            let candidate = generate_group_id();
            if !self.contains_group_id(&candidate) {
                return candidate;
            }
        }
    }

    fn next_unique_rule_id(&self) -> String {
        loop {
            let candidate = generate_rule_id();
            if !self.contains_rule_id(&candidate) {
                return candidate;
            }
        }
    }

    /// Advances global ID counters past all persisted `grp-*` / `pat-*` IDs in this collection.
    pub fn sync_id_counters(&self) {
        for group in &self.groups {
            sync_group_id_counter(&group.id);
            for rule in &group.rules {
                sync_rule_id_counter(&rule.id);
            }
        }
    }

    /// Ensures at least one group exists and returns the ID of the first group.
    pub fn ensure_default_group(&mut self) -> String {
        if self.groups.is_empty() {
            let id = self.next_unique_group_id();
            self.groups.push(PatternGroup::with_id(id, "Default"));
        }
        self.groups[0].id.clone()
    }

    /// Total number of rules across all groups.
    pub fn total_rules(&self) -> usize {
        self.groups.iter().map(|g| g.rules.len()).sum()
    }

    /// Iterates over all active rules in priority order (top-to-bottom across enabled groups).
    pub fn active_rules(&self) -> impl Iterator<Item = &PatternRule> {
        let master = self.master_enabled;
        self.groups
            .iter()
            .filter(move |g| master && g.enabled)
            .flat_map(|g| g.rules.iter())
            .filter(|r| r.enabled && !r.query.is_empty())
    }

    /// Returns true if any active rule applies background or foreground styling.
    pub fn has_active_visual_rules(&self) -> bool {
        self.active_rules().any(PatternRule::has_visual_style)
    }

    /// Returns true if any active rule requests a logical line break.
    pub fn has_active_line_break_rules(&self) -> bool {
        self.active_rules().any(PatternRule::has_line_break)
    }

    pub fn find_rule_mut(&mut self, rule_id: &str) -> Option<&mut PatternRule> {
        self.groups.iter_mut().flat_map(|g| g.rules.iter_mut()).find(|r| r.id == rule_id)
    }

    pub fn add_group(&mut self, name: impl Into<String>) -> String {
        let id = self.next_unique_group_id();
        self.groups.push(PatternGroup::with_id(id.clone(), name));
        id
    }

    pub fn rename_group(&mut self, group_id: &str, new_name: impl Into<String>) -> bool {
        let new_name = new_name.into();
        if new_name.trim().is_empty() {
            return false;
        }
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            group.name = new_name.trim().to_string();
            true
        } else {
            false
        }
    }

    pub fn toggle_group(&mut self, group_id: &str) -> bool {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            group.enabled = !group.enabled;
            true
        } else {
            false
        }
    }

    pub fn toggle_group_collapsed(&mut self, group_id: &str) -> bool {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            group.collapsed = !group.collapsed;
            true
        } else {
            false
        }
    }

    pub fn remove_group(&mut self, group_id: &str) -> bool {
        let prev_len = self.groups.len();
        self.groups.retain(|g| g.id != group_id);
        self.groups.len() != prev_len
    }

    pub fn move_group_up(&mut self, group_id: &str) -> bool {
        if let Some(idx) = self.groups.iter().position(|g| g.id == group_id)
            && idx > 0
        {
            self.groups.swap(idx - 1, idx);
            return true;
        }
        false
    }

    pub fn move_group_down(&mut self, group_id: &str) -> bool {
        if let Some(idx) = self.groups.iter().position(|g| g.id == group_id)
            && idx + 1 < self.groups.len()
        {
            self.groups.swap(idx, idx + 1);
            return true;
        }
        false
    }

    /// Adds a rule into the specified group (or falls back to the first/default group).
    pub fn add_rule(&mut self, group_id: Option<&str>, mut rule: PatternRule) -> String {
        if rule.id.trim().is_empty() || self.contains_rule_id(&rule.id) {
            rule.id = self.next_unique_rule_id();
        } else {
            sync_rule_id_counter(&rule.id);
        }
        let rule_id = rule.id.clone();
        if let Some(gid) = group_id
            && let Some(group) = self.groups.iter_mut().find(|g| g.id == gid)
        {
            group.collapsed = false;
            group.rules.push(rule);
            return rule_id;
        }
        let default_gid = self.ensure_default_group();
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == default_gid) {
            group.collapsed = false;
            group.rules.push(rule);
        }
        rule_id
    }

    /// Updates an existing rule in-place and optionally moves it to `target_group_id`.
    pub fn update_rule(&mut self, updated: PatternRule, target_group_id: Option<&str>) -> bool {
        let rule_id = updated.id.clone();
        let current_group_idx = self.groups.iter().position(|g| g.rules.iter().any(|r| r.id == rule_id));
        let Some(src_g_idx) = current_group_idx else {
            return false;
        };

        let target_g_idx = target_group_id.and_then(|gid| self.groups.iter().position(|g| g.id == gid));
        if let Some(dst_g_idx) = target_g_idx
            && dst_g_idx != src_g_idx
        {
            self.groups[src_g_idx].rules.retain(|r| r.id != rule_id);
            self.groups[dst_g_idx].collapsed = false;
            self.groups[dst_g_idx].rules.push(updated);
            return true;
        }

        if let Some(rule) = self.groups[src_g_idx].rules.iter_mut().find(|r| r.id == rule_id) {
            *rule = updated;
            return true;
        }
        false
    }

    pub fn toggle_rule(&mut self, rule_id: &str) -> bool {
        if let Some(rule) = self.find_rule_mut(rule_id) {
            rule.enabled = !rule.enabled;
            true
        } else {
            false
        }
    }

    pub fn remove_rule(&mut self, rule_id: &str) -> bool {
        for group in &mut self.groups {
            let prev = group.rules.len();
            group.rules.retain(|r| r.id != rule_id);
            if group.rules.len() != prev {
                return true;
            }
        }
        false
    }

    pub fn duplicate_rule(&mut self, rule_id: &str, copy_suffix: &str) -> Option<String> {
        let target = self
            .groups
            .iter()
            .enumerate()
            .find_map(|(g_idx, group)| group.rules.iter().position(|r| r.id == rule_id).map(|r_idx| (g_idx, r_idx)));
        let (g_idx, r_idx) = target?;
        let new_id = self.next_unique_rule_id();
        let mut copy = self.groups[g_idx].rules[r_idx].duplicated(copy_suffix);
        copy.id = new_id.clone();
        self.groups[g_idx].rules.insert(r_idx + 1, copy);
        Some(new_id)
    }

    pub fn move_rule_up(&mut self, rule_id: &str) -> bool {
        for group in &mut self.groups {
            if let Some(idx) = group.rules.iter().position(|r| r.id == rule_id) {
                if idx > 0 {
                    group.rules.swap(idx - 1, idx);
                    return true;
                }
                return false;
            }
        }
        false
    }

    pub fn move_rule_down(&mut self, rule_id: &str) -> bool {
        for group in &mut self.groups {
            if let Some(idx) = group.rules.iter().position(|r| r.id == rule_id) {
                if idx + 1 < group.rules.len() {
                    group.rules.swap(idx, idx + 1);
                    return true;
                }
                return false;
            }
        }
        false
    }

    /// Merges imported groups/rules into this collection, assigning fresh unique IDs to avoid collisions.
    /// Returns the total number of imported rules.
    pub fn merge_imported(&mut self, imported: PatternCollection) -> usize {
        let mut imported_rules = 0usize;
        for mut group in imported.groups {
            if group.rules.is_empty() && self.groups.iter().any(|g| g.name == group.name) {
                continue;
            }
            for rule in &mut group.rules {
                rule.id = self.next_unique_rule_id();
                imported_rules += 1;
            }
            if let Some(existing) = self.groups.iter_mut().find(|g| g.name == group.name) {
                existing.rules.extend(group.rules);
            } else {
                group.id = self.next_unique_group_id();
                self.groups.push(group);
            }
        }
        imported_rules
    }
}
