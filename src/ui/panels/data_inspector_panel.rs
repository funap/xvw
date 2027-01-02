use crate::core::editor::Editor;
use crate::core::format::HexCase;
use crate::core::inspector::{InspectorParseError, format_hex_values_with_case};
use crate::core::selection::Selection;
use crate::settings::appearance::Appearance;
use crate::settings::language::Language;
use crate::ui::i18n::errors::format_inspector_parse_error;
use crate::ui::i18n::labels::inspector_field_label;
use crate::ui::icon::IconName;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{self, Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, WindowExt as _, button::Button, button::ButtonVariants, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

pub const CONTEXT: &str = "DataInspectorPanel";
pub const EDIT_CONTEXT: &str = "InspectorEdit";

actions!(data_inspector_panel, [CommitInspectorEdit, CancelInspectorEdit, Dismiss]);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("DataInspectorPanel && !InspectorEdit && !Input")),
        KeyBinding::new("enter", CommitInspectorEdit, Some(EDIT_CONTEXT)),
        KeyBinding::new("escape", CancelInspectorEdit, Some(EDIT_CONTEXT)),
    ]);
}

#[allow(unused_imports)]
pub use crate::core::inspector::{InspectorField, format_hex_values};

pub struct DataInspectorPanel {
    pub editor: Option<Entity<Editor>>,
    pub focus_handle: FocusHandle,
    pub is_big_endian: bool,
    _editor_subscription: Option<Subscription>,
    _hex_case_subscription: Subscription,
    _language_subscription: Subscription,
    pub editing_field: Option<InspectorField>,
    pub editing_offset: usize,
    pub original_selection: Option<Selection>,
    pub edit_input: Entity<InputState>,
    pub edit_error: Option<InspectorParseError>,
    is_panel_active: bool,
    orientation: crate::core::panel_layout::PanelOrientation,
    needs_editor_sync: bool,
    _input_subscription: Option<Subscription>,
}

impl DataInspectorPanel {
    pub fn new(editor: Option<Entity<Editor>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let _editor_subscription = editor.as_ref().map(|ed| Self::subscribe_editor(ed, cx));
        let _hex_case_subscription = cx.observe_global::<HexCase>(|_this, cx| {
            cx.notify();
        });
        let _language_subscription = cx.observe_global::<Language>(|_this, cx| {
            cx.notify();
        });

        let edit_input = cx.new(|cx| InputState::new(window, cx));
        let _input_subscription = cx.subscribe_in(&edit_input, window, |this, input, event: &input::InputEvent, window, cx| match event {
            input::InputEvent::PressEnter { .. } => {
                this.commit_edit(window, cx);
            }
            input::InputEvent::Change => {
                if let Some(field) = this.editing_field {
                    let text = input.read(cx).value().to_string();
                    match field.parse_and_serialize(&text, this.is_big_endian) {
                        Ok(_) => {
                            if this.edit_error.is_some() {
                                this.edit_error = None;
                                cx.notify();
                            }
                        }
                        Err(err) => {
                            if this.edit_error != Some(err) {
                                this.edit_error = Some(err);
                                cx.notify();
                            }
                        }
                    }
                }
            }
            _ => {}
        });

        Self {
            editor,
            focus_handle,
            is_big_endian: false,
            _editor_subscription,
            _hex_case_subscription,
            _language_subscription,
            editing_field: None,
            editing_offset: 0,
            original_selection: None,
            edit_input,
            edit_error: None,
            is_panel_active: true,
            orientation: crate::core::panel_layout::PanelOrientation::Vertical,
            needs_editor_sync: false,
            _input_subscription: Some(_input_subscription),
        }
    }

    fn subscribe_editor(ed: &Entity<Editor>, cx: &mut Context<Self>) -> Subscription {
        cx.observe(ed, |this, ed, cx| {
            if !this.is_panel_active {
                this.needs_editor_sync = true;
                return;
            }
            this.sync_edit_state(&ed, cx);
            cx.notify();
        })
    }

    fn sync_edit_state(&mut self, ed: &Entity<Editor>, cx: &App) {
        if let Some(field) = self.editing_field {
            let ed_read = ed.read(cx);
            if !is_edit_still_valid(
                self.editing_offset,
                field.byte_len(),
                ed_read.cursor.offset,
                ed_read.total_size(),
                ed_read.is_read_only(),
            ) {
                self.editing_field = None;
                self.original_selection = None;
                self.edit_error = None;
            }
        }
    }

