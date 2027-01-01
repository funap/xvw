use std::any::TypeId;
use std::sync::{Arc, Mutex};

use crate::core::encoding::Encoding;
use crate::core::radix::{ByteGroupSize, ByteOrder, DisplayRadix};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::{Action, Context, Menu, MenuItem, OsAction, SharedString, Window};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct MenuEditorState {
    pub has_doc: bool,
    pub has_tab: bool,
    pub has_diff: bool,
    pub has_any_editor: bool,
    pub has_open_folder: bool,
    pub has_file_path: bool,
    pub has_non_empty_doc: bool,
    pub is_read_only: bool,
    pub is_insert_mode: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_selection: bool,
    pub can_copy: bool,
    pub has_search_query: bool,
    pub can_switch_column: bool,
    pub can_navigate_back: bool,
    pub can_navigate_forward: bool,
    pub has_bookmarks: bool,
    pub has_bookmark_filter: bool,
    pub can_unfold_bookmark_at_cursor: bool,
    pub has_custom_layout: bool,
    pub can_remove_break_backward: bool,
    pub can_remove_break_forward: bool,
    pub has_structure: bool,
    pub has_structure_result: bool,
    pub can_compare_open_files: bool,
    pub can_compare_visible_panes: bool,
    pub has_multiple_panes: bool,
    pub has_diff_differences: bool,
    pub can_close_others: bool,
    pub can_close_right: bool,
    pub has_saved: bool,
    pub has_scratch: bool,
    pub encoding: Option<Encoding>,
    pub radix: Option<DisplayRadix>,
    pub group_size: Option<ByteGroupSize>,
    pub byte_order: Option<ByteOrder>,
    pub inline_structure_view: bool,
    pub hide_unbookmarked: bool,
    pub has_unsaved_changes: bool,
    pub show_unsaved_change_markers: bool,
}

impl MenuEditorState {
    /// Returns `true` when either a single-document editor or a diff view is active.
    #[inline]
    pub const fn has_document(&self) -> bool {
        self.has_doc || self.has_diff
    }

    /// Returns `true` when an active tab exists in the workspace.
    #[inline]
    pub const fn has_active_tab(&self) -> bool {
        self.has_tab || self.has_doc || self.has_diff
    }
}

type StatePredicate = Arc<dyn Fn(&MenuEditorState) -> bool + Send + Sync>;

#[derive(Clone)]
pub enum MenuItemDef {
    Action {
        label: SharedString,
        action: Arc<dyn Fn() -> Box<dyn Action> + Send + Sync>,
        action_type: TypeId,
        is_enabled: Option<fn(&MenuEditorState) -> bool>,
        is_checked: Option<StatePredicate>,
        os_action: Option<OsAction>,
    },
    /// Non-actionable disabled menu placeholder (shown in menus, omitted from the Command Palette).
    Placeholder {
        label: SharedString,
    },
    Submenu {
        label: SharedString,
        items: Vec<MenuItemDef>,
    },
    Separator,
}

impl MenuItemDef {
    pub fn action<A: Action + Clone + 'static + Sync>(label: impl Into<SharedString>, action: A) -> Self {
        Self::Action {
            label: label.into(),
            action: Arc::new(move || Box::new(action.clone())),
            action_type: TypeId::of::<A>(),
            is_enabled: None,
            is_checked: None,
            os_action: None,
        }
    }

    pub fn action_with_condition<A: Action + Clone + 'static + Sync>(
        label: impl Into<SharedString>,
        action: A,
        is_enabled: fn(&MenuEditorState) -> bool,
    ) -> Self {
        Self::Action {
            label: label.into(),
            action: Arc::new(move || Box::new(action.clone())),
            action_type: TypeId::of::<A>(),
            is_enabled: Some(is_enabled),
            is_checked: None,
            os_action: None,
        }
    }

    pub fn action_with_check<A, F>(label: impl Into<SharedString>, action: A, is_checked: F) -> Self
    where
        A: Action + Clone + 'static + Sync,
        F: Fn(&MenuEditorState) -> bool + Send + Sync + 'static,
    {
        Self::Action {
            label: label.into(),
            action: Arc::new(move || Box::new(action.clone())),
            action_type: TypeId::of::<A>(),
            is_enabled: None,
            is_checked: Some(Arc::new(is_checked)),
            os_action: None,
        }
    }

    pub fn action_with_condition_and_check<A, F>(label: impl Into<SharedString>, action: A, is_enabled: fn(&MenuEditorState) -> bool, is_checked: F) -> Self
    where
        A: Action + Clone + 'static + Sync,
        F: Fn(&MenuEditorState) -> bool + Send + Sync + 'static,
    {
        Self::Action {
            label: label.into(),
            action: Arc::new(move || Box::new(action.clone())),
            action_type: TypeId::of::<A>(),
            is_enabled: Some(is_enabled),
            is_checked: Some(Arc::new(is_checked)),
            os_action: None,
        }
    }

    pub fn action_with_condition_and_os_action<A: Action + Clone + 'static + Sync>(
        label: impl Into<SharedString>,
        action: A,
        is_enabled: fn(&MenuEditorState) -> bool,
        os_action: OsAction,
    ) -> Self {
        Self::Action {
            label: label.into(),
            action: Arc::new(move || Box::new(action.clone())),
            action_type: TypeId::of::<A>(),
            is_enabled: Some(is_enabled),
            is_checked: None,
            os_action: Some(os_action),
        }
    }

    pub fn placeholder(label: impl Into<SharedString>) -> Self {
        Self::Placeholder { label: label.into() }
    }

    pub fn submenu(label: impl Into<SharedString>, items: Vec<MenuItemDef>) -> Self {
        Self::Submenu { label: label.into(), items }
    }

    pub fn separator() -> Self {
        Self::Separator
    }

    pub fn to_gpui_menu_item(&self, state: &MenuEditorState) -> MenuItem {
        match self {
            MenuItemDef::Action {
                label,
                action,
                is_enabled,
                is_checked,
                os_action,
                ..
            } => MenuItem::Action {
                name: label.clone(),
                action: (action)(),
                os_action: *os_action,
                checked: is_checked.as_ref().is_some_and(|f| f(state)),
                disabled: is_enabled.is_some_and(|f| !f(state)),
            },
            MenuItemDef::Placeholder { label } => MenuItem::Action {
                name: label.clone(),
                action: Box::new(gpui_kit::NoAction),
                os_action: None,
                checked: false,
                disabled: true,
            },
            MenuItemDef::Submenu { label, items } => MenuItem::submenu(Menu {
                name: label.clone(),
                items: items.iter().map(|item| item.to_gpui_menu_item(state)).collect(),
                disabled: false,
            }),
            MenuItemDef::Separator => MenuItem::separator(),
        }
    }

    pub fn apply_to_popup_menu(&self, menu: PopupMenu, state: &MenuEditorState, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        match self {
            MenuItemDef::Action {
                label,
                action,
                is_enabled,
                is_checked,
                ..
            } => {
                let disabled = is_enabled.is_some_and(|f| !f(state));
                if let Some(checked_fn) = is_checked {
                    menu.menu_with_check_and_disabled(label.clone(), checked_fn(state), (action)(), disabled)
                } else {
                    menu.menu_with_disabled(label.clone(), (action)(), disabled)
                }
            }
            MenuItemDef::Placeholder { label } => menu.menu_with_disabled(label.clone(), Box::new(gpui_kit::NoAction), true),
            MenuItemDef::Submenu { label, items } => {
                let sub_items = items.clone();
                let state_copy = *state;
                menu.submenu(label.clone(), window, cx, move |sub_menu, window, cx| {
                    sub_items.iter().fold(sub_menu, |m, item| item.apply_to_popup_menu(m, &state_copy, window, cx))
                })
            }
            MenuItemDef::Separator => menu.separator(),
        }
    }
}

#[derive(Clone)]
pub struct MenuDef {
    pub name: SharedString,
    pub items: Vec<MenuItemDef>,
}

impl MenuDef {
    pub fn to_gpui_menu(&self, state: &MenuEditorState) -> Menu {
        Menu {
            name: self.name.clone(),
            items: self.items.iter().map(|item| item.to_gpui_menu_item(state)).collect(),
            disabled: false,
        }
    }

    pub fn build_popup_menu(&self, mut menu: PopupMenu, state: &MenuEditorState, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        for item in &self.items {
            menu = item.apply_to_popup_menu(menu, state, window, cx);
        }
        menu
    }
}

/// A flat command descriptor suitable for display and filtering in the Command Palette.
#[derive(Clone)]
pub struct PaletteCommand {
    pub category: SharedString,
    pub label: SharedString,
    pub title: SharedString,
    /// Optional English label used as a secondary search target when the UI locale is non-English.
    pub english_label: Option<SharedString>,
    /// Optional English full title (`"{Category}: {Path}"`) used for cross-language search and subtitle display.
    pub english_title: Option<SharedString>,
    pub action: Arc<dyn Fn() -> Box<dyn Action> + Send + Sync>,
    pub is_enabled: Option<fn(&MenuEditorState) -> bool>,
    pub shortcut: Option<SharedString>,
}

impl PaletteCommand {
    pub fn is_executable(&self, state: &MenuEditorState) -> bool {
        self.is_enabled.map(|f| f(state)).unwrap_or(true)
    }
}

/// Returns the platform-specific display shortcut string for an action type.
pub(crate) fn shortcut_for_action<A: Action + 'static>() -> Option<&'static str> {
    shortcut_for_action_type(TypeId::of::<A>())
}

/// Returns the platform-specific display shortcut string for a runtime action `TypeId`.
pub(crate) fn shortcut_for_action_type(type_id: TypeId) -> Option<&'static str> {
    use crate::actions::*;

    macro_rules! map_shortcuts {
        ($($action:ty => ($mac:expr, $other:expr)),* $(,)?) => {
            $(
                if type_id == TypeId::of::<$action>() {
                    #[cfg(target_os = "macos")]
                    {
                        return Some($mac);
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        return Some($other);
                    }
                }
            )*
        };
    }

    map_shortcuts!(
        NewFile => ("⌘N", "Ctrl+N"),
        OpenFileDialog => ("⌘O", "Ctrl+O"),
        QuickOpen => ("⌘P", "Ctrl+P"),
        OpenFolder => ("⇧⌘O", "Ctrl+Shift+O"),
        Save => ("⌘S", "Ctrl+S"),
        SaveAs => ("⇧⌘S", "Ctrl+Shift+S"),
        CloseActivePanel => ("⌘W", "Ctrl+W"),
        OpenSettings => ("⌘,", "Ctrl+,"),
        Quit => ("⌘Q", "Ctrl+Q"),
        Undo => ("⌘Z", "Ctrl+Z"),
        Redo => ("⇧⌘Z", "Ctrl+Shift+Z"),
        Cut => ("⌘X", "Ctrl+X"),
        Copy => ("⌘C", "Ctrl+C"),
        Paste => ("⌘V", "Ctrl+V"),
        CopyAsHexDump => ("⇧⌘C", "Ctrl+Shift+C"),
        SelectAll => ("⌘A", "Ctrl+A"),
        ToggleSearch => ("⌘F", "Ctrl+F"),
        ToggleReplace => ("⌥⌘F", "Ctrl+H"),
        ToggleSearchPanel => ("⇧⌘F", "Ctrl+Shift+F"),
        ShowSearchTab => ("⇧⌘F", "Ctrl+Shift+F"),
        SearchNext => ("⌘G", "F3"),
        SearchPrev => ("⇧⌘G", "Shift+F3"),
        ToggleInsertMode => ("⌥⌘I", "Insert"),
        UnfoldBookmarkAtCursor => ("⇧⌘]", "Ctrl+Shift+]"),
        ToggleLeftPanel => ("⌘B", "Ctrl+B"),
        ToggleBottomPanel => ("⌘J", "Ctrl+J"),
        ToggleRightPanel => ("⌥⌘B", "Alt+Ctrl+B"),
        FocusHexView => ("Esc", "Esc"),
        CommandPalette => ("⇧⌘P", "Ctrl+Shift+P"),
        ZoomIn => ("⌘+", "Ctrl++"),
        ZoomOut => ("⌘-", "Ctrl+-"),
        ResetZoom => ("⌘0", "Ctrl+0"),
        AddCustomBreak => ("Enter", "Enter"),
        JoinLine => ("⇧⌘J", "Ctrl+Shift+J"),
        ClearAllCustomBreaks => ("⇧⌘Backspace", "Ctrl+Shift+Backspace"),
        RemoveCustomBreaksInRange => ("⇧Enter", "Shift+Enter"),
        ToggleGoToAddress => ("⌘L", "Ctrl+L"),
        NavigateBack => ("⌃-", "Alt+Left"),
        NavigateForward => ("⌃⇧-", "Alt+Right"),
        GoToBeginning => ("⌘Home", "Ctrl+Home"),
        GoToEnd => ("⌘End", "Ctrl+End"),
        ToggleEditColumn => ("Tab", "Tab"),
        NextDifference => ("F7", "F7"),
        PrevDifference => ("⇧F7", "Shift+F7"),
        NextUnsavedChange => ("⌥F5", "Alt+F5"),
        PrevUnsavedChange => ("⇧⌥F5", "Shift+Alt+F5"),
        LoadStructureDefinition => ("⇧⌘K", "Ctrl+Shift+K"),
        ToggleInlineStructureView => ("⇧⌘V", "Ctrl+Shift+V"),
        CompareOpenFiles => ("⌥⌘D", "Alt+Ctrl+D"),
        NewScratchpad => ("⇧⌘N", "Ctrl+Shift+N"),
        ToggleScratchpadMode => ("⌘E", "Ctrl+E"),
        InsertActiveOffsetOnly => ("⌥⌘O", "Alt+Ctrl+O"),
        InsertActiveHexBytes => ("⌥⌘H", "Alt+Ctrl+H"),
        InsertActiveText => ("⌥⌘T", "Alt+Ctrl+T"),
        SplitRight => ("⌘\\", "Ctrl+\\"),
        SplitDown => ("⇧⌘D", "Ctrl+Shift+D"),
        FocusNextPane => ("⌥⌘]", "Alt+Ctrl+]"),
        FocusPrevPane => ("⌥⌘[", "Alt+Ctrl+["),
        ActivateNextTab => ("⌃Tab", "Ctrl+Tab"),
        ActivatePreviousTab => ("⌃⇧Tab", "Ctrl+Shift+Tab"),
    );

    None
}

