#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HudItemDto {
    pub key: String,
    pub label: String,
    pub desc: String,
    pub is_group: bool,
    pub active: bool,
    pub icon_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HudViewState {
    pub title: String,
    pub items: Vec<HudItemDto>,
    pub breadcrumbs: Vec<String>,
    pub visible: bool,
    pub prompt_hint: String,
    pub error_message: String,
    pub is_sticky: bool,
    pub is_repeat_mode: bool,
    pub repeat_hint: String,
    pub compact_indicator: bool,
    pub compact_keys: String,
    pub compact_label: String,
    pub is_confirm_mode: bool,
    pub confirm_label: String,
    pub confirm_command: String,
    pub is_input_mode: bool,
    pub input_prompt: String,
    pub input_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordNodeDto {
    pub key: String,
    pub label: String,
    pub action_type: String,
    pub command: String,
    pub icon_path: Option<String>,
    pub is_group: bool,
    pub expanded: bool,
    pub visible: bool,
    pub indent: i32,
    pub focus_app: bool,
    pub has_duplicate_key: bool,
    pub matches_filter: bool,
    pub repeat_mode: bool,
    pub input: bool,
    pub ask: bool,
    pub is_terminal: bool,
    pub volume_step: String,
    pub is_group_footer: bool,
    pub footer_group_idx: i32,
    pub child_count: i32,
}

impl Default for ChordNodeDto {
    fn default() -> Self {
        Self {
            key: String::new(),
            label: String::new(),
            action_type: String::new(),
            command: String::new(),
            icon_path: None,
            is_group: false,
            expanded: false,
            visible: false,
            indent: 0,
            focus_app: false,
            has_duplicate_key: false,
            matches_filter: false,
            repeat_mode: false,
            input: false,
            ask: false,
            is_terminal: false,
            volume_step: String::new(),
            is_group_footer: false,
            footer_group_idx: -1,
            child_count: 0,
        }
    }
}

pub type FlatChordRow = ChordNodeDto;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DesktopAppDto {
    pub name: String,
    pub exec: String,
    pub icon_path: Option<String>,
    pub is_terminal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreferencesViewState {
    pub tree_rows: Vec<ChordNodeDto>,
    pub desktop_apps: Vec<DesktopAppDto>,
    pub filter_query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiCommand {
    TriggerChord(String),
    SelectApp {
        name: String,
        exec: String,
        is_terminal: bool,
    },
    SavePreferences,
    ReloadConfig,
    CloseHud,
    ClosePreferences,
    ConfirmAction,
    CancelAction,
    SubmitInput(String),
    CancelInput,
    OpenPreferences,
}

#[derive(Debug, Clone, PartialEq, Eq)]
// View states are passed by value over the UI channel to keep event matching
// ergonomic and avoid extra heap allocations on frequent HUD updates.
#[allow(clippy::large_enum_variant)]
pub enum UiEvent {
    UpdateHud(HudViewState),
    UpdatePreferences(PreferencesViewState),
    ShowHud,
    HideHud,
    ShowPreferences,
}

pub struct UiHandle<T: slint::ComponentHandle + 'static> {
    weak: slint::Weak<T>,
}

impl<T: slint::ComponentHandle + 'static> Clone for UiHandle<T> {
    fn clone(&self) -> Self {
        Self {
            weak: self.weak.clone(),
        }
    }
}

impl<T: slint::ComponentHandle + 'static> UiHandle<T> {
    pub fn new(weak: slint::Weak<T>) -> Self {
        Self { weak }
    }

    pub fn update<F>(&self, f: F) -> Result<(), slint::EventLoopError>
    where
        F: FnOnce(T) + Send + 'static,
    {
        self.weak.upgrade_in_event_loop(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_static<T: Send + 'static>() {}
    fn assert_send_sync<T: Send + Sync>() {}
    #[allow(dead_code)]
    fn assert_ui_handle_send_sync<T: slint::ComponentHandle + 'static>() {
        assert_send_sync::<UiHandle<T>>();
    }

    #[test]
    fn chord_node_dto_default_has_minus_one_footer_group_idx() {
        assert_eq!(ChordNodeDto::default().footer_group_idx, -1);
    }

    #[test]
    fn dtos_and_enums_are_send_static() {
        assert_send_static::<HudItemDto>();
        assert_send_static::<HudViewState>();
        assert_send_static::<ChordNodeDto>();
        assert_send_static::<DesktopAppDto>();
        assert_send_static::<PreferencesViewState>();
        assert_send_static::<UiCommand>();
        assert_send_static::<UiEvent>();
    }
}