    /// Controls whether editor updates redraw the inspector eagerly or defer until activated.
    pub fn set_panel_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_panel_active == active {
            return;
        }
        self.is_panel_active = active;
        if active && self.needs_editor_sync {
            self.needs_editor_sync = false;
            if let Some(editor) = self.editor.clone() {
                self.sync_edit_state(&editor, cx);
            }
            cx.notify();
        }
    }

    pub fn set_orientation(&mut self, orientation: crate::core::panel_layout::PanelOrientation, cx: &mut Context<Self>) {
        if self.orientation != orientation {
            self.orientation = orientation;
            cx.notify();
        }
    }

    pub fn set_editor(&mut self, editor: Option<Entity<Editor>>, cx: &mut Context<Self>) {
        let same_editor = match (&self.editor, &editor) {
            (Some(current), Some(next)) => current.entity_id() == next.entity_id(),
            (None, None) => true,
            _ => false,
        };
        if same_editor {
            return;
        }

        if self.editing_field.is_some() {
            self.cancel_edit_internal(cx);
        }
        self._editor_subscription = None;
        self.editor = editor.clone();
        if let Some(ed) = &editor {
            self._editor_subscription = Some(Self::subscribe_editor(ed, cx));
        }
        if self.is_panel_active {
            self.needs_editor_sync = false;
            cx.notify();
        } else {
            self.needs_editor_sync = true;
        }
    }

    pub fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_field.is_none() {
            window.dispatch_action(Box::new(crate::actions::FocusHexView), cx);
        }
    }

    /// Selects `byte_len` bytes starting from current cursor_offset in the active editor.
    pub fn select_bytes(&mut self, byte_len: usize, cx: &mut Context<Self>) {
        if self.editing_field.is_some() {
            self.cancel_edit_internal(cx);
        }
        let Some(ed) = &self.editor else { return };
        ed.update(cx, |editor, cx| {
            let cursor_offset = editor.cursor.offset;
            let total = editor.total_size();
            let end = (cursor_offset + byte_len).min(total);
            editor.set_selection(cursor_offset, end);
            cx.notify();
        });
    }

    pub fn start_editing(&mut self, field: InspectorField, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.clone() else { return };
        let (cursor_offset, is_read_only, bytes) = {
            let reader = ed.read(cx);
            if reader.is_read_only() {
                return;
            }
            let bytes = reader.read_bytes_at_cursor(field.byte_len());
            if bytes.len() < field.byte_len() {
                return;
            }
            (reader.cursor.offset, reader.is_read_only(), bytes)
        };

        if is_read_only {
            return;
        }

        if self.editing_field.is_some() {
            self.cancel_edit_internal(cx);
        }

        let orig_sel = ed.read(cx).selection();
        self.original_selection = Some(orig_sel);
        self.editing_field = Some(field);
        self.editing_offset = cursor_offset;
        self.edit_error = None;

        ed.update(cx, |editor, cx| {
            editor.set_selection(cursor_offset, cursor_offset + field.byte_len());
            cx.notify();
        });

        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();
        let initial_val = field.current_input_value_with_case(&bytes, self.is_big_endian, hex_case);
        self.edit_input.update(cx, |input, cx| {
            input.set_value(initial_val, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });

        cx.notify();
    }

    pub fn commit_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.editing_field else { return };
        let Some(ed) = &self.editor else { return };

        if ed.read(cx).is_read_only() {
            self.cancel_edit(window, cx);
            return;
        }

        let input_text = self.edit_input.read(cx).value().to_string();
        let parse_result = field.parse_and_serialize(&input_text, self.is_big_endian);

        let replacement = match parse_result {
            Ok(bytes) => {
                assert_eq!(bytes.len(), field.byte_len(), "replacement length must match field byte length");
                bytes
            }
            Err(err) => {
                self.edit_error = Some(err);
                cx.notify();
                return;
            }
        };

        let cursor_offset = self.editing_offset;
        let byte_len = field.byte_len();
        let orig_sel = self.original_selection.take();

        let changed = ed.update(cx, |editor, cx| {
            let (changed, should_notify) = apply_inspector_commit(editor, cursor_offset, byte_len, replacement, orig_sel);
            if should_notify {
                cx.notify();
            }
            changed
        });

        if changed {
            let path = ed.read(cx).document.read().ok().map(|d| d.path().to_path_buf());
            if let Some(path) = path {
                let service = crate::app_state::AppState::global(cx).document_service.clone();
                service.notify_document_changed(&path, cx);
            }
        }

        self.editing_field = None;
        self.edit_error = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn cancel_edit_internal(&mut self, cx: &mut Context<Self>) {
        if let (Some(ed), Some(orig)) = (&self.editor, self.original_selection.take()) {
            ed.update(cx, |editor, cx| {
                editor.set_selection(orig.anchor(), orig.active());
                cx.notify();
            });
        }
        self.editing_field = None;
        self.original_selection = None;
        self.edit_error = None;
    }

    pub fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_edit_internal(cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn render_row(
        &self,
        field: Option<InspectorField>,
        fallback_byte_len: usize,
        label: &'static str,
        value: String,
        font_family: &str,
        view: &Entity<Self>,
        window: &mut Window,
        theme: &gpui_kit::component::Theme,
        is_read_only: bool,
    ) -> impl IntoElement {
        let id_key = field.map_or(label, |f| f.label());
        let display_label = field.map(inspector_field_label).unwrap_or_else(|| label.to_string());
        let byte_len = field.map_or(fallback_byte_len, |f| f.byte_len());
        let val_for_click = value.clone();
        let is_editing = field.is_some() && self.editing_field == field;
        let can_copy = value != "--" && value != "-" && !value.is_empty();

        let label_width = if self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal {
            px(86.0)
        } else {
            px(100.0)
        };
        let label_el = div()
            .flex_shrink_0()
            .w(label_width)
            .text_xs()
            .whitespace_nowrap()
            .text_color(theme.muted_foreground)
            .child(display_label.clone());

        let value_color = if value == "--" { theme.muted_foreground } else { theme.foreground };

        let value_el = if is_editing {
            let has_error = self.edit_error.is_some();
            h_flex()
                .key_context(EDIT_CONTEXT)
                .on_action(window.listener_for(view, |this, _: &CommitInspectorEdit, window, cx| {
                    this.commit_edit(window, cx);
                }))
                .on_action(window.listener_for(view, |this, _: &CancelInspectorEdit, window, cx| {
                    this.cancel_edit(window, cx);
                }))
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(has_error, |el| el.border_1().border_color(theme.danger).rounded_sm())
                        .child(Input::new(&self.edit_input).with_size(gpui_kit::component::Size::XSmall)),
                )
                .child(
                    Button::new("commit-inspector-edit")
                        .icon(IconName::Check)
                        .ghost()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .tooltip(t!("panel.inspector.save_tooltip").into_owned())
                        .on_click(window.listener_for(view, |this, _, window, cx| {
                            this.commit_edit(window, cx);
                        })),
                )
                .child(
                    Button::new("cancel-inspector-edit")
                        .icon(IconName::Close)
                        .ghost()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .tooltip(t!("panel.inspector.cancel_tooltip").into_owned())
                        .on_click(window.listener_for(view, |this, _, window, cx| {
                            this.cancel_edit(window, cx);
                        })),
                )
                .into_any_element()
        } else {
            let mut action_buttons = h_flex().items_center().gap_0p5().flex_shrink_0().on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            });

            if let Some(f) = field
                && can_copy
            {
                let mut edit_btn = Button::new(SharedString::from(format!("inspector-edit-{}", id_key)))
                    .ghost()
                    .icon(IconName::PenLine)
                    .with_size(gpui_kit::component::Size::XSmall);

                if is_read_only {
                    edit_btn = edit_btn.disabled(true).tooltip(t!("panel.inspector.readonly_edit_tooltip").into_owned());
                } else {
                    edit_btn = edit_btn
                        .tooltip(t!("panel.inspector.edit_value_tooltip").into_owned())
                        .on_click(window.listener_for(view, move |this, _, window, cx| {
                            this.start_editing(f, window, cx);
                        }));
                }
                action_buttons = action_buttons.child(edit_btn);
            }

            if can_copy {
                let copied_label = display_label.clone();
                action_buttons = action_buttons.child(
                    Clipboard::new(SharedString::from(format!("inspector-copy-{}", id_key)))
                        .value(val_for_click.clone())
                        .tooltip(t!("panel.common.copy_value").into_owned())
                        .with_size(gpui_kit::component::Size::XSmall)
                        .on_copied(move |_, window, cx| {
                            window.push_notification(Notification::info(t!("panel.inspector.copied_field", field = &copied_label).into_owned()), cx);
                        }),
                );
            }

            let tooltip_val = val_for_click.clone();
            let value_text_el = div()
                .id(SharedString::from(format!("inspector-value-{}", id_key)))
                .flex_1()
                .min_w_0()
                .text_right()
                .font_family(font_family.to_string())
                .text_xs()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_color(value_color)
                .when(can_copy, |el| el.tooltip(move |window, cx| Tooltip::new(tooltip_val.clone()).build(window, cx)))
                .child(value);

            h_flex()
                .flex_1()
                .justify_end()
                .items_center()
                .gap_1()
                .overflow_hidden()
                .min_w_0()
                .child(value_text_el)
                .child(action_buttons)
                .into_any_element()
        };

        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let mut row_content = h_flex()
            .id(id_key)
            .w_full()
            .justify_between()
            .items_center()
            .gap_2()
            .when(is_horizontal, |el| el.py_0p5().pl_2().pr_1())
            .when(!is_horizontal, |el| el.py_1().pl_3().pr_1())
            .rounded_sm();

        if !is_editing {
            row_content = row_content.cursor_pointer().hover(|style| style.bg(theme.table_hover));

            row_content = row_content.on_mouse_down(
                MouseButton::Left,
                window.listener_for(view, move |this, _, _window, cx| {
                    if byte_len > 0 && val_for_click != "--" && val_for_click != "-" {
                        this.select_bytes(byte_len, cx);
                    }
                }),
            );
        }

        let row_content = row_content.child(label_el).child(value_el);

        if is_editing && let Some(err) = &self.edit_error {
            v_flex()
                .w_full()
                .child(row_content)
                .child(div().px_3().pb_1().text_xs().text_color(theme.danger).child(format_inspector_parse_error(*err)))
                .into_any_element()
        } else {
            row_content.into_any_element()
        }
    }

    fn render_section_header(&self, label: impl Into<SharedString>, theme: &gpui_kit::component::Theme) -> impl IntoElement {
        crate::ui::panels::panel_section_header(label, theme)
    }

    fn format_unix_time(&self, timestamp: i64) -> String {
        if !(0..=253402300799).contains(&timestamp) {
            // up to year 9999
            return t!("panel.inspector.out_of_range").into_owned();
        }

        let seconds = timestamp;
        let day_clock = seconds % 86400;
        let mut days_since_epoch = seconds / 86400;

        let hour = day_clock / 3600;
        let minute = (day_clock % 3600) / 60;
        let second = day_clock % 60;

        let mut year = 1970;
        loop {
            let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            let year_days = if is_leap { 366 } else { 365 };
            if days_since_epoch < year_days {
                break;
            }
            days_since_epoch -= year_days;
            year += 1;
        }

        let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
        let month_days = if is_leap {
            [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        } else {
            [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        };

        let mut month = 1;
        for &days in &month_days {
            if days_since_epoch < days {
                break;
            }
            days_since_epoch -= days;
            month += 1;
        }

        let day = days_since_epoch + 1;
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC", year, month, day, hour, minute, second)
    }
}

impl Render for DataInspectorPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let active_editor = self.editor.as_ref();

        let bytes_at_cursor = if let Some(editor) = active_editor {
            editor.read(cx).read_bytes_at_cursor(8)
        } else {
            Vec::new()
        };

        let is_read_only = active_editor.is_none_or(|ed| ed.read(cx).is_read_only());
        let is_big_endian = self.is_big_endian;
        let hex_case = cx.try_global::<HexCase>().copied().unwrap_or_default();

        let (hex8_val, hex16_val, hex32_val, hex64_val) = format_hex_values_with_case(&bytes_at_cursor, is_big_endian, hex_case);

        // Data conversion logic
        let mut i8_val = "--".to_string();
        let mut u8_val = "--".to_string();
        let mut i16_val = "--".to_string();
        let mut u16_val = "--".to_string();
        let mut i32_val = "--".to_string();
        let mut u32_val = "--".to_string();
        let mut i64_val = "--".to_string();
        let mut u64_val = "--".to_string();
        let mut f32_val = "--".to_string();
        let mut f64_val = "--".to_string();
        let mut unix_time_32 = "--".to_string();
        let mut unix_time_64 = "--".to_string();
        let mut ascii_val = "--".to_string();
        let mut utf16_val = "--".to_string();

        if !bytes_at_cursor.is_empty() {
            let b = bytes_at_cursor[0];
            i8_val = format!("{}", b as i8);
            u8_val = format!("{}", b);

            let ch = b as char;
            if ch.is_ascii_graphic() || ch == ' ' {
                ascii_val = format!("'{}'", ch);
            } else {
                ascii_val = ".".to_string();
            }
        }

        if bytes_at_cursor.len() >= 2 {
            let arr: [u8; 2] = bytes_at_cursor[0..2].try_into().expect("2-byte slice");
            let i16_val_raw = if is_big_endian { i16::from_be_bytes(arr) } else { i16::from_le_bytes(arr) };
            let u16_val_raw = if is_big_endian { u16::from_be_bytes(arr) } else { u16::from_le_bytes(arr) };
            i16_val = format!("{}", i16_val_raw);
            u16_val = format!("{}", u16_val_raw);

            let ch = u16_val_raw;
            if let Some(c) = char::from_u32(ch as u32) {
                if !c.is_control() {
                    utf16_val = format!("'{}'", c);
                } else {
                    utf16_val = ".".to_string();
                }
            } else {
                utf16_val = ".".to_string();
            }
        }

        if bytes_at_cursor.len() >= 4 {
            let arr: [u8; 4] = bytes_at_cursor[0..4].try_into().expect("4-byte slice");
            let i32_val_raw = if is_big_endian { i32::from_be_bytes(arr) } else { i32::from_le_bytes(arr) };
            let u32_val_raw = if is_big_endian { u32::from_be_bytes(arr) } else { u32::from_le_bytes(arr) };
            let f32_val_raw = if is_big_endian { f32::from_be_bytes(arr) } else { f32::from_le_bytes(arr) };
            i32_val = format!("{}", i32_val_raw);
            u32_val = format!("{}", u32_val_raw);
            f32_val = format!("{:.6}", f32_val_raw);
            unix_time_32 = self.format_unix_time(i32_val_raw as i64);
        }

        if bytes_at_cursor.len() >= 8 {
            let arr: [u8; 8] = bytes_at_cursor[0..8].try_into().expect("8-byte slice");
            let i64_val_raw = if is_big_endian { i64::from_be_bytes(arr) } else { i64::from_le_bytes(arr) };
            let u64_val_raw = if is_big_endian { u64::from_be_bytes(arr) } else { u64::from_le_bytes(arr) };
            let f64_val_raw = if is_big_endian { f64::from_be_bytes(arr) } else { f64::from_le_bytes(arr) };
            i64_val = format!("{}", i64_val_raw);
            u64_val = format!("{}", u64_val_raw);
            f64_val = format!("{:.6}", f64_val_raw);
            unix_time_64 = self.format_unix_time(i64_val_raw);
        }

        let (utf8_val, utf8_byte_len) = decode_utf8_preview(&bytes_at_cursor);

        let current_encoding_info = if let Some(ed) = &self.editor {
            let ed = ed.read(cx);
            let enc = ed.options.encoding;
            if !enc.is_primary() {
                let (val, len) = decode_encoding_preview(&bytes_at_cursor, enc);
                Some((enc.label(), val, len))
            } else {
                None
            }
        } else {
            None
        };

        let is_input_focused = self.edit_input.read(cx).focus_handle(cx).is_focused(window);
        let is_focused = self.focus_handle.is_focused(window) || is_input_focused;

        let view = cx.entity().clone();

        let font_family = cx.global::<Appearance>().font_family.clone();
        let is_horizontal = self.orientation == crate::core::panel_layout::PanelOrientation::Horizontal;
        let container = crate::ui::panels::panel_container(is_focused, theme);

        let body: AnyElement = if active_editor.is_none() {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::Binary,
                t!("panel.common.no_active_file").into_owned(),
                Some(t!("panel.inspector.no_active_file_desc").into_owned()),
                None,
                theme,
            )
            .into_any_element()
        } else if bytes_at_cursor.is_empty() {
            crate::ui::panels::panel_empty_state_for(
                self.orientation,
                IconName::Binary,
                t!("panel.inspector.no_bytes_title").into_owned(),
                Some(t!("panel.inspector.no_bytes_desc").into_owned()),
                None,
                theme,
            )
            .into_any_element()
        } else if is_horizontal {
            let col_integers = v_flex()
                .flex_1()
                .min_w(px(260.0))
                .pr_2()
                .child(crate::ui::panels::panel_section_header_compact(
                    t!("panel.inspector.section_integers").into_owned(),
                    true,
                    theme,
                ))
                .child(self.render_row(Some(InspectorField::Int8), 1, "Int8", i8_val, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(
                    Some(InspectorField::UInt8),
                    1,
                    "UInt8",
                    u8_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Int16),
                    2,
                    "Int16",
                    i16_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::UInt16),
                    2,
                    "UInt16",
                    u16_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Int32),
                    4,
                    "Int32",
                    i32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::UInt32),
                    4,
                    "UInt32",
                    u32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Int64),
                    8,
                    "Int64",
                    i64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::UInt64),
                    8,
                    "UInt64",
                    u64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ));

            let col_hex_floats = v_flex()
                .flex_1()
                .min_w(px(260.0))
                .pr_2()
                .child(crate::ui::panels::panel_section_header_compact(
                    t!("panel.inspector.section_hex").into_owned(),
                    true,
                    theme,
                ))
                .child(self.render_row(
                    Some(InspectorField::Hex8),
                    1,
                    "Hex (1 byte)",
                    hex8_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Hex16),
                    2,
                    "Hex (2 bytes)",
                    hex16_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Hex32),
                    4,
                    "Hex (4 bytes)",
                    hex32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Hex64),
                    8,
                    "Hex (8 bytes)",
                    hex64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(crate::ui::panels::panel_section_header_compact(
                    t!("panel.inspector.section_floats").into_owned(),
                    false,
                    theme,
                ))
                .child(self.render_row(
                    Some(InspectorField::Float32),
                    4,
                    "Float32",
                    f32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Float64),
                    8,
                    "Float64",
                    f64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ));

            let col_time_text = v_flex()
                .flex_1()
                .min_w(px(260.0))
                .child(crate::ui::panels::panel_section_header_compact(
                    t!("panel.inspector.section_time").into_owned(),
                    true,
                    theme,
                ))
                .child(self.render_row(None, 4, "UnixTime32", unix_time_32, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(None, 8, "UnixTime64", unix_time_64, &font_family, &view, window, theme, is_read_only))
                .child(crate::ui::panels::panel_section_header_compact(
                    t!("panel.inspector.section_text").into_owned(),
                    false,
                    theme,
                ))
                .child(self.render_row(None, 1, "ASCII", ascii_val, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(None, utf8_byte_len, "UTF-8", utf8_val, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(None, 2, "UTF-16", utf16_val, &font_family, &view, window, theme, is_read_only))
                .when_some(current_encoding_info, |parent, (enc_label, enc_val, enc_byte_len)| {
                    parent.child(self.render_row(None, enc_byte_len, enc_label, enc_val, &font_family, &view, window, theme, is_read_only))
                });

            v_flex()
                .flex_1()
                .w_full()
                .min_w_0()
                .min_h_0()
                .overflow_y_scrollbar()
                .px_2()
                .py_1p5()
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .flex_wrap()
                        .items_start()
                        .gap_3()
                        .child(col_integers)
                        .child(col_hex_floats)
                        .child(col_time_text),
                )
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .min_w_0()
                .overflow_y_scrollbar()
                .py_2()
                .pl_2()
                .pr_1()
                .child(self.render_section_header(t!("panel.inspector.section_hex").into_owned(), theme))
                .child(self.render_row(
                    Some(InspectorField::Hex8),
                    1,
                    "Hex (1 byte)",
                    hex8_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Hex16),
                    2,
                    "Hex (2 bytes)",
                    hex16_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Hex32),
                    4,
                    "Hex (4 bytes)",
                    hex32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Hex64),
                    8,
                    "Hex (8 bytes)",
                    hex64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_section_header(t!("panel.inspector.section_integers").into_owned(), theme))
                .child(self.render_row(Some(InspectorField::Int8), 1, "Int8", i8_val, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(
                    Some(InspectorField::UInt8),
                    1,
                    "UInt8",
                    u8_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Int16),
                    2,
                    "Int16",
                    i16_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::UInt16),
                    2,
                    "UInt16",
                    u16_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Int32),
                    4,
                    "Int32",
                    i32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::UInt32),
                    4,
                    "UInt32",
                    u32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Int64),
                    8,
                    "Int64",
                    i64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::UInt64),
                    8,
                    "UInt64",
                    u64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_section_header(t!("panel.inspector.section_floats").into_owned(), theme))
                .child(self.render_row(
                    Some(InspectorField::Float32),
                    4,
                    "Float32",
                    f32_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_row(
                    Some(InspectorField::Float64),
                    8,
                    "Float64",
                    f64_val,
                    &font_family,
                    &view,
                    window,
                    theme,
                    is_read_only,
                ))
                .child(self.render_section_header(t!("panel.inspector.section_time").into_owned(), theme))
                .child(self.render_row(None, 4, "UnixTime32", unix_time_32, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(None, 8, "UnixTime64", unix_time_64, &font_family, &view, window, theme, is_read_only))
                .child(self.render_section_header(t!("panel.inspector.section_text").into_owned(), theme))
                .child(self.render_row(None, 1, "ASCII", ascii_val, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(None, utf8_byte_len, "UTF-8", utf8_val, &font_family, &view, window, theme, is_read_only))
                .child(self.render_row(None, 2, "UTF-16", utf16_val, &font_family, &view, window, theme, is_read_only))
                .when_some(current_encoding_info, |parent, (enc_label, enc_val, enc_byte_len)| {
                    parent.child(self.render_row(None, enc_byte_len, enc_label, enc_val, &font_family, &view, window, theme, is_read_only))
                })
                .into_any_element()
        };

        let root = container
            .id("data-inspector")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::dismiss))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.editing_field.is_none() {
                        this.focus_handle.focus(window, cx);
                    }
                }),
            );

        let endian_little = Button::new("endian_little")
            .label("LE")
            .ghost()
            .selected(!is_big_endian)
            .with_size(gpui_kit::component::Size::XSmall)
            .tooltip(t!("labels.byte_order.little").into_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                if this.is_big_endian {
                    if this.editing_field.is_some() {
                        this.cancel_edit_internal(cx);
                    }
                    this.is_big_endian = false;
                    cx.notify();
                }
            }));
        let endian_big = Button::new("endian_big")
            .label("BE")
            .ghost()
            .selected(is_big_endian)
            .with_size(gpui_kit::component::Size::XSmall)
            .tooltip(t!("labels.byte_order.big").into_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.is_big_endian {
                    if this.editing_field.is_some() {
                        this.cancel_edit_internal(cx);
                    }
                    this.is_big_endian = true;
                    cx.notify();
                }
            }));

        if is_horizontal {
            let mut rail_items = vec![endian_little.into_any_element(), endian_big.into_any_element()];
            if active_editor.is_some() && is_read_only {
                rail_items.push(
                    Button::new("inspector-read-only")
                        .icon(IconName::PenOff)
                        .ghost()
                        .with_size(gpui_kit::component::Size::XSmall)
                        .tooltip(t!("common.read_only").into_owned())
                        .disabled(true)
                        .into_any_element(),
                );
            }
            root.child(crate::ui::panels::panel_with_action_rail(
                crate::core::panel_layout::PanelId::Inspector,
                theme,
                body,
                rail_items,
            ))
        } else {
            let read_only_badge = (active_editor.is_some() && is_read_only)
                .then(|| crate::ui::panels::panel_badge(t!("common.read_only").into_owned(), theme).into_any_element());
            let endian_controls = h_flex().items_center().gap_1().child(endian_little).child(endian_big);
            let header = crate::ui::panels::panel_header_for(
                crate::core::panel_layout::PanelId::Inspector,
                t!("panel.inspector.header").into_owned(),
                is_focused,
                theme,
                read_only_badge,
                Some(endian_controls.into_any_element()),
            );
            root.child(header).child(body)
        }
    }
}