fn format_palette_title(category: &str, prefix_path: &str, label: &str) -> String {
    if prefix_path.is_empty() {
        format!("{category}: {label}")
    } else {
        format!("{category}: {prefix_path} > {label}")
    }
}

fn format_submenu_prefix(prefix_path: &str, label: &str) -> String {
    if prefix_path.is_empty() {
        label.to_string()
    } else {
        format!("{prefix_path} > {label}")
    }
}

fn collect_items_into(category: &str, prefix_path: &str, items: &[MenuItemDef], out: &mut Vec<PaletteCommand>) {
    for item in items {
        match item {
            MenuItemDef::Action {
                label,
                action,
                action_type,
                is_enabled,
                ..
            } => {
                let full_title = format_palette_title(category, prefix_path, label.as_ref());
                let shortcut = shortcut_for_action_type(*action_type).map(SharedString::from);
                out.push(PaletteCommand {
                    category: SharedString::from(category.to_string()),
                    label: label.clone(),
                    title: SharedString::from(full_title),
                    english_label: None,
                    english_title: None,
                    action: Arc::clone(action),
                    is_enabled: *is_enabled,
                    shortcut,
                });
            }
            MenuItemDef::Submenu { label, items } => {
                let next_prefix = format_submenu_prefix(prefix_path, label.as_ref());
                collect_items_into(category, &next_prefix, items, out);
            }
            MenuItemDef::Placeholder { .. } | MenuItemDef::Separator => {}
        }
    }
}

fn collect_items_into_with_aliases(
    category: &str,
    prefix_path: &str,
    items: &[MenuItemDef],
    alias_category: &str,
    alias_prefix_path: &str,
    alias_items: &[MenuItemDef],
    out: &mut Vec<PaletteCommand>,
) {
    for (idx, item) in items.iter().enumerate() {
        let alias_item = alias_items.get(idx);
        match item {
            MenuItemDef::Action {
                label,
                action,
                action_type,
                is_enabled,
                ..
            } => {
                let full_title = format_palette_title(category, prefix_path, label.as_ref());
                let (english_label, english_title) = match alias_item {
                    Some(MenuItemDef::Action { label: alias_label, .. }) => {
                        let alias_full_title = format_palette_title(alias_category, alias_prefix_path, alias_label.as_ref());
                        if alias_full_title != full_title {
                            (Some(alias_label.clone()), Some(SharedString::from(alias_full_title)))
                        } else {
                            (None, None)
                        }
                    }
                    _ => (None, None),
                };
                let shortcut = shortcut_for_action_type(*action_type).map(SharedString::from);
                out.push(PaletteCommand {
                    category: SharedString::from(category.to_string()),
                    label: label.clone(),
                    title: SharedString::from(full_title),
                    english_label,
                    english_title,
                    action: Arc::clone(action),
                    is_enabled: *is_enabled,
                    shortcut,
                });
            }
            MenuItemDef::Submenu { label, items } => {
                let next_prefix = format_submenu_prefix(prefix_path, label.as_ref());
                if let Some(MenuItemDef::Submenu {
                    label: alias_label,
                    items: sub_alias_items,
                }) = alias_item
                {
                    let next_alias_prefix = format_submenu_prefix(alias_prefix_path, alias_label.as_ref());
                    collect_items_into_with_aliases(category, &next_prefix, items, alias_category, &next_alias_prefix, sub_alias_items, out);
                } else {
                    collect_items_into(category, &next_prefix, items, out);
                }
            }
            MenuItemDef::Placeholder { .. } | MenuItemDef::Separator => {}
        }
    }
}

/// Recursively flattens application menu hierarchies into a list of searchable palette commands.
pub fn collect_palette_commands(menus: &[MenuDef]) -> Vec<PaletteCommand> {
    let mut commands = Vec::new();
    for menu in menus {
        collect_items_into(menu.name.as_ref(), "", &menu.items, &mut commands);
    }
    commands
}

/// Recursively flattens localized menu hierarchies alongside structurally matching English menus,
/// attaching English command aliases whenever an English title differs from the localized title.
pub fn collect_palette_commands_with_aliases(menus: &[MenuDef], alias_menus: &[MenuDef]) -> Vec<PaletteCommand> {
    let mut commands = Vec::new();
    for (idx, menu) in menus.iter().enumerate() {
        if let Some(alias_menu) = alias_menus.get(idx) {
            collect_items_into_with_aliases(
                menu.name.as_ref(),
                "",
                &menu.items,
                alias_menu.name.as_ref(),
                "",
                &alias_menu.items,
                &mut commands,
            );
        } else {
            collect_items_into(menu.name.as_ref(), "", &menu.items, &mut commands);
        }
    }
    commands
}

/// Removes duplicate palette commands that dispatch an identical action, preserving first occurrence.
/// Uses `Action::partial_eq` so parameterized actions with distinct payloads (e.g. `SetEncoding`,
/// `OpenScratchpadFile`) remain separate entries.
fn deduplicate_palette_commands(commands: Vec<PaletteCommand>) -> Vec<PaletteCommand> {
    let mut unique: Vec<PaletteCommand> = Vec::with_capacity(commands.len());
    let mut seen: Vec<Box<dyn Action>> = Vec::with_capacity(commands.len());
    for cmd in commands {
        let action = (cmd.action)();
        if !seen.iter().any(|existing| existing.partial_eq(action.as_ref())) {
            seen.push(action);
            unique.push(cmd);
        }
    }
    unique
}

/// Builds Command Palette entries for the active UI locale, attaching English aliases when
/// the active locale is non-English.
pub fn application_palette_commands() -> Vec<PaletteCommand> {
    let locale = rust_i18n::locale();
    let recent_scratches = crate::service::ScratchService::list_scratches();
    application_palette_commands_for_locale_with_scratches(&locale, &recent_scratches)
}

pub(crate) fn application_palette_commands_for_locale_with_scratches(
    locale: &str,
    recent_scratches: &[crate::service::scratch_service::ScratchEntry],
) -> Vec<PaletteCommand> {
    let menus = application_menus_for_locale_with_scratches(locale, recent_scratches);
    let commands = if crate::settings::language::supports_english_command_alias(locale) {
        let english_menus = application_menus_for_locale_with_scratches(crate::settings::language::LOCALE_EN, recent_scratches);
        collect_palette_commands_with_aliases(&menus, &english_menus)
    } else {
        collect_palette_commands(&menus)
    };
    deduplicate_palette_commands(commands)
}

pub fn application_menus() -> Vec<MenuDef> {
    let locale = rust_i18n::locale();
    application_menus_for_locale(&locale)
}

/// Builds the full application menu tree in the specified `rust-i18n` locale.
pub fn application_menus_for_locale(locale: &str) -> Vec<MenuDef> {
    let recent_scratches = crate::service::ScratchService::list_scratches();
    application_menus_for_locale_with_scratches(locale, &recent_scratches)
}

fn application_menus_for_locale_with_scratches(locale: &str, recent_scratches: &[crate::service::scratch_service::ScratchEntry]) -> Vec<MenuDef> {
    vec![
        build_file_menu(locale),
        build_edit_menu(locale),
        build_view_menu(locale),
        build_go_menu(locale),
        build_analysis_menu(locale),
        build_scratch_menu(locale, recent_scratches),
        build_window_menu(locale),
        build_help_menu(locale),
    ]
}

fn build_macos_app_menu(locale: &str) -> MenuDef {
    MenuDef {
        name: "xvw".into(),
        items: vec![
            MenuItemDef::action(rust_i18n::t!("menu.app.about", locale = locale).into_owned(), crate::actions::OpenAbout),
            MenuItemDef::separator(),
            MenuItemDef::action(rust_i18n::t!("menu.app.settings", locale = locale).into_owned(), crate::actions::OpenSettings),
            MenuItemDef::separator(),
            MenuItemDef::action(rust_i18n::t!("menu.app.quit", locale = locale).into_owned(), crate::actions::Quit),
        ],
    }
}

pub(crate) fn build_native_menus(state: &MenuEditorState, include_macos_app_menu: bool) -> Vec<Menu> {
    let locale = rust_i18n::locale();
    let mut menus = Vec::new();
    if include_macos_app_menu {
        menus.push(build_macos_app_menu(&locale).to_gpui_menu(state));
    }
    menus.extend(application_menus_for_locale(&locale).iter().map(|menu| menu.to_gpui_menu(state)));
    menus
}

static LAST_MENU_STATE: Mutex<Option<MenuEditorState>> = Mutex::new(None);

fn store_last_menu_state(state: MenuEditorState) {
    let mut guard = LAST_MENU_STATE.lock().unwrap_or_else(|poison| poison.into_inner());
    *guard = Some(state);
}

pub(crate) fn last_menu_state() -> MenuEditorState {
    let guard = LAST_MENU_STATE.lock().unwrap_or_else(|poison| poison.into_inner());
    guard.unwrap_or_default()
}

/// Updates the system menu bar with the latest application menus and editor state.
pub fn update_application_menus_with_state(state: &MenuEditorState, cx: &gpui_kit::App) {
    store_last_menu_state(*state);
    cx.set_menus(build_native_menus(state, cfg!(target_os = "macos")));
}

/// Refreshes the system menu bar (e.g. during startup or scratchpad list updates) while preserving the last known editor state.
pub fn update_application_menus(cx: &gpui_kit::App) {
    let state = last_menu_state();
    cx.set_menus(build_native_menus(&state, cfg!(target_os = "macos")));
}

fn build_file_menu(locale: &str) -> MenuDef {
    MenuDef {
        name: rust_i18n::t!("menu.file.title", locale = locale).into_owned().into(),
        items: vec![
            MenuItemDef::action(rust_i18n::t!("menu.file.new_file", locale = locale).into_owned(), crate::actions::NewFile),
            MenuItemDef::action(
                rust_i18n::t!("menu.file.open_file", locale = locale).into_owned(),
                crate::actions::OpenFileDialog,
            ),
            MenuItemDef::action(rust_i18n::t!("menu.file.quick_open", locale = locale).into_owned(), crate::actions::QuickOpen),
            MenuItemDef::action(rust_i18n::t!("menu.file.open_folder", locale = locale).into_owned(), crate::actions::OpenFolder),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.file.close_folder", locale = locale).into_owned(),
                crate::actions::CloseFolder,
                |s| s.has_open_folder,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(rust_i18n::t!("menu.file.save", locale = locale).into_owned(), crate::actions::Save, |s| {
                !s.is_read_only && s.has_document()
            }),
            MenuItemDef::action_with_condition(rust_i18n::t!("menu.file.save_as", locale = locale).into_owned(), crate::actions::SaveAs, |s| {
                s.has_document()
            }),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.file.import", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action(
                        rust_i18n::t!("menu.file.import_hex_mot", locale = locale).into_owned(),
                        crate::actions::ImportHexOrMot,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.file.import_base64", locale = locale).into_owned(),
                        crate::actions::ImportBase64,
                    ),
                ],
            ),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.file.export", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.export_base64", locale = locale).into_owned(),
                        crate::actions::ExportBase64,
                        |s| s.has_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.export_motorola_srec", locale = locale).into_owned(),
                        crate::actions::ExportMotorolaSrec,
                        |s| s.has_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.export_intel_hex", locale = locale).into_owned(),
                        crate::actions::ExportIntelHex,
                        |s| s.has_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.export_raw_binary", locale = locale).into_owned(),
                        crate::actions::ExportRawBinary,
                        |s| s.has_doc,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.export_diff_html", locale = locale).into_owned(),
                        crate::actions::ExportDiffHtml,
                        |s| s.has_diff,
                    ),
                ],
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.file.close_tab", locale = locale).into_owned(),
                crate::actions::CloseActivePanel,
                |s| s.has_active_tab(),
            ),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.file.close_other_tabs", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.close_others", locale = locale).into_owned(),
                        crate::actions::CloseOtherTabs,
                        |s| s.can_close_others,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.close_tabs_to_right", locale = locale).into_owned(),
                        crate::actions::CloseTabsToRight,
                        |s| s.can_close_right,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.close_saved_tabs", locale = locale).into_owned(),
                        crate::actions::CloseSavedTabs,
                        |s| s.has_saved,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.file.close_all_tabs", locale = locale).into_owned(),
                        crate::actions::CloseAllTabs,
                        |s| s.has_active_tab(),
                    ),
                ],
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.file.copy_path", locale = locale).into_owned(),
                crate::actions::CopyPath,
                |s| s.has_document() && s.has_file_path,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.file.copy_file_name", locale = locale).into_owned(),
                crate::actions::CopyFileName,
                |s| s.has_document(),
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.file.reveal_in_file_manager", locale = locale).into_owned(),
                crate::actions::RevealInExplorer,
                |s| s.has_doc && s.has_file_path,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action(rust_i18n::t!("menu.file.settings", locale = locale).into_owned(), crate::actions::OpenSettings),
            MenuItemDef::separator(),
            MenuItemDef::action(rust_i18n::t!("menu.file.quit", locale = locale).into_owned(), crate::actions::Quit),
        ],
    }
}

