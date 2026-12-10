use super::progress::ArrayRunningMinMax;
use super::{KaitaiInterpreter, MAX_RECURSION, normalize_enum};
use crate::core::structure::definition::*;
use crate::core::structure::expression::EvalContext;
use crate::core::structure::stream::*;
use crate::core::structure::types::{FieldValue, ParseError, ParsedField};
use std::collections::HashMap;

#[derive(Clone)]
pub struct ResolvedType<'a> {
    pub type_def: &'a KsyType,
    pub chain: Vec<&'a KsyType>,
    pub imported_module: Option<&'a ImportModule>,
    pub is_imported_unit_root: bool,
}

#[derive(Clone, Copy)]
pub struct TypeScope<'a> {
    parent: Option<&'a TypeScope<'a>>,
    types: &'a HashMap<String, KsyType>,
    enums: &'a HashMap<String, HashMap<String, serde_yaml::Value>>,
    root_id: &'a str,
    root_type: Option<&'a KsyType>,
    registry: Option<&'a ImportRegistry>,
    unit_imports: Option<&'a HashMap<String, String>>,
}

impl<'a> TypeScope<'a> {
    #[cfg(test)]
    pub fn root(types: &'a HashMap<String, KsyType>, enums: &'a HashMap<String, HashMap<String, serde_yaml::Value>>) -> Self {
        Self {
            parent: None,
            types,
            enums,
            root_id: "",
            root_type: None,
            registry: None,
            unit_imports: None,
        }
    }

    pub fn root_with_imports(
        root_id: &'a str,
        root_type: &'a KsyType,
        registry: Option<&'a ImportRegistry>,
        unit_imports: Option<&'a HashMap<String, String>>,
    ) -> Self {
        Self {
            parent: None,
            types: &root_type.types,
            enums: &root_type.enums,
            root_id,
            root_type: Some(root_type),
            registry,
            unit_imports,
        }
    }

    pub fn child(&'a self, types: &'a HashMap<String, KsyType>, enums: &'a HashMap<String, HashMap<String, serde_yaml::Value>>) -> Self {
        Self {
            parent: Some(self),
            types,
            enums,
            root_id: self.root_id,
            root_type: self.root_type,
            registry: self.registry,
            unit_imports: self.unit_imports,
        }
    }