impl Focusable for DataInspectorPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Decodes the leading UTF-8 character preview and its byte length (1..=4, or 1 on fallback).
pub(crate) fn decode_utf8_preview(bytes: &[u8]) -> (String, usize) {
    if bytes.is_empty() {
        return ("--".to_string(), 1);
    }
    let first_byte = bytes[0];
    let expected_len = if first_byte & 0x80 == 0 {
        1
    } else if first_byte & 0xE0 == 0xC0 {
        2
    } else if first_byte & 0xF0 == 0xE0 {
        3
    } else if first_byte & 0xF8 == 0xF0 {
        4
    } else {
        0
    };

    if expected_len > 0
        && expected_len <= bytes.len()
        && let Ok(s) = std::str::from_utf8(&bytes[0..expected_len])
        && let Some(c) = s.chars().next()
    {
        let display = if !c.is_control() { format!("'{}'", c) } else { ".".to_string() };
        return (display, expected_len);
    }
    (".".to_string(), 1)
}

/// Decodes the leading character preview and its byte length using `encoding`.
pub(crate) fn decode_encoding_preview(bytes: &[u8], encoding: crate::core::encoding::Encoding) -> (String, usize) {
    if !bytes.is_empty()
        && let Some((c, len)) = encoding.decode_char_at(bytes, 0)
    {
        return (format!("'{}'", c), len.max(1));
    }
    (".".to_string(), 1)
}