fn build_edit_menu(locale: &str) -> MenuDef {
    use crate::core::bookmark::BookmarkColor;
    use crate::ui::i18n::labels::{bookmark_color_name_for_locale, bookmark_color_only_label_for_locale};

    MenuDef {
        name: rust_i18n::t!("menu.edit.title", locale = locale).into_owned().into(),
        items: vec![
            MenuItemDef::action_with_condition_and_os_action(
                rust_i18n::t!("menu.edit.undo", locale = locale).into_owned(),
                crate::actions::Undo,
                |s| s.can_undo,
                OsAction::Undo,
            ),
            MenuItemDef::action_with_condition_and_os_action(
                rust_i18n::t!("menu.edit.redo", locale = locale).into_owned(),
                crate::actions::Redo,
                |s| s.can_redo,
                OsAction::Redo,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition_and_os_action(
                rust_i18n::t!("menu.edit.cut", locale = locale).into_owned(),
                crate::actions::Cut,
                |s| !s.is_read_only && s.has_document() && s.has_selection,
                OsAction::Cut,
            ),
            MenuItemDef::action_with_condition_and_os_action(
                rust_i18n::t!("menu.edit.copy", locale = locale).into_owned(),
                crate::actions::Copy,
                |s| s.can_copy,
                OsAction::Copy,
            ),
            MenuItemDef::action_with_condition_and_os_action(
                rust_i18n::t!("menu.edit.paste", locale = locale).into_owned(),
                crate::actions::Paste,
                |s| !s.is_read_only && s.has_document(),
                OsAction::Paste,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.edit.fill_selection", locale = locale).into_owned(),
                crate::actions::FillSelection,
                |s| !s.is_read_only && s.has_doc && s.has_selection,
            ),
            MenuItemDef::action_with_condition_and_check(
                rust_i18n::t!("menu.edit.toggle_insert_mode", locale = locale).into_owned(),
                crate::actions::ToggleInsertMode,
                |s| !s.is_read_only && s.has_document(),
                |s| s.is_insert_mode,
            ),
            MenuItemDef::action_with_condition_and_check(
                rust_i18n::t!("menu.edit.toggle_read_only", locale = locale).into_owned(),
                crate::actions::ToggleReadOnly,
                |s| s.has_document(),
                |s| s.has_document() && s.is_read_only,
            ),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.edit.copy_as", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_hex_dump", locale = locale).into_owned(),
                        crate::actions::CopyAsHexDump,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_hex_spaces", locale = locale).into_owned(),
                        crate::actions::CopyAsHexSpaces,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_hex_stream", locale = locale).into_owned(),
                        crate::actions::CopyAsHexStream,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_printable_text", locale = locale).into_owned(),
                        crate::actions::CopyAsPrintableText,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_escaped_string", locale = locale).into_owned(),
                        crate::actions::CopyAsEscapedString,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_base64", locale = locale).into_owned(),
                        crate::actions::CopyAsBase64,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_binary", locale = locale).into_owned(),
                        crate::actions::CopyAsBinary,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_cpp_array", locale = locale).into_owned(),
                        crate::actions::CopyAsCppArray,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_rust_array", locale = locale).into_owned(),
                        crate::actions::CopyAsRustArray,
                        |s| s.has_doc && s.can_copy,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.as_json_array", locale = locale).into_owned(),
                        crate::actions::CopyAsJsonArray,
                        |s| s.has_doc && s.can_copy,
                    ),
                ],
            ),
            MenuItemDef::action_with_condition_and_os_action(
                rust_i18n::t!("menu.edit.select_all", locale = locale).into_owned(),
                crate::actions::SelectAll,
                |s| s.has_document() && s.has_non_empty_doc,
                OsAction::SelectAll,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.edit.find", locale = locale).into_owned(),
                crate::actions::ToggleSearch,
                |s| s.has_document(),
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.edit.replace", locale = locale).into_owned(),
                crate::actions::ToggleReplace,
                |s| !s.is_read_only && s.has_document(),
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.edit.find_in_file", locale = locale).into_owned(),
                crate::actions::ToggleSearchPanel,
                |s| s.has_doc,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.edit.find_next", locale = locale).into_owned(),
                crate::actions::SearchNext,
                |s| s.has_document() && s.has_search_query,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.edit.find_previous", locale = locale).into_owned(),
                crate::actions::SearchPrev,
                |s| s.has_document() && s.has_search_query,
            ),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.edit.bookmark", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(bookmark_color_name_for_locale(BookmarkColor::Red, locale), crate::actions::BookmarkRed, |s| {
                        s.has_doc && s.has_non_empty_doc
                    }),
                    MenuItemDef::action_with_condition(
                        bookmark_color_name_for_locale(BookmarkColor::Orange, locale),
                        crate::actions::BookmarkOrange,
                        |s| s.has_doc && s.has_non_empty_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        bookmark_color_name_for_locale(BookmarkColor::Yellow, locale),
                        crate::actions::BookmarkYellow,
                        |s| s.has_doc && s.has_non_empty_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        bookmark_color_name_for_locale(BookmarkColor::Green, locale),
                        crate::actions::BookmarkGreen,
                        |s| s.has_doc && s.has_non_empty_doc,
                    ),
                    MenuItemDef::action_with_condition(bookmark_color_name_for_locale(BookmarkColor::Cyan, locale), crate::actions::BookmarkCyan, |s| {
                        s.has_doc && s.has_non_empty_doc
                    }),
                    MenuItemDef::action_with_condition(bookmark_color_name_for_locale(BookmarkColor::Blue, locale), crate::actions::BookmarkBlue, |s| {
                        s.has_doc && s.has_non_empty_doc
                    }),
                    MenuItemDef::action_with_condition(
                        bookmark_color_name_for_locale(BookmarkColor::Purple, locale),
                        crate::actions::BookmarkPurple,
                        |s| s.has_doc && s.has_non_empty_doc,
                    ),
                    MenuItemDef::action_with_condition(bookmark_color_name_for_locale(BookmarkColor::Pink, locale), crate::actions::BookmarkPink, |s| {
                        s.has_doc && s.has_non_empty_doc
                    }),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.clear_bookmark", locale = locale).into_owned(),
                        crate::actions::ClearBookmark,
                        |s| s.has_doc && s.has_bookmarks,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.clear_all_bookmarks", locale = locale).into_owned(),
                        crate::actions::ClearAllBookmarks,
                        |s| s.has_doc && s.has_bookmarks,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.import_bookmarks", locale = locale).into_owned(),
                        crate::actions::ImportBookmarks,
                        |s| s.has_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.export_bookmarks", locale = locale).into_owned(),
                        crate::actions::ExportBookmarks,
                        |s| s.has_doc && s.has_bookmarks,
                    ),
                ],
            ),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.edit.bookmark_visibility", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.show_all_bookmarks", locale = locale).into_owned(),
                        crate::actions::ShowAllBookmarks,
                        |s| s.has_doc && s.has_bookmark_filter,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.hide_all_bookmarks", locale = locale).into_owned(),
                        crate::actions::HideAllBookmarks,
                        |s| s.has_doc && s.has_bookmarks,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition_and_check(
                        rust_i18n::t!("menu.edit.show_only_bookmarked", locale = locale).into_owned(),
                        crate::actions::ToggleHideUnbookmarked,
                        |s| s.has_doc && (s.has_bookmarks || s.hide_unbookmarked),
                        |s| s.has_doc && s.hide_unbookmarked,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.edit.unfold_at_cursor", locale = locale).into_owned(),
                        crate::actions::UnfoldBookmarkAtCursor,
                        |s| s.has_doc && s.can_unfold_bookmark_at_cursor,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::submenu(
                        rust_i18n::t!("menu.edit.toggle_by_color", locale = locale).into_owned(),
                        vec![
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Red, locale),
                                crate::actions::ToggleBookmarkRed,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Orange, locale),
                                crate::actions::ToggleBookmarkOrange,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Yellow, locale),
                                crate::actions::ToggleBookmarkYellow,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Green, locale),
                                crate::actions::ToggleBookmarkGreen,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Cyan, locale),
                                crate::actions::ToggleBookmarkCyan,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Blue, locale),
                                crate::actions::ToggleBookmarkBlue,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Purple, locale),
                                crate::actions::ToggleBookmarkPurple,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_name_for_locale(BookmarkColor::Pink, locale),
                                crate::actions::ToggleBookmarkPink,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                        ],
                    ),
                    MenuItemDef::submenu(
                        rust_i18n::t!("menu.edit.show_only_color", locale = locale).into_owned(),
                        vec![
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Red, locale),
                                crate::actions::ShowOnlyBookmarkRed,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Orange, locale),
                                crate::actions::ShowOnlyBookmarkOrange,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Yellow, locale),
                                crate::actions::ShowOnlyBookmarkYellow,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Green, locale),
                                crate::actions::ShowOnlyBookmarkGreen,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Cyan, locale),
                                crate::actions::ShowOnlyBookmarkCyan,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Blue, locale),
                                crate::actions::ShowOnlyBookmarkBlue,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Purple, locale),
                                crate::actions::ShowOnlyBookmarkPurple,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                            MenuItemDef::action_with_condition(
                                bookmark_color_only_label_for_locale(BookmarkColor::Pink, locale),
                                crate::actions::ShowOnlyBookmarkPink,
                                |s| s.has_doc && (s.has_bookmarks || s.has_bookmark_filter),
                            ),
                        ],
                    ),
                ],
            ),
        ],
    }
}

fn build_view_menu(locale: &str) -> MenuDef {
    use crate::ui::i18n::labels::{
        byte_group_size_label_for_locale, byte_order_label_for_locale, display_radix_label_for_locale, encoding_category_label_for_locale,
    };

    let mut encoding_items = Vec::new();

    // Primary encodings (ASCII, UTF-8, UTF-16LE, UTF-16BE) directly at top level
    for &encoding in Encoding::primary_encodings() {
        encoding_items.push(MenuItemDef::action_with_condition_and_check(
            encoding.label(),
            crate::actions::SetEncoding { encoding },
            |s| s.has_document(),
            move |s| s.encoding == Some(encoding),
        ));
    }

    encoding_items.push(MenuItemDef::separator());

    // Regional/legacy categories as submenus
    for (category, encodings) in Encoding::secondary_categories() {
        let cat_items = encodings
            .iter()
            .copied()
            .map(|encoding| {
                MenuItemDef::action_with_condition_and_check(
                    encoding.label(),
                    crate::actions::SetEncoding { encoding },
                    |s| s.has_document(),
                    move |s| s.encoding == Some(encoding),
                )
            })
            .collect();
        encoding_items.push(MenuItemDef::submenu(encoding_category_label_for_locale(*category, locale), cat_items));
    }

    MenuDef {
        name: rust_i18n::t!("menu.view.title", locale = locale).into_owned().into(),
        items: vec![
            MenuItemDef::action(
                rust_i18n::t!("menu.view.command_palette", locale = locale).into_owned(),
                crate::actions::CommandPalette,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action(
                rust_i18n::t!("menu.view.toggle_left_panel", locale = locale).into_owned(),
                crate::actions::ToggleLeftPanel,
            ),
            MenuItemDef::action(
                rust_i18n::t!("menu.view.toggle_bottom_panel", locale = locale).into_owned(),
                crate::actions::ToggleBottomPanel,
            ),
            MenuItemDef::action(
                rust_i18n::t!("menu.view.toggle_right_panel", locale = locale).into_owned(),
                crate::actions::ToggleRightPanel,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.view.focus_active_editor", locale = locale).into_owned(),
                crate::actions::FocusHexView,
                |s| s.has_active_tab() || s.has_scratch,
            ),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.view.panels", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_files", locale = locale).into_owned(),
                        crate::actions::ShowFilesTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_search", locale = locale).into_owned(),
                        crate::actions::ShowSearchTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_strings", locale = locale).into_owned(),
                        crate::actions::ShowStringsTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_compression", locale = locale).into_owned(),
                        crate::actions::ShowCompressionTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_structure", locale = locale).into_owned(),
                        crate::actions::ShowStructureTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_inspector", locale = locale).into_owned(),
                        crate::actions::ShowInspectorTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_visual_map", locale = locale).into_owned(),
                        crate::actions::OpenVisualMap,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_checksum", locale = locale).into_owned(),
                        crate::actions::ShowChecksumTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_bookmarks", locale = locale).into_owned(),
                        crate::actions::ShowBookmarksTab,
                    ),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_patterns", locale = locale).into_owned(),
                        crate::actions::ShowPatternsTab,
                    ),
                    MenuItemDef::action(rust_i18n::t!("menu.view.panel_yara", locale = locale).into_owned(), crate::actions::ShowYaraTab),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.panel_scratchpad", locale = locale).into_owned(),
                        crate::actions::ShowScratchpadTab,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action(
                        rust_i18n::t!("menu.view.reset_panel_layout", locale = locale).into_owned(),
                        crate::actions::ResetPanelLayout,
                    ),
                ],
            ),
            MenuItemDef::separator(),
            MenuItemDef::action(rust_i18n::t!("menu.view.zoom_in", locale = locale).into_owned(), crate::actions::ZoomIn),
            MenuItemDef::action(rust_i18n::t!("menu.view.zoom_out", locale = locale).into_owned(), crate::actions::ZoomOut),
            MenuItemDef::action(rust_i18n::t!("menu.view.reset_zoom", locale = locale).into_owned(), crate::actions::ResetZoom),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.view.radix", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition_and_check(
                        display_radix_label_for_locale(DisplayRadix::Hexadecimal, locale),
                        crate::actions::SetRadixHex,
                        |s| s.has_document(),
                        |s| s.radix == Some(DisplayRadix::Hexadecimal),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        display_radix_label_for_locale(DisplayRadix::SignedDecimal, locale),
                        crate::actions::SetRadixSignedDec,
                        |s| s.has_document(),
                        |s| s.radix == Some(DisplayRadix::SignedDecimal),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        display_radix_label_for_locale(DisplayRadix::Decimal, locale),
                        crate::actions::SetRadixDec,
                        |s| s.has_document(),
                        |s| s.radix == Some(DisplayRadix::Decimal),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        display_radix_label_for_locale(DisplayRadix::Octal, locale),
                        crate::actions::SetRadixOct,
                        |s| s.has_document(),
                        |s| s.radix == Some(DisplayRadix::Octal),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        display_radix_label_for_locale(DisplayRadix::Binary, locale),
                        crate::actions::SetRadixBin,
                        |s| s.has_document(),
                        |s| s.radix == Some(DisplayRadix::Binary),
                    ),
                ],
            ),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.view.grouping", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition_and_check(
                        byte_group_size_label_for_locale(ByteGroupSize::One, locale),
                        crate::actions::SetGroupSize1,
                        |s| s.has_document(),
                        |s| s.group_size == Some(ByteGroupSize::One),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        byte_group_size_label_for_locale(ByteGroupSize::Two, locale),
                        crate::actions::SetGroupSize2,
                        |s| s.has_document(),
                        |s| s.group_size == Some(ByteGroupSize::Two),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        byte_group_size_label_for_locale(ByteGroupSize::Four, locale),
                        crate::actions::SetGroupSize4,
                        |s| s.has_document(),
                        |s| s.group_size == Some(ByteGroupSize::Four),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        byte_group_size_label_for_locale(ByteGroupSize::Eight, locale),
                        crate::actions::SetGroupSize8,
                        |s| s.has_document(),
                        |s| s.group_size == Some(ByteGroupSize::Eight),
                    ),
                ],
            ),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.view.byte_order", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition_and_check(
                        byte_order_label_for_locale(ByteOrder::LittleEndian, locale),
                        crate::actions::SetByteOrderLittleEndian,
                        |s| s.has_document(),
                        |s| s.byte_order == Some(ByteOrder::LittleEndian),
                    ),
                    MenuItemDef::action_with_condition_and_check(
                        byte_order_label_for_locale(ByteOrder::BigEndian, locale),
                        crate::actions::SetByteOrderBigEndian,
                        |s| s.has_document(),
                        |s| s.byte_order == Some(ByteOrder::BigEndian),
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.view.toggle_byte_order", locale = locale).into_owned(),
                        crate::actions::ToggleByteOrder,
                        |s| s.has_document(),
                    ),
                ],
            ),
            MenuItemDef::submenu(rust_i18n::t!("menu.view.encoding", locale = locale).into_owned(), encoding_items),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.view.custom_line_breaks", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.view.break_line", locale = locale).into_owned(),
                        crate::actions::AddCustomBreak,
                        |s| s.has_doc && s.has_non_empty_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.view.join_lines", locale = locale).into_owned(),
                        crate::actions::JoinLine,
                        |s| s.has_doc && s.has_non_empty_doc,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.view.remove_break_backward", locale = locale).into_owned(),
                        crate::actions::RemoveCustomBreakBackward,
                        |s| s.has_doc && s.can_remove_break_backward,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.view.remove_break_forward", locale = locale).into_owned(),
                        crate::actions::RemoveCustomBreakForward,
                        |s| s.has_doc && s.can_remove_break_forward,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.view.reset_breaks_in_selection", locale = locale).into_owned(),
                        crate::actions::RemoveCustomBreaksInRange,
                        |s| s.has_doc && s.has_selection && s.has_custom_layout,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.view.reset_custom_breaks", locale = locale).into_owned(),
                        crate::actions::ClearAllCustomBreaks,
                        |s| s.has_doc && s.has_custom_layout,
                    ),
                ],
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_check(
                rust_i18n::t!("menu.view.show_unsaved_change_markers", locale = locale).into_owned(),
                crate::actions::ToggleUnsavedChangeMarkers,
                |s| s.show_unsaved_change_markers,
            ),
        ],
    }
}