    pub fn registry(&self) -> Option<&'a ImportRegistry> {
        self.registry
    }

    pub fn for_imported_module(&self, module: &'a ImportModule) -> Self {
        Self::root_with_imports(&module.def.meta.id, &module.as_type, self.registry, Some(&module.imports))
    }

    fn resolve_path_in_map<'b>(mut types: &'b HashMap<String, KsyType>, path: &str) -> Option<(&'b KsyType, Vec<&'b KsyType>)> {
        let mut parts = path.split("::").filter(|s| !s.is_empty());
        let first = parts.next()?;
        let mut curr = types.get(first)?;
        let mut ancestors = Vec::new();
        for seg in parts {
            ancestors.push(curr);
            types = &curr.types;
            curr = types.get(seg)?;
        }
        Some((curr, ancestors))
    }

    pub fn resolve_type(&self, name: &str) -> Option<ResolvedType<'a>> {
        if !self.root_id.is_empty()
            && name == self.root_id
            && let Some(rt) = self.root_type
        {
            return Some(ResolvedType {
                type_def: rt,
                chain: Vec::new(),
                imported_module: None,
                is_imported_unit_root: false,
            });
        }
        if !self.root_id.is_empty()
            && let Some(rt) = self.root_type
            && let Some(rest) = name.strip_prefix(&format!("{}::", self.root_id))
            && let Some((type_def, chain)) = Self::resolve_path_in_map(&rt.types, rest)
        {
            return Some(ResolvedType {
                type_def,
                chain,
                imported_module: None,
                is_imported_unit_root: false,
            });
        }
        let mut scope = Some(self);
        while let Some(current) = scope {
            if let Some((type_def, chain)) = Self::resolve_path_in_map(current.types, name) {
                return Some(ResolvedType {
                    type_def,
                    chain,
                    imported_module: None,
                    is_imported_unit_root: false,
                });
            }
            scope = current.parent;
        }
        if let (Some(reg), Some(imps)) = (self.registry, self.unit_imports) {
            if let Some((first, rest)) = name.split_once("::") {
                if let Some(mod_key) = imps.get(first)
                    && let Some(module) = reg.modules.get(mod_key)
                    && let Some((type_def, chain)) = Self::resolve_path_in_map(&module.as_type.types, rest)
                {
                    return Some(ResolvedType {
                        type_def,
                        chain,
                        imported_module: Some(module),
                        is_imported_unit_root: false,
                    });
                }
            } else if let Some(mod_key) = imps.get(name)
                && let Some(module) = reg.modules.get(mod_key)
            {
                return Some(ResolvedType {
                    type_def: &module.as_type,
                    chain: Vec::new(),
                    imported_module: Some(module),
                    is_imported_unit_root: true,
                });
            }
        }
        None
    }

    fn resolve_enum_in_unit<'b>(
        enums: &'b HashMap<String, HashMap<String, serde_yaml::Value>>,
        types: &'b HashMap<String, KsyType>,
        name: &str,
    ) -> Option<&'b HashMap<String, serde_yaml::Value>> {
        if let Some((type_path, enum_id)) = name.rsplit_once("::") {
            let (target_type, _) = Self::resolve_path_in_map(types, type_path)?;
            target_type.enums.get(enum_id)
        } else {
            enums.get(name)
        }
    }

    pub fn get_enum(&self, name: &str) -> Option<&'a HashMap<String, serde_yaml::Value>> {
        let mut scope = Some(self);
        while let Some(current) = scope {
            if let Some(enum_def) = Self::resolve_enum_in_unit(current.enums, current.types, name) {
                return Some(enum_def);
            }
            scope = current.parent;
        }
        if !self.root_id.is_empty()
            && let Some(rt) = self.root_type
            && let Some(rest) = name.strip_prefix(&format!("{}::", self.root_id))
            && let Some(enum_def) = Self::resolve_enum_in_unit(&rt.enums, &rt.types, rest)
        {
            return Some(enum_def);
        }
        if let (Some(reg), Some(imps)) = (self.registry, self.unit_imports)
            && let Some((first, rest)) = name.split_once("::")
            && let Some(mod_key) = imps.get(first)
            && let Some(module) = reg.modules.get(mod_key)
            && let Some(enum_def) = Self::resolve_enum_in_unit(&module.def.enums, &module.def.types, rest)
        {
            return Some(enum_def);
        }
        None
    }
}

#[derive(Default)]
pub(super) struct ContextUndoLog {
    ints: Vec<(String, Option<i64>)>,
    strings: Vec<(String, Option<String>)>,
    bytes: Vec<(String, Option<Vec<u8>>)>,
    arrays: Vec<(String, Option<Vec<crate::core::structure::expression::ExprValue>>)>,
    enums: Vec<(String, Option<HashMap<String, String>>)>,
    seen_ints: std::collections::HashSet<String>,
    seen_strings: std::collections::HashSet<String>,
    seen_bytes: std::collections::HashSet<String>,
    seen_arrays: std::collections::HashSet<String>,
    seen_enums: std::collections::HashSet<String>,
}

pub(super) struct SavedRootIoState {
    target_prefix: String,
    stream_size: usize,
    active_io_prefixes: Vec<String>,
    pos: Option<i64>,
    size: Option<i64>,
    eof: Option<i64>,
    eof_bool: Option<i64>,
}