fn is_edit_still_valid(editing_offset: usize, byte_len: usize, cursor_offset: usize, total_size: usize, is_read_only: bool) -> bool {
    cursor_offset == editing_offset && !is_read_only && editing_offset.saturating_add(byte_len) <= total_size
}

fn apply_inspector_commit(editor: &mut Editor, cursor_offset: usize, byte_len: usize, replacement: Vec<u8>, orig_sel: Option<Selection>) -> (bool, bool) {
    let total = editor.total_size();
    if editor.is_read_only() || cursor_offset.saturating_add(byte_len) > total {
        if let Some(orig) = orig_sel {
            editor.set_selection(orig.anchor().min(total), orig.active().min(total));
        } else {
            editor.clear_selection();
        }
        return (false, true);
    }

    let success = editor.replace_range_with_cursor(cursor_offset..cursor_offset + byte_len, replacement, cursor_offset);
    let updated_total = editor.total_size();
    if let Some(orig) = orig_sel {
        editor.set_selection(orig.anchor().min(updated_total), orig.active().min(updated_total));
    }
    // Always notify because start_editing mutated the editor's temporary field selection.
    (success, true)
}

#[cfg(test)]
mod tests {
    use super::{InspectorField, apply_inspector_commit, decode_encoding_preview, decode_utf8_preview, is_edit_still_valid};
    use crate::core::buffer::Buffer;
    use crate::core::document::Document;
    use crate::core::editor::Editor;
    use crate::core::encoding::Encoding;
    use crate::core::selection::Selection;
    use std::path::PathBuf;
    use std::sync::{Arc, RwLock};

