mod dependency;
mod progress;
mod scope;
mod validation;

#[cfg(test)]
mod tests;

use crate::core::structure::definition::*;
use crate::core::structure::expression::{EvalContext, ExprAST, ExprEvaluator};
use crate::core::structure::palette;
use crate::core::structure::stream::*;
use crate::core::structure::types::{FieldCollection, FieldValue, ParseError, ParseProgress, ParseResult, ParsedField, StructureIndexBuilder};
use std::collections::HashMap;

use dependency::{collect_attr_all_parent_refs, collect_attr_all_root_refs, collect_attr_body_idents, collect_expr_idents, expr_uses_ident, is_cancelled};
use progress::{ArrayRunningMinMax, ProgressOrigin, ProgressTracker, empty_field_chunk};
use scope::ContextUndoLog;
pub use scope::TypeScope;

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstanceEvalResult {
    Evaluated,
    Deferred(usize),
}

struct DeferredChildInstance {
    rel_path: Vec<String>,
    child_full_stack: Vec<String>,
    child_types: HashMap<String, KsyType>,
    child_enums: HashMap<String, HashMap<String, serde_yaml::Value>>,
    instances: HashMap<String, KsyAttr>,
    deferred_ids: Vec<String>,
    child_meta: Option<KsyMeta>,
    evaluated_params: Vec<EvaluatedParam>,
    child_stream_size: usize,
    saved_active_io: Vec<String>,
    substream_bytes: Option<Vec<u8>>,
    stream_abs_base: usize,
    saved_stream_pos: u64,
    saved_child_endian: String,
    saved_child_bit_endian: String,
    saved_child_encoding: Option<String>,
    saved_unit_root: Option<String>,
    saved_unit_module_key: Option<String>,
}

struct InstanceFrame {
    stack_len: usize,
    type_ptr: usize,
    instances: HashMap<String, KsyAttr>,
    evaluated: std::collections::HashSet<String>,
    in_progress: std::collections::HashSet<String>,
    cycle_skipped: std::collections::HashSet<String>,
    deferred_targets: HashMap<String, usize>,
    memoized: HashMap<String, Vec<ParsedField>>,
    origin: ProgressOrigin,
    seq_finished: bool,
    deferred_children: Vec<DeferredChildInstance>,
}

impl InstanceFrame {
    fn new(stack_len: usize, type_ptr: usize, instances: &HashMap<String, KsyAttr>, origin: ProgressOrigin) -> Self {
        Self {
            stack_len,
            type_ptr,
            instances: instances.clone(),
            evaluated: std::collections::HashSet::new(),
            in_progress: std::collections::HashSet::new(),
            cycle_skipped: std::collections::HashSet::new(),
            deferred_targets: HashMap::new(),
            memoized: HashMap::new(),
            origin,
            seq_finished: false,
            deferred_children: Vec::new(),
        }
    }
}

pub struct KaitaiInterpreter {
    ksy: std::sync::Arc<KsyDefinition>,
    root_as_type: std::sync::Arc<KsyType>,
    stream_size: usize,
    context: HashMap<String, i64>,
    string_context: HashMap<String, String>,
    byte_arrays: HashMap<String, Vec<u8>>,
    array_values: HashMap<String, Vec<crate::core::structure::expression::ExprValue>>,
    io_buffers: HashMap<String, std::sync::Arc<[u8]>>,
    io_aliases: HashMap<String, String>,
    io_base_offsets: HashMap<String, usize>,
    id_stack: Vec<String>,
    active_io_prefixes: Vec<String>,
    instance_frames: Vec<InstanceFrame>,
    active_instance_sites: Vec<(usize, String, usize)>,
    color_index: usize,
    errors: std::cell::RefCell<Vec<ParseError>>,
    global_endian: String,
    global_bit_endian: String,
    global_encoding: Option<String>,
    field_count: usize,
    recursion_depth: usize,
    all_enums: HashMap<String, HashMap<String, String>>,
    current_unit_root: Option<String>,
    current_unit_module_key: Option<String>,
    struct_parents: HashMap<String, Option<String>>,
    struct_roots: HashMap<String, Option<String>>,
}

const MAX_RECURSION: usize = 24;
const MAX_PROGRESS_FIELDS: usize = 512;

type ResolvedIoTarget = (String, Option<std::sync::Arc<[u8]>>, usize);

enum AttrOnceOutcome {
    Parsed(ParsedField),
    Partial(ParsedField),
    SkippedByCondition,
    Failed,
}

struct AttrRepeatedOutcome {
    fields: Vec<ParsedField>,
    skipped_by_condition: bool,
    aborted: bool,
}