fn build_go_menu(locale: &str) -> MenuDef {
    MenuDef {
        name: rust_i18n::t!("menu.go.title", locale = locale).into_owned().into(),
        items: vec![
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.go_to_address", locale = locale).into_owned(),
                crate::actions::ToggleGoToAddress,
                |s| s.has_document(),
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.navigate_back", locale = locale).into_owned(),
                crate::actions::NavigateBack,
                |s| s.has_doc && s.can_navigate_back,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.navigate_forward", locale = locale).into_owned(),
                crate::actions::NavigateForward,
                |s| s.has_doc && s.can_navigate_forward,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.go_to_beginning", locale = locale).into_owned(),
                crate::actions::GoToBeginning,
                |s| s.has_document(),
            ),
            MenuItemDef::action_with_condition(rust_i18n::t!("menu.go.go_to_end", locale = locale).into_owned(), crate::actions::GoToEnd, |s| {
                s.has_document()
            }),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.switch_hex_ascii", locale = locale).into_owned(),
                crate::actions::ToggleEditColumn,
                |s| s.has_document() && s.can_switch_column,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.next_difference", locale = locale).into_owned(),
                crate::actions::NextDifference,
                |s| s.has_diff && s.has_diff_differences,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.previous_difference", locale = locale).into_owned(),
                crate::actions::PrevDifference,
                |s| s.has_diff && s.has_diff_differences,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.next_unsaved_change", locale = locale).into_owned(),
                crate::actions::NextUnsavedChange,
                |s| s.has_document() && s.has_unsaved_changes,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.go.previous_unsaved_change", locale = locale).into_owned(),
                crate::actions::PrevUnsavedChange,
                |s| s.has_document() && s.has_unsaved_changes,
            ),
        ],
    }
}

fn build_analysis_menu(locale: &str) -> MenuDef {
    MenuDef {
        name: rust_i18n::t!("menu.analysis.title", locale = locale).into_owned().into(),
        items: vec![
            MenuItemDef::submenu(
                rust_i18n::t!("menu.analysis.structure", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.load_definition", locale = locale).into_owned(),
                        crate::actions::LoadStructureDefinition,
                        |s| s.has_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.load_protobuf_schema", locale = locale).into_owned(),
                        crate::actions::LoadProtobufSchema,
                        |s| s.has_doc,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.clear_definition", locale = locale).into_owned(),
                        crate::actions::ClearStructureDefinition,
                        |s| s.has_doc && s.has_structure,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition_and_check(
                        rust_i18n::t!("menu.analysis.toggle_inline_structure", locale = locale).into_owned(),
                        crate::actions::ToggleInlineStructureView,
                        |s| s.has_doc,
                        |s| s.has_doc && s.inline_structure_view,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.expand_all", locale = locale).into_owned(),
                        crate::actions::ExpandAllStructure,
                        |s| s.has_doc && s.has_structure_result,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.collapse_all", locale = locale).into_owned(),
                        crate::actions::CollapseAllStructure,
                        |s| s.has_doc && s.has_structure_result,
                    ),
                ],
            ),
            MenuItemDef::separator(),
            MenuItemDef::action(
                rust_i18n::t!("menu.analysis.visual_map", locale = locale).into_owned(),
                crate::actions::OpenVisualMap,
            ),
            MenuItemDef::action(
                rust_i18n::t!("menu.analysis.checksum_calculation", locale = locale).into_owned(),
                crate::actions::ShowChecksumTab,
            ),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.analysis.decompress_selection", locale = locale).into_owned(),
                crate::core::compression::CompressionAlgorithm::ALL
                    .into_iter()
                    .map(|algorithm| {
                        MenuItemDef::action_with_condition(algorithm.label(), crate::actions::DecompressSelection { algorithm }, |s| {
                            s.has_document() && s.has_selection
                        })
                    })
                    .collect(),
            ),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.analysis.compare_diff", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.compare_open_files", locale = locale).into_owned(),
                        crate::actions::CompareOpenFiles,
                        |s| s.can_compare_open_files,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.compare_visible_panes", locale = locale).into_owned(),
                        crate::actions::CompareVisiblePanes,
                        |s| s.can_compare_visible_panes,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.swap_diff_files", locale = locale).into_owned(),
                        crate::actions::SwapDiffFiles,
                        |s| s.has_diff,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.refresh_diff", locale = locale).into_owned(),
                        crate::actions::RefreshDiff,
                        |s| s.has_diff,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.analysis.export_diff_html", locale = locale).into_owned(),
                        crate::actions::ExportDiffHtml,
                        |s| s.has_diff,
                    ),
                    MenuItemDef::separator(),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.go.next_difference", locale = locale).into_owned(),
                        crate::actions::NextDifference,
                        |s| s.has_diff && s.has_diff_differences,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.go.previous_difference", locale = locale).into_owned(),
                        crate::actions::PrevDifference,
                        |s| s.has_diff && s.has_diff_differences,
                    ),
                ],
            ),
        ],
    }
}

fn build_scratch_menu(locale: &str, recent_scratches: &[crate::service::scratch_service::ScratchEntry]) -> MenuDef {
    let mut recent_items = Vec::new();
    if recent_scratches.is_empty() {
        recent_items.push(MenuItemDef::placeholder(
            rust_i18n::t!("menu.scratch.no_recent_scratches", locale = locale).into_owned(),
        ));
    } else {
        for entry in recent_scratches.iter().take(15) {
            let label = crate::ui::i18n::labels::scratch_entry_menu_label_for_locale(entry, locale);
            recent_items.push(MenuItemDef::action(label, crate::actions::OpenScratchpadFile { path: entry.path.clone() }));
        }
    }

    MenuDef {
        name: rust_i18n::t!("menu.scratch.title", locale = locale).into_owned().into(),
        items: vec![
            MenuItemDef::action(
                rust_i18n::t!("menu.scratch.toggle_scratchpad_panel", locale = locale).into_owned(),
                crate::actions::ShowScratchpadTab,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action(
                rust_i18n::t!("menu.scratch.new_scratchpad", locale = locale).into_owned(),
                crate::actions::NewScratchpad,
            ),
            MenuItemDef::action(
                rust_i18n::t!("menu.scratch.open_scratchpad", locale = locale).into_owned(),
                crate::actions::OpenScratchpadDialog,
            ),
            MenuItemDef::action(
                rust_i18n::t!("menu.scratch.switch_note_palette", locale = locale).into_owned(),
                crate::actions::QuickOpen,
            ),
            MenuItemDef::submenu(rust_i18n::t!("menu.scratch.recent_scratches", locale = locale).into_owned(), recent_items),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.scratch.toggle_view_mode", locale = locale).into_owned(),
                crate::actions::ToggleScratchpadMode,
                |s| s.has_scratch,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action(
                rust_i18n::t!("menu.scratch.reveal_in_file_manager", locale = locale).into_owned(),
                crate::actions::RevealScratchesInExplorer,
            ),
            MenuItemDef::separator(),
            MenuItemDef::submenu(
                rust_i18n::t!("menu.scratch.insert_into_scratchpad", locale = locale).into_owned(),
                vec![
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.scratch.as_offset", locale = locale).into_owned(),
                        crate::actions::InsertActiveOffsetOnly,
                        |s| s.has_any_editor,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.scratch.as_hex_bytes", locale = locale).into_owned(),
                        crate::actions::InsertActiveHexBytes,
                        |s| s.has_any_editor,
                    ),
                    MenuItemDef::action_with_condition(
                        rust_i18n::t!("menu.scratch.as_text_string", locale = locale).into_owned(),
                        crate::actions::InsertActiveText,
                        |s| s.has_any_editor,
                    ),
                ],
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.scratch.export_scratchpad_as", locale = locale).into_owned(),
                crate::actions::ExportScratchpadAs,
                |s| s.has_scratch,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.scratch.delete_current_scratchpad", locale = locale).into_owned(),
                crate::actions::DeleteCurrentScratchpad,
                |s| s.has_scratch,
            ),
        ],
    }
}

fn build_window_menu(locale: &str) -> MenuDef {
    MenuDef {
        name: rust_i18n::t!("menu.window.title", locale = locale).into_owned().into(),
        items: vec![
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.window.split_right", locale = locale).into_owned(),
                crate::actions::SplitRight,
                |s| s.has_active_tab(),
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.window.split_down", locale = locale).into_owned(),
                crate::actions::SplitDown,
                |s| s.has_active_tab(),
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.window.focus_next_pane", locale = locale).into_owned(),
                crate::actions::FocusNextPane,
                |s| s.has_multiple_panes,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.window.focus_previous_pane", locale = locale).into_owned(),
                crate::actions::FocusPrevPane,
                |s| s.has_multiple_panes,
            ),
            MenuItemDef::separator(),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.window.next_tab", locale = locale).into_owned(),
                crate::actions::ActivateNextTab,
                |s| s.can_close_others,
            ),
            MenuItemDef::action_with_condition(
                rust_i18n::t!("menu.window.previous_tab", locale = locale).into_owned(),
                crate::actions::ActivatePreviousTab,
                |s| s.can_close_others,
            ),
        ],
    }
}