impl KaitaiInterpreter {
    pub(super) fn make_eval_ctx<'b>(&'b self, stream: &KaitaiStream) -> EvalContext<'b> {
        EvalContext {
            values: &self.context,
            string_values: &self.string_context,
            byte_arrays: &self.byte_arrays,
            array_values: &self.array_values,
            base_path: &self.id_stack,
            active_io_prefixes: &self.active_io_prefixes,
            stream_eof: stream.is_eof(),
            stream_size: self.stream_size,
            stream_pos: stream.pos() as usize,
            enums: &self.all_enums,
            errors: Some(&self.errors),
            instance_resolver: None,
            current_unit_root: self.current_unit_root.as_deref(),
            struct_parents: &self.struct_parents,
            struct_roots: &self.struct_roots,
        }
    }

    pub(super) fn make_eval_ctx_silent<'b>(&'b self, stream: &KaitaiStream) -> EvalContext<'b> {
        EvalContext {
            values: &self.context,
            string_values: &self.string_context,
            byte_arrays: &self.byte_arrays,
            array_values: &self.array_values,
            base_path: &self.id_stack,
            active_io_prefixes: &self.active_io_prefixes,
            stream_eof: stream.is_eof(),
            stream_size: self.stream_size,
            stream_pos: stream.pos() as usize,
            enums: &self.all_enums,
            errors: None,
            instance_resolver: None,
            current_unit_root: self.current_unit_root.as_deref(),
            struct_parents: &self.struct_parents,
            struct_roots: &self.struct_roots,
        }
    }

    pub(super) fn check_recursion_limit(&self, stream: &KaitaiStream) -> bool {
        if self.recursion_depth > MAX_RECURSION {
            self.errors.borrow_mut().push(ParseError::new(
                crate::core::structure::types::ParseErrorKind::MaxRecursionDepth(MAX_RECURSION),
                stream.pos() as usize,
            ));
            true
        } else {
            false
        }
    }

    pub(super) fn record_io_state(&mut self, prefix: &str, stream: &KaitaiStream) {
        let pos = stream.pos() as i64;
        let size = stream.size() as i64;
        let eof = if stream.is_eof() { 1 } else { 0 };
        self.context.insert(format!("{prefix}._io.pos"), pos);
        self.context.insert(format!("{prefix}._io.size"), size);
        self.context.insert(format!("{prefix}._io.eof"), eof);
        self.context.insert(format!("__bool__:{prefix}._io.eof"), eof);
    }

    pub(super) fn sync_active_io_states(&mut self, stream: &KaitaiStream) {
        let prefixes = self.active_io_prefixes.clone();
        for prefix in &prefixes {
            self.record_io_state(prefix, stream);
        }
    }

    pub(super) fn save_io_redirect_state(&self, target_prefix: &str) -> SavedRootIoState {
        SavedRootIoState {
            target_prefix: target_prefix.to_string(),
            stream_size: self.stream_size,
            active_io_prefixes: self.active_io_prefixes.clone(),
            pos: self.context.get(&format!("{target_prefix}._io.pos")).copied(),
            size: self.context.get(&format!("{target_prefix}._io.size")).copied(),
            eof: self.context.get(&format!("{target_prefix}._io.eof")).copied(),
            eof_bool: self.context.get(&format!("__bool__:{target_prefix}._io.eof")).copied(),
        }
    }

    pub(super) fn restore_io_redirect_state(&mut self, saved: SavedRootIoState) {
        self.stream_size = saved.stream_size;
        self.active_io_prefixes = saved.active_io_prefixes;
        let p = &saved.target_prefix;
        let restore_key = |ctx: &mut HashMap<String, i64>, key: String, val: Option<i64>| match val {
            Some(v) => {
                ctx.insert(key, v);
            }
            None => {
                ctx.remove(&key);
            }
        };
        restore_key(&mut self.context, format!("{p}._io.pos"), saved.pos);
        restore_key(&mut self.context, format!("{p}._io.size"), saved.size);
        restore_key(&mut self.context, format!("{p}._io.eof"), saved.eof);
        restore_key(&mut self.context, format!("__bool__:{p}._io.eof"), saved.eof_bool);
    }

    pub(super) fn set_context_int_with_undo(&mut self, key: String, val: i64, undo: &mut ContextUndoLog) {
        if undo.seen_ints.insert(key.clone()) {
            let prev = self.context.insert(key.clone(), val);
            undo.ints.push((key, prev));
        } else {
            self.context.insert(key, val);
        }
    }

    pub(super) fn set_context_string_with_undo(&mut self, key: String, val: String, undo: &mut ContextUndoLog) {
        if undo.seen_strings.insert(key.clone()) {
            let prev = self.string_context.insert(key.clone(), val);
            undo.strings.push((key, prev));
        } else {
            self.string_context.insert(key, val);
        }
    }

    pub(super) fn set_context_bytes_with_undo(&mut self, key: String, val: Vec<u8>, undo: &mut ContextUndoLog) {
        if undo.seen_bytes.insert(key.clone()) {
            let prev = self.byte_arrays.insert(key.clone(), val);
            undo.bytes.push((key, prev));
        } else {
            self.byte_arrays.insert(key, val);
        }
    }

    pub(super) fn set_context_array_with_undo(&mut self, key: String, val: Vec<crate::core::structure::expression::ExprValue>, undo: &mut ContextUndoLog) {
        if undo.seen_arrays.insert(key.clone()) {
            let prev = self.array_values.insert(key.clone(), val);
            undo.arrays.push((key, prev));
        } else {
            self.array_values.insert(key, val);
        }
    }

    pub(super) fn set_enum_with_undo(&mut self, key: String, val: HashMap<String, String>, undo: &mut ContextUndoLog) {
        if undo.seen_enums.insert(key.clone()) {
            let prev = self.all_enums.insert(key.clone(), val);
            undo.enums.push((key, prev));
        } else {
            self.all_enums.insert(key, val);
        }
    }

    pub(super) fn bind_scoped_enums_with_undo(&mut self, prefix: &str, type_def: &KsyType, undo: &mut ContextUndoLog) {
        for (ename, raw) in &type_def.enums {
            let key = if prefix.is_empty() { ename.clone() } else { format!("{prefix}::{ename}") };
            self.set_enum_with_undo(key, normalize_enum(raw), undo);
        }
        for (child_name, child_def) in &type_def.types {
            let child_prefix = if prefix.is_empty() {
                child_name.clone()
            } else {
                format!("{prefix}::{child_name}")
            };
            self.bind_scoped_enums_with_undo(&child_prefix, child_def, undo);
        }
    }

    pub(super) fn bind_unit_enums_with_undo(&mut self, module: &ImportModule, undo: &mut ContextUndoLog) {
        self.bind_scoped_enums_with_undo("", &module.as_type, undo);
        if !module.def.meta.id.is_empty() {
            self.bind_scoped_enums_with_undo(&module.def.meta.id, &module.as_type, undo);
        }
        if let Some(reg) = self.ksy.import_registry.clone() {
            for (imp_id, target_key) in &module.imports {
                if let Some(target_mod) = reg.modules.get(target_key) {
                    self.bind_scoped_enums_with_undo(imp_id, &target_mod.as_type, undo);
                }
            }
        }
    }

    pub(super) fn record_expr_value_with_undo(&mut self, key: &str, val: &crate::core::structure::expression::ExprValue, undo: &mut ContextUndoLog) {
        self.set_context_int_with_undo(key.to_string(), val.to_i64(), undo);
        if !matches!(val, crate::core::structure::expression::ExprValue::Null) {
            let null_key = format!("__null__:{key}");
            if self.context.contains_key(&null_key) {
                self.set_context_int_with_undo(null_key, 0, undo);
            }
        }
        match val {
            crate::core::structure::expression::ExprValue::Float(f) => {
                self.set_context_int_with_undo(format!("__float__:{key}"), f.to_bits() as i64, undo);
            }
            crate::core::structure::expression::ExprValue::Bool(b) => {
                self.set_context_int_with_undo(format!("__bool__:{key}"), if *b { 1 } else { 0 }, undo);
            }
            crate::core::structure::expression::ExprValue::Str(s) => {
                self.set_context_string_with_undo(key.to_string(), s.clone(), undo);
            }
            crate::core::structure::expression::ExprValue::Bytes(b) => {
                self.set_context_bytes_with_undo(key.to_string(), b.clone(), undo);
            }
            crate::core::structure::expression::ExprValue::Array(arr) => {
                self.set_context_array_with_undo(key.to_string(), arr.clone(), undo);
                if let Some(b) = val.as_bytes() {
                    self.set_context_bytes_with_undo(key.to_string(), b, undo);
                }
                let len = arr.len() as i64;
                self.set_context_int_with_undo(format!("__array_len__:{key}"), len, undo);
                self.set_context_int_with_undo(format!("{key}.size"), len, undo);
                self.set_context_int_with_undo(format!("{key}.length"), len, undo);
                for (idx, item) in arr.iter().enumerate() {
                    self.record_expr_value_with_undo(&format!("{key}[{idx}]"), item, undo);
                }
                if let Some(first) = arr.first() {
                    self.record_expr_value_with_undo(&format!("{key}.first"), first, undo);
                }
                if let Some(last) = arr.last() {
                    self.record_expr_value_with_undo(&format!("{key}.last"), last, undo);
                }
            }
            crate::core::structure::expression::ExprValue::Int(_) => {}
            crate::core::structure::expression::ExprValue::Null => {
                self.set_context_int_with_undo(format!("__null__:{key}"), 1, undo);
            }
            crate::core::structure::expression::ExprValue::StructRef(target) => {
                self.set_context_string_with_undo(format!("__struct__:{key}"), target.clone(), undo);
            }
            crate::core::structure::expression::ExprValue::IoRef(target) => {
                self.set_context_string_with_undo(format!("__io__:{key}"), target.clone(), undo);
            }
            crate::core::structure::expression::ExprValue::UInt(_) => {
                self.set_context_int_with_undo(format!("__uint__:{key}"), 1, undo);
            }
        }
    }

    pub(super) fn restore_scope_bindings(&mut self, undo: ContextUndoLog) {
        for (k, prev) in undo.ints {
            match prev {
                Some(v) => {
                    self.context.insert(k, v);
                }
                None => {
                    self.context.remove(&k);
                }
            }
        }
        for (k, prev) in undo.strings {
            match prev {
                Some(v) => {
                    self.string_context.insert(k, v);
                }
                None => {
                    self.string_context.remove(&k);
                }
            }
        }
        for (k, prev) in undo.bytes {
            match prev {
                Some(v) => {
                    self.byte_arrays.insert(k, v);
                }
                None => {
                    self.byte_arrays.remove(&k);
                }
            }
        }
        for (k, prev) in undo.arrays {
            match prev {
                Some(v) => {
                    self.array_values.insert(k, v);
                }
                None => {
                    self.array_values.remove(&k);
                }
            }
        }
        for (k, prev) in undo.enums {
            match prev {
                Some(v) => {
                    self.all_enums.insert(k, v);
                }
                None => {
                    self.all_enums.remove(&k);
                }
            }
        }
    }

    pub(super) fn record_expr_value(&mut self, key: &str, val: &crate::core::structure::expression::ExprValue) {
        self.context.insert(key.to_string(), val.to_i64());
        self.context.remove(&format!("__uint__:{key}"));
        self.context.remove(&format!("__float__:{key}"));
        self.context.remove(&format!("__bool__:{key}"));
        self.string_context.remove(&format!("__struct__:{key}"));
        self.string_context.remove(&format!("__io__:{key}"));
        if !matches!(val, crate::core::structure::expression::ExprValue::Null) {
            self.context.remove(&format!("__null__:{key}"));
        }
        match val {
            crate::core::structure::expression::ExprValue::Float(f) => {
                self.context.insert(format!("__float__:{key}"), f.to_bits() as i64);
            }
            crate::core::structure::expression::ExprValue::Bool(b) => {
                self.context.insert(format!("__bool__:{key}"), if *b { 1 } else { 0 });
            }
            crate::core::structure::expression::ExprValue::Str(s) => {
                self.string_context.insert(key.to_string(), s.clone());
            }
            crate::core::structure::expression::ExprValue::Bytes(b) => {
                self.byte_arrays.insert(key.to_string(), b.clone());
            }
            crate::core::structure::expression::ExprValue::Array(arr) => {
                self.array_values.insert(key.to_string(), arr.clone());
                if let Some(b) = val.as_bytes() {
                    self.byte_arrays.insert(key.to_string(), b);
                }
                let len = arr.len() as i64;
                self.context.insert(format!("__array_len__:{key}"), len);
                self.context.insert(format!("{key}.size"), len);
                self.context.insert(format!("{key}.length"), len);
                for (idx, item) in arr.iter().enumerate() {
                    self.record_expr_value(&format!("{key}[{idx}]"), item);
                }
                if let Some(first) = arr.first() {
                    self.record_expr_value(&format!("{key}.first"), first);
                }
                if let Some(last) = arr.last() {
                    self.record_expr_value(&format!("{key}.last"), last);
                }
            }
            crate::core::structure::expression::ExprValue::Int(_) => {}
            crate::core::structure::expression::ExprValue::Null => {
                self.context.insert(format!("__null__:{key}"), 1);
            }
            crate::core::structure::expression::ExprValue::StructRef(target) => {
                self.string_context.insert(format!("__struct__:{key}"), target.clone());
            }
            crate::core::structure::expression::ExprValue::IoRef(target) => {
                self.string_context.insert(format!("__io__:{key}"), target.clone());
            }
            crate::core::structure::expression::ExprValue::UInt(_) => {
                self.context.insert(format!("__uint__:{key}"), 1);
            }
        }
    }

    pub(super) fn record_field_value(&mut self, key: &str, val: &FieldValue) {
        self.context.remove(&format!("__null__:{key}"));
        self.context.remove(&format!("__uint__:{key}"));
        self.context.remove(&format!("__float__:{key}"));
        self.context.remove(&format!("__bool__:{key}"));
        self.string_context.remove(&format!("__struct__:{key}"));
        self.string_context.remove(&format!("__io__:{key}"));
        if key == "_" {
            self.string_context.remove(key);
            self.byte_arrays.remove(key);
            self.array_values.remove(key);
        }
        self.context.insert(key.to_string(), val.to_i64());
        match val {
            FieldValue::U64(v) if *v > i64::MAX as u64 => {
                self.context.insert(format!("__uint__:{key}"), 1);
            }
            FieldValue::F32(f) => {
                self.context.insert(format!("__float__:{key}"), (*f as f64).to_bits() as i64);
            }
            FieldValue::F64(f) => {
                self.context.insert(format!("__float__:{key}"), f.to_bits() as i64);
            }
            FieldValue::Bool(b) => {
                self.context.insert(format!("__bool__:{key}"), if *b { 1 } else { 0 });
            }
            FieldValue::String(s) => {
                self.string_context.insert(key.to_string(), s.clone());
            }
            FieldValue::Bytes(b) => {
                self.byte_arrays.insert(key.to_string(), b.clone());
            }
            FieldValue::Struct => {
                self.string_context.insert(format!("__struct__:{key}"), key.to_string());
            }
            _ => {}
        }
    }

    pub(super) fn record_children_values(&mut self, prefix: &str, children: &[ParsedField]) {
        let is_repeat_current = prefix == "_" || prefix.starts_with("_.");
        for child in children {
            let child_key = format!("{prefix}.{}", child.id);
            if !(child.field_type == "value" && !is_repeat_current && self.context.contains_key(&child_key)) {
                self.record_field_value(&child_key, &child.value);
            }
            self.context.insert(format!("{child_key}._sizeof"), child.size as i64);
            self.record_children_values(&child_key, &child.children);
        }
    }

    pub(super) fn update_array_metadata(&mut self, attr: &KsyAttr, results: &[ParsedField], stats: &mut ArrayRunningMinMax) {
        let Some(ref raw_id) = attr.id else {
            return;
        };
        let full_prefix = if self.id_stack.is_empty() {
            raw_id.clone()
        } else {
            format!("{}.{}", self.id_stack.join("."), raw_id)
        };
        let prefixes = [full_prefix.clone()];

        let len = results.len() as i64;
        if let Some(last) = results.last() {
            let idx = results.len() - 1;
            let last_expr = match &last.value {
                FieldValue::U8(v) => crate::core::structure::expression::ExprValue::Int(*v as i64),
                FieldValue::U16(v) => crate::core::structure::expression::ExprValue::Int(*v as i64),
                FieldValue::U32(v) => crate::core::structure::expression::ExprValue::Int(*v as i64),
                FieldValue::U64(v) => {
                    if *v > i64::MAX as u64 {
                        crate::core::structure::expression::ExprValue::UInt(*v)
                    } else {
                        crate::core::structure::expression::ExprValue::Int(*v as i64)
                    }
                }
                FieldValue::I8(v) => crate::core::structure::expression::ExprValue::Int(*v as i64),
                FieldValue::I16(v) => crate::core::structure::expression::ExprValue::Int(*v as i64),
                FieldValue::I32(v) => crate::core::structure::expression::ExprValue::Int(*v as i64),
                FieldValue::I64(v) => crate::core::structure::expression::ExprValue::Int(*v),
                FieldValue::F32(f) => crate::core::structure::expression::ExprValue::Float(*f as f64),
                FieldValue::F64(f) => crate::core::structure::expression::ExprValue::Float(*f),
                FieldValue::Bool(b) => crate::core::structure::expression::ExprValue::Bool(*b),
                FieldValue::String(s) => crate::core::structure::expression::ExprValue::Str(s.clone()),
                FieldValue::Bytes(b) => crate::core::structure::expression::ExprValue::Bytes(b.clone()),
                FieldValue::Struct => crate::core::structure::expression::ExprValue::StructRef(format!("{full_prefix}[{idx}]")),
            };
            for prefix in &prefixes {
                self.array_values.entry(prefix.clone()).or_default().push(last_expr.clone());
            }
            match (&mut *stats, &last.value) {
                (s @ ArrayRunningMinMax::Uninit, FieldValue::String(str_val)) => {
                    *s = ArrayRunningMinMax::Strings {
                        min: str_val.clone(),
                        max: str_val.clone(),
                    };
                }
                (s @ ArrayRunningMinMax::Uninit, FieldValue::F32(f)) => {
                    let v = *f as f64;
                    *s = ArrayRunningMinMax::Floats { min: v, max: v };
                }
                (s @ ArrayRunningMinMax::Uninit, FieldValue::F64(f)) => {
                    *s = ArrayRunningMinMax::Floats { min: *f, max: *f };
                }
                (s @ ArrayRunningMinMax::Uninit, val) => {
                    let n = val.to_i64();
                    *s = ArrayRunningMinMax::Ints { min: n, max: n };
                }
                (ArrayRunningMinMax::Strings { min, max }, FieldValue::String(str_val)) => {
                    if str_val < min {
                        *min = str_val.clone();
                    }
                    if str_val > max {
                        *max = str_val.clone();
                    }
                }
                (ArrayRunningMinMax::Strings { .. }, _) => {}
                (ArrayRunningMinMax::Floats { min, max }, FieldValue::F32(f)) => {
                    let v = *f as f64;
                    if v < *min {
                        *min = v;
                    }
                    if v > *max {
                        *max = v;
                    }
                }
                (ArrayRunningMinMax::Floats { min, max }, FieldValue::F64(f)) => {
                    if *f < *min {
                        *min = *f;
                    }
                    if *f > *max {
                        *max = *f;
                    }
                }
                (ArrayRunningMinMax::Floats { .. }, _) => {}
                (ArrayRunningMinMax::Ints { min, max }, val) => {
                    let n = val.to_i64();
                    if n < *min {
                        *min = n;
                    }
                    if n > *max {
                        *max = n;
                    }
                }
            }
        } else {
            for prefix in &prefixes {
                self.array_values.insert(prefix.clone(), Vec::new());
            }
        }

        for prefix in &prefixes {
            self.context.insert(format!("__array_len__:{prefix}"), len);
            self.context.insert(format!("{prefix}.size"), len);
            self.context.insert(format!("{prefix}.length"), len);

            if results.len() == 1
                && let Some(first) = results.first()
            {
                self.record_field_value(&format!("{prefix}.first"), &first.value);
                if first.value == FieldValue::Struct {
                    self.string_context.insert(format!("__struct__:{prefix}.first"), format!("{full_prefix}[0]"));
                }
                self.record_children_values(&format!("{prefix}.first"), &first.children);
            }
            if let Some(last) = results.last() {
                self.record_field_value(&format!("{prefix}.last"), &last.value);
                if last.value == FieldValue::Struct {
                    self.string_context
                        .insert(format!("__struct__:{prefix}.last"), format!("{full_prefix}[{}]", results.len() - 1));
                }
                self.record_children_values(&format!("{prefix}.last"), &last.children);
            }
            match &*stats {
                ArrayRunningMinMax::Uninit => {}
                ArrayRunningMinMax::Strings { min, max } => {
                    self.string_context.insert(format!("{prefix}.min"), min.clone());
                    self.string_context.insert(format!("{prefix}.max"), max.clone());
                }
                ArrayRunningMinMax::Ints { min, max } => {
                    self.context.insert(format!("{prefix}.min"), *min);
                    self.context.insert(format!("{prefix}.max"), *max);
                }
                ArrayRunningMinMax::Floats { min, max } => {
                    self.context.insert(format!("__float__:{prefix}.min"), min.to_bits() as i64);
                    self.context.insert(format!("__float__:{prefix}.max"), max.to_bits() as i64);
                }
            }
        }
    }
}
