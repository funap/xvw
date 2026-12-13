//! Resilient TOML serialization and deserialization for pattern collections.

use super::model::{
    PatternCollection, PatternColor, PatternGroup, PatternLineBreak, PatternMode, PatternRule, generate_group_id, generate_rule_id, sync_group_id_counter,
    sync_rule_id_counter,
};
use crate::core::encoding::Encoding;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const PATTERN_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternCodecError {
    Serialize(String),
    Deserialize(String),
}

impl std::fmt::Display for PatternCodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Serialize(msg) => write!(f, "failed to serialize patterns: {msg}"),
            Self::Deserialize(msg) => write!(f, "failed to parse patterns: {msg}"),
        }
    }
}

impl std::error::Error for PatternCodecError {}

#[derive(Serialize)]
struct PatternFileV1<'a> {
    schema_version: u32,
    master_enabled: bool,
    groups: &'a [PatternGroup],
}

fn table_field_or<T>(table: &toml::map::Map<String, toml::Value>, key: &str, default: T) -> T
where
    T: for<'de> Deserialize<'de>,
{
    table.get(key).cloned().and_then(|v| T::deserialize(v).ok()).unwrap_or(default)
}

/// Serializes a `PatternCollection` into pretty TOML suitable for persistence and export.
pub fn to_toml_string(collection: &PatternCollection) -> Result<String, PatternCodecError> {
    let payload = PatternFileV1 {
        schema_version: PATTERN_SCHEMA_VERSION,
        master_enabled: collection.master_enabled,
        groups: &collection.groups,
    };
    toml::to_string_pretty(&payload).map_err(|e| PatternCodecError::Serialize(e.to_string()))
}

/// Parses a `PatternCollection` from TOML, tolerating unknown or malformed individual fields
/// so older or hand-edited files load cleanly without data loss.
pub fn from_toml_str(input: &str) -> Result<PatternCollection, PatternCodecError> {
    let value: toml::Value = toml::from_str(input).map_err(|e| PatternCodecError::Deserialize(e.to_string()))?;
    let Some(root) = value.as_table() else {
        return Err(PatternCodecError::Deserialize("root document must be a TOML table".to_string()));
    };

    let master_enabled = table_field_or(root, "master_enabled", true);

    // Pre-sync global ID counters across all persisted IDs before generating any replacement IDs
    // so newly generated IDs after restart or deduplication can never collide with loaded entries.
    if let Some(raw_groups) = root.get("groups").and_then(|v| v.as_array()) {
        for raw_group in raw_groups {
            let Some(gt) = raw_group.as_table() else {
                continue;
            };
            let gid: String = table_field_or(gt, "id", String::new());
            sync_group_id_counter(&gid);
            if let Some(raw_rules) = gt.get("rules").and_then(|v| v.as_array()) {
                for raw_rule in raw_rules {
                    let Some(rt) = raw_rule.as_table() else {
                        continue;
                    };
                    let rid: String = table_field_or(rt, "id", String::new());
                    sync_rule_id_counter(&rid);
                }
            }
        }
    }

    let mut seen_group_ids = HashSet::new();
    let mut seen_rule_ids = HashSet::new();
    let mut groups = Vec::new();

    if let Some(raw_groups) = root.get("groups").and_then(|v| v.as_array()) {
        for raw_group in raw_groups {
            let Some(gt) = raw_group.as_table() else {
                continue;
            };
            let mut gid: String = table_field_or(gt, "id", String::new());
            while gid.trim().is_empty() || !seen_group_ids.insert(gid.clone()) {
                gid = generate_group_id();
            }
            let name = {
                let raw_name: String = table_field_or(gt, "name", String::new());
                if raw_name.trim().is_empty() { "Default".to_string() } else { raw_name }
            };
            let enabled = table_field_or(gt, "enabled", true);
            let collapsed = table_field_or(gt, "collapsed", false);

            let mut rules = Vec::new();
            if let Some(raw_rules) = gt.get("rules").and_then(|v| v.as_array()) {
                for raw_rule in raw_rules {
                    let Some(rt) = raw_rule.as_table() else {
                        continue;
                    };
                    let mut rid: String = table_field_or(rt, "id", String::new());
                    while rid.trim().is_empty() || !seen_rule_ids.insert(rid.clone()) {
                        rid = generate_rule_id();
                    }
                    let rule = PatternRule {
                        id: rid,
                        name: table_field_or(rt, "name", String::new()),
                        enabled: table_field_or(rt, "enabled", true),
                        mode: table_field_or(rt, "mode", PatternMode::Hex),
                        query: table_field_or(rt, "query", String::new()),
                        case_insensitive: table_field_or(rt, "case_insensitive", false),
                        encoding: table_field_or::<Option<Encoding>>(rt, "encoding", None),
                        bg_color: table_field_or(rt, "bg_color", PatternColor::None),
                        fg_color: table_field_or(rt, "fg_color", PatternColor::None),
                        line_break: table_field_or(rt, "line_break", PatternLineBreak::None),
                    };
                    rules.push(rule);
                }
            }

            groups.push(PatternGroup {
                id: gid,
                name,
                enabled,
                collapsed,
                rules,
            });
        }
    }

    if groups.is_empty() {
        groups.push(PatternGroup::default());
    }

    let collection = PatternCollection { master_enabled, groups };
    collection.sync_id_counters();
    Ok(collection)
}