fn build_help_menu(locale: &str) -> MenuDef {
    MenuDef {
        name: rust_i18n::t!("menu.help.title", locale = locale).into_owned().into(),
        items: vec![MenuItemDef::action(
            rust_i18n::t!("menu.help.about", locale = locale).into_owned(),
            crate::actions::OpenAbout,
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::{MenuEditorState, MenuItemDef, application_menus};

    #[test]
    fn test_application_menus_structure() {
        let menus = application_menus();
        assert_eq!(menus.len(), 8);
        assert_eq!(menus[0].name, "File");
        assert_eq!(menus[1].name, "Edit");
        assert_eq!(menus[2].name, "View");
        assert_eq!(menus[3].name, "Go");
        assert_eq!(menus[4].name, "Analysis");
        assert_eq!(menus[5].name, "Scratch");
        assert_eq!(menus[6].name, "Window");
        assert_eq!(menus[7].name, "Help");
    }

    #[test]
    fn test_to_gpui_menu_conversion() {
        let menus = application_menus();
        let state = MenuEditorState::default();
        for menu in &menus {
            let gpui_menu = menu.to_gpui_menu(&state);
            assert_eq!(gpui_menu.name, menu.name);
            assert!(!gpui_menu.items.is_empty());
        }
    }

    #[test]
    fn test_scratch_menu_structure() {
        let menus = application_menus();
        let scratch_menu = menus.iter().find(|m| m.name == "Scratch").expect("Scratch menu found");
        let has_new = scratch_menu
            .items
            .iter()
            .any(|item| matches!(item, MenuItemDef::Action { label, .. } if label.as_ref() == "New Scratchpad"));
        let has_open = scratch_menu
            .items
            .iter()
            .any(|item| matches!(item, MenuItemDef::Action { label, .. } if label.as_ref() == "Open Scratchpad..."));
        let has_recent = scratch_menu
            .items
            .iter()
            .any(|item| matches!(item, MenuItemDef::Submenu { label, .. } if label.as_ref() == "Recent Scratches"));
        assert!(has_new);
        assert!(has_open);
        assert!(has_recent);

        let switch_note = scratch_menu
            .items
            .iter()
            .find(|item| matches!(item, MenuItemDef::Action { label, .. } if label.as_ref() == "Switch Note Palette..."))
            .expect("Switch Note Palette item found");
        assert!(matches!(switch_note, MenuItemDef::Action { is_enabled: None, .. }));

        let insert_submenu = scratch_menu
            .items
            .iter()
            .find_map(|item| match item {
                MenuItemDef::Submenu { label, items } if label.as_ref() == "Insert into Scratchpad" => Some(items),
                _ => None,
            })
            .expect("Insert into Scratchpad submenu found");
        assert_eq!(insert_submenu.len(), 3);
        for item in insert_submenu {
            if let MenuItemDef::Action { is_enabled: Some(cond), .. } = item {
                assert!(cond(&MenuEditorState {
                    has_any_editor: true,
                    has_scratch: false,
                    ..Default::default()
                }));
                assert!(!cond(&MenuEditorState {
                    has_any_editor: false,
                    has_scratch: true,
                    ..Default::default()
                }));
            } else {
                panic!("Insert into Scratchpad item must have condition");
            }
        }

        let export_item = scratch_menu
            .items
            .iter()
            .find(|item| matches!(item, MenuItemDef::Action { label, .. } if label.as_ref() == "Export Scratchpad As..."))
            .expect("Export item found");
        if let MenuItemDef::Action { is_enabled: Some(cond), .. } = export_item {
            assert!(cond(&MenuEditorState {
                has_scratch: true,
                ..Default::default()
            }));
            assert!(!cond(&MenuEditorState {
                has_scratch: false,
                ..Default::default()
            }));
        } else {
            panic!("Export item must have condition");
        }

        let delete_item = scratch_menu
            .items
            .iter()
            .find(|item| matches!(item, MenuItemDef::Action { label, .. } if label.as_ref() == "Delete Current Scratchpad"))
            .expect("Delete item found");
        if let MenuItemDef::Action { is_enabled: Some(cond), .. } = delete_item {
            assert!(cond(&MenuEditorState {
                has_scratch: true,
                ..Default::default()
            }));
            assert!(!cond(&MenuEditorState {
                has_scratch: false,
                ..Default::default()
            }));
        } else {
            panic!("Delete item must have condition");
        }
    }

    #[test]
    fn test_view_encoding_menu_structure() {
        let menus = application_menus();
        let view_menu = menus.iter().find(|m| m.name == "View").expect("View menu found");
        let encoding_submenu = view_menu
            .items
            .iter()
            .find_map(|item| match item {
                MenuItemDef::Submenu { label, items } if label.as_ref() == "Encoding" => Some(items),
                _ => None,
            })
            .expect("Encoding submenu found");

        // The first 4 items must be top-level action items for ASCII & Unicode
        assert_eq!(encoding_submenu.len(), 4 + 1 + 5); // 4 primary + 1 separator + 5 categories
        let primary_labels: Vec<&str> = encoding_submenu[..4]
            .iter()
            .map(|item| match item {
                MenuItemDef::Action { label, .. } => label.as_ref(),
                _ => panic!("Expected action item"),
            })
            .collect();
        assert_eq!(primary_labels, vec!["ASCII", "UTF-8", "UTF-16 LE", "UTF-16 BE"]);

        // Followed by a separator
        assert!(matches!(encoding_submenu[4], MenuItemDef::Separator));

        // Followed by regional/legacy submenus
        let category_labels: Vec<&str> = encoding_submenu[5..]
            .iter()
            .map(|item| match item {
                MenuItemDef::Submenu { label, .. } => label.as_ref(),
                _ => panic!("Expected submenu"),
            })
            .collect();
        assert_eq!(
            category_labels,
            vec!["Japanese", "Chinese & Korean", "ISO-8859", "Windows Code Pages", "Legacy / DOS / Mac"]
        );
    }

    #[test]
    fn test_view_encoding_enabled_for_doc_or_diff() {
        let menus = application_menus();
        let view_menu = menus.iter().find(|m| m.name == "View").expect("View menu found");
        let encoding_submenu = view_menu
            .items
            .iter()
            .find_map(|item| match item {
                MenuItemDef::Submenu { label, items } if label.as_ref() == "Encoding" => Some(items),
                _ => None,
            })
            .expect("Encoding submenu found");

        let doc_only = MenuEditorState {
            has_doc: true,
            ..Default::default()
        };
        let diff_only = MenuEditorState {
            has_diff: true,
            ..Default::default()
        };
        let neither = MenuEditorState::default();

        for item in &encoding_submenu[..4] {
            let MenuItemDef::Action { is_enabled: Some(cond), .. } = item else {
                panic!("Expected conditional primary encoding action");
            };
            assert!(cond(&doc_only));
            assert!(cond(&diff_only));
            assert!(!cond(&neither));
        }

        for category in &encoding_submenu[5..] {
            let MenuItemDef::Submenu { items, .. } = category else {
                panic!("Expected encoding category submenu");
            };
            assert!(!items.is_empty());
            for item in items {
                let MenuItemDef::Action { is_enabled: Some(cond), .. } = item else {
                    panic!("Expected conditional secondary encoding action");
                };
                assert!(cond(&doc_only));
                assert!(cond(&diff_only));
                assert!(!cond(&neither));
            }
        }

        let commands = super::collect_palette_commands(&menus);
        let utf8_cmd = commands.iter().find(|c| c.title == "View: Encoding > UTF-8").expect("UTF-8 command in palette");
        let sjis_cmd = commands
            .iter()
            .find(|c| c.title == "View: Encoding > Japanese > Shift-JIS")
            .expect("Shift-JIS command in palette");
        assert!(utf8_cmd.is_executable(&diff_only));
        assert!(sjis_cmd.is_executable(&diff_only));
        assert!(!utf8_cmd.is_executable(&neither));
        assert!(!sjis_cmd.is_executable(&neither));
    }

    #[test]
    fn test_edit_menu_copy_conditions() {
        let menus = application_menus();
        let edit_menu = menus.iter().find(|m| m.name == "Edit").expect("Edit menu found");

        let copy_item = edit_menu
            .items
            .iter()
            .find(|item| matches!(item, MenuItemDef::Action { label, .. } if label.as_ref() == "Copy"))
            .expect("Copy item found");

        let is_enabled = match copy_item {
            MenuItemDef::Action { is_enabled: Some(f), .. } => *f,
            _ => panic!("Expected action with is_enabled"),
        };

        let state_can_copy_doc = MenuEditorState {
            has_doc: true,
            can_copy: true,
            has_selection: false,
            ..Default::default()
        };
        assert!(is_enabled(&state_can_copy_doc));

        let state_can_copy_diff = MenuEditorState {
            has_doc: false,
            has_diff: true,
            can_copy: true,
            has_selection: false,
            ..Default::default()
        };
        assert!(is_enabled(&state_can_copy_diff));

        let state_cannot_copy = MenuEditorState {
            has_doc: true,
            can_copy: false,
            has_selection: false,
            ..Default::default()
        };
        assert!(!is_enabled(&state_cannot_copy));

        let copy_as_submenu = edit_menu
            .items
            .iter()
            .find_map(|item| match item {
                MenuItemDef::Submenu { label, items } if label.as_ref() == "Copy As" => Some(items),
                _ => None,
            })
            .expect("Copy As submenu found");

        assert_eq!(copy_as_submenu.len(), 10);
        for item in copy_as_submenu {
            match item {
                MenuItemDef::Action { is_enabled: Some(f), .. } => {
                    assert!(f(&state_can_copy_doc));
                    assert!(!f(&state_can_copy_diff));
                    assert!(!f(&state_cannot_copy));
                }
                _ => panic!("Expected action item with is_enabled in Copy As"),
            }
        }
    }

    #[test]
    fn test_scratch_menu_recent_label_formatting() {
        use crate::service::scratch_service::ScratchEntry;
        use std::path::PathBuf;

        let entry_same_title = ScratchEntry {
            id: Some(1),
            filename: "scratch_1.md".to_string(),
            path: PathBuf::from("scratch_1.md"),
            title: Some("Scratchpad".to_string()),
            modified: None,
            target_file: None,
        };
        let label1 = crate::ui::i18n::labels::scratch_entry_menu_label(&entry_same_title);
        assert_eq!(label1, "Scratchpad (scratch_1.md)");

        let entry_custom = ScratchEntry {
            id: Some(2),
            filename: "scratch_2.md".to_string(),
            path: PathBuf::from("scratch_2.md"),
            title: Some("My Custom Notes".to_string()),
            modified: None,
            target_file: None,
        };
        let label2 = crate::ui::i18n::labels::scratch_entry_menu_label(&entry_custom);
        assert_eq!(label2, "My Custom Notes (scratch_2.md)");
    }

    #[test]
    fn test_collect_palette_commands() {
        let menus = application_menus();
        let commands = super::collect_palette_commands(&menus);
        assert!(!commands.is_empty());

        // Check presence of key commands
        let save_cmd = commands.iter().find(|c| c.title == "File: Save");
        assert!(save_cmd.is_some());
        let save_cmd = save_cmd.unwrap();
        assert_eq!(save_cmd.category.as_ref(), "File");
        assert_eq!(save_cmd.label.as_ref(), "Save");
        #[cfg(target_os = "macos")]
        assert_eq!(save_cmd.shortcut.as_deref(), Some("⌘S"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(save_cmd.shortcut.as_deref(), Some("Ctrl+S"));

        // Check submenu flattening
        let copy_hex = commands.iter().find(|c| c.title == "Edit: Copy As > as Hex Dump");
        assert!(copy_hex.is_some());
        let copy_hex = copy_hex.unwrap();
        #[cfg(target_os = "macos")]
        assert_eq!(copy_hex.shortcut.as_deref(), Some("⇧⌘C"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(copy_hex.shortcut.as_deref(), Some("Ctrl+Shift+C"));

        let insert_mode = commands.iter().find(|c| c.title == "Edit: Toggle Insert Mode").expect("Toggle Insert Mode");
        #[cfg(target_os = "macos")]
        assert_eq!(insert_mode.shortcut.as_deref(), Some("⌥⌘I"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(insert_mode.shortcut.as_deref(), Some("Insert"));

        let find_next = commands.iter().find(|c| c.title == "Edit: Find Next").expect("Find Next");
        #[cfg(target_os = "macos")]
        assert_eq!(find_next.shortcut.as_deref(), Some("⌘G"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(find_next.shortcut.as_deref(), Some("F3"));

        let find_prev = commands.iter().find(|c| c.title == "Edit: Find Previous").expect("Find Previous");
        #[cfg(target_os = "macos")]
        assert_eq!(find_prev.shortcut.as_deref(), Some("⇧⌘G"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(find_prev.shortcut.as_deref(), Some("Shift+F3"));

        let unfold_bm = commands
            .iter()
            .find(|c| c.title == "Edit: Bookmark Visibility > Unfold at Cursor")
            .expect("Unfold at Cursor");
        #[cfg(target_os = "macos")]
        assert_eq!(unfold_bm.shortcut.as_deref(), Some("⇧⌘]"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(unfold_bm.shortcut.as_deref(), Some("Ctrl+Shift+]"));

        let break_line = commands
            .iter()
            .find(|c| c.title == "View: Custom Line Breaks > Break Line")
            .expect("Break Line");
        assert_eq!(break_line.shortcut.as_deref(), Some("Enter"));

        let join_lines = commands
            .iter()
            .find(|c| c.title == "View: Custom Line Breaks > Join Lines")
            .expect("Join Lines");
        #[cfg(target_os = "macos")]
        assert_eq!(join_lines.shortcut.as_deref(), Some("⇧⌘J"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(join_lines.shortcut.as_deref(), Some("Ctrl+Shift+J"));

        let reset_breaks = commands
            .iter()
            .find(|c| c.title == "View: Custom Line Breaks > Reset Custom Breaks")
            .expect("Reset Custom Breaks");
        #[cfg(target_os = "macos")]
        assert_eq!(reset_breaks.shortcut.as_deref(), Some("⇧⌘Backspace"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(reset_breaks.shortcut.as_deref(), Some("Ctrl+Shift+Backspace"));

        let reset_range = commands
            .iter()
            .find(|c| c.title == "View: Custom Line Breaks > Reset Breaks in Selection")
            .expect("Reset Breaks in Selection");
        #[cfg(target_os = "macos")]
        assert_eq!(reset_range.shortcut.as_deref(), Some("⇧Enter"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(reset_range.shortcut.as_deref(), Some("Shift+Enter"));

        let go_addr = commands.iter().find(|c| c.title == "Go: Go to Address...").expect("Go to Address...");
        #[cfg(target_os = "macos")]
        assert_eq!(go_addr.shortcut.as_deref(), Some("⌘L"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(go_addr.shortcut.as_deref(), Some("Ctrl+L"));

        let go_begin = commands.iter().find(|c| c.title == "Go: Go to Beginning").expect("Go to Beginning");
        #[cfg(target_os = "macos")]
        assert_eq!(go_begin.shortcut.as_deref(), Some("⌘Home"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(go_begin.shortcut.as_deref(), Some("Ctrl+Home"));

        let go_end = commands.iter().find(|c| c.title == "Go: Go to End").expect("Go to End");
        #[cfg(target_os = "macos")]
        assert_eq!(go_end.shortcut.as_deref(), Some("⌘End"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(go_end.shortcut.as_deref(), Some("Ctrl+End"));

        let next_diff = commands.iter().find(|c| c.title == "Go: Next Difference").expect("Next Difference");
        assert_eq!(next_diff.shortcut.as_deref(), Some("F7"));

        let prev_diff = commands.iter().find(|c| c.title == "Go: Previous Difference").expect("Previous Difference");
        #[cfg(target_os = "macos")]
        assert_eq!(prev_diff.shortcut.as_deref(), Some("⇧F7"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(prev_diff.shortcut.as_deref(), Some("Shift+F7"));

        let diff_next = commands
            .iter()
            .find(|c| c.title == "Analysis: Compare / Diff > Next Difference")
            .expect("Analysis Next Difference");
        assert_eq!(diff_next.shortcut.as_deref(), Some("F7"));

        let diff_prev = commands
            .iter()
            .find(|c| c.title == "Analysis: Compare / Diff > Previous Difference")
            .expect("Analysis Previous Difference");
        #[cfg(target_os = "macos")]
        assert_eq!(diff_prev.shortcut.as_deref(), Some("⇧F7"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(diff_prev.shortcut.as_deref(), Some("Shift+F7"));

        // Check that all 9 left panels are available in commands
        let panel_commands = [
            "View: Panels > Files",
            "View: Panels > Search",
            "View: Panels > Strings",
            "View: Panels > Compression",
            "View: Panels > Structure",
            "View: Panels > Inspector",
            "View: Panels > 2D Visual Map",
            "View: Panels > Checksum",
            "View: Panels > Bookmarks",
        ];
        for title in panel_commands {
            assert!(commands.iter().any(|c| c.title == title), "missing panel command: {title}");
        }

        // Check condition evaluation
        let state_ro = MenuEditorState {
            is_read_only: true,
            has_doc: true,
            ..Default::default()
        };
        assert!(!save_cmd.is_executable(&state_ro));

        let state_writable = MenuEditorState {
            is_read_only: false,
            has_doc: true,
            ..Default::default()
        };
        assert!(save_cmd.is_executable(&state_writable));
    }

    #[test]
    fn test_focus_active_editor_menu_item() {
        use super::collect_palette_commands;

        let menus = application_menus();
        let view_menu = menus.iter().find(|m| m.name == "View").expect("View menu found");
        let focus_item = view_menu
            .items
            .iter()
            .find(|item| matches!(item, MenuItemDef::Action { label, .. } if label.as_ref() == "Focus Active Editor"))
            .expect("Focus Active Editor item found");

        if let MenuItemDef::Action { is_enabled: Some(cond), .. } = focus_item {
            assert!(cond(&MenuEditorState {
                has_doc: true,
                ..Default::default()
            }));
            assert!(cond(&MenuEditorState {
                has_diff: true,
                ..Default::default()
            }));
            assert!(cond(&MenuEditorState {
                has_tab: true,
                ..Default::default()
            }));
            assert!(cond(&MenuEditorState {
                has_scratch: true,
                ..Default::default()
            }));
            assert!(!cond(&MenuEditorState::default()));
        } else {
            panic!("Focus Active Editor item must have condition");
        }

        let commands = collect_palette_commands(&menus);
        let focus_cmd = commands
            .iter()
            .find(|c| c.title == "View: Focus Active Editor")
            .expect("Focus Active Editor in palette");
        assert_eq!(focus_cmd.shortcut.as_deref(), Some("Esc"));
    }

    #[test]
    fn test_shortcut_for_action_alignment() {
        use super::shortcut_for_action;
        use crate::actions::*;

        // Next Difference and Previous Difference
        assert_eq!(shortcut_for_action::<NextDifference>(), Some("F7"));
        #[cfg(target_os = "macos")]
        assert_eq!(shortcut_for_action::<PrevDifference>(), Some("⇧F7"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(shortcut_for_action::<PrevDifference>(), Some("Shift+F7"));

        // Find Next / Find Previous
        #[cfg(target_os = "macos")]
        {
            assert_eq!(shortcut_for_action::<SearchNext>(), Some("⌘G"));
            assert_eq!(shortcut_for_action::<SearchPrev>(), Some("⇧⌘G"));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(shortcut_for_action::<SearchNext>(), Some("F3"));
            assert_eq!(shortcut_for_action::<SearchPrev>(), Some("Shift+F3"));
        }

        // Toggle Insert Mode
        #[cfg(target_os = "macos")]
        assert_eq!(shortcut_for_action::<ToggleInsertMode>(), Some("⌥⌘I"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(shortcut_for_action::<ToggleInsertMode>(), Some("Insert"));

        // Save As, Settings, Load Definition, Scratchpad shortcuts
        #[cfg(target_os = "macos")]
        {
            assert_eq!(shortcut_for_action::<SaveAs>(), Some("⇧⌘S"));
            assert_eq!(shortcut_for_action::<OpenSettings>(), Some("⌘,"));
            assert_eq!(shortcut_for_action::<LoadStructureDefinition>(), Some("⇧⌘K"));
            assert_eq!(shortcut_for_action::<ToggleBottomPanel>(), Some("⌘J"));
            assert_eq!(shortcut_for_action::<ToggleRightPanel>(), Some("⌥⌘B"));
            assert_eq!(shortcut_for_action::<QuickOpen>(), Some("⌘P"));
            assert_eq!(shortcut_for_action::<ToggleScratchpadMode>(), Some("⌘E"));
            assert_eq!(shortcut_for_action::<CopyAsHexDump>(), Some("⇧⌘C"));
            assert_eq!(shortcut_for_action::<GoToBeginning>(), Some("⌘Home"));
            assert_eq!(shortcut_for_action::<GoToEnd>(), Some("⌘End"));
            assert_eq!(shortcut_for_action::<UnfoldBookmarkAtCursor>(), Some("⇧⌘]"));
            assert_eq!(shortcut_for_action::<JoinLine>(), Some("⇧⌘J"));
            assert_eq!(shortcut_for_action::<ClearAllCustomBreaks>(), Some("⇧⌘Backspace"));
            assert_eq!(shortcut_for_action::<RemoveCustomBreaksInRange>(), Some("⇧Enter"));
            assert_eq!(shortcut_for_action::<NextUnsavedChange>(), Some("⌥F5"));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(shortcut_for_action::<SaveAs>(), Some("Ctrl+Shift+S"));
            assert_eq!(shortcut_for_action::<OpenSettings>(), Some("Ctrl+,"));
            assert_eq!(shortcut_for_action::<LoadStructureDefinition>(), Some("Ctrl+Shift+K"));
            assert_eq!(shortcut_for_action::<ToggleBottomPanel>(), Some("Ctrl+J"));
            assert_eq!(shortcut_for_action::<ToggleRightPanel>(), Some("Alt+Ctrl+B"));
            assert_eq!(shortcut_for_action::<QuickOpen>(), Some("Ctrl+P"));
            assert_eq!(shortcut_for_action::<ToggleScratchpadMode>(), Some("Ctrl+E"));
            assert_eq!(shortcut_for_action::<CopyAsHexDump>(), Some("Ctrl+Shift+C"));
            assert_eq!(shortcut_for_action::<GoToBeginning>(), Some("Ctrl+Home"));
            assert_eq!(shortcut_for_action::<GoToEnd>(), Some("Ctrl+End"));
            assert_eq!(shortcut_for_action::<UnfoldBookmarkAtCursor>(), Some("Ctrl+Shift+]"));
            assert_eq!(shortcut_for_action::<JoinLine>(), Some("Ctrl+Shift+J"));
            assert_eq!(shortcut_for_action::<ClearAllCustomBreaks>(), Some("Ctrl+Shift+Backspace"));
            assert_eq!(shortcut_for_action::<RemoveCustomBreaksInRange>(), Some("Shift+Enter"));
            assert_eq!(shortcut_for_action::<NextUnsavedChange>(), Some("Alt+F5"));
        }

        // Custom Line Breaks (Enter)
        assert_eq!(shortcut_for_action::<AddCustomBreak>(), Some("Enter"));
    }

    #[test]
    fn test_settings_and_about_in_palette_and_menus() {
        let menus = application_menus();
        let commands = super::collect_palette_commands(&menus);
        let state = MenuEditorState::default();

        let settings_cmd = commands.iter().find(|c| c.title == "File: Settings...").expect("Settings command in palette");
        assert!(settings_cmd.is_executable(&state));
        #[cfg(target_os = "macos")]
        assert_eq!(settings_cmd.shortcut.as_deref(), Some("⌘,"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(settings_cmd.shortcut.as_deref(), Some("Ctrl+,"));

        let about_cmd = commands.iter().find(|c| c.title == "Help: About xvw").expect("About command in palette");
        assert!(about_cmd.is_executable(&state));
    }

    #[test]
    fn test_diff_and_close_tab_menu_conditions() {
        let menus = application_menus();
        let commands = super::collect_palette_commands(&menus);
        let find_cmd = |title: &str| commands.iter().find(|c| c.title == title).unwrap_or_else(|| panic!("missing command {title}"));

        let empty = MenuEditorState::default();
        let doc_only = MenuEditorState {
            has_doc: true,
            has_tab: true,
            has_file_path: true,
            has_non_empty_doc: true,
            has_selection: true,
            can_copy: true,
            has_search_query: true,
            can_switch_column: true,
            can_navigate_back: true,
            can_navigate_forward: true,
            has_bookmarks: true,
            has_bookmark_filter: true,
            can_unfold_bookmark_at_cursor: true,
            has_custom_layout: true,
            can_remove_break_backward: true,
            can_remove_break_forward: true,
            has_structure: true,
            has_structure_result: true,
            ..Default::default()
        };
        let diff_no_diffs = MenuEditorState {
            has_diff: true,
            has_tab: true,
            has_file_path: true,
            has_non_empty_doc: true,
            has_selection: true,
            can_copy: true,
            has_search_query: true,
            can_switch_column: true,
            has_diff_differences: false,
            ..Default::default()
        };
        let diff_with_diffs = MenuEditorState {
            has_diff_differences: true,
            ..diff_no_diffs
        };
        let settings_tab_only = MenuEditorState {
            has_tab: true,
            ..Default::default()
        };

        for title in [
            "File: Export > Diff Report (HTML)...",
            "Analysis: Compare / Diff > Swap Diff Files",
            "Analysis: Compare / Diff > Refresh Diff",
            "Analysis: Compare / Diff > Export Diff as HTML...",
        ] {
            let cmd = find_cmd(title);
            assert!(cmd.is_executable(&diff_no_diffs), "{title} must be enabled for diff even with zero differences");
            assert!(cmd.is_executable(&diff_with_diffs), "{title} must be enabled for diff");
            assert!(!cmd.is_executable(&doc_only), "{title} must be disabled for non-diff doc");
            assert!(!cmd.is_executable(&empty), "{title} must be disabled when empty");
        }

        for title in [
            "Go: Next Difference",
            "Go: Previous Difference",
            "Analysis: Compare / Diff > Next Difference",
            "Analysis: Compare / Diff > Previous Difference",
        ] {
            let cmd = find_cmd(title);
            assert!(cmd.is_executable(&diff_with_diffs), "{title} must be enabled when diff has differences");
            assert!(!cmd.is_executable(&diff_no_diffs), "{title} must be disabled when diff has zero differences");
            assert!(!cmd.is_executable(&doc_only), "{title} must be disabled for non-diff doc");
            assert!(!cmd.is_executable(&empty), "{title} must be disabled when empty");
        }

        // Commands supported in both EditorView and DiffView
        for title in [
            "File: Save",
            "File: Save As...",
            "File: Copy Path",
            "File: Copy File Name",
            "Edit: Cut",
            "Edit: Copy",
            "Edit: Paste",
            "Edit: Toggle Insert Mode",
            "Edit: Toggle Read-only",
            "Edit: Select All",
            "Edit: Find",
            "Edit: Replace...",
            "Edit: Find Next",
            "Edit: Find Previous",
            "View: Radix > Hexadecimal (16)",
            "View: Radix > Decimal (Signed)",
            "View: Radix > Decimal (Unsigned)",
            "View: Grouping > 1 Byte (8-bit)",
            "View: Byte Order > Little Endian",
            "View: Byte Order > Toggle Byte Order",
            "Go: Go to Address...",
            "Go: Go to Beginning",
            "Go: Go to End",
            "Go: Switch Hex / ASCII Column",
        ] {
            let cmd = find_cmd(title);
            assert!(cmd.is_executable(&doc_only), "{title} must be enabled for EditorView");
            assert!(cmd.is_executable(&diff_no_diffs), "{title} must be enabled for DiffView");
            assert!(!cmd.is_executable(&empty), "{title} must be disabled when empty");
        }

        // Commands exclusive to single-document EditorView (must be disabled in DiffView)
        for title in [
            "File: Export > Base64...",
            "File: Export > Motorola S-Record...",
            "File: Export > Intel HEX...",
            "File: Export > Raw Binary...",
            "File: Reveal in File Manager",
            "Edit: Fill Selection...",
            "Edit: Copy As > as Hex Dump",
            "Edit: Find in File (Scan All)",
            "Edit: Bookmark > Red",
            "Edit: Bookmark > Clear Bookmark",
            "Edit: Bookmark > Clear All Bookmarks",
            "Edit: Bookmark > Import Bookmarks...",
            "Edit: Bookmark > Export Bookmarks...",
            "Edit: Bookmark Visibility > Show All Bookmarks",
            "Edit: Bookmark Visibility > Hide All Bookmarks",
            "Edit: Bookmark Visibility > Show Only Bookmarked Regions",
            "Edit: Bookmark Visibility > Unfold at Cursor",
            "Edit: Bookmark Visibility > Toggle by Color > Red",
            "Edit: Bookmark Visibility > Show Only Color > Only Red",
            "View: Custom Line Breaks > Break Line",
            "View: Custom Line Breaks > Join Lines",
            "View: Custom Line Breaks > Remove Break Backward",
            "View: Custom Line Breaks > Remove Break Forward",
            "View: Custom Line Breaks > Reset Breaks in Selection",
            "View: Custom Line Breaks > Reset Custom Breaks",
            "Go: Navigate Back",
            "Go: Navigate Forward",
            "Analysis: Structure > Load Definition...",
            "Analysis: Structure > Load Protobuf Schema (.proto)...",
            "Analysis: Structure > Clear Definition",
            "Analysis: Structure > Toggle Inline Structure View",
            "Analysis: Structure > Expand All",
            "Analysis: Structure > Collapse All",
        ] {
            let cmd = find_cmd(title);
            assert!(cmd.is_executable(&doc_only), "{title} must be enabled for EditorView");
            assert!(!cmd.is_executable(&diff_with_diffs), "{title} must be disabled for DiffView");
            assert!(!cmd.is_executable(&empty), "{title} must be disabled when empty");
        }

        for title in [
            "File: Close Tab",
            "File: Close Other Tabs > Close All Tabs",
            "Window: Split Right",
            "Window: Split Down",
        ] {
            let cmd = find_cmd(title);
            assert!(cmd.is_executable(&settings_tab_only), "{title} must be enabled for Settings/non-doc tab");
            assert!(cmd.is_executable(&diff_no_diffs), "{title} must be enabled for Diff tab");
            assert!(cmd.is_executable(&doc_only), "{title} must be enabled for Doc tab");
            assert!(!cmd.is_executable(&empty), "{title} must be disabled when no tabs open");
        }
    }

    #[test]
    fn test_refined_menu_disabled_conditions() {
        let menus = application_menus();
        let commands = super::collect_palette_commands(&menus);
        let find_cmd = |title: &str| commands.iter().find(|c| c.title == title).unwrap_or_else(|| panic!("missing command {title}"));

        let empty = MenuEditorState::default();

        // File: Close Folder
        let close_folder = find_cmd("File: Close Folder");
        assert!(!close_folder.is_executable(&empty));
        assert!(close_folder.is_executable(&MenuEditorState {
            has_open_folder: true,
            ..Default::default()
        }));

        // Untitled doc (no absolute file path): Copy File Name allowed, Copy Path / Reveal disabled
        let untitled_doc = MenuEditorState {
            has_doc: true,
            has_file_path: false,
            ..Default::default()
        };
        assert!(find_cmd("File: Copy File Name").is_executable(&untitled_doc));
        assert!(!find_cmd("File: Copy Path").is_executable(&untitled_doc));
        assert!(!find_cmd("File: Reveal in File Manager").is_executable(&untitled_doc));

        // Read-only doc: Find enabled, Replace disabled
        let ro_doc = MenuEditorState {
            has_doc: true,
            is_read_only: true,
            ..Default::default()
        };
        assert!(find_cmd("Edit: Find").is_executable(&ro_doc));
        assert!(!find_cmd("Edit: Replace...").is_executable(&ro_doc));

        // Find Next / Previous require a non-empty search query
        let doc_no_query = MenuEditorState {
            has_doc: true,
            has_search_query: false,
            ..Default::default()
        };
        let doc_with_query = MenuEditorState {
            has_search_query: true,
            ..doc_no_query
        };
        assert!(!find_cmd("Edit: Find Next").is_executable(&doc_no_query));
        assert!(!find_cmd("Edit: Find Previous").is_executable(&doc_no_query));
        assert!(find_cmd("Edit: Find Next").is_executable(&doc_with_query));
        assert!(find_cmd("Edit: Find Previous").is_executable(&doc_with_query));

        // Empty (0-byte) doc: Select All, Bookmark add, Break/Join Line disabled
        let empty_doc = MenuEditorState {
            has_doc: true,
            has_non_empty_doc: false,
            ..Default::default()
        };
        assert!(!find_cmd("Edit: Select All").is_executable(&empty_doc));
        assert!(!find_cmd("Edit: Bookmark > Red").is_executable(&empty_doc));
        assert!(!find_cmd("View: Custom Line Breaks > Break Line").is_executable(&empty_doc));
        assert!(!find_cmd("View: Custom Line Breaks > Join Lines").is_executable(&empty_doc));
        // Import Bookmarks works even on a doc with no bookmarks yet
        assert!(find_cmd("Edit: Bookmark > Import Bookmarks...").is_executable(&empty_doc));

        // Bookmark clear / export / visibility conditions
        assert!(!find_cmd("Edit: Bookmark > Clear Bookmark").is_executable(&empty_doc));
        assert!(!find_cmd("Edit: Bookmark > Clear All Bookmarks").is_executable(&empty_doc));
        assert!(!find_cmd("Edit: Bookmark > Export Bookmarks...").is_executable(&empty_doc));
        assert!(!find_cmd("Edit: Bookmark Visibility > Show All Bookmarks").is_executable(&empty_doc));
        assert!(!find_cmd("Edit: Bookmark Visibility > Hide All Bookmarks").is_executable(&empty_doc));
        assert!(!find_cmd("Edit: Bookmark Visibility > Show Only Bookmarked Regions").is_executable(&empty_doc));
        assert!(!find_cmd("Edit: Bookmark Visibility > Unfold at Cursor").is_executable(&empty_doc));
        // Hide unbookmarked toggle remains enabled when active so user can turn it off even if bookmarks were cleared
        let hide_unbookmarked_only = MenuEditorState {
            has_doc: true,
            hide_unbookmarked: true,
            has_bookmark_filter: true,
            ..Default::default()
        };
        assert!(find_cmd("Edit: Bookmark Visibility > Show Only Bookmarked Regions").is_executable(&hide_unbookmarked_only));
        assert!(find_cmd("Edit: Bookmark Visibility > Show All Bookmarks").is_executable(&hide_unbookmarked_only));

        // Custom Line Breaks removal / reset conditions
        let no_layout = MenuEditorState {
            has_doc: true,
            has_selection: true,
            has_custom_layout: false,
            ..Default::default()
        };
        assert!(!find_cmd("View: Custom Line Breaks > Remove Break Backward").is_executable(&no_layout));
        assert!(!find_cmd("View: Custom Line Breaks > Remove Break Forward").is_executable(&no_layout));
        assert!(!find_cmd("View: Custom Line Breaks > Reset Breaks in Selection").is_executable(&no_layout));
        assert!(!find_cmd("View: Custom Line Breaks > Reset Custom Breaks").is_executable(&no_layout));
        let layout_no_sel = MenuEditorState {
            has_doc: true,
            has_selection: false,
            has_custom_layout: true,
            ..Default::default()
        };
        assert!(!find_cmd("View: Custom Line Breaks > Reset Breaks in Selection").is_executable(&layout_no_sel));
        assert!(find_cmd("View: Custom Line Breaks > Reset Custom Breaks").is_executable(&layout_no_sel));

        // Navigation history and column switching
        assert!(!find_cmd("Go: Navigate Back").is_executable(&empty_doc));
        assert!(!find_cmd("Go: Navigate Forward").is_executable(&empty_doc));
        assert!(!find_cmd("Go: Switch Hex / ASCII Column").is_executable(&empty_doc));
        assert!(find_cmd("Go: Switch Hex / ASCII Column").is_executable(&MenuEditorState {
            has_doc: true,
            can_switch_column: true,
            ..Default::default()
        }));

        // Structure definition vs parse result
        let struct_def_only = MenuEditorState {
            has_doc: true,
            has_structure: true,
            has_structure_result: false,
            ..Default::default()
        };
        assert!(find_cmd("Analysis: Structure > Load Definition...").is_executable(&empty_doc));
        assert!(find_cmd("Analysis: Structure > Load Protobuf Schema (.proto)...").is_executable(&empty_doc));
        assert!(!find_cmd("Analysis: Structure > Clear Definition").is_executable(&empty_doc));
        assert!(find_cmd("Analysis: Structure > Clear Definition").is_executable(&struct_def_only));
        assert!(!find_cmd("Analysis: Structure > Expand All").is_executable(&struct_def_only));
        assert!(!find_cmd("Analysis: Structure > Collapse All").is_executable(&struct_def_only));

        // Compare Open Files / Compare Visible Split Panes
        assert!(!find_cmd("Analysis: Compare / Diff > Compare Open Files...").is_executable(&empty));
        assert!(!find_cmd("Analysis: Compare / Diff > Compare Visible Split Panes").is_executable(&empty));
        assert!(find_cmd("Analysis: Compare / Diff > Compare Open Files...").is_executable(&MenuEditorState {
            can_compare_open_files: true,
            ..Default::default()
        }));
        assert!(
            find_cmd("Analysis: Compare / Diff > Compare Visible Split Panes").is_executable(&MenuEditorState {
                can_compare_visible_panes: true,
                ..Default::default()
            })
        );

        // Window: Next Tab / Previous Tab require multiple tabs
        let single_tab = MenuEditorState {
            has_tab: true,
            can_close_others: false,
            ..Default::default()
        };
        let multi_tab = MenuEditorState {
            has_tab: true,
            can_close_others: true,
            ..Default::default()
        };
        assert!(!find_cmd("Window: Next Tab").is_executable(&single_tab));
        assert!(!find_cmd("Window: Previous Tab").is_executable(&single_tab));
        assert!(find_cmd("Window: Next Tab").is_executable(&multi_tab));
        assert!(find_cmd("Window: Previous Tab").is_executable(&multi_tab));

        // Window: Focus Next Pane / Focus Previous Pane require multiple panes
        let single_pane = MenuEditorState {
            has_multiple_panes: false,
            ..Default::default()
        };
        let multi_pane = MenuEditorState {
            has_multiple_panes: true,
            ..Default::default()
        };
        assert!(!find_cmd("Window: Focus Next Pane").is_executable(&single_pane));
        assert!(!find_cmd("Window: Focus Previous Pane").is_executable(&single_pane));
        assert!(find_cmd("Window: Focus Next Pane").is_executable(&multi_pane));
        assert!(find_cmd("Window: Focus Previous Pane").is_executable(&multi_pane));
    }

    #[test]
    fn test_last_menu_state_roundtrip() {
        let state = MenuEditorState {
            has_doc: true,
            has_tab: true,
            has_open_folder: true,
            can_undo: true,
            ..Default::default()
        };
        super::store_last_menu_state(state);
        assert_eq!(super::last_menu_state(), state);
    }

    #[test]
    fn test_command_palette_omits_placeholders_and_includes_shortcuts() {
        let menus = vec![super::MenuDef {
            name: "Scratch".into(),
            items: vec![
                MenuItemDef::action("New Scratchpad", crate::actions::NewScratchpad),
                MenuItemDef::submenu("Recent Scratches", vec![MenuItemDef::placeholder("No Recent Scratches")]),
            ],
        }];
        let commands = super::collect_palette_commands(&menus);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].title, "Scratch: New Scratchpad");

        // Verify real application menus never expose "No Recent Scratches" in the Command Palette
        let app_commands = super::collect_palette_commands(&application_menus());
        assert!(
            !app_commands.iter().any(|c| c.label.as_ref() == "No Recent Scratches"),
            "Placeholder entries must not appear in Command Palette"
        );

        let find_shortcut = |title: &str| {
            app_commands
                .iter()
                .find(|c| c.title == title)
                .unwrap_or_else(|| panic!("missing command {title}"))
                .shortcut
                .as_deref()
        };

        assert_eq!(find_shortcut("Go: Switch Hex / ASCII Column"), Some("Tab"));
        #[cfg(target_os = "macos")]
        {
            assert_eq!(find_shortcut("Edit: Replace..."), Some("⌥⌘F"));
            assert_eq!(find_shortcut("View: Zoom In"), Some("⌘+"));
            assert_eq!(find_shortcut("View: Zoom Out"), Some("⌘-"));
            assert_eq!(find_shortcut("View: Reset Zoom"), Some("⌘0"));
            assert_eq!(find_shortcut("Go: Navigate Back"), Some("⌃-"));
            assert_eq!(find_shortcut("Go: Navigate Forward"), Some("⌃⇧-"));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(find_shortcut("Edit: Replace..."), Some("Ctrl+H"));
            assert_eq!(find_shortcut("View: Zoom In"), Some("Ctrl++"));
            assert_eq!(find_shortcut("View: Zoom Out"), Some("Ctrl+-"));
            assert_eq!(find_shortcut("View: Reset Zoom"), Some("Ctrl+0"));
            assert_eq!(find_shortcut("Go: Navigate Back"), Some("Alt+Left"));
            assert_eq!(find_shortcut("Go: Navigate Forward"), Some("Alt+Right"));
        }
    }

    #[test]
    fn test_native_menu_state_propagation_and_macos_app_menu() {
        use crate::core::encoding::Encoding;
        use crate::core::radix::{ByteGroupSize, ByteOrder, DisplayRadix};
        use gpui_kit::{MenuItem, OsAction};

        let state = MenuEditorState {
            has_doc: true,
            has_tab: true,
            is_read_only: false,
            is_insert_mode: true,
            can_undo: true,
            can_redo: false,
            can_copy: true,
            encoding: Some(Encoding::Utf8),
            radix: Some(DisplayRadix::Decimal),
            group_size: Some(ByteGroupSize::Four),
            byte_order: Some(ByteOrder::BigEndian),
            inline_structure_view: true,
            hide_unbookmarked: true,
            ..Default::default()
        };

        let mac_menus = super::build_native_menus(&state, true);
        assert_eq!(mac_menus[0].name.as_ref(), "xvw");
        assert_eq!(mac_menus[1].name.as_ref(), "File");

        let std_menus = super::build_native_menus(&state, false);
        assert_eq!(std_menus[0].name.as_ref(), "File");

        let edit_menu = std_menus.iter().find(|m| m.name.as_ref() == "Edit").expect("Edit menu");
        let os_action_name = |os_action: Option<OsAction>| -> Option<&'static str> {
            os_action.map(|action| match action {
                OsAction::Cut => "Cut",
                OsAction::Copy => "Copy",
                OsAction::Paste => "Paste",
                OsAction::SelectAll => "SelectAll",
                OsAction::Undo => "Undo",
                OsAction::Redo => "Redo",
            })
        };
        let find_action = |items: &[MenuItem], name: &str| -> (bool, bool, Option<&'static str>) {
            items
                .iter()
                .find_map(|item| match item {
                    MenuItem::Action {
                        name: item_name,
                        disabled,
                        checked,
                        os_action,
                        ..
                    } if item_name.as_ref() == name => Some((*disabled, *checked, os_action_name(*os_action))),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing menu item {name}"))
        };

        assert_eq!(find_action(&edit_menu.items, "Undo"), (false, false, Some("Undo")));
        assert_eq!(find_action(&edit_menu.items, "Redo"), (true, false, Some("Redo")));
        assert_eq!(find_action(&edit_menu.items, "Copy"), (false, false, Some("Copy")));
        assert_eq!(find_action(&edit_menu.items, "Toggle Insert Mode"), (false, true, None));
        assert_eq!(find_action(&edit_menu.items, "Toggle Read-only"), (false, false, None));

        let view_menu = std_menus.iter().find(|m| m.name.as_ref() == "View").expect("View menu");
        fn submenu_items<'a>(items: &'a [MenuItem], name: &str) -> &'a [MenuItem] {
            items
                .iter()
                .find_map(|item| match item {
                    MenuItem::Submenu(sub) if sub.name.as_ref() == name => Some(sub.items.as_slice()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing submenu {name}"))
        }

        let radix_items = submenu_items(&view_menu.items, "Radix");
        let radix_labels: Vec<&str> = radix_items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(
            radix_labels,
            vec!["Hexadecimal (16)", "Decimal (Signed)", "Decimal (Unsigned)", "Octal (8)", "Binary (2)"]
        );
        assert_eq!(find_action(radix_items, "Hexadecimal (16)"), (false, false, None));
        assert_eq!(find_action(radix_items, "Decimal (Signed)"), (false, false, None));
        assert_eq!(find_action(radix_items, "Decimal (Unsigned)"), (false, true, None));

        let signed_state = MenuEditorState {
            radix: Some(DisplayRadix::SignedDecimal),
            ..state
        };
        let signed_menus = super::build_native_menus(&signed_state, false);
        let signed_view_menu = signed_menus.iter().find(|m| m.name.as_ref() == "View").expect("View menu");
        let signed_radix_items = submenu_items(&signed_view_menu.items, "Radix");
        assert_eq!(find_action(signed_radix_items, "Decimal (Signed)"), (false, true, None));
        assert_eq!(find_action(signed_radix_items, "Decimal (Unsigned)"), (false, false, None));

        let group_items = submenu_items(&view_menu.items, "Grouping");
        assert_eq!(find_action(group_items, "4 Bytes (32-bit)"), (false, true, None));

        let order_items = submenu_items(&view_menu.items, "Byte Order");
        assert_eq!(find_action(order_items, "Big Endian"), (false, true, None));

        let enc_items = submenu_items(&view_menu.items, "Encoding");
        assert_eq!(find_action(enc_items, "UTF-8"), (false, true, None));
        assert_eq!(find_action(enc_items, "ASCII"), (false, false, None));
    }

    #[test]
    fn test_unsaved_change_menus_and_palette_commands() {
        use gpui_kit::MenuItem;

        let menus = application_menus();
        let commands = super::collect_palette_commands(&menus);
        let find_cmd = |title: &str| {
            commands
                .iter()
                .find(|cmd| cmd.title == title)
                .unwrap_or_else(|| panic!("missing command palette item: {title}"))
        };

        let toggle_markers = find_cmd("View: Show Unsaved Change Markers");
        assert!(toggle_markers.is_executable(&MenuEditorState::default()));

        let next_change = find_cmd("Go: Next Unsaved Change");
        let prev_change = find_cmd("Go: Previous Unsaved Change");
        #[cfg(target_os = "macos")]
        {
            assert_eq!(next_change.shortcut.as_deref(), Some("⌥F5"));
            assert_eq!(prev_change.shortcut.as_deref(), Some("⇧⌥F5"));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(next_change.shortcut.as_deref(), Some("Alt+F5"));
            assert_eq!(prev_change.shortcut.as_deref(), Some("Shift+Alt+F5"));
        }

        let no_doc = MenuEditorState::default();
        let clean_doc = MenuEditorState {
            has_doc: true,
            has_unsaved_changes: false,
            ..Default::default()
        };
        let dirty_doc = MenuEditorState {
            has_doc: true,
            has_unsaved_changes: true,
            ..Default::default()
        };
        let dirty_diff = MenuEditorState {
            has_diff: true,
            has_unsaved_changes: true,
            ..Default::default()
        };

        assert!(!next_change.is_executable(&no_doc));
        assert!(!next_change.is_executable(&clean_doc));
        assert!(next_change.is_executable(&dirty_doc));
        assert!(next_change.is_executable(&dirty_diff));
        assert!(!prev_change.is_executable(&no_doc));
        assert!(!prev_change.is_executable(&clean_doc));
        assert!(prev_change.is_executable(&dirty_doc));
        assert!(prev_change.is_executable(&dirty_diff));

        let find_action = |items: &[MenuItem], name: &str| -> (bool, bool) {
            items
                .iter()
                .find_map(|item| match item {
                    MenuItem::Action {
                        name: item_name,
                        disabled,
                        checked,
                        ..
                    } if item_name.as_ref() == name => Some((*disabled, *checked)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing menu item {name}"))
        };

        let menus_checked = super::build_native_menus(
            &MenuEditorState {
                has_doc: true,
                has_unsaved_changes: true,
                show_unsaved_change_markers: true,
                ..Default::default()
            },
            false,
        );
        let view_checked = menus_checked.iter().find(|m| m.name.as_ref() == "View").expect("View menu");
        let go_enabled = menus_checked.iter().find(|m| m.name.as_ref() == "Go").expect("Go menu");
        assert_eq!(find_action(&view_checked.items, "Show Unsaved Change Markers"), (false, true));
        assert_eq!(find_action(&go_enabled.items, "Next Unsaved Change"), (false, false));
        assert_eq!(find_action(&go_enabled.items, "Previous Unsaved Change"), (false, false));

        let menus_unchecked = super::build_native_menus(
            &MenuEditorState {
                has_doc: true,
                has_unsaved_changes: false,
                show_unsaved_change_markers: false,
                ..Default::default()
            },
            false,
        );
        let view_unchecked = menus_unchecked.iter().find(|m| m.name.as_ref() == "View").expect("View menu");
        let go_disabled = menus_unchecked.iter().find(|m| m.name.as_ref() == "Go").expect("Go menu");
        assert_eq!(find_action(&view_unchecked.items, "Show Unsaved Change Markers"), (false, false));
        assert_eq!(find_action(&go_disabled.items, "Next Unsaved Change"), (true, false));
        assert_eq!(find_action(&go_disabled.items, "Previous Unsaved Change"), (true, false));
    }

    #[test]
    fn test_decompress_selection_menu_and_palette_commands() {
        let menus = application_menus();
        let analysis_menu = menus.iter().find(|m| m.name == "Analysis").expect("Analysis menu found");
        let decompress_submenu = analysis_menu
            .items
            .iter()
            .find_map(|item| match item {
                MenuItemDef::Submenu { label, items } if label.as_ref() == "Decompress Selection" => Some(items),
                _ => None,
            })
            .expect("Decompress Selection submenu found");

        let labels: Vec<&str> = decompress_submenu
            .iter()
            .map(|item| match item {
                MenuItemDef::Action { label, .. } => label.as_ref(),
                _ => panic!("expected action item inside Decompress Selection submenu"),
            })
            .collect();
        assert_eq!(labels, vec!["Zlib", "Gzip", "Raw Deflate", "Zstd", "Base64"]);

        let commands = super::collect_palette_commands(&menus);
        let no_doc = MenuEditorState::default();
        let doc_no_sel = MenuEditorState {
            has_doc: true,
            has_selection: false,
            ..Default::default()
        };
        let doc_with_sel = MenuEditorState {
            has_doc: true,
            has_selection: true,
            ..Default::default()
        };
        let ro_doc_with_sel = MenuEditorState {
            has_doc: true,
            is_read_only: true,
            has_selection: true,
            ..Default::default()
        };
        let diff_with_sel = MenuEditorState {
            has_diff: true,
            has_selection: true,
            ..Default::default()
        };

        for label in ["Zlib", "Gzip", "Raw Deflate", "Zstd", "Base64"] {
            let title = format!("Analysis: Decompress Selection > {label}");
            let cmd = commands
                .iter()
                .find(|c| c.title == title)
                .unwrap_or_else(|| panic!("missing command palette entry {title}"));
            assert!(!cmd.is_executable(&no_doc));
            assert!(!cmd.is_executable(&doc_no_sel));
            assert!(cmd.is_executable(&doc_with_sel));
            assert!(cmd.is_executable(&ro_doc_with_sel));
            assert!(cmd.is_executable(&diff_with_sel));
        }
    }

    #[test]
    fn test_application_menus_for_locale_translates_all_supported_locales() {
        use crate::settings::language::{LOCALE_EN, LOCALE_ES, LOCALE_FR, LOCALE_IT, LOCALE_JA, LOCALE_PT_BR, LOCALE_ZH_CN};

        let en_menus = super::application_menus_for_locale_with_scratches(LOCALE_EN, &[]);
        let en_count = super::collect_palette_commands(&en_menus).len();

        for (locale, expected_file_menu) in [
            (LOCALE_EN, "File"),
            (LOCALE_JA, "ファイル"),
            (LOCALE_ZH_CN, "文件"),
            (LOCALE_ES, "Archivo"),
            (LOCALE_FR, "Fichier"),
            (LOCALE_PT_BR, "Arquivo"),
            (LOCALE_IT, "File"),
        ] {
            let menus = super::application_menus_for_locale_with_scratches(locale, &[]);
            assert_eq!(menus.len(), en_menus.len(), "menu count mismatch for {locale}");
            assert_eq!(menus[0].name.as_ref(), expected_file_menu);
            assert_eq!(super::collect_palette_commands(&menus).len(), en_count, "command count mismatch for {locale}");
        }
    }

    #[test]
    fn test_collect_palette_commands_with_aliases_omits_identical_and_preserves_distinct() {
        let localized = vec![super::MenuDef {
            name: "ファイル".into(),
            items: vec![
                MenuItemDef::action("保存", crate::actions::Save),
                MenuItemDef::submenu("インポート", vec![MenuItemDef::action("Base64...", crate::actions::ImportBase64)]),
            ],
        }];
        let english = vec![super::MenuDef {
            name: "File".into(),
            items: vec![
                MenuItemDef::action("Save", crate::actions::Save),
                MenuItemDef::submenu("Import", vec![MenuItemDef::action("Base64...", crate::actions::ImportBase64)]),
            ],
        }];

        let commands = super::collect_palette_commands_with_aliases(&localized, &english);
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].title, "ファイル: 保存");
        assert_eq!(commands[0].english_label.as_deref(), Some("Save"));
        assert_eq!(commands[0].english_title.as_deref(), Some("File: Save"));
        assert_eq!(commands[1].title, "ファイル: インポート > Base64...");
        assert_eq!(commands[1].english_label.as_deref(), Some("Base64..."));
        assert_eq!(commands[1].english_title.as_deref(), Some("File: Import > Base64..."));

        // Identical titles do not attach redundant English aliases
        let same = super::collect_palette_commands_with_aliases(&english, &english);
        assert!(same.iter().all(|c| c.english_title.is_none() && c.english_label.is_none()));
    }

    #[test]
    fn test_application_palette_commands_for_locale_attaches_aliases_for_all_non_english_locales() {
        use crate::settings::language::{LOCALE_EN, LOCALE_ES, LOCALE_FR, LOCALE_IT, LOCALE_JA, LOCALE_PT_BR, LOCALE_ZH_CN};

        let en_commands = super::application_palette_commands_for_locale_with_scratches(LOCALE_EN, &[]);
        assert!(!en_commands.is_empty());
        assert!(en_commands.iter().all(|c| c.english_title.is_none()));

        for locale in [LOCALE_JA, LOCALE_ZH_CN, LOCALE_ES, LOCALE_FR, LOCALE_PT_BR, LOCALE_IT] {
            let commands = super::application_palette_commands_for_locale_with_scratches(locale, &[]);
            assert_eq!(commands.len(), en_commands.len(), "command count mismatch for {locale}");
            for (loc_cmd, en_cmd) in commands.iter().zip(en_commands.iter()) {
                assert_eq!(
                    loc_cmd.english_title.as_deref(),
                    Some(en_cmd.title.as_ref()),
                    "missing or mismatched English alias for '{}' in locale '{locale}'",
                    loc_cmd.title
                );
                assert_eq!(loc_cmd.english_label.as_deref(), Some(en_cmd.label.as_ref()));
            }
        }
    }

    #[test]
    fn test_application_palette_commands_deduplicates_actions_and_preserves_payloads() {
        use crate::core::encoding::Encoding;
        use crate::settings::language::LOCALE_EN;

        let commands = super::application_palette_commands_for_locale_with_scratches(LOCALE_EN, &[]);
        let actions: Vec<Box<dyn gpui_kit::Action>> = commands.iter().map(|c| (c.action)()).collect();
        for i in 0..commands.len() {
            for j in (i + 1)..commands.len() {
                assert!(
                    !actions[i].partial_eq(actions[j].as_ref()),
                    "duplicate palette action found: '{}' and '{}'",
                    commands[i].title,
                    commands[j].title
                );
            }
        }

        let count_action = |target: &dyn gpui_kit::Action| actions.iter().filter(|a| a.partial_eq(target)).count();
        assert_eq!(count_action(&crate::actions::QuickOpen), 1);
        assert_eq!(count_action(&crate::actions::NextDifference), 1);
        assert_eq!(count_action(&crate::actions::ToggleRightPanel), 1);
        assert_eq!(count_action(&crate::actions::SetEncoding { encoding: Encoding::Utf8 }), 1);
        assert_eq!(count_action(&crate::actions::SetEncoding { encoding: Encoding::Ascii }), 1);
    }
}