/// Helper: extract a simple type string from serde_yaml::Value
fn type_as_str(val: &serde_yaml::Value) -> Option<String> {
    match val {
        serde_yaml::Value::String(s) => Some(s.clone()),
        serde_yaml::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Helper: parse parameterized type string, e.g. "utf8_codepoint(_io.pos)" -> ("utf8_codepoint", ["_io.pos"])
fn parse_type_with_args(type_str: &str) -> (String, Vec<String>) {
    let s = type_str.trim();
    if let Some(paren_open) = s.find('(')
        && s.ends_with(')')
    {
        let type_name = s[..paren_open].trim().to_string();
        let args_str = &s[paren_open + 1..s.len() - 1];
        let mut args = Vec::new();
        let mut current = String::new();
        let mut paren_depth = 0;
        for ch in args_str.chars() {
            match ch {
                '(' => {
                    paren_depth += 1;
                    current.push(ch);
                }
                ')' => {
                    if paren_depth > 0 {
                        paren_depth -= 1;
                    }
                    current.push(ch);
                }
                ',' if paren_depth == 0 => {
                    let trimmed = current.trim().to_string();
                    if !trimmed.is_empty() {
                        args.push(trimmed);
                    }
                    current.clear();
                }
                _ => {
                    current.push(ch);
                }
            }
        }
        let trimmed = current.trim().to_string();
        if !trimmed.is_empty() {
            args.push(trimmed);
        }
        return (type_name, args);
    }
    (s.to_string(), Vec::new())
}

fn is_bitfield_type(t: &str) -> bool {
    t.starts_with('b')
        && !t[1..].trim_end_matches("le").trim_end_matches("be").is_empty()
        && t[1..].trim_end_matches("le").trim_end_matches("be").chars().all(|c| c.is_ascii_digit())
}

/// Helper: check if type value is a switch-on/cases
fn type_as_switch(val: &serde_yaml::Value) -> Option<(String, HashMap<String, String>)> {
    parse_switch_map(val)
}

/// Normalize enum definitions: support both simple string values and {id: ...} map values,
/// as well as hex/negative integer keys.
fn normalize_enum(raw: &HashMap<String, serde_yaml::Value>) -> HashMap<String, String> {
    let mut result = HashMap::new();
    for (key, val) in raw {
        let label_opt = match val {
            serde_yaml::Value::String(s) => Some(s.clone()),
            serde_yaml::Value::Mapping(m) => m.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
            _ => None,
        };
        if let Some(label) = label_opt {
            result.insert(key.clone(), label.clone());
            let trimmed = key.trim();
            if let Some(hex_part) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
                if let Ok(int_val) = u64::from_str_radix(&hex_part.replace('_', ""), 16) {
                    result.insert(int_val.to_string(), label.clone());
                    if int_val <= i64::MAX as u64 {
                        result.insert((int_val as i64).to_string(), label);
                    }
                }
            } else if let Some(hex_part) = trimmed.strip_prefix("-0x").or_else(|| trimmed.strip_prefix("-0X")) {
                if let Ok(int_val) = u64::from_str_radix(&hex_part.replace('_', ""), 16) {
                    result.insert((int_val as i64).wrapping_neg().to_string(), label);
                }
            } else if let Ok(int_val) = trimmed.parse::<i64>() {
                result.insert(int_val.to_string(), label);
            } else if let Ok(u_val) = trimmed.parse::<u64>() {
                result.insert(u_val.to_string(), label);
            }
        }
    }
    result
}

fn collect_enums_from_types(prefix: &str, types: &HashMap<String, KsyType>, all: &mut HashMap<String, HashMap<String, String>>) {
    for (tname, type_def) in types {
        let scoped_tname = if prefix.is_empty() { tname.clone() } else { format!("{prefix}::{tname}") };
        for (ename, raw) in &type_def.enums {
            let norm = normalize_enum(raw);
            all.insert(format!("{scoped_tname}::{ename}"), norm);
        }
        collect_enums_from_types(&scoped_tname, &type_def.types, all);
    }
}

fn collect_enums(ksy: &KsyDefinition) -> HashMap<String, HashMap<String, String>> {
    let mut all = HashMap::new();
    for (name, raw) in &ksy.enums {
        all.insert(name.clone(), normalize_enum(raw));
    }
    collect_enums_from_types("", &ksy.types, &mut all);
    if !ksy.meta.id.is_empty() {
        let root_aliased: Vec<(String, HashMap<String, String>)> = all.iter().map(|(k, v)| (format!("{}::{k}", ksy.meta.id), v.clone())).collect();
        for (k, v) in root_aliased {
            all.insert(k, v);
        }
    }
    if let Some(ref reg) = ksy.import_registry {
        for (imp_id, mod_key) in &reg.root_imports {
            if let Some(mod_entry) = reg.modules.get(mod_key) {
                for (name, raw) in &mod_entry.def.enums {
                    all.insert(format!("{imp_id}::{name}"), normalize_enum(raw));
                }
                collect_enums_from_types(imp_id, &mod_entry.def.types, &mut all);
            }
        }
    }
    all
}

fn eval_const_non_negative_int(ast: Option<&ExprAST>, raw: Option<&str>) -> Option<usize> {
    let empty_values = HashMap::new();
    let ctx = EvalContext::simple(&empty_values, &[]);
    let val = if let Some(ast) = ast {
        ExprEvaluator::eval_ast_i64(ast, &ctx)
    } else {
        let raw = raw?;
        ExprEvaluator::eval_i64(raw, &ctx)
    };
    usize::try_from(val).ok()
}

fn compute_type_sizeof(type_def: &KsyType, scope: TypeScope<'_>, visited: &mut Vec<*const KsyType>) -> Option<usize> {
    let ptr = type_def as *const KsyType;
    if visited.contains(&ptr) {
        return None;
    }
    visited.push(ptr);
    let mut total_bytes = 0usize;
    let mut bit_accum = 0usize;
    for attr in &type_def.seq {
        if attr.condition.is_some() || attr.size_eos {
            visited.pop();
            return None;
        }
        let repeat_count = match attr.repeat.as_deref() {
            None => 1usize,
            Some("expr") => match eval_const_non_negative_int(attr.compiled_repeat_expr.as_ref(), attr.repeat_expr.as_deref()) {
                Some(n) => n,
                None => {
                    visited.pop();
                    return None;
                }
            },
            _ => {
                visited.pop();
                return None;
            }
        };
        let raw_type = attr.attr_type.as_ref().and_then(type_as_str);
        if let Some(ref t) = raw_type
            && is_bitfield_type(t)
        {
            let bits_str = t[1..].trim_end_matches("le").trim_end_matches("be");
            let Ok(bits) = bits_str.parse::<usize>() else {
                visited.pop();
                return None;
            };
            bit_accum += bits * repeat_count;
            continue;
        }
        total_bytes += bit_accum.div_ceil(8);
        bit_accum = 0;

        let item_bytes = if let Some(ref sz) = attr.size {
            match sz {
                KsyValue::Int(n) => *n,
                KsyValue::Expr(raw) => match eval_const_non_negative_int(attr.compiled_size.as_ref(), Some(raw.as_str())) {
                    Some(n) => n,
                    None => {
                        visited.pop();
                        return None;
                    }
                },
            }
        } else if let Some(ref t) = raw_type {
            let (tname, _) = parse_type_with_args(t);
            match tname.as_str() {
                "u1" | "s1" => 1,
                "u2" | "u2le" | "u2be" | "s2" | "s2le" | "s2be" => 2,
                "u4" | "u4le" | "u4be" | "s4" | "s4le" | "s4be" | "f4" | "f4le" | "f4be" => 4,
                "u8" | "u8le" | "u8be" | "s8" | "s8le" | "s8be" | "f8" | "f8le" | "f8be" => 8,
                _ => {
                    let Some(resolved) = scope.resolve_type(&tname) else {
                        visited.pop();
                        return None;
                    };
                    let base_scope = if let Some(imp_mod) = resolved.imported_module {
                        scope.for_imported_module(imp_mod)
                    } else {
                        scope
                    };
                    match compute_resolved_type_sizeof(resolved.type_def, &resolved.chain, base_scope, visited) {
                        Some(n) => n,
                        None => {
                            visited.pop();
                            return None;
                        }
                    }
                }
            }
        } else {
            visited.pop();
            return None;
        };
        total_bytes += item_bytes * repeat_count;
    }
    visited.pop();
    total_bytes += bit_accum.div_ceil(8);
    Some(total_bytes)
}

fn compute_resolved_type_sizeof(type_def: &KsyType, chain: &[&KsyType], scope: TypeScope<'_>, visited: &mut Vec<*const KsyType>) -> Option<usize> {
    if let Some((first, rest)) = chain.split_first() {
        let child_scope = scope.child(&first.types, &first.enums);
        return compute_resolved_type_sizeof(type_def, rest, child_scope, visited);
    }
    let sub_scope = scope.child(&type_def.types, &type_def.enums);
    compute_type_sizeof(type_def, sub_scope, visited)
}

fn collect_type_sizeofs(prefix: &str, types: &HashMap<String, KsyType>, parent_scope: TypeScope<'_>, out: &mut HashMap<String, i64>) {
    let mut visited = Vec::new();
    for (tname, type_def) in types {
        let scoped_tname = if prefix.is_empty() { tname.clone() } else { format!("{prefix}::{tname}") };
        let sub_scope = parent_scope.child(&type_def.types, &type_def.enums);
        if let Some(sz) = compute_type_sizeof(type_def, sub_scope, &mut visited) {
            out.insert(format!("__sizeof__:{scoped_tname}"), sz as i64);
        }
        collect_type_sizeofs(&scoped_tname, &type_def.types, sub_scope, out);
    }
}

impl KaitaiInterpreter {
    pub fn new(ksy: KsyDefinition) -> Self {
        let global_endian = ksy.meta.fixed_endian().unwrap_or("le").to_string();
        let global_bit_endian = ksy.meta.bit_endian.clone().unwrap_or_else(|| "be".to_string());
        let global_encoding = ksy.meta.encoding.clone();
        let all_enums = collect_enums(&ksy);
        let mut ksy = ksy;
        ksy.compile_expressions();
        let root_as_type = ksy.to_root_type();
        let mut context = HashMap::new();
        let is_le_int = if global_endian == "le" { 1 } else { 0 };
        context.insert("_is_le".to_string(), is_le_int);
        context.insert("__bool__:_is_le".to_string(), is_le_int);
        let root_scope = TypeScope::root_with_imports(
            &ksy.meta.id,
            &root_as_type,
            ksy.import_registry.as_deref(),
            ksy.import_registry.as_ref().map(|r| &r.root_imports),
        );
        collect_type_sizeofs("", &ksy.types, root_scope, &mut context);
        if let Some(ref reg) = ksy.import_registry {
            for (imp_id, mod_key) in &reg.root_imports {
                if let Some(mod_entry) = reg.modules.get(mod_key) {
                    let mod_scope = root_scope.for_imported_module(mod_entry);
                    let mut visited = Vec::new();
                    if let Some(sz) = compute_type_sizeof(&mod_entry.as_type, mod_scope, &mut visited) {
                        context.insert(format!("__sizeof__:{imp_id}"), sz as i64);
                    }
                    collect_type_sizeofs(imp_id, &mod_entry.as_type.types, mod_scope, &mut context);
                }
            }
        }
        Self {
            ksy: std::sync::Arc::new(ksy),
            root_as_type: std::sync::Arc::new(root_as_type),
            stream_size: 0,
            context,
            string_context: HashMap::new(),
            byte_arrays: HashMap::new(),
            array_values: HashMap::new(),
            io_buffers: HashMap::new(),
            io_aliases: HashMap::new(),
            io_base_offsets: HashMap::new(),
            id_stack: Vec::new(),
            active_io_prefixes: vec!["_root".to_string()],
            instance_frames: Vec::new(),
            active_instance_sites: Vec::new(),
            color_index: 0,
            errors: std::cell::RefCell::new(Vec::new()),
            global_endian,
            global_bit_endian,
            global_encoding,
            field_count: 0,
            recursion_depth: 0,
            all_enums,
            current_unit_root: Some(String::new()),
            current_unit_module_key: None,
            struct_parents: HashMap::new(),
            struct_roots: HashMap::new(),
        }
    }

    fn set_endian(&mut self, endian: String) {
        let is_le_int = if endian == "le" { 1 } else { 0 };
        self.global_endian = endian;
        self.context.insert("_is_le".to_string(), is_le_int);
        self.context.insert("__bool__:_is_le".to_string(), is_le_int);
        if !self.id_stack.is_empty() {
            let scoped = format!("{}._is_le", self.id_stack.join("."));
            self.context.insert(scoped.clone(), is_le_int);
            self.context.insert(format!("__bool__:{scoped}"), is_le_int);
        }
    }

    fn record_eof_error(&self, stream: &KaitaiStream) {
        self.errors.borrow_mut().push(ParseError::new(
            crate::core::structure::types::ParseErrorKind::EndOfStream,
            stream.pos() as usize,
        ));
    }

    fn update_endian_from_meta(
        &mut self,
        meta: &KsyMeta,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        report_undecided: bool,
    ) -> bool {
        if let Some(fixed) = meta.fixed_endian() {
            if fixed == "le" || fixed == "be" {
                self.set_endian(fixed.to_string());
            }
            return true;
        }
        if let Some((switch_on, cases)) = meta.switch_endian() {
            let _ = self.ensure_expr_deps(&switch_on, None, stream, scope, origin, cancel_token, None);
            let ctx = self.make_eval_ctx_silent(stream);
            let switch_val = ExprEvaluator::evaluate_rich(&switch_on, &ctx);
            if let Some(chosen) = self.match_switch_case(&switch_val, &cases, stream)
                && (chosen == "le" || chosen == "be")
            {
                self.set_endian(chosen);
                return true;
            }
            if report_undecided {
                self.errors.borrow_mut().push(ParseError::new(
                    crate::core::structure::types::ParseErrorKind::UndecidedEndianness,
                    stream.pos() as usize,
                ));
                return false;
            }
        }
        true
    }

    #[cfg(test)]
    pub fn parse(self, stream: &mut KaitaiStream) -> ParseResult {
        self.parse_with_progress_cancellable_impl(stream, None, |_| {}, false)
    }

    #[allow(dead_code)]
    pub fn parse_with_progress<F>(self, stream: &mut KaitaiStream, on_progress: F) -> ParseResult
    where
        F: FnMut(&ParseProgress),
    {
        self.parse_with_progress_cancellable_impl(stream, None, on_progress, true)
    }

    pub fn parse_with_progress_cancellable<F>(
        self,
        stream: &mut KaitaiStream,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        on_progress: F,
    ) -> ParseResult
    where
        F: FnMut(&ParseProgress),
    {
        self.parse_with_progress_cancellable_impl(stream, cancel_token, on_progress, true)
    }

    fn parse_with_progress_cancellable_impl<F>(
        mut self,
        stream: &mut KaitaiStream,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut on_progress: F,
        prepare_display_layout: bool,
    ) -> ParseResult
    where
        F: FnMut(&ParseProgress),
    {
        // Try to determine stream size
        self.stream_size = stream.size() as usize;
        self.record_io_state("_root", stream);
        let ksy_arc = self.ksy.clone();
        let root_type_arc = self.root_as_type.clone();
        let def_id = ksy_arc.meta.id.clone();
        let total_bytes = self.stream_size;

        let mut fields = Vec::new();
        self.current_unit_root = Some(String::new());
        self.current_unit_module_key = None;
        self.struct_parents.insert(String::new(), None);
        self.struct_roots.insert(String::new(), Some(String::new()));
        let root_scope = TypeScope::root_with_imports(
            &ksy_arc.meta.id,
            &root_type_arc,
            ksy_arc.import_registry.as_deref(),
            ksy_arc.import_registry.as_ref().map(|r| &r.root_imports),
        );
        let root_origin = ProgressOrigin::root(prepare_display_layout);

        // Initial progress notification
        on_progress(&ParseProgress {
            definition_id: def_id.clone(),
            fields: empty_field_chunk(),
            parsed_offset: stream.pos() as usize,
            total_bytes,
            is_done: false,
            is_finalizing: false,
            errors: Vec::new(),
            parse_result: None,
        });

        self.instance_frames.push(InstanceFrame::new(
            0,
            std::sync::Arc::as_ptr(&root_type_arc) as usize,
            &ksy_arc.instances,
            root_origin,
        ));

        let _ = self.update_endian_from_meta(&ksy_arc.meta, stream, root_scope, root_origin, cancel_token, false);

        let mut tracker = prepare_display_layout.then(|| ProgressTracker {
            def_id: &def_id,
            total_bytes,
            last_notify_time: std::time::Instant::now(),
            last_notify_offset: 0,
            pending_fields: Vec::new(),
            index_builder: Some(StructureIndexBuilder::new()),
            on_progress: &mut on_progress,
        });

        for attr in &ksy_arc.seq {
            if is_cancelled(cancel_token) {
                break;
            }
            let parsed = self.parse_attr_repeated_cancellable(attr, stream, root_scope, false, root_origin, cancel_token, tracker.as_mut());
            let had_fields = !parsed.fields.is_empty();
            fields.extend(parsed.fields);
            if let Some(t) = tracker.as_mut() {
                t.flush_if_pending(stream.pos() as usize);
            }
            if parsed.aborted || (!parsed.skipped_by_condition && !had_fields && attr.repeat.is_none()) {
                break;
            }
            if is_cancelled(cancel_token) {
                break;
            }
            let _ = self.update_endian_from_meta(&ksy_arc.meta, stream, root_scope, root_origin, cancel_token, false);
        }

        let root_sizeof = stream.pos() as i64;
        self.context.insert("_sizeof".to_string(), root_sizeof);
        self.context.insert("_root._sizeof".to_string(), root_sizeof);

        if let Some(frame) = self.instance_frames.last_mut() {
            frame.seq_finished = true;
        }

        // Evaluate remaining/emit all root instances lazily with memoization
        if !is_cancelled(cancel_token) {
            let inst_fields = self.evaluate_current_frame_instances(stream, root_scope, root_origin, 0, cancel_token, tracker.as_mut());
            fields.extend(inst_fields);
            self.resolve_deferred_children(&mut fields, stream, root_scope, 0, cancel_token);
        }
        self.instance_frames.pop();

        let mut index_builder = tracker.take().and_then(|t| t.index_builder);

        let final_offset = stream.pos() as usize;
        let final_errors = self.errors.into_inner();
        if prepare_display_layout {
            // Let the UI show 100% while the final index and default line map
            // are prepared on the parser thread. The receiver treats this as
            // a separate phase and does not coalesce it with the final result.
            on_progress(&ParseProgress {
                definition_id: def_id.clone(),
                fields: empty_field_chunk(),
                parsed_offset: final_offset,
                total_bytes,
                is_done: false,
                is_finalizing: true,
                errors: final_errors.clone(),
                parse_result: None,
            });
        }

        let final_result = if prepare_display_layout {
            let fields = FieldCollection::from_vec(fields);
            let index = index_builder
                .take()
                .expect("display-layout parsing must initialize a structure index builder")
                .finish();
            ParseResult::new_with_index(def_id.clone(), fields, final_offset, final_errors.clone(), index).with_structure_line_map(total_bytes)
        } else {
            ParseResult::new(def_id.clone(), fields, final_offset, final_errors.clone())
        };
        let final_result_arc = std::sync::Arc::new(final_result.clone());

        on_progress(&ParseProgress {
            definition_id: def_id.clone(),
            fields: empty_field_chunk(),
            parsed_offset: final_offset,
            total_bytes,
            is_done: true,
            is_finalizing: false,
            errors: final_errors.clone(),
            parse_result: Some(final_result_arc),
        });

        final_result
    }

    fn has_field_key(&self, prefix: &str, name: &str) -> bool {
        let key = if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") };
        self.context.contains_key(&key)
            || self.string_context.contains_key(&key)
            || self.byte_arrays.contains_key(&key)
            || self.array_values.contains_key(&key)
            || self.context.contains_key(&format!("__float__:{key}"))
            || self.context.contains_key(&format!("__bool__:{key}"))
            || self.context.contains_key(&format!("__null__:{key}"))
            || self.string_context.contains_key(&format!("__struct__:{key}"))
            || self.string_context.contains_key(&format!("__io__:{key}"))
    }

    fn find_missing_parent_dep(&self, attr: &KsyAttr) -> Option<usize> {
        let current_idx = self.instance_frames.len().checked_sub(1)?;
        let mut parent_refs = Vec::new();
        collect_attr_all_parent_refs(attr, &mut parent_refs);
        let mut target_ancestor: Option<usize> = None;
        for (hops, field_name) in parent_refs {
            let Some(anc_idx) = current_idx.checked_sub(hops) else {
                continue;
            };
            if self.instance_frames[anc_idx].seq_finished {
                continue;
            }
            let anc_stack_len = self.instance_frames[anc_idx].stack_len;
            let anc_prefix = if anc_stack_len == 0 {
                String::new()
            } else {
                self.id_stack[..anc_stack_len].join(".")
            };
            if !self.has_field_key(&anc_prefix, &field_name) {
                target_ancestor = Some(target_ancestor.map_or(anc_idx, |cur| cur.min(anc_idx)));
            }
        }
        if current_idx > 0 && !self.instance_frames[0].seq_finished {
            let mut root_refs = Vec::new();
            collect_attr_all_root_refs(attr, &mut root_refs);
            for field_name in root_refs {
                if !self.has_field_key("", &field_name) {
                    target_ancestor = Some(0);
                    break;
                }
            }
        }
        target_ancestor
    }

    fn ensure_idents_evaluated(
        &mut self,
        idents: &[String],
        stream: &mut KaitaiStream,
        scope: TypeScope,
        origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<usize> {
        if idents.is_empty() || self.instance_frames.is_empty() {
            return None;
        }
        for ident in idents {
            if let InstanceEvalResult::Deferred(target_idx) = self.ensure_instance_evaluated(ident, stream, scope, origin, cancel_token, tracker.as_deref_mut())
            {
                return Some(target_idx);
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn ensure_expr_deps(
        &mut self,
        expr: &str,
        compiled: Option<&crate::core::structure::expression::ExprAST>,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<usize> {
        if self.instance_frames.last().is_none_or(|f| f.instances.is_empty()) {
            return None;
        }
        let mut idents = Vec::new();
        collect_expr_idents(expr, compiled, &mut idents);
        self.ensure_idents_evaluated(&idents, stream, scope, origin, cancel_token, tracker)
    }

    fn ensure_attr_condition_deps(
        &mut self,
        attr: &KsyAttr,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<usize> {
        let cond = attr.condition.as_deref()?;
        self.ensure_expr_deps(cond, attr.compiled_condition.as_ref(), stream, scope, origin, cancel_token, tracker)
    }

    fn ensure_attr_body_deps(
        &mut self,
        attr: &KsyAttr,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<usize> {
        if self.instance_frames.last().is_none_or(|f| f.instances.is_empty()) {
            return None;
        }
        let mut idents = Vec::new();
        collect_attr_body_idents(attr, &mut idents);
        self.ensure_idents_evaluated(&idents, stream, scope, origin, cancel_token, tracker)
    }

    fn ensure_instance_evaluated(
        &mut self,
        id: &str,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut tracker: Option<&mut ProgressTracker<'_>>,
    ) -> InstanceEvalResult {
        if is_cancelled(cancel_token) {
            return InstanceEvalResult::Evaluated;
        }
        let Some(frame_idx) = self.instance_frames.len().checked_sub(1) else {
            return InstanceEvalResult::Evaluated;
        };
        if let Some(&target_idx) = self.instance_frames[frame_idx].deferred_targets.get(id) {
            return InstanceEvalResult::Deferred(target_idx);
        }
        if self.instance_frames[frame_idx].evaluated.contains(id)
            || self.instance_frames[frame_idx].in_progress.contains(id)
            || self.instance_frames[frame_idx].cycle_skipped.contains(id)
        {
            return InstanceEvalResult::Evaluated;
        }
        let frame_type_ptr = self.instance_frames[frame_idx].type_ptr;
        let Some(inst_attr) = self.instance_frames[frame_idx].instances.get(id).cloned() else {
            return InstanceEvalResult::Evaluated;
        };
        if inst_attr.pos.is_none() && inst_attr.value.is_none() {
            return InstanceEvalResult::Evaluated;
        }
        if let Some(target_idx) = self.find_missing_parent_dep(&inst_attr) {
            self.instance_frames[frame_idx].deferred_targets.insert(id.to_string(), target_idx);
            return InstanceEvalResult::Deferred(target_idx);
        }

        self.instance_frames[frame_idx].in_progress.insert(id.to_string());

        let mark_cycle_skipped = |interp: &mut KaitaiInterpreter| {
            let full_id = if interp.id_stack.is_empty() {
                id.to_string()
            } else {
                format!("{}.{id}", interp.id_stack.join("."))
            };
            interp.context.insert(format!("__null__:{full_id}"), 1);
            if let Some(frame) = interp.instance_frames.get_mut(frame_idx) {
                frame.in_progress.remove(id);
                frame.cycle_skipped.insert(id.to_string());
                frame.evaluated.insert(id.to_string());
                frame.memoized.insert(id.to_string(), Vec::new());
            }
        };

        // Check condition dependencies first; if condition triggers a deferred dependency, defer us too.
        if let Some(target_idx) = self.ensure_attr_condition_deps(&inst_attr, stream, scope, origin, cancel_token, tracker.as_deref_mut()) {
            self.instance_frames[frame_idx].in_progress.remove(id);
            self.instance_frames[frame_idx].deferred_targets.insert(id.to_string(), target_idx);
            return InstanceEvalResult::Deferred(target_idx);
        }
        if let Some(ref cond) = inst_attr.condition {
            let mut cond_idents = Vec::new();
            collect_expr_idents(cond, inst_attr.compiled_condition.as_ref(), &mut cond_idents);
            if cond_idents.iter().any(|d| self.instance_frames[frame_idx].cycle_skipped.contains(d)) {
                mark_cycle_skipped(self);
                return InstanceEvalResult::Evaluated;
            }
        }

        let cond_uses_index = inst_attr.condition.as_deref().is_some_and(|c| expr_uses_ident(c, "_index"));
        if !cond_uses_index && let Some(cond) = &inst_attr.condition {
            let ctx = self.make_eval_ctx(stream);
            let cond_holds = if let Some(ref ast) = inst_attr.compiled_condition {
                ExprEvaluator::eval_ast_bool(ast, &ctx)
            } else {
                ExprEvaluator::eval_bool(cond, &ctx)
            };
            if !cond_holds {
                let full_id = if self.id_stack.is_empty() {
                    id.to_string()
                } else {
                    format!("{}.{id}", self.id_stack.join("."))
                };
                if !self.has_field_key("", &full_id) {
                    self.context.insert(format!("__null__:{full_id}"), 1);
                }
                self.instance_frames[frame_idx].in_progress.remove(id);
                self.instance_frames[frame_idx].evaluated.insert(id.to_string());
                self.instance_frames[frame_idx].memoized.insert(id.to_string(), Vec::new());
                return InstanceEvalResult::Evaluated;
            }
        }

        if let Some(ref value_expr) = inst_attr.value
            && let Some(target_idx) = self.ensure_expr_deps(
                value_expr,
                inst_attr.compiled_value.as_ref(),
                stream,
                scope,
                origin,
                cancel_token,
                tracker.as_deref_mut(),
            )
        {
            self.instance_frames[frame_idx].in_progress.remove(id);
            self.instance_frames[frame_idx].deferred_targets.insert(id.to_string(), target_idx);
            return InstanceEvalResult::Deferred(target_idx);
        }
        if let Some(KsyValue::Expr(ref pos_expr)) = inst_attr.pos
            && !expr_uses_ident(pos_expr, "_index")
            && let Some(target_idx) = self.ensure_expr_deps(
                pos_expr,
                inst_attr.compiled_pos.as_ref(),
                stream,
                scope,
                origin,
                cancel_token,
                tracker.as_deref_mut(),
            )
        {
            self.instance_frames[frame_idx].in_progress.remove(id);
            self.instance_frames[frame_idx].deferred_targets.insert(id.to_string(), target_idx);
            return InstanceEvalResult::Deferred(target_idx);
        }
        if let Some(target_idx) = self.ensure_attr_body_deps(&inst_attr, stream, scope, origin, cancel_token, tracker.as_deref_mut()) {
            self.instance_frames[frame_idx].in_progress.remove(id);
            self.instance_frames[frame_idx].deferred_targets.insert(id.to_string(), target_idx);
            return InstanceEvalResult::Deferred(target_idx);
        }

        let mut dep_idents = Vec::new();
        if let Some(ref value_expr) = inst_attr.value {
            collect_expr_idents(value_expr, inst_attr.compiled_value.as_ref(), &mut dep_idents);
        }
        if let Some(KsyValue::Expr(ref pos_expr)) = inst_attr.pos {
            collect_expr_idents(pos_expr, inst_attr.compiled_pos.as_ref(), &mut dep_idents);
        }
        collect_attr_body_idents(&inst_attr, &mut dep_idents);
        if dep_idents.iter().any(|d| self.instance_frames[frame_idx].cycle_skipped.contains(d)) {
            mark_cycle_skipped(self);
            return InstanceEvalResult::Evaluated;
        }

        let site_opt = if frame_type_ptr != 0 && inst_attr.pos.is_some() && !matches!(&inst_attr.pos, Some(KsyValue::Expr(e)) if expr_uses_ident(e, "_index")) {
            self.resolve_pos(&inst_attr, stream)
                .map(|p| (frame_type_ptr, id.to_string(), origin.abs_base.saturating_add(p)))
        } else {
            None
        };
        if let Some(ref site) = site_opt
            && self.active_instance_sites.contains(site)
        {
            mark_cycle_skipped(self);
            return InstanceEvalResult::Evaluated;
        }
        if let Some(site) = site_opt.clone() {
            self.active_instance_sites.push(site);
        }

        let saved_pos = stream.pos();
        let mut inst_copy = inst_attr.clone();
        inst_copy.id = Some(id.to_string());
        let eval_origin = ProgressOrigin {
            abs_base: origin.abs_base,
            abs_limit: origin.abs_limit,
            emit_root_fields: false,
        };
        let parsed = self.parse_attr_repeated_cancellable(&inst_copy, stream, scope, true, eval_origin, cancel_token, tracker);
        if site_opt.is_some() {
            self.active_instance_sites.pop();
        }
        if inst_attr.pos.is_some() && inst_attr.io.is_none() && stream.pos() != saved_pos {
            stream.set_pos(saved_pos);
        }

        if let Some(frame) = self.instance_frames.get_mut(frame_idx) {
            frame.in_progress.remove(id);
            frame.evaluated.insert(id.to_string());
            frame.memoized.insert(id.to_string(), parsed.fields);
        }
        InstanceEvalResult::Evaluated
    }

    fn evaluate_current_frame_instances(
        &mut self,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        origin: ProgressOrigin,
        substream_shift: usize,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Vec<ParsedField> {
        let mut all_fields = Vec::new();
        let Some(frame_idx) = self.instance_frames.len().checked_sub(1) else {
            return all_fields;
        };
        let mut keys_and_attrs: Vec<(String, KsyAttr)> = self.instance_frames[frame_idx].instances.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        // Order deterministically and evaluate simple value instances (without child-field member chains) before dotted member accesses.
        keys_and_attrs.sort_by(|(a_id, a_attr), (b_id, b_attr)| {
            let a_dotted = a_attr.value.as_ref().is_some_and(|v| {
                let mut idents = Vec::new();
                collect_expr_idents(v, a_attr.compiled_value.as_ref(), &mut idents);
                !idents.is_empty() && v.contains('.')
            });
            let b_dotted = b_attr.value.as_ref().is_some_and(|v| {
                let mut idents = Vec::new();
                collect_expr_idents(v, b_attr.compiled_value.as_ref(), &mut idents);
                !idents.is_empty() && v.contains('.')
            });
            a_dotted.cmp(&b_dotted).then_with(|| a_id.cmp(b_id))
        });
        for is_pos_pass in [true, false] {
            for (id, attr) in &keys_and_attrs {
                if is_cancelled(cancel_token) {
                    break;
                }
                let is_pos_inst = attr.pos.is_some();
                if is_pos_inst != is_pos_pass {
                    continue;
                }
                if attr.pos.is_none() && attr.value.is_none() {
                    continue;
                }
                let eval_res = self.ensure_instance_evaluated(id, stream, scope, origin, cancel_token, tracker.as_deref_mut());
                if matches!(eval_res, InstanceEvalResult::Deferred(_)) {
                    continue;
                }
                let mut inst_fields = self.instance_frames[frame_idx].memoized.remove(id).unwrap_or_default();
                if substream_shift > 0 && attr.io.as_deref() != Some("_root._io") {
                    let mut inst_pending = inst_fields.iter_mut().map(|field| (field, substream_shift)).collect::<Vec<_>>();
                    while let Some((field, base)) = inst_pending.pop() {
                        field.offset = field.offset.saturating_add(base);
                        for child in &mut field.children {
                            inst_pending.push((child, base));
                        }
                    }
                }
                if origin.emit_root_fields
                    && let Some(t) = tracker.as_deref_mut()
                {
                    for field in &inst_fields {
                        t.record_root_field(field);
                    }
                    if !is_cancelled(cancel_token) {
                        t.maybe_notify(origin.resolve_offset(stream.pos()));
                    }
                }
                all_fields.extend(inst_fields);
            }
        }
        if let Some(t) = tracker {
            t.flush_if_pending(origin.resolve_offset(stream.pos()));
        }
        all_fields
    }

    fn find_field_by_rel_path_mut<'a>(fields: &'a mut [ParsedField], rel_path: &[String]) -> Option<&'a mut ParsedField> {
        let (first, rest) = rel_path.split_first()?;
        let target = fields.iter_mut().find(|f| f.id == *first)?;
        if rest.is_empty() {
            Some(target)
        } else {
            Self::find_field_by_rel_path_mut(&mut target.children, rest)
        }
    }

    fn resolve_deferred_children(
        &mut self,
        fields: &mut [ParsedField],
        parent_stream: &mut KaitaiStream,
        parent_scope: TypeScope,
        parent_caller_abs_base: usize,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
    ) {
        let Some(frame) = self.instance_frames.last_mut() else {
            return;
        };
        if frame.deferred_children.is_empty() {
            return;
        }
        let deferred_list = std::mem::take(&mut frame.deferred_children);
        let saved_id_stack = self.id_stack.clone();
        let saved_active_io = self.active_io_prefixes.clone();
        let saved_stream_size = self.stream_size;
        let saved_endian = self.global_endian.clone();
        let saved_bit_endian = self.global_bit_endian.clone();
        let saved_encoding = self.global_encoding.clone();
        let saved_unit_root = self.current_unit_root.clone();
        let saved_unit_module_key = self.current_unit_module_key.clone();

        for deferred in deferred_list {
            if is_cancelled(cancel_token) {
                break;
            }
            self.id_stack = deferred.child_full_stack.clone();
            self.active_io_prefixes = deferred.saved_active_io.clone();
            self.stream_size = deferred.child_stream_size;
            self.set_endian(deferred.saved_child_endian.clone());
            self.global_bit_endian = deferred.saved_child_bit_endian.clone();
            self.global_encoding = deferred.saved_child_encoding.clone();
            self.current_unit_root = deferred.saved_unit_root.clone();
            self.current_unit_module_key = deferred.saved_unit_module_key.clone();

            let mut scope_undo = ContextUndoLog::default();
            let stack_prefix = self.id_stack.join(".");
            for param in &deferred.evaluated_params {
                let scoped_param = format!("{stack_prefix}.{}", param.name);
                self.record_expr_value(&scoped_param, &param.val);
                self.record_expr_value_with_undo(&param.name, &param.val, &mut scope_undo);
                for (suffix, v) in &param.child_ints {
                    if let Some(f_suf) = suffix.strip_prefix("__float__:") {
                        self.context.insert(format!("__float__:{scoped_param}.{f_suf}"), *v);
                        self.set_context_int_with_undo(format!("__float__:{}.{f_suf}", param.name), *v, &mut scope_undo);
                    } else if let Some(b_suf) = suffix.strip_prefix("__bool__:") {
                        self.context.insert(format!("__bool__:{scoped_param}.{b_suf}"), *v);
                        self.set_context_int_with_undo(format!("__bool__:{}.{b_suf}", param.name), *v, &mut scope_undo);
                    } else {
                        self.context.insert(format!("{scoped_param}.{suffix}"), *v);
                        self.set_context_int_with_undo(format!("{}.{suffix}", param.name), *v, &mut scope_undo);
                    }
                }
                for (suffix, s) in &param.child_strs {
                    self.string_context.insert(format!("{scoped_param}.{suffix}"), s.clone());
                    self.set_context_string_with_undo(format!("{}.{suffix}", param.name), s.clone(), &mut scope_undo);
                }
                for (suffix, b) in &param.child_bytes {
                    self.byte_arrays.insert(format!("{scoped_param}.{suffix}"), b.clone());
                    self.set_context_bytes_with_undo(format!("{}.{suffix}", param.name), b.clone(), &mut scope_undo);
                }
            }

            let temp_type = KsyType {
                meta: deferred.child_meta.clone(),
                params: Vec::new(),
                seq: Vec::new(),
                types: deferred.child_types.clone(),
                instances: deferred.instances.clone(),
                enums: deferred.child_enums.clone(),
            };
            let imported_mod = deferred
                .saved_unit_module_key
                .as_deref()
                .and_then(|key| parent_scope.registry().and_then(|reg| reg.modules.get(key)));
            if let Some(mod_entry) = imported_mod {
                self.bind_unit_enums_with_undo(mod_entry, &mut scope_undo);
            }
            self.bind_scoped_enums_with_undo("", &temp_type, &mut scope_undo);
            let unit_base_scope = imported_mod.map(|m| parent_scope.for_imported_module(m)).unwrap_or(parent_scope);
            let child_scope = unit_base_scope.child(&temp_type.types, &temp_type.enums);
            let eval_origin = ProgressOrigin {
                abs_base: deferred.stream_abs_base,
                abs_limit: None,
                emit_root_fields: false,
            };

            let deferred_set: std::collections::HashSet<String> = deferred.deferred_ids.iter().cloned().collect();
            let mut temp_frame = InstanceFrame::new(self.id_stack.len(), 0, &deferred.instances, eval_origin);
            temp_frame.seq_finished = true;
            for key in deferred.instances.keys() {
                if !deferred_set.contains(key) {
                    temp_frame.evaluated.insert(key.clone());
                }
            }
            self.instance_frames.push(temp_frame);

            let mut evaluated_fields = Vec::new();
            if let Some(ref bytes) = deferred.substream_bytes {
                let mut sub_stream = KaitaiStream::new_with_root(bytes, parent_stream.root_data());
                sub_stream.set_pos(deferred.saved_stream_pos);
                let shift = deferred.stream_abs_base.saturating_sub(parent_caller_abs_base);
                for is_pos_pass in [true, false] {
                    for id in &deferred.deferred_ids {
                        if let Some(attr) = deferred.instances.get(id) {
                            let is_pos_inst = attr.pos.is_some();
                            if is_pos_inst != is_pos_pass || (attr.pos.is_none() && attr.value.is_none()) {
                                continue;
                            }
                            self.ensure_instance_evaluated(id, &mut sub_stream, child_scope, eval_origin, cancel_token, None);
                            if let Some(cur_frame) = self.instance_frames.last_mut()
                                && let Some(mut inst_fields) = cur_frame.memoized.remove(id)
                            {
                                if shift > 0 && attr.io.as_deref() != Some("_root._io") {
                                    let mut pending = inst_fields.iter_mut().map(|f| (f, shift)).collect::<Vec<_>>();
                                    while let Some((field, base)) = pending.pop() {
                                        field.offset = field.offset.saturating_add(base);
                                        for child in &mut field.children {
                                            pending.push((child, base));
                                        }
                                    }
                                }
                                evaluated_fields.extend(inst_fields);
                            }
                        }
                    }
                }
            } else {
                let parent_saved_pos = parent_stream.pos();
                parent_stream.set_pos(deferred.saved_stream_pos);
                let shift = deferred.stream_abs_base.saturating_sub(parent_caller_abs_base);
                for is_pos_pass in [true, false] {
                    for id in &deferred.deferred_ids {
                        if let Some(attr) = deferred.instances.get(id) {
                            let is_pos_inst = attr.pos.is_some();
                            if is_pos_inst != is_pos_pass || (attr.pos.is_none() && attr.value.is_none()) {
                                continue;
                            }
                            self.ensure_instance_evaluated(id, parent_stream, child_scope, eval_origin, cancel_token, None);
                            if let Some(cur_frame) = self.instance_frames.last_mut()
                                && let Some(mut inst_fields) = cur_frame.memoized.remove(id)
                            {
                                if shift > 0 && attr.io.as_deref() != Some("_root._io") {
                                    let mut pending = inst_fields.iter_mut().map(|f| (f, shift)).collect::<Vec<_>>();
                                    while let Some((field, base)) = pending.pop() {
                                        field.offset = field.offset.saturating_add(base);
                                        for child in &mut field.children {
                                            pending.push((child, base));
                                        }
                                    }
                                }
                                evaluated_fields.extend(inst_fields);
                            }
                        }
                    }
                }
                parent_stream.set_pos(parent_saved_pos);
            }

            self.instance_frames.pop();
            self.restore_scope_bindings(scope_undo);

            if let Some(target_field) = Self::find_field_by_rel_path_mut(fields, &deferred.rel_path) {
                target_field.children.extend(evaluated_fields);
            }
        }

        self.set_endian(saved_endian);
        self.global_bit_endian = saved_bit_endian;
        self.global_encoding = saved_encoding;
        self.current_unit_root = saved_unit_root;
        self.current_unit_module_key = saved_unit_module_key;
        self.stream_size = saved_stream_size;
        self.active_io_prefixes = saved_active_io;
        self.id_stack = saved_id_stack;
    }

    fn resolve_io_expr(&self, io_expr: &str, stream: &KaitaiStream) -> Option<ResolvedIoTarget> {
        let mut key = if io_expr == "_root._io" {
            "_root".to_string()
        } else if io_expr == "_io" {
            self.active_io_prefixes.last().cloned().unwrap_or_else(|| "_root".to_string())
        } else {
            let ctx = self.make_eval_ctx(stream);
            match ExprEvaluator::evaluate_rich(io_expr, &ctx) {
                crate::core::structure::expression::ExprValue::IoRef(target) | crate::core::structure::expression::ExprValue::StructRef(target) => {
                    if target.is_empty() { "_root".to_string() } else { target }
                }
                _ => return None,
            }
        };
        while let Some(next) = self.io_aliases.get(&key) {
            if next == &key {
                break;
            }
            key = next.clone();
        }
        if key == "_root" {
            return Some((key, None, 0));
        }
        let buf = self.io_buffers.get(&key).cloned()?;
        let base = self.io_base_offsets.get(&key).copied().unwrap_or(0);
        Some((key, Some(buf), base))
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_attr_repeated_cancellable(
        &mut self,
        attr: &KsyAttr,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        is_instance: bool,
        origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut tracker: Option<&mut ProgressTracker<'_>>,
    ) -> AttrRepeatedOutcome {
        if is_cancelled(cancel_token) || self.check_recursion_limit(stream) {
            return AttrRepeatedOutcome {
                fields: Vec::new(),
                skipped_by_condition: false,
                aborted: false,
            };
        }

        // Redirect io: <expr> at repeat level so repeated reads advance on the target stream.
        if let Some(io_expr) = attr.io.clone()
            && attr.repeat.is_some()
        {
            let cond_uses_index = attr.condition.as_deref().is_some_and(|c| expr_uses_ident(c, "_index"));
            if let Some(cond) = &attr.condition
                && !cond_uses_index
            {
                let _ = self.ensure_attr_condition_deps(attr, stream, scope, origin, cancel_token, tracker.as_deref_mut());
                let ctx = self.make_eval_ctx(stream);
                let cond_holds = if let Some(ref ast) = attr.compiled_condition {
                    ExprEvaluator::eval_ast_bool(ast, &ctx)
                } else {
                    ExprEvaluator::eval_bool(cond, &ctx)
                };
                if !cond_holds {
                    return AttrRepeatedOutcome {
                        fields: Vec::new(),
                        skipped_by_condition: true,
                        aborted: false,
                    };
                }
            }
            let pos_uses_index = matches!(
                &attr.pos,
                Some(KsyValue::Expr(expr)) if expr_uses_ident(expr, "_index") || expr_uses_ident(expr, "_")
            );
            let resolved_pos = if attr.pos.is_some() && !pos_uses_index {
                if let Some(KsyValue::Expr(ref pos_expr)) = attr.pos {
                    let _ = self.ensure_expr_deps(
                        pos_expr,
                        attr.compiled_pos.as_ref(),
                        stream,
                        scope,
                        origin,
                        cancel_token,
                        tracker.as_deref_mut(),
                    );
                }
                self.resolve_pos(attr, stream)
            } else {
                None
            };
            let _ = self.ensure_attr_body_deps(attr, stream, scope, origin, cancel_token, tracker.as_deref_mut());
            let resolved_count = if attr.repeat.as_deref() == Some("expr")
                && let Some(ref expr) = attr.repeat_expr
            {
                Some(if let Some(ref ast) = attr.compiled_repeat_expr {
                    self.resolve_count_ast(ast, stream)
                } else {
                    self.resolve_count(expr, stream)
                })
            } else {
                None
            };

            let Some((target_owner, target_buf_opt, target_base)) = self.resolve_io_expr(&io_expr, stream) else {
                return AttrRepeatedOutcome {
                    fields: Vec::new(),
                    skipped_by_condition: false,
                    aborted: false,
                };
            };
            let mut target_stream = if let Some(ref arc) = target_buf_opt {
                KaitaiStream::new_with_root(arc, stream.root_data())
            } else {
                KaitaiStream::new(stream.root_data())
            };
            let saved = self.save_io_redirect_state(&target_owner);
            self.sync_active_io_states(stream);
            self.stream_size = target_stream.size() as usize;
            self.active_io_prefixes = vec![target_owner.clone()];
            self.record_io_state(&target_owner, &target_stream);

            let mut attr_no_io = attr.clone();
            attr_no_io.io = None;
            if !cond_uses_index {
                attr_no_io.condition = None;
                attr_no_io.compiled_condition = None;
            }
            if let Some(p) = resolved_pos {
                attr_no_io.pos = Some(KsyValue::Int(p));
                attr_no_io.compiled_pos = None;
            }
            if let Some(cnt) = resolved_count {
                attr_no_io.repeat_expr = Some(cnt.to_string());
                attr_no_io.compiled_repeat_expr = None;
            }
            let target_origin = ProgressOrigin {
                abs_base: target_base,
                abs_limit: None,
                emit_root_fields: origin.emit_root_fields && target_owner == "_root",
            };
            let mut res = self.parse_attr_repeated_cancellable(&attr_no_io, &mut target_stream, scope, is_instance, target_origin, cancel_token, tracker);
            self.restore_io_redirect_state(saved);
            if target_base > 0 && io_expr != "_root._io" {
                let mut pending = res.fields.iter_mut().map(|f| (f, target_base)).collect::<Vec<_>>();
                while let Some((field, base)) = pending.pop() {
                    field.offset = field.offset.saturating_add(base);
                    for child in &mut field.children {
                        pending.push((child, base));
                    }
                }
            }
            return res;
        }

        let mut results = Vec::new();

        // Handle value instances (computed fields, no stream reading)
        if let Some(value_expr) = &attr.value {
            if let Some(cond) = &attr.condition {
                let _ = self.ensure_attr_condition_deps(attr, stream, scope, origin, cancel_token, tracker.as_deref_mut());
                let ctx = self.make_eval_ctx(stream);
                let cond_holds = if let Some(ref ast) = attr.compiled_condition {
                    ExprEvaluator::eval_ast_bool(ast, &ctx)
                } else {
                    ExprEvaluator::eval_bool(cond, &ctx)
                };
                if !cond_holds {
                    return AttrRepeatedOutcome {
                        fields: results,
                        skipped_by_condition: true,
                        aborted: false,
                    };
                }
            }
            let _ = self.ensure_expr_deps(
                value_expr,
                attr.compiled_value.as_ref(),
                stream,
                scope,
                origin,
                cancel_token,
                tracker.as_deref_mut(),
            );
            let ctx = self.make_eval_ctx(stream);
            let rich_val = if let Some(ref ast) = attr.compiled_value {
                ExprEvaluator::eval_ast_rich(ast, &ctx)
            } else {
                ExprEvaluator::evaluate_rich(value_expr, &ctx)
            };
            let field_id = attr.id.clone().unwrap_or_else(|| format!("value_{}", self.field_count));
            let full_id = if self.id_stack.is_empty() {
                field_id.clone()
            } else {
                format!("{}.{}", self.id_stack.join("."), field_id)
            };
            self.record_expr_value(&full_id, &rich_val);
            if is_instance {
                let f_val = match rich_val {
                    crate::core::structure::expression::ExprValue::Int(v) => {
                        if v >= 0 {
                            FieldValue::U64(v as u64)
                        } else {
                            FieldValue::I64(v)
                        }
                    }
                    crate::core::structure::expression::ExprValue::UInt(v) => FieldValue::U64(v),
                    crate::core::structure::expression::ExprValue::Float(v) => FieldValue::F64(v),
                    crate::core::structure::expression::ExprValue::Str(s) => FieldValue::String(s),
                    crate::core::structure::expression::ExprValue::Bool(b) => FieldValue::Bool(b),
                    crate::core::structure::expression::ExprValue::Null => FieldValue::Bytes(Vec::new()),
                    crate::core::structure::expression::ExprValue::StructRef(_) | crate::core::structure::expression::ExprValue::IoRef(_) => FieldValue::Struct,
                    crate::core::structure::expression::ExprValue::Bytes(b) => FieldValue::Bytes(b),
                    crate::core::structure::expression::ExprValue::Array(ref arr) => {
                        if let Some(b) = rich_val.as_bytes() {
                            FieldValue::Bytes(b)
                        } else {
                            FieldValue::U64(arr.len() as u64)
                        }
                    }
                };
                let effective_enum = attr.enum_ref.clone().or_else(|| {
                    let ast = attr.compiled_value.clone().or_else(|| ExprAST::compile(value_expr))?;
                    let silent_ctx = self.make_eval_ctx_silent(stream);
                    ast.infer_enum_ref(&silent_ctx)
                });
                if let Some(ref ename) = effective_enum {
                    self.string_context.insert(format!("__enum_type__:{full_id}"), ename.clone());
                }
                let enum_label = effective_enum
                    .as_deref()
                    .and_then(|ename| self.resolve_enum_label_by_name(ename, &f_val, scope));
                let color = palette::color(self.color_index);
                self.color_index += 1;
                self.field_count += 1;
                let field = ParsedField {
                    id: field_id,
                    field_type: "value".to_string(),
                    offset: stream.pos() as usize,
                    size: 0,
                    value: f_val,
                    color,
                    description: attr.doc.clone(),
                    children: Vec::new(),
                    enum_label,
                    is_instance: true,
                };
                results.push(field);
            }
            return AttrRepeatedOutcome {
                fields: results,
                skipped_by_condition: false,
                aborted: false,
            };
        }

        if let Some(repeat) = &attr.repeat {
            let cond_uses_index = attr.condition.as_deref().is_some_and(|c| expr_uses_ident(c, "_index"));
            // Check attribute condition once before starting repetition if it does not depend on _index
            if let Some(cond) = &attr.condition
                && !cond_uses_index
            {
                let _ = self.ensure_attr_condition_deps(attr, stream, scope, origin, cancel_token, tracker.as_deref_mut());
                let ctx = self.make_eval_ctx(stream);
                let cond_holds = if let Some(ref ast) = attr.compiled_condition {
                    ExprEvaluator::eval_ast_bool(ast, &ctx)
                } else {
                    ExprEvaluator::eval_bool(cond, &ctx)
                };
                if !cond_holds {
                    return AttrRepeatedOutcome {
                        fields: results,
                        skipped_by_condition: true,
                        aborted: false,
                    };
                }
            }

            // When `pos` does not depend on `_index` or `_`, seek once for the repetition block and
            // restore the original position afterwards so sequential reads advance and terminate.
            let pos_uses_index = matches!(
                &attr.pos,
                Some(KsyValue::Expr(expr)) if expr_uses_ident(expr, "_index") || expr_uses_ident(expr, "_")
            );
            let mut adjusted_attr = None;
            let mut saved_pos_before_repeat = None;
            if attr.pos.is_some() && !pos_uses_index {
                if let Some(KsyValue::Expr(ref pos_expr)) = attr.pos {
                    let _ = self.ensure_expr_deps(
                        pos_expr,
                        attr.compiled_pos.as_ref(),
                        stream,
                        scope,
                        origin,
                        cancel_token,
                        tracker.as_deref_mut(),
                    );
                }
                if let Some(target_pos) = self.resolve_pos(attr, stream) {
                    saved_pos_before_repeat = Some(stream.pos());
                    stream.set_pos(u64::try_from(target_pos).unwrap_or(u64::MAX));
                    let mut cloned = attr.clone();
                    cloned.pos = None;
                    cloned.compiled_pos = None;
                    adjusted_attr = Some(cloned);
                }
            }
            if attr.condition.is_some() && !cond_uses_index {
                let cloned = adjusted_attr.get_or_insert_with(|| attr.clone());
                cloned.condition = None;
                cloned.compiled_condition = None;
            }
            let loop_attr = adjusted_attr.as_ref().unwrap_or(attr);
            let stream_len = stream.size() as usize;
            let mut array_stats = ArrayRunningMinMax::Uninit;

            self.update_array_metadata(loop_attr, &results, &mut array_stats);
            let mut aborted = false;

            match repeat.as_str() {
                "expr" => {
                    if let Some(expr) = &loop_attr.repeat_expr {
                        let _ = self.ensure_expr_deps(
                            expr,
                            loop_attr.compiled_repeat_expr.as_ref(),
                            stream,
                            scope,
                            origin,
                            cancel_token,
                            tracker.as_deref_mut(),
                        );
                        let count = if let Some(ref ast) = loop_attr.compiled_repeat_expr {
                            self.resolve_count_ast(ast, stream)
                        } else {
                            self.resolve_count(expr, stream)
                        };
                        let mut prev_zero_pos: Option<usize> = None;
                        for i in 0..count {
                            if is_cancelled(cancel_token) {
                                break;
                            }
                            self.set_repeat_index(i);
                            let bit_pos_before = stream.bit_pos();
                            match self.parse_attr_once(loop_attr, Some(i), stream, scope, is_instance, origin, cancel_token, tracker.as_deref_mut()) {
                                AttrOnceOutcome::Parsed(field) => {
                                    let field_offset = field.offset;
                                    let field_size = field.size;
                                    if let Some(t) = tracker.as_mut() {
                                        if origin.emit_root_fields {
                                            t.record_root_field(&field);
                                        }
                                        if !is_cancelled(cancel_token) {
                                            t.maybe_notify(origin.resolve_offset(stream.pos()));
                                        }
                                    }
                                    results.push(field);
                                    self.update_array_metadata(loop_attr, &results, &mut array_stats);
                                    if loop_attr.pos.is_none() {
                                        if stream.bit_pos() <= bit_pos_before && i >= 1024 {
                                            break;
                                        }
                                    } else if field_size == 0 && (field_offset >= stream_len || prev_zero_pos == Some(field_offset)) {
                                        break;
                                    } else if field_size == 0 {
                                        prev_zero_pos = Some(field_offset);
                                    } else {
                                        prev_zero_pos = None;
                                    }
                                }
                                AttrOnceOutcome::Partial(field) => {
                                    if let Some(t) = tracker.as_mut() {
                                        if origin.emit_root_fields {
                                            t.record_root_field(&field);
                                        }
                                        if !is_cancelled(cancel_token) {
                                            t.maybe_notify(origin.resolve_offset(stream.pos()));
                                        }
                                    }
                                    results.push(field);
                                    self.update_array_metadata(loop_attr, &results, &mut array_stats);
                                    aborted = true;
                                    break;
                                }
                                AttrOnceOutcome::SkippedByCondition => {
                                    if cond_uses_index {
                                        continue;
                                    }
                                    break;
                                }
                                AttrOnceOutcome::Failed => {
                                    aborted = true;
                                    break;
                                }
                            }
                        }
                    }
                }
                "eos" => {
                    let mut i = 0;
                    let mut max_end: Option<usize> = None;
                    while !stream.is_eof() {
                        if is_cancelled(cancel_token) {
                            break;
                        }
                        self.set_repeat_index(i);
                        let bit_pos_before = stream.bit_pos();
                        match self.parse_attr_once(loop_attr, Some(i), stream, scope, is_instance, origin, cancel_token, tracker.as_deref_mut()) {
                            AttrOnceOutcome::Parsed(field) => {
                                let span_end = field.offset.saturating_add(field.size);
                                if loop_attr.pos.is_some() && max_end.is_some_and(|me| span_end <= me) {
                                    break;
                                }
                                if let Some(t) = tracker.as_mut() {
                                    if origin.emit_root_fields {
                                        t.record_root_field(&field);
                                    }
                                    if !is_cancelled(cancel_token) {
                                        t.maybe_notify(origin.resolve_offset(stream.pos()));
                                    }
                                }
                                results.push(field);
                                self.update_array_metadata(loop_attr, &results, &mut array_stats);
                                if loop_attr.pos.is_none() {
                                    if stream.bit_pos() <= bit_pos_before {
                                        break;
                                    }
                                } else if span_end >= stream_len {
                                    break;
                                } else {
                                    max_end = Some(max_end.map_or(span_end, |me| me.max(span_end)));
                                }
                            }
                            AttrOnceOutcome::Partial(field) => {
                                if let Some(t) = tracker.as_mut() {
                                    if origin.emit_root_fields {
                                        t.record_root_field(&field);
                                    }
                                    if !is_cancelled(cancel_token) {
                                        t.maybe_notify(origin.resolve_offset(stream.pos()));
                                    }
                                }
                                results.push(field);
                                self.update_array_metadata(loop_attr, &results, &mut array_stats);
                                aborted = true;
                                break;
                            }
                            AttrOnceOutcome::SkippedByCondition | AttrOnceOutcome::Failed => break,
                        }
                        i += 1;
                    }
                }
                "until" => {
                    if let Some(until) = &loop_attr.repeat_until {
                        let mut i = 0;
                        let mut max_end: Option<usize> = None;
                        let mut visited_spans: Option<std::collections::HashSet<(usize, usize)>> = None;
                        while !stream.is_eof() {
                            if is_cancelled(cancel_token) {
                                break;
                            }
                            self.set_repeat_index(i);
                            let bit_pos_before = stream.bit_pos();
                            match self.parse_attr_once(loop_attr, Some(i), stream, scope, is_instance, origin, cancel_token, tracker.as_deref_mut()) {
                                AttrOnceOutcome::Parsed(field) => {
                                    let span = (field.offset, field.size);
                                    let span_end = field.offset.saturating_add(field.size);
                                    if loop_attr.pos.is_some() {
                                        if max_end.is_some_and(|me| span_end <= me) {
                                            let seen = visited_spans.get_or_insert_with(|| results.iter().map(|f| (f.offset, f.size)).collect());
                                            if !seen.insert(span) {
                                                break;
                                            }
                                        } else if let Some(seen) = visited_spans.as_mut()
                                            && !seen.insert(span)
                                        {
                                            break;
                                        }
                                    }
                                    self.record_field_value("_", &field.value);
                                    self.record_children_values("_", &field.children);
                                    if !self.id_stack.is_empty() {
                                        let full_underscore = format!("{}._", self.id_stack.join("."));
                                        self.record_field_value(&full_underscore, &field.value);
                                        self.record_children_values(&full_underscore, &field.children);
                                    }
                                    if let Some(t) = tracker.as_mut() {
                                        if origin.emit_root_fields {
                                            t.record_root_field(&field);
                                        }
                                        if !is_cancelled(cancel_token) {
                                            t.maybe_notify(origin.resolve_offset(stream.pos()));
                                        }
                                    }
                                    results.push(field);
                                    self.update_array_metadata(loop_attr, &results, &mut array_stats);
                                    if is_cancelled(cancel_token) {
                                        break;
                                    }
                                    let _ = self.ensure_expr_deps(
                                        until,
                                        loop_attr.compiled_repeat_until.as_ref(),
                                        stream,
                                        scope,
                                        origin,
                                        cancel_token,
                                        tracker.as_deref_mut(),
                                    );
                                    let ctx = self.make_eval_ctx(stream);
                                    let until_holds = if let Some(ref ast) = loop_attr.compiled_repeat_until {
                                        ExprEvaluator::eval_ast_bool(ast, &ctx)
                                    } else {
                                        ExprEvaluator::eval_bool(until, &ctx)
                                    };
                                    if until_holds {
                                        break;
                                    }
                                    if loop_attr.pos.is_none() {
                                        if stream.bit_pos() <= bit_pos_before {
                                            break;
                                        }
                                    } else {
                                        if span.1 == 0 && span.0 >= stream_len {
                                            break;
                                        }
                                        max_end = Some(max_end.map_or(span_end, |me| me.max(span_end)));
                                    }
                                }
                                AttrOnceOutcome::Partial(field) => {
                                    if let Some(t) = tracker.as_mut() {
                                        if origin.emit_root_fields {
                                            t.record_root_field(&field);
                                        }
                                        if !is_cancelled(cancel_token) {
                                            t.maybe_notify(origin.resolve_offset(stream.pos()));
                                        }
                                    }
                                    results.push(field);
                                    self.update_array_metadata(loop_attr, &results, &mut array_stats);
                                    aborted = true;
                                    break;
                                }
                                AttrOnceOutcome::SkippedByCondition | AttrOnceOutcome::Failed => break,
                            }
                            i += 1;
                        }
                    }
                }
                _ => {}
            }

            if let Some(old_pos) = saved_pos_before_repeat {
                stream.set_pos(old_pos);
            }
            return AttrRepeatedOutcome {
                fields: results,
                skipped_by_condition: false,
                aborted,
            };
        }

        match self.parse_attr_once(attr, None, stream, scope, is_instance, origin, cancel_token, tracker.as_deref_mut()) {
            AttrOnceOutcome::Parsed(field) => {
                if let Some(t) = tracker.as_mut() {
                    if origin.emit_root_fields {
                        t.record_root_field(&field);
                    }
                    if !is_cancelled(cancel_token) {
                        t.maybe_notify(origin.resolve_offset(stream.pos()));
                    }
                }
                results.push(field);
                AttrRepeatedOutcome {
                    fields: results,
                    skipped_by_condition: false,
                    aborted: false,
                }
            }
            AttrOnceOutcome::Partial(field) => {
                if let Some(t) = tracker.as_mut() {
                    if origin.emit_root_fields {
                        t.record_root_field(&field);
                    }
                    if !is_cancelled(cancel_token) {
                        t.maybe_notify(origin.resolve_offset(stream.pos()));
                    }
                }
                results.push(field);
                AttrRepeatedOutcome {
                    fields: results,
                    skipped_by_condition: false,
                    aborted: true,
                }
            }
            AttrOnceOutcome::SkippedByCondition => AttrRepeatedOutcome {
                fields: results,
                skipped_by_condition: true,
                aborted: false,
            },
            AttrOnceOutcome::Failed => AttrRepeatedOutcome {
                fields: results,
                skipped_by_condition: false,
                aborted: true,
            },
        }
    }

    fn set_repeat_index(&mut self, index: usize) {
        self.context.insert("_index".to_string(), index as i64);
        if !self.id_stack.is_empty() {
            self.context.insert(format!("{}._index", self.id_stack.join(".")), index as i64);
        }
    }

    fn match_switch_case(
        &self,
        switch_val: &crate::core::structure::expression::ExprValue,
        cases: &HashMap<String, String>,
        stream: &KaitaiStream,
    ) -> Option<String> {
        let switch_str = switch_val.to_string_val();
        let switch_int = switch_val.to_i64();

        if let Some(chosen) = cases
            .get(&switch_str)
            .or_else(|| cases.get(&format!("\"{}\"", switch_str)))
            .or_else(|| cases.get(&format!("'{}'", switch_str)))
            .or_else(|| {
                if matches!(
                    switch_val,
                    crate::core::structure::expression::ExprValue::Int(_)
                        | crate::core::structure::expression::ExprValue::UInt(_)
                        | crate::core::structure::expression::ExprValue::Bool(_)
                ) {
                    if let crate::core::structure::expression::ExprValue::UInt(u) = switch_val {
                        cases.get(&u.to_string()).or_else(|| cases.get(&switch_int.to_string()))
                    } else {
                        cases.get(&switch_int.to_string())
                    }
                } else {
                    None
                }
            })
        {
            return Some(chosen.clone());
        }

        let silent_ctx = self.make_eval_ctx_silent(stream);
        for (k, v) in cases {
            if k == "_" {
                continue;
            }
            let case_val = ExprEvaluator::evaluate_rich(k, &silent_ctx);
            let matched = match (switch_val, &case_val) {
                (crate::core::structure::expression::ExprValue::Int(a), crate::core::structure::expression::ExprValue::Int(b)) => a == b,
                (
                    crate::core::structure::expression::ExprValue::UInt(_) | crate::core::structure::expression::ExprValue::Int(_),
                    crate::core::structure::expression::ExprValue::UInt(_) | crate::core::structure::expression::ExprValue::Int(_),
                ) => switch_val.to_i128() == case_val.to_i128(),
                (crate::core::structure::expression::ExprValue::Bool(a), crate::core::structure::expression::ExprValue::Bool(b)) => a == b,
                (crate::core::structure::expression::ExprValue::Str(a), crate::core::structure::expression::ExprValue::Str(b)) => a == b,
                (crate::core::structure::expression::ExprValue::Bytes(a), _) => case_val.as_bytes().is_some_and(|b| a == &b),
                (_, crate::core::structure::expression::ExprValue::Bytes(b)) => switch_val.as_bytes().is_some_and(|a| &a == b),
                (crate::core::structure::expression::ExprValue::Array(a), crate::core::structure::expression::ExprValue::Array(b)) => a == b,
                _ => false,
            };
            if matched {
                return Some(v.clone());
            }
        }

        cases.get("_").cloned()
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_attr_once(
        &mut self,
        attr: &KsyAttr,
        index: Option<usize>,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        is_instance: bool,
        progress_origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut tracker: Option<&mut ProgressTracker<'_>>,
    ) -> AttrOnceOutcome {
        if is_cancelled(cancel_token) || self.check_recursion_limit(stream) {
            return AttrOnceOutcome::Failed;
        }

        // Redirect io: <expr> (evaluating condition, pos, and size in the caller's stream context first)
        if let Some(io_expr) = attr.io.clone() {
            if let Some(cond) = &attr.condition {
                let _ = self.ensure_attr_condition_deps(attr, stream, scope, progress_origin, cancel_token, tracker.as_deref_mut());
                let ctx = self.make_eval_ctx(stream);
                let cond_holds = if let Some(ref ast) = attr.compiled_condition {
                    ExprEvaluator::eval_ast_bool(ast, &ctx)
                } else {
                    ExprEvaluator::eval_bool(cond, &ctx)
                };
                if !cond_holds {
                    if index.is_none()
                        && let Some(ref raw_id) = attr.id
                    {
                        let full_id = if self.id_stack.is_empty() {
                            raw_id.clone()
                        } else {
                            format!("{}.{raw_id}", self.id_stack.join("."))
                        };
                        if !self.has_field_key("", &full_id) {
                            self.context.insert(format!("__null__:{full_id}"), 1);
                        }
                    }
                    return AttrOnceOutcome::SkippedByCondition;
                }
            }

            let resolved_pos = if attr.pos.is_some() {
                if let Some(KsyValue::Expr(ref pos_expr)) = attr.pos {
                    let _ = self.ensure_expr_deps(
                        pos_expr,
                        attr.compiled_pos.as_ref(),
                        stream,
                        scope,
                        progress_origin,
                        cancel_token,
                        tracker.as_deref_mut(),
                    );
                }
                let Some(p) = self.resolve_pos(attr, stream) else {
                    return AttrOnceOutcome::Failed;
                };
                Some(p)
            } else {
                None
            };

            let _ = self.ensure_attr_body_deps(attr, stream, scope, progress_origin, cancel_token, tracker.as_deref_mut());

            let resolved_size = if attr.size.is_some() && !attr.size_eos {
                self.resolve_size_attr(attr, stream)
            } else {
                None
            };

            let Some((target_owner, target_buf_opt, target_base)) = self.resolve_io_expr(&io_expr, stream) else {
                return AttrOnceOutcome::Failed;
            };
            let mut target_stream = if let Some(ref arc) = target_buf_opt {
                KaitaiStream::new_with_root(arc, stream.root_data())
            } else {
                KaitaiStream::new(stream.root_data())
            };
            let saved = self.save_io_redirect_state(&target_owner);
            self.sync_active_io_states(stream);
            self.stream_size = target_stream.size() as usize;
            self.active_io_prefixes = vec![target_owner.clone()];
            self.record_io_state(&target_owner, &target_stream);

            let mut attr_no_io = attr.clone();
            attr_no_io.io = None;
            attr_no_io.condition = None;
            attr_no_io.compiled_condition = None;
            if let Some(p) = resolved_pos {
                attr_no_io.pos = Some(KsyValue::Int(p));
                attr_no_io.compiled_pos = None;
            }
            if let Some(sz) = resolved_size {
                attr_no_io.size = Some(KsyValue::Int(sz));
                attr_no_io.compiled_size = None;
            }
            let target_origin = ProgressOrigin {
                abs_base: target_base,
                abs_limit: None,
                emit_root_fields: progress_origin.emit_root_fields && target_owner == "_root",
            };
            let res = self.parse_attr_once(&attr_no_io, index, &mut target_stream, scope, is_instance, target_origin, cancel_token, tracker);
            self.restore_io_redirect_state(saved);
            let (mut field, is_partial) = match res {
                AttrOnceOutcome::Parsed(field) => (field, false),
                AttrOnceOutcome::Partial(field) => (field, true),
                other => return other,
            };
            if target_base > 0 && io_expr != "_root._io" {
                let mut pending = vec![(&mut field, target_base)];
                while let Some((f, base)) = pending.pop() {
                    f.offset = f.offset.saturating_add(base);
                    for child in &mut f.children {
                        pending.push((child, base));
                    }
                }
            }
            return if is_partial {
                AttrOnceOutcome::Partial(field)
            } else {
                AttrOnceOutcome::Parsed(field)
            };
        }

        // Condition check
        if let Some(cond) = &attr.condition {
            let _ = self.ensure_attr_condition_deps(attr, stream, scope, progress_origin, cancel_token, tracker.as_deref_mut());
            let ctx = self.make_eval_ctx(stream);
            let cond_holds = if let Some(ref ast) = attr.compiled_condition {
                ExprEvaluator::eval_ast_bool(ast, &ctx)
            } else {
                ExprEvaluator::eval_bool(cond, &ctx)
            };
            if !cond_holds {
                if index.is_none()
                    && let Some(ref raw_id) = attr.id
                {
                    let full_id = if self.id_stack.is_empty() {
                        raw_id.clone()
                    } else {
                        format!("{}.{raw_id}", self.id_stack.join("."))
                    };
                    if !self.context.contains_key(&full_id)
                        && !self.string_context.contains_key(&full_id)
                        && !self.byte_arrays.contains_key(&full_id)
                        && !self.array_values.contains_key(&full_id)
                    {
                        self.context.insert(format!("__null__:{full_id}"), 1);
                    }
                }
                return AttrOnceOutcome::SkippedByCondition;
            }
        }

        let old_pos = if attr.pos.is_some() {
            if let Some(KsyValue::Expr(ref pos_expr)) = attr.pos {
                let _ = self.ensure_expr_deps(
                    pos_expr,
                    attr.compiled_pos.as_ref(),
                    stream,
                    scope,
                    progress_origin,
                    cancel_token,
                    tracker.as_deref_mut(),
                );
            }
            let Some(target_pos) = self.resolve_pos(attr, stream) else {
                return AttrOnceOutcome::Failed;
            };
            let prev = stream.pos();
            stream.set_pos(u64::try_from(target_pos).unwrap_or(u64::MAX));
            Some(prev)
        } else {
            None
        };
        let mut start_offset = stream.pos() as usize;
        let mut switch_null = false;

        let _ = self.ensure_attr_body_deps(attr, stream, scope, progress_origin, cancel_token, tracker.as_deref_mut());

        let parsed = (|| -> Option<(ParsedField, bool)> {
            let is_little = self.global_endian == "le";
            let mut size = self.resolve_size_attr(attr, stream);

            // size-eos: read remaining bytes
            if attr.size_eos {
                size = None;
            }

            // Contents-based size
            if !attr.size_eos
                && (size.is_none() || size == Some(0))
                && let Some(expected_contents) = &attr.contents
            {
                if let Some(arr) = expected_contents.as_sequence() {
                    let mut sum = 0;
                    for v in arr {
                        if let Some(s) = v.as_str() {
                            sum += s.len();
                        } else {
                            sum += 1;
                        }
                    }
                    size = Some(sum);
                } else if let Some(s) = expected_contents.as_str() {
                    size = Some(s.len());
                }
            }
            let computed_size = size.unwrap_or(0);

            // Resolve type and type arguments
            let mut is_switch = false;
            let (raw_type_str, type_args) = attr
                .attr_type
                .as_ref()
                .and_then(|v| {
                    if let Some(s) = type_as_str(v) {
                        let (tname, args) = parse_type_with_args(&s);
                        Some((tname, args))
                    } else if let Some((ref switch_on, ref cases)) = attr.compiled_switch {
                        is_switch = true;
                        let ctx = self.make_eval_ctx(stream);
                        let switch_val = ExprEvaluator::evaluate_rich(switch_on, &ctx);
                        let chosen = self.match_switch_case(&switch_val, cases, stream);
                        chosen.map(|s| parse_type_with_args(&s))
                    } else if let Some((switch_on, cases)) = type_as_switch(v) {
                        is_switch = true;
                        let ctx = self.make_eval_ctx(stream);
                        let switch_val = ExprEvaluator::evaluate_rich(&switch_on, &ctx);
                        let chosen = self.match_switch_case(&switch_val, &cases, stream);
                        chosen.map(|s| parse_type_with_args(&s))
                    } else {
                        None
                    }
                })
                .unzip();

            let resolved_type = raw_type_str;
            let type_args = type_args.unwrap_or_default();
            if resolved_type.as_deref().is_some_and(is_bitfield_type) {
                start_offset = stream.current_bit_byte_offset();
            }

            if resolved_type.is_none() && is_switch && attr.size.is_none() && !attr.size_eos && attr.contents.is_none() && Self::attr_terminator(attr).is_none()
            {
                if let Some(p) = old_pos {
                    stream.set_pos(p);
                }
                if let Some(ref raw_id) = attr.id {
                    let fid = if let Some(i) = index { format!("{raw_id}[{i}]") } else { raw_id.clone() };
                    if self.id_stack.is_empty() {
                        self.context.insert(format!("__null__:{fid}"), 1);
                        if index.is_some() {
                            self.context.insert(format!("__null__:{raw_id}"), 1);
                        }
                    } else {
                        let stack_prefix = self.id_stack.join(".");
                        self.context.insert(format!("__null__:{stack_prefix}.{fid}"), 1);
                        if index.is_some() {
                            self.context.insert(format!("__null__:{stack_prefix}.{raw_id}"), 1);
                        }
                    }
                }
                switch_null = true;
                return None;
            }

            let typed_result = if let Some(type_str) = &resolved_type {
                self.parse_typed_value(
                    type_str,
                    &type_args,
                    index,
                    is_little,
                    computed_size,
                    attr,
                    start_offset,
                    old_pos,
                    stream,
                    scope,
                    progress_origin,
                    cancel_token,
                    tracker,
                )
            } else if attr.size.is_some() || attr.size_eos || attr.contents.is_some() {
                let read_size = if attr.size_eos { self.remaining_bytes(stream) } else { computed_size };
                match stream.read_bytes(read_size) {
                    Some(buf) => {
                        let processed = Self::process_fixed_bytes(&buf, Self::attr_terminator(attr), Self::attr_pad_right(attr), attr.include).to_vec();
                        Some((FieldValue::Bytes(processed), read_size, Vec::new(), false))
                    }
                    None => {
                        self.record_eof_error(stream);
                        None
                    }
                }
            } else if let Some(term) = Self::attr_terminator(attr) {
                let pos_before = stream.pos() as usize;
                match stream.read_bytes_term(term, attr.include, attr.consume, attr.eos_error) {
                    Some(buf) => {
                        let sz = (stream.pos() as usize).saturating_sub(pos_before).max(buf.len());
                        let processed = Self::process_fixed_bytes(&buf, None, Self::attr_pad_right(attr), attr.include).to_vec();
                        Some((FieldValue::Bytes(processed), sz, Vec::new(), false))
                    }
                    None => {
                        self.record_eof_error(stream);
                        None
                    }
                }
            } else {
                Some((FieldValue::Bytes(Vec::new()), 0, Vec::new(), false))
            };

            // Restore position if we jumped
            if let Some(p) = old_pos {
                stream.set_pos(p);
            }

            let (mut value, final_size, children, aborted) = typed_result?;

            // Apply process transformation if present (for raw bytes; custom types apply process before parsing their substream)
            if let Some(process_val) = &attr.process
                && let FieldValue::Bytes(ref bytes) = value
                && let Some(processed) = self.apply_process(process_val, bytes, stream)
            {
                value = FieldValue::Bytes(processed);
            }

            // Contents validation
            if let Some(expected) = &attr.contents
                && !self.validate_contents(expected, &value, stream)
            {
                return None;
            }

            // Value validation
            if let Some(valid_rule) = &attr.valid
                && !self.validate_value(valid_rule, &value, attr, scope, stream)
            {
                return None;
            }

            // Context update
            let field_id = if let Some(ref raw_id) = attr.id {
                let fid = if let Some(i) = index { format!("{}[{}]", raw_id, i) } else { raw_id.clone() };
                if self.id_stack.is_empty() {
                    self.record_field_value(&fid, &value);
                    self.context.insert(format!("{fid}._sizeof"), final_size as i64);
                    self.record_children_values(&fid, &children);
                    if index.is_some() {
                        self.record_field_value(raw_id, &value);
                        if value == FieldValue::Struct {
                            self.string_context.remove(&format!("__struct__:{raw_id}"));
                        }
                        self.context.insert(format!("{raw_id}._sizeof"), final_size as i64);
                        self.record_children_values(raw_id, &children);
                    }
                } else {
                    let stack_prefix = self.id_stack.join(".");
                    let full_id = format!("{}.{}", stack_prefix, fid);
                    let unindexed_id = format!("{}.{}", stack_prefix, raw_id);

                    self.record_field_value(&full_id, &value);
                    self.context.insert(format!("{full_id}._sizeof"), final_size as i64);
                    self.record_children_values(&full_id, &children);

                    if index.is_some() {
                        self.record_field_value(&unindexed_id, &value);
                        if value == FieldValue::Struct {
                            self.string_context.remove(&format!("__struct__:{unindexed_id}"));
                        }
                        self.context.insert(format!("{unindexed_id}._sizeof"), final_size as i64);
                        self.record_children_values(&unindexed_id, &children);
                    }
                }
                fid
            } else if let Some(i) = index {
                format!("unnamed_{}[{}]", self.field_count, i)
            } else {
                format!("unnamed_{}", self.field_count)
            };

            // Enum label
            if let Some(ref ename) = attr.enum_ref
                && let Some(ref raw_id) = attr.id
            {
                let fid = if let Some(i) = index { format!("{raw_id}[{i}]") } else { raw_id.clone() };
                if self.id_stack.is_empty() {
                    self.string_context.insert(format!("__enum_type__:{fid}"), ename.clone());
                    if index.is_some() {
                        self.string_context.insert(format!("__enum_type__:{raw_id}"), ename.clone());
                    }
                } else {
                    let stack_prefix = self.id_stack.join(".");
                    self.string_context.insert(format!("__enum_type__:{stack_prefix}.{fid}"), ename.clone());
                    if index.is_some() {
                        self.string_context.insert(format!("__enum_type__:{stack_prefix}.{raw_id}"), ename.clone());
                    }
                }
            }
            let enum_label = self.resolve_enum_label(attr, &value, scope);

            let color = palette::color(self.color_index);
            self.color_index += 1;
            self.field_count += 1;

            let type_name = resolved_type.unwrap_or_else(|| "bytes".to_string());
            Some((
                ParsedField {
                    id: field_id,
                    field_type: type_name,
                    offset: start_offset,
                    size: final_size,
                    value,
                    color,
                    description: attr.doc.clone(),
                    children,
                    enum_label,
                    is_instance,
                },
                aborted,
            ))
        })();

        match parsed {
            Some((field, true)) => AttrOnceOutcome::Partial(field),
            Some((field, false)) => AttrOnceOutcome::Parsed(field),
            None if switch_null => AttrOnceOutcome::SkippedByCondition,
            None => AttrOnceOutcome::Failed,
        }
    }

    fn process_fixed_bytes(buf: &[u8], term: Option<u8>, pad: Option<u8>, include: bool) -> &[u8] {
        let mut slice = buf;
        if let Some(p) = pad
            && term != Some(p)
        {
            let mut end = slice.len();
            while end > 0 && slice[end - 1] == p {
                end -= 1;
            }
            slice = &slice[..end];
        }
        if let Some(t) = term
            && let Some(pos) = slice.iter().position(|&b| b == t)
        {
            let end = if include { pos + 1 } else { pos };
            slice = &slice[..end];
        }
        slice
    }

    fn process_fixed_bytes_multi<'b>(buf: &'b [u8], term: &[u8], pad: Option<u8>, include: bool) -> &'b [u8] {
        let mut slice = buf;
        if let Some(p) = pad
            && !(term.len() == 1 && term[0] == p)
        {
            let mut end = slice.len();
            while end > 0 && slice[end - 1] == p {
                end -= 1;
            }
            slice = &slice[..end];
        }
        let unit_size = term.len();
        if unit_size > 0
            && let Some(chunk_idx) = slice.chunks_exact(unit_size).position(|c| c == term)
        {
            let idx = chunk_idx * unit_size;
            let end = if include { idx + unit_size } else { idx };
            slice = &slice[..end];
        }
        slice
    }

    fn strz_terminator(&self, attr: &KsyAttr) -> Vec<u8> {
        if let Some(t) = Self::attr_terminator(attr) {
            return vec![t];
        }
        let enc = attr.encoding.as_deref().or(self.global_encoding.as_deref()).unwrap_or("");
        let norm = enc.trim().to_ascii_uppercase().replace('_', "-");
        match norm.as_str() {
            "UTF-16LE" | "UTF16LE" | "UTF16-LE" | "UTF-16-LE" | "CSUTF16LE" | "UCS-2LE" | "UCS2LE" | "UTF-16BE" | "UTF16BE" | "UTF16-BE" | "UTF-16-BE"
            | "CSUTF16BE" | "UCS-2BE" | "UCS2BE" => vec![0, 0],
            "UTF-32LE" | "UTF32LE" | "UTF32-LE" | "UTF-32-LE" | "CSUTF32LE" | "UTF-32BE" | "UTF32BE" | "UTF32-BE" | "UTF-32-BE" | "CSUTF32BE" => {
                vec![0, 0, 0, 0]
            }
            _ => vec![0],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_typed_value(
        &mut self,
        type_str: &str,
        type_args: &[String],
        index: Option<usize>,
        is_little: bool,
        size: usize,
        attr: &KsyAttr,
        start_offset: usize,
        old_pos: Option<u64>,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        progress_origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<(FieldValue, usize, Vec<ParsedField>, bool)> {
        let is_built_in = matches!(
            type_str,
            "u1" | "u2"
                | "u4"
                | "u8"
                | "s1"
                | "s2"
                | "s4"
                | "s8"
                | "u2le"
                | "u2be"
                | "u4le"
                | "u4be"
                | "u8le"
                | "u8be"
                | "s2le"
                | "s2be"
                | "s4le"
                | "s4be"
                | "s8le"
                | "s8be"
                | "f4"
                | "f8"
                | "f4le"
                | "f4be"
                | "f8le"
                | "f8be"
                | "str"
                | "strz"
        ) || is_bitfield_type(type_str);
        if !is_built_in {
            return self.parse_custom_type(
                type_str,
                type_args,
                index,
                attr,
                start_offset,
                old_pos,
                stream,
                scope,
                progress_origin,
                cancel_token,
                tracker,
            );
        }
        let built_in: Option<(FieldValue, usize, Vec<ParsedField>)> = (|| match type_str {
            "u1" => Some((FieldValue::U8(stream.read_u1()?), 1, Vec::new())),
            "u2" => {
                let v = if is_little { stream.read_u2le()? } else { stream.read_u2be()? };
                Some((FieldValue::U16(v), 2, Vec::new()))
            }
            "u4" => {
                let v = if is_little { stream.read_u4le()? } else { stream.read_u4be()? };
                Some((FieldValue::U32(v), 4, Vec::new()))
            }
            "u8" => {
                let v = if is_little { stream.read_u8le()? } else { stream.read_u8be()? };
                Some((FieldValue::U64(v), 8, Vec::new()))
            }
            "s1" => Some((FieldValue::I8(stream.read_s1()?), 1, Vec::new())),
            "s2" => {
                let v = if is_little { stream.read_s2le()? } else { stream.read_s2be()? };
                Some((FieldValue::I16(v), 2, Vec::new()))
            }
            "s4" => {
                let v = if is_little { stream.read_s4le()? } else { stream.read_s4be()? };
                Some((FieldValue::I32(v), 4, Vec::new()))
            }
            "s8" => {
                let v = if is_little { stream.read_s8le()? } else { stream.read_s8be()? };
                Some((FieldValue::I64(v), 8, Vec::new()))
            }
            // Explicit endian types
            "u2le" => Some((FieldValue::U16(stream.read_u2le()?), 2, Vec::new())),
            "u2be" => Some((FieldValue::U16(stream.read_u2be()?), 2, Vec::new())),
            "u4le" => Some((FieldValue::U32(stream.read_u4le()?), 4, Vec::new())),
            "u4be" => Some((FieldValue::U32(stream.read_u4be()?), 4, Vec::new())),
            "u8le" => Some((FieldValue::U64(stream.read_u8le()?), 8, Vec::new())),
            "u8be" => Some((FieldValue::U64(stream.read_u8be()?), 8, Vec::new())),
            "s2le" => Some((FieldValue::I16(stream.read_s2le()?), 2, Vec::new())),
            "s2be" => Some((FieldValue::I16(stream.read_s2be()?), 2, Vec::new())),
            "s4le" => Some((FieldValue::I32(stream.read_s4le()?), 4, Vec::new())),
            "s4be" => Some((FieldValue::I32(stream.read_s4be()?), 4, Vec::new())),
            "s8le" => Some((FieldValue::I64(stream.read_s8le()?), 8, Vec::new())),
            "s8be" => Some((FieldValue::I64(stream.read_s8be()?), 8, Vec::new())),
            // Float types
            "f4" => {
                let v = if is_little { stream.read_f4le()? } else { stream.read_f4be()? };
                Some((FieldValue::F32(v), 4, Vec::new()))
            }
            "f8" => {
                let v = if is_little { stream.read_f8le()? } else { stream.read_f8be()? };
                Some((FieldValue::F64(v), 8, Vec::new()))
            }
            "f4le" => Some((FieldValue::F32(stream.read_f4le()?), 4, Vec::new())),
            "f4be" => Some((FieldValue::F32(stream.read_f4be()?), 4, Vec::new())),
            "f8le" => Some((FieldValue::F64(stream.read_f8le()?), 8, Vec::new())),
            "f8be" => Some((FieldValue::F64(stream.read_f8be()?), 8, Vec::new())),
            // String types
            "str" => {
                if attr.size.is_some() || attr.size_eos {
                    let read_size = if attr.size_eos { self.remaining_bytes(stream) } else { size };
                    let buf = stream.read_bytes_slice(read_size)?;
                    let processed = Self::process_fixed_bytes(buf, Self::attr_terminator(attr), Self::attr_pad_right(attr), attr.include);
                    let s = self.decode_string(processed, attr, stream.pos() as usize);
                    Some((FieldValue::String(s), read_size, Vec::new()))
                } else if let Some(term) = Self::attr_terminator(attr) {
                    let pos_before = stream.pos() as usize;
                    let buf = stream.read_bytes_term(term, attr.include, attr.consume, attr.eos_error)?;
                    let read_sz = (stream.pos() as usize).saturating_sub(pos_before).max(buf.len());
                    let processed = Self::process_fixed_bytes(&buf, None, Self::attr_pad_right(attr), attr.include);
                    let s = self.decode_string(processed, attr, stream.pos() as usize);
                    Some((FieldValue::String(s), read_sz, Vec::new()))
                } else {
                    Some((FieldValue::String(String::new()), 0, Vec::new()))
                }
            }
            "strz" => {
                let term = self.strz_terminator(attr);
                if attr.size.is_some() || attr.size_eos {
                    let read_size = if attr.size_eos { self.remaining_bytes(stream) } else { size };
                    let buf = stream.read_bytes_slice(read_size)?;
                    let processed = Self::process_fixed_bytes_multi(buf, &term, Self::attr_pad_right(attr), attr.include);
                    let s = self.decode_string(processed, attr, stream.pos() as usize);
                    Some((FieldValue::String(s), read_size, Vec::new()))
                } else {
                    let pos_before = stream.pos() as usize;
                    let buf = if term.len() == 1 {
                        stream.read_bytes_term(term[0], attr.include, attr.consume, attr.eos_error)?
                    } else {
                        stream.read_bytes_term_multi_aligned(&term, attr.include, attr.consume, attr.eos_error)?
                    };
                    let sz = (stream.pos() as usize).saturating_sub(pos_before).max(buf.len());
                    let processed = Self::process_fixed_bytes(&buf, None, Self::attr_pad_right(attr), attr.include);
                    let s = self.decode_string(processed, attr, stream.pos() as usize);
                    Some((FieldValue::String(s), sz, Vec::new()))
                }
            }
            // Bit fields (supporting bN, bNle, bNbe)
            t if is_bitfield_type(t) => {
                let (bits_str, is_le) = if t.ends_with("le") {
                    (&t[1..t.len() - 2], true)
                } else if t.ends_with("be") {
                    (&t[1..t.len() - 2], false)
                } else {
                    (&t[1..], self.global_bit_endian == "le")
                };
                if let Ok(bits) = bits_str.parse::<usize>() {
                    let bit_start = stream.current_bit_byte_offset();
                    let val = if is_le {
                        stream.read_bits_int_le(bits)?
                    } else {
                        stream.read_bits_int_be(bits)?
                    };
                    let bit_end = (stream.pos() as usize).saturating_sub(stream.bits_left() / 8);
                    let bytes_needed = if bits == 0 { 0 } else { bit_end.saturating_sub(bit_start).max(1) };
                    let field_val = if bits == 1 && attr.enum_ref.is_none() {
                        FieldValue::Bool(val != 0)
                    } else {
                        FieldValue::U64(val)
                    };
                    Some((field_val, bytes_needed, Vec::new()))
                } else {
                    None
                }
            }
            _ => None,
        })();
        if built_in.is_none() {
            self.record_eof_error(stream);
        }
        built_in.map(|(v, s, c)| (v, s, c, false))
    }

    fn decode_string(&self, buf: &[u8], attr: &KsyAttr, offset: usize) -> String {
        if let Some(encoding_str) = attr.encoding.as_ref().or(self.global_encoding.as_ref()) {
            match crate::core::structure::expression::try_decode_bytes(buf, encoding_str) {
                Ok(s) => s,
                Err(unknown_encoding) => {
                    self.errors.borrow_mut().push(ParseError::new(
                        crate::core::structure::types::ParseErrorKind::UnknownEncoding(unknown_encoding),
                        offset,
                    ));
                    String::from_utf8_lossy(buf).into_owned()
                }
            }
        } else if let Ok(s) = std::str::from_utf8(buf) {
            s.to_string()
        } else {
            String::from_utf8_lossy(buf).into_owned()
        }
    }

    fn rotate_bits(data: &[u8], amount: i64, left: bool) -> Option<Vec<u8>> {
        let shift = (amount.unsigned_abs() % 8) as u32;
        let effective_left = if amount >= 0 { left } else { !left };
        if effective_left {
            process::rotate_left(data, shift, 1).ok()
        } else {
            process::rotate_right(data, shift, 1).ok()
        }
    }

    fn apply_process(&self, process_val: &serde_yaml::Value, data: &[u8], stream: &KaitaiStream) -> Option<Vec<u8>> {
        if let Some(s) = process_val.as_str() {
            let s = s.trim();
            if s == "zlib" {
                return process::zlib_decompress(data);
            }

            if s.starts_with("xor(") && s.ends_with(')') {
                let expr = &s[4..s.len() - 1];
                let ctx = self.make_eval_ctx(stream);
                let val = ExprEvaluator::evaluate_rich(expr, &ctx);
                if let Some(key_bytes) = val.as_bytes() {
                    if key_bytes.is_empty() {
                        return Some(data.to_vec());
                    }
                    return Some(process::xor_many(data, &key_bytes));
                }
                return Some(process::xor_one(data, val.to_i64() as u8));
            }

            if s.starts_with("rol(") && s.ends_with(')') {
                let expr = &s[4..s.len() - 1];
                let ctx = self.make_eval_ctx(stream);
                let val = ExprEvaluator::eval_i64(expr, &ctx);
                return Self::rotate_bits(data, val, true);
            }

            if s.starts_with("ror(") && s.ends_with(')') {
                let expr = &s[4..s.len() - 1];
                let ctx = self.make_eval_ctx(stream);
                let val = ExprEvaluator::eval_i64(expr, &ctx);
                return Self::rotate_bits(data, val, false);
            }
        } else if let Some(map) = process_val.as_mapping() {
            let algo = map.get("algo")?.as_str()?;
            if algo == "xor" {
                let key_val = map.get("key")?;
                let ctx = self.make_eval_ctx(stream);
                if let Some(k_str) = key_val.as_str() {
                    let val = ExprEvaluator::evaluate_rich(k_str, &ctx);
                    if let Some(key_bytes) = val.as_bytes() {
                        return Some(process::xor_many(data, &key_bytes));
                    }
                    return Some(process::xor_one(data, val.to_i64() as u8));
                } else if let Some(k_int) = key_val.as_i64() {
                    return Some(process::xor_one(data, k_int as u8));
                } else if let Some(seq) = key_val.as_sequence() {
                    let key_bytes: Vec<u8> = seq.iter().filter_map(|v| v.as_u64().map(|n| n as u8)).collect();
                    return Some(process::xor_many(data, &key_bytes));
                }
            } else if algo == "rol" {
                let n = map.get("amount").or_else(|| map.get("n")).and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_u64().map(|u| u as i64))
                        .or_else(|| v.as_str().map(|s| ExprEvaluator::eval_i64(s, &self.make_eval_ctx(stream))))
                })?;
                return Self::rotate_bits(data, n, true);
            } else if algo == "ror" {
                let n = map.get("amount").or_else(|| map.get("n")).and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_u64().map(|u| u as i64))
                        .or_else(|| v.as_str().map(|s| ExprEvaluator::eval_i64(s, &self.make_eval_ctx(stream))))
                })?;
                return Self::rotate_bits(data, n, false);
            } else if algo == "zlib" {
                return process::zlib_decompress(data);
            }
        }
        None
    }
}

#[derive(Clone)]
struct EvaluatedParam {
    name: String,
    val: crate::core::structure::expression::ExprValue,
    child_ints: Vec<(String, i64)>,
    child_strs: Vec<(String, String)>,
    child_bytes: Vec<(String, Vec<u8>)>,
}

impl KaitaiInterpreter {
    #[allow(clippy::too_many_arguments)]
    fn parse_custom_type(
        &mut self,
        type_name: &str,
        type_args: &[String],
        index: Option<usize>,
        attr: &KsyAttr,
        start_offset: usize,
        _old_pos: Option<u64>,
        stream: &mut KaitaiStream,
        scope: TypeScope,
        progress_origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<(FieldValue, usize, Vec<ParsedField>, bool)> {
        if is_cancelled(cancel_token) {
            return None;
        }
        if self.recursion_depth >= MAX_RECURSION {
            self.errors.borrow_mut().push(ParseError::new(
                crate::core::structure::types::ParseErrorKind::MaxRecursionDepth(MAX_RECURSION),
                stream.pos() as usize,
            ));
            return None;
        }

        let resolved = match scope.resolve_type(type_name) {
            Some(found) => found,
            None => {
                // Type not found (e.g. unresolved external type like dos_datetime without imports).
                // Still consume the declared `size` bytes so the stream position stays correct.
                let size_val = self.resolve_size_attr(attr, stream);
                if let Some(sz) = size_val
                    && sz > 0
                {
                    let Some(buf) = stream.read_bytes(sz) else {
                        self.record_eof_error(stream);
                        return None;
                    };
                    return Some((FieldValue::Bytes(buf), sz, Vec::new(), false));
                } else if attr.size_eos {
                    let Some(buf) = stream.read_bytes_remaining() else {
                        self.record_eof_error(stream);
                        return None;
                    };
                    let sz = buf.len();
                    return Some((FieldValue::Bytes(buf), sz, Vec::new(), false));
                }
                return None;
            }
        };
        let type_def = resolved.type_def;
        let ancestor_chain = resolved.chain;
        let cross_unit = resolved.imported_module.map(|m| (m, resolved.is_imported_unit_root));

        // Evaluate size and type_args in the caller's scope BEFORE pushing callee onto id_stack
        let size_val = self.resolve_size_attr(attr, stream);
        let mut evaluated_params = Vec::new();
        for (i, param) in type_def.params.iter().enumerate() {
            if let Some(arg_expr) = type_args.get(i) {
                let _ = self.ensure_expr_deps(arg_expr, None, stream, scope, progress_origin, cancel_token, tracker.as_deref_mut());
                let ctx = self.make_eval_ctx(stream);
                let rich_val = ExprEvaluator::evaluate_rich(arg_expr, &ctx);

                if let crate::core::structure::expression::ExprValue::StructRef(ref target) = rich_val
                    && let Some(cur_frame) = self.instance_frames.last()
                    && cur_frame.seq_finished
                {
                    let cur_prefix = if cur_frame.stack_len == 0 {
                        String::new()
                    } else {
                        self.id_stack[..cur_frame.stack_len].join(".")
                    };
                    if target == &cur_prefix {
                        let mut val_ids: Vec<String> = cur_frame
                            .instances
                            .iter()
                            .filter(|(k, a)| {
                                a.value.is_some()
                                    && a.pos.is_none()
                                    && !cur_frame.evaluated.contains(*k)
                                    && !cur_frame.in_progress.contains(*k)
                                    && !cur_frame.deferred_targets.contains_key(*k)
                            })
                            .map(|(k, _)| k.clone())
                            .collect();
                        val_ids.sort();
                        for vid in val_ids {
                            let _ = self.ensure_instance_evaluated(&vid, stream, scope, progress_origin, cancel_token, tracker.as_deref_mut());
                        }
                    }
                }

                // Also collect any struct child entries if arg_expr references a struct in caller scope
                let arg_trimmed = arg_expr.trim();
                let mut struct_prefixes = Vec::new();
                if !self.id_stack.is_empty() {
                    struct_prefixes.push(format!("{}.{}.", self.id_stack.join("."), arg_trimmed));
                }
                struct_prefixes.push(format!("{arg_trimmed}."));

                let mut child_ints = Vec::new();
                let mut child_strs = Vec::new();
                let mut child_bytes = Vec::new();
                for sp in &struct_prefixes {
                    for (k, v) in &self.context {
                        if let Some(suffix) = k.strip_prefix(sp) {
                            child_ints.push((suffix.to_string(), *v));
                        } else if let Some(rest) = k.strip_prefix("__float__:")
                            && let Some(suffix) = rest.strip_prefix(sp)
                        {
                            child_ints.push((format!("__float__:{suffix}"), *v));
                        } else if let Some(rest) = k.strip_prefix("__bool__:")
                            && let Some(suffix) = rest.strip_prefix(sp)
                        {
                            child_ints.push((format!("__bool__:{suffix}"), *v));
                        }
                    }
                    for (k, v) in &self.string_context {
                        if let Some(suffix) = k.strip_prefix(sp) {
                            child_strs.push((suffix.to_string(), v.clone()));
                        }
                    }
                    for (k, v) in &self.byte_arrays {
                        if let Some(suffix) = k.strip_prefix(sp) {
                            child_bytes.push((suffix.to_string(), v.clone()));
                        }
                    }
                }
                evaluated_params.push(EvaluatedParam {
                    name: param.id.clone(),
                    val: rich_val,
                    child_ints,
                    child_strs,
                    child_bytes,
                });
            }
        }

        let target_scope = if let Some((imp_mod, _)) = cross_unit {
            scope.for_imported_module(imp_mod)
        } else {
            scope
        };
        self.parse_custom_type_in_chain(
            type_def,
            &ancestor_chain,
            target_scope,
            cross_unit,
            size_val,
            evaluated_params,
            index,
            attr,
            start_offset,
            stream,
            progress_origin,
            cancel_token,
            tracker,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_custom_type_in_chain(
        &mut self,
        type_def: &KsyType,
        chain: &[&KsyType],
        scope: TypeScope,
        cross_unit: Option<(&ImportModule, bool)>,
        size_val: Option<usize>,
        evaluated_params: Vec<EvaluatedParam>,
        index: Option<usize>,
        attr: &KsyAttr,
        start_offset: usize,
        stream: &mut KaitaiStream,
        progress_origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<(FieldValue, usize, Vec<ParsedField>, bool)> {
        if let Some((first, rest)) = chain.split_first() {
            let child_scope = scope.child(&first.types, &first.enums);
            return self.parse_custom_type_in_chain(
                type_def,
                rest,
                child_scope,
                cross_unit,
                size_val,
                evaluated_params,
                index,
                attr,
                start_offset,
                stream,
                progress_origin,
                cancel_token,
                tracker,
            );
        }
        self.parse_custom_type_body(
            type_def,
            scope,
            cross_unit,
            size_val,
            evaluated_params,
            index,
            attr,
            start_offset,
            stream,
            progress_origin,
            cancel_token,
            tracker,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_custom_type_body(
        &mut self,
        type_def: &KsyType,
        scope: TypeScope,
        cross_unit: Option<(&ImportModule, bool)>,
        size_val: Option<usize>,
        evaluated_params: Vec<EvaluatedParam>,
        index: Option<usize>,
        attr: &KsyAttr,
        start_offset: usize,
        stream: &mut KaitaiStream,
        progress_origin: ProgressOrigin,
        cancel_token: Option<&std::sync::atomic::AtomicBool>,
        mut tracker: Option<&mut ProgressTracker<'_>>,
    ) -> Option<(FieldValue, usize, Vec<ParsedField>, bool)> {
        let raw_id = attr.id.clone().unwrap_or_else(|| format!("field_{}", self.field_count));
        let stack_id = if let Some(i) = index { format!("{raw_id}[{i}]") } else { raw_id };
        self.id_stack.push(stack_id);
        self.recursion_depth += 1;

        // Bind evaluated parameters in callee's scope, tracking unqualified bindings for restoration
        let mut scope_undo = ContextUndoLog::default();
        let stack_prefix = self.id_stack.join(".");
        let saved_unit_root = self.current_unit_root.clone();
        let saved_unit_module_key = self.current_unit_module_key.clone();
        if let Some((imp_mod, is_unit_root)) = cross_unit {
            self.struct_parents.insert(stack_prefix.clone(), None);
            let new_root = if is_unit_root { Some(stack_prefix.clone()) } else { None };
            self.struct_roots.insert(stack_prefix.clone(), new_root.clone());
            self.current_unit_root = new_root;
            self.current_unit_module_key = Some(imp_mod.key.clone());
            self.bind_unit_enums_with_undo(imp_mod, &mut scope_undo);
        } else {
            let parent_prefix = if self.id_stack.len() > 1 {
                self.id_stack[..self.id_stack.len() - 1].join(".")
            } else {
                String::new()
            };
            self.struct_parents.insert(stack_prefix.clone(), Some(parent_prefix));
            self.struct_roots.insert(stack_prefix.clone(), self.current_unit_root.clone());
        }
        let evaluated_params_for_defer = if type_def.instances.is_empty() {
            Vec::new()
        } else {
            evaluated_params.clone()
        };
        for param in evaluated_params {
            let EvaluatedParam {
                name: param_id,
                val: rich_val,
                child_ints,
                child_strs,
                child_bytes,
            } = param;
            let scoped_param = format!("{stack_prefix}.{param_id}");
            self.record_expr_value(&scoped_param, &rich_val);
            self.record_expr_value_with_undo(&param_id, &rich_val, &mut scope_undo);
            for (suffix, v) in child_ints {
                if let Some(f_suf) = suffix.strip_prefix("__float__:") {
                    self.context.insert(format!("__float__:{scoped_param}.{f_suf}"), v);
                    self.set_context_int_with_undo(format!("__float__:{param_id}.{f_suf}"), v, &mut scope_undo);
                } else if let Some(b_suf) = suffix.strip_prefix("__bool__:") {
                    self.context.insert(format!("__bool__:{scoped_param}.{b_suf}"), v);
                    self.set_context_int_with_undo(format!("__bool__:{param_id}.{b_suf}"), v, &mut scope_undo);
                } else {
                    self.context.insert(format!("{scoped_param}.{suffix}"), v);
                    self.set_context_int_with_undo(format!("{param_id}.{suffix}"), v, &mut scope_undo);
                }
            }
            for (suffix, s) in child_strs {
                self.string_context.insert(format!("{scoped_param}.{suffix}"), s.clone());
                self.set_context_string_with_undo(format!("{param_id}.{suffix}"), s, &mut scope_undo);
            }
            for (suffix, b) in child_bytes {
                self.byte_arrays.insert(format!("{scoped_param}.{suffix}"), b.clone());
                self.set_context_bytes_with_undo(format!("{param_id}.{suffix}"), b, &mut scope_undo);
            }
        }

        let nested_scope = scope.child(&type_def.types, &type_def.enums);
        self.bind_scoped_enums_with_undo("", type_def, &mut scope_undo);
        self.instance_frames.push(InstanceFrame::new(
            self.id_stack.len(),
            type_def as *const KsyType as usize,
            &type_def.instances,
            progress_origin,
        ));

        // Save and apply subtype/unit-level meta (endian, bit-endian, encoding)
        let saved_endian = self.global_endian.clone();
        let saved_bit_endian = self.global_bit_endian.clone();
        let saved_encoding = self.global_encoding.clone();
        let mut endian_ok = true;
        if let Some((imp_mod, is_unit_root)) = cross_unit {
            self.global_bit_endian = imp_mod.def.meta.bit_endian.clone().unwrap_or_else(|| "be".to_string());
            self.global_encoding = imp_mod.def.meta.encoding.clone();
            if !is_unit_root {
                endian_ok = self.update_endian_from_meta(&imp_mod.def.meta, stream, nested_scope, progress_origin, cancel_token, true);
            }
        }
        if endian_ok && let Some(ref sub_meta) = type_def.meta {
            if let Some(ref be) = sub_meta.bit_endian {
                self.global_bit_endian = be.clone();
            }
            if sub_meta.encoding.is_some() {
                self.global_encoding = sub_meta.encoding.clone();
            }
            endian_ok = self.update_endian_from_meta(sub_meta, stream, nested_scope, progress_origin, cancel_token, true);
        }

        let term_opt = Self::attr_terminator(attr);
        let pad_opt = Self::attr_pad_right(attr);
        let use_substream = size_val.is_some() || attr.size_eos || term_opt.is_some();
        let saved_stream_size = self.stream_size;
        let saved_active_io = self.active_io_prefixes.clone();

        let res = (|| -> Option<(Vec<ParsedField>, bool)> {
            if !endian_ok {
                return None;
            }
            if use_substream {
                let (outer_consumed, owned_buf_opt) = if size_val.is_some() || attr.size_eos {
                    let sub_size = if attr.size_eos { self.remaining_bytes(stream) } else { size_val.unwrap_or(0) };
                    if term_opt.is_some() || pad_opt.is_some() || attr.process.is_some() {
                        let Some(raw_bytes) = stream.read_bytes(sub_size) else {
                            self.record_eof_error(stream);
                            return None;
                        };
                        let stripped = Self::process_fixed_bytes(&raw_bytes, term_opt, pad_opt, attr.include);
                        let final_bytes = if let Some(ref process_val) = attr.process {
                            self.apply_process(process_val, stripped, stream)?
                        } else {
                            stripped.to_vec()
                        };
                        (sub_size, Some(final_bytes))
                    } else {
                        (sub_size, None)
                    }
                } else {
                    let term = term_opt.expect("term_opt must be Some when size/size-eos are absent");
                    let pos_before = stream.pos() as usize;
                    let Some(raw_bytes) = stream.read_bytes_term(term, attr.include, attr.consume, attr.eos_error) else {
                        self.record_eof_error(stream);
                        return None;
                    };
                    let consumed = (stream.pos() as usize).saturating_sub(pos_before);
                    let stripped = Self::process_fixed_bytes(&raw_bytes, None, pad_opt, attr.include);
                    let final_bytes = if let Some(ref process_val) = attr.process {
                        self.apply_process(process_val, stripped, stream)?
                    } else {
                        stripped.to_vec()
                    };
                    (consumed, Some(final_bytes))
                };

                let mut sub_stream = if let Some(ref processed_buf) = owned_buf_opt {
                    KaitaiStream::new_with_root(processed_buf, stream.root_data())
                } else {
                    match stream.take_substream(outer_consumed) {
                        Some(s) => s,
                        None => {
                            self.record_eof_error(stream);
                            return None;
                        }
                    }
                };

                let effective_sub_size = sub_stream.size() as usize;
                let sub_buf_arc: std::sync::Arc<[u8]> = std::sync::Arc::from(sub_stream.raw_bytes());
                let sub_base_offset = if owned_buf_opt.is_some() {
                    0
                } else {
                    progress_origin.abs_base.saturating_add(start_offset)
                };
                self.io_buffers.insert(stack_prefix.clone(), sub_buf_arc);
                self.io_base_offsets.insert(stack_prefix.clone(), sub_base_offset);
                self.sync_active_io_states(stream);
                self.active_io_prefixes = vec![stack_prefix.clone()];
                self.stream_size = effective_sub_size;
                self.record_io_state(&stack_prefix, &sub_stream);

                let child_base = progress_origin.abs_base.saturating_add(start_offset);
                let child_limit = if owned_buf_opt.is_some() {
                    let proc_cap = child_base.saturating_add(outer_consumed);
                    Some(progress_origin.abs_limit.map_or(proc_cap, |lim| lim.min(proc_cap)))
                } else {
                    progress_origin.abs_limit
                };
                let child_origin = ProgressOrigin {
                    abs_base: child_base,
                    abs_limit: child_limit,
                    emit_root_fields: false,
                };
                if let Some(frame) = self.instance_frames.last_mut() {
                    frame.origin = child_origin;
                }

                let mut fields = Vec::new();
                let mut aborted = false;
                for nested_attr in &type_def.seq {
                    if is_cancelled(cancel_token) {
                        break;
                    }
                    let parsed = self.parse_attr_repeated_cancellable(
                        nested_attr,
                        &mut sub_stream,
                        nested_scope,
                        false,
                        child_origin,
                        cancel_token,
                        tracker.as_deref_mut(),
                    );
                    if parsed.fields.is_empty() && is_cancelled(cancel_token) {
                        break;
                    }
                    let had_fields = !parsed.fields.is_empty();
                    fields.extend(parsed.fields);
                    if parsed.aborted || (!parsed.skipped_by_condition && !had_fields && nested_attr.repeat.is_none()) {
                        if fields.is_empty() {
                            return None;
                        }
                        aborted = true;
                        break;
                    }
                    if is_cancelled(cancel_token) {
                        break;
                    }
                    if let Some(ref sub_meta) = type_def.meta
                        && !self.update_endian_from_meta(sub_meta, &mut sub_stream, nested_scope, child_origin, cancel_token, true)
                    {
                        if fields.is_empty() {
                            return None;
                        }
                        aborted = true;
                        break;
                    }
                }

                // Adjust seq offsets from substream-relative to absolute file offsets
                let mut pending = fields.iter_mut().map(|field| (field, start_offset)).collect::<Vec<_>>();
                while let Some((field, base)) = pending.pop() {
                    field.offset = field.offset.saturating_add(base);
                    for child in &mut field.children {
                        pending.push((child, base));
                    }
                }

                if let Some(frame) = self.instance_frames.last_mut() {
                    frame.seq_finished = true;
                }

                // Evaluate instances after seq lazily with memoization
                if !aborted && !is_cancelled(cancel_token) {
                    let inst_fields =
                        self.evaluate_current_frame_instances(&mut sub_stream, nested_scope, child_origin, start_offset, cancel_token, tracker.as_deref_mut());
                    fields.extend(inst_fields);
                    self.resolve_deferred_children(&mut fields, &mut sub_stream, nested_scope, progress_origin.abs_base, cancel_token);
                }

                if !aborted
                    && !is_cancelled(cancel_token)
                    && let Some(frame) = self.instance_frames.last_mut()
                    && !frame.deferred_targets.is_empty()
                {
                    let targets = std::mem::take(&mut frame.deferred_targets);
                    let mut grouped: HashMap<usize, Vec<String>> = HashMap::new();
                    for (id, anc_idx) in targets {
                        grouped.entry(anc_idx).or_default().push(id);
                    }
                    let substream_bytes = Some(sub_stream.raw_bytes().to_vec());
                    let saved_pos = sub_stream.pos();
                    let active_io = self.active_io_prefixes.clone();
                    let stream_sz = self.stream_size;
                    for (anc_idx, ids) in grouped {
                        let rel_path = self.id_stack[self.instance_frames[anc_idx].stack_len..].to_vec();
                        self.instance_frames[anc_idx].deferred_children.push(DeferredChildInstance {
                            rel_path,
                            child_full_stack: self.id_stack.clone(),
                            child_types: type_def.types.clone(),
                            child_enums: type_def.enums.clone(),
                            instances: type_def.instances.clone(),
                            deferred_ids: ids,
                            child_meta: type_def.meta.clone(),
                            evaluated_params: evaluated_params_for_defer.clone(),
                            child_stream_size: stream_sz,
                            saved_active_io: active_io.clone(),
                            substream_bytes: substream_bytes.clone(),
                            stream_abs_base: child_origin.abs_base,
                            saved_stream_pos: saved_pos,
                            saved_child_endian: self.global_endian.clone(),
                            saved_child_bit_endian: self.global_bit_endian.clone(),
                            saved_child_encoding: self.global_encoding.clone(),
                            saved_unit_root: self.current_unit_root.clone(),
                            saved_unit_module_key: self.current_unit_module_key.clone(),
                        });
                    }
                }

                self.record_io_state(&stack_prefix, &sub_stream);
                let new_pos = u64::try_from(start_offset.saturating_add(outer_consumed)).unwrap_or(u64::MAX);
                stream.set_pos(new_pos);
                Some((fields, aborted))
            } else {
                self.active_io_prefixes.push(stack_prefix.clone());
                let child_origin = ProgressOrigin {
                    emit_root_fields: false,
                    ..progress_origin
                };
                if let Some(frame) = self.instance_frames.last_mut() {
                    frame.origin = child_origin;
                }

                let mut fields = Vec::new();
                let mut aborted = false;
                for nested_attr in &type_def.seq {
                    if is_cancelled(cancel_token) {
                        break;
                    }
                    let parsed =
                        self.parse_attr_repeated_cancellable(nested_attr, stream, nested_scope, false, child_origin, cancel_token, tracker.as_deref_mut());
                    if parsed.fields.is_empty() && is_cancelled(cancel_token) {
                        break;
                    }
                    let had_fields = !parsed.fields.is_empty();
                    fields.extend(parsed.fields);
                    if parsed.aborted || (!parsed.skipped_by_condition && !had_fields && nested_attr.repeat.is_none()) {
                        if fields.is_empty() {
                            return None;
                        }
                        aborted = true;
                        break;
                    }
                    if is_cancelled(cancel_token) {
                        break;
                    }
                    if let Some(ref sub_meta) = type_def.meta
                        && !self.update_endian_from_meta(sub_meta, stream, nested_scope, child_origin, cancel_token, true)
                    {
                        if fields.is_empty() {
                            return None;
                        }
                        aborted = true;
                        break;
                    }
                }

                if let Some(frame) = self.instance_frames.last_mut() {
                    frame.seq_finished = true;
                }

                // Evaluate instances after seq lazily with memoization
                if !aborted && !is_cancelled(cancel_token) {
                    let inst_fields = self.evaluate_current_frame_instances(stream, nested_scope, child_origin, 0, cancel_token, tracker.as_deref_mut());
                    fields.extend(inst_fields);
                    self.resolve_deferred_children(&mut fields, stream, nested_scope, progress_origin.abs_base, cancel_token);
                }

                if !aborted
                    && !is_cancelled(cancel_token)
                    && let Some(frame) = self.instance_frames.last_mut()
                    && !frame.deferred_targets.is_empty()
                {
                    let targets = std::mem::take(&mut frame.deferred_targets);
                    let mut grouped: HashMap<usize, Vec<String>> = HashMap::new();
                    for (id, anc_idx) in targets {
                        grouped.entry(anc_idx).or_default().push(id);
                    }
                    let saved_pos = stream.pos();
                    let active_io = self.active_io_prefixes.clone();
                    let stream_sz = self.stream_size;
                    for (anc_idx, ids) in grouped {
                        let rel_path = self.id_stack[self.instance_frames[anc_idx].stack_len..].to_vec();
                        self.instance_frames[anc_idx].deferred_children.push(DeferredChildInstance {
                            rel_path,
                            child_full_stack: self.id_stack.clone(),
                            child_types: type_def.types.clone(),
                            child_enums: type_def.enums.clone(),
                            instances: type_def.instances.clone(),
                            deferred_ids: ids,
                            child_meta: type_def.meta.clone(),
                            evaluated_params: evaluated_params_for_defer.clone(),
                            child_stream_size: stream_sz,
                            saved_active_io: active_io.clone(),
                            substream_bytes: None,
                            stream_abs_base: progress_origin.abs_base,
                            saved_stream_pos: saved_pos,
                            saved_child_endian: self.global_endian.clone(),
                            saved_child_bit_endian: self.global_bit_endian.clone(),
                            saved_child_encoding: self.global_encoding.clone(),
                            saved_unit_root: self.current_unit_root.clone(),
                            saved_unit_module_key: self.current_unit_module_key.clone(),
                        });
                    }
                }

                let parent_io = saved_active_io.last().cloned().unwrap_or_else(|| "_root".to_string());
                self.io_aliases.insert(stack_prefix.clone(), parent_io);
                self.record_io_state(&stack_prefix, stream);
                Some((fields, aborted))
            }
        })();

        self.instance_frames.pop();
        self.stream_size = saved_stream_size;
        self.active_io_prefixes = saved_active_io;
        self.restore_scope_bindings(scope_undo);
        self.set_endian(saved_endian);
        self.global_bit_endian = saved_bit_endian;
        self.global_encoding = saved_encoding;
        self.current_unit_root = saved_unit_root;
        self.current_unit_module_key = saved_unit_module_key;
        self.recursion_depth -= 1;
        self.id_stack.pop();

        let (nested_fields, aborted) = res?;
        let current_pos = stream.pos() as usize;
        let total_size = current_pos.saturating_sub(start_offset);
        self.context.insert(format!("{stack_prefix}._sizeof"), total_size as i64);

        Some((FieldValue::Struct, total_size, nested_fields, aborted))
    }
}