    fn make_editor(bytes: &[u8]) -> Editor {
        let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("test.bin"), Buffer::new(bytes.to_vec()))));
        Editor::new(doc)
    }

    #[test]
    fn test_inspector_field_reexport() {
        assert_eq!(InspectorField::Hex8.byte_len(), 1);
        assert_eq!(InspectorField::ALL.len(), 14);
    }

    #[test]
    fn test_selection_range_clamping() {
        let cursor_offset = 10;
        let total = 15;
        let byte_len = 8;
        let end = (cursor_offset + byte_len).min(total);
        assert_eq!(end, 15);

        let byte_len = 2;
        let end = (cursor_offset + byte_len).min(total);
        assert_eq!(end, 12);
    }

    #[test]
    fn test_decode_utf8_preview_byte_lengths() {
        assert_eq!(decode_utf8_preview(&[]), ("--".to_string(), 1));
        assert_eq!(decode_utf8_preview(b"A"), ("'A'".to_string(), 1));
        assert_eq!(decode_utf8_preview("é".as_bytes()), ("'é'".to_string(), 2));
        assert_eq!(decode_utf8_preview("あ".as_bytes()), ("'あ'".to_string(), 3));
        assert_eq!(decode_utf8_preview("😀".as_bytes()), ("'😀'".to_string(), 4));
        assert_eq!(decode_utf8_preview(&[0x00]), (".".to_string(), 1));
        assert_eq!(decode_utf8_preview(&[0xFF]), (".".to_string(), 1));
        assert_eq!(decode_utf8_preview(&[0xE3, 0x81]), (".".to_string(), 1));
    }

    #[test]
    fn test_decode_encoding_preview_multibyte() {
        assert_eq!(decode_encoding_preview(&[0x82, 0xA0], Encoding::ShiftJis), ("'あ'".to_string(), 2));
        assert_eq!(decode_encoding_preview(b"X", Encoding::ShiftJis), ("'X'".to_string(), 1));
        assert_eq!(decode_encoding_preview(&[], Encoding::ShiftJis), (".".to_string(), 1));
    }

    #[test]
    fn test_edit_invalidated_when_buffer_shrinks() {
        assert!(!is_edit_still_valid(0, 8, 0, 4, false));
        assert!(is_edit_still_valid(0, 4, 0, 4, false));
        assert!(!is_edit_still_valid(2, 4, 2, 5, false));
    }

    #[test]
    fn test_commit_rejects_shrunk_buffer_without_inserting() {
        let mut ed = make_editor(&[1, 2, 3, 4]);
        let (changed, should_notify) = apply_inspector_commit(&mut ed, 0, 8, vec![9; 8], Some(Selection::new(1, 3)));
        assert!(!changed);
        assert!(should_notify);
        assert_eq!(ed.total_size(), 4);
    }

    #[test]
    fn test_commit_unchanged_restores_selection_and_notifies() {
        let mut ed = make_editor(&[1, 2, 3, 4]);
        ed.set_selection(0, 4);
        let (changed, should_notify) = apply_inspector_commit(&mut ed, 0, 4, vec![1, 2, 3, 4], Some(Selection::new(1, 3)));
        assert!(!changed);
        assert!(should_notify);
        assert_eq!(ed.selection_range(), Some(1..3));
    }

    #[test]
    fn test_commit_changed_restores_selection() {
        let mut ed = make_editor(&[1, 2, 3, 4]);
        let (changed, should_notify) = apply_inspector_commit(&mut ed, 0, 4, vec![5, 6, 7, 8], Some(Selection::new(1, 3)));
        assert!(changed);
        assert!(should_notify);
        assert_eq!(ed.selection_range(), Some(1..3));
    }
}
