use std::rc::Rc;

use config::model::{AppearanceConfig, ColorScheme, LayoutMode};
use pressflow_core::presenter::{HudItem, HudViewModel};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::mappers::load_slint_image;
use crate::{HudChordItem, HudWindow, ThemeTokens};

#[must_use]
pub fn layout_mode_str(layout: LayoutMode) -> &'static str {
    match layout {
        LayoutMode::Classic => "classic",
        LayoutMode::WhichKey => "which-key",
        LayoutMode::Compact => "compact",
    }
}

#[must_use]
pub fn format_breadcrumb(parts: &[String]) -> String {
    if parts.is_empty() {
        "[root]".to_string()
    } else {
        parts.join(" › ")
    }
}

pub fn sync_appearance(hud: &HudWindow, appearance: &AppearanceConfig) {
    sync_layout(hud, appearance);
    sync_theme_tokens(hud, appearance);
}

fn sync_layout(hud: &HudWindow, appearance: &AppearanceConfig) {
    let layout = layout_mode_str(appearance.layout);
    if hud.get_layout().as_str() != layout {
        hud.set_layout(SharedString::from(layout));
    }

    let columns = appearance.columns.max(1) as i32;
    if hud.get_columns() != columns {
        hud.set_columns(columns);
    }
}

fn sync_theme_tokens(hud: &HudWindow, appearance: &AppearanceConfig) {
    let tokens = hud.global::<ThemeTokens>();
    let dark_mode = !matches!(appearance.color_scheme, ColorScheme::Light);
    if tokens.get_dark_mode() != dark_mode {
        tokens.set_dark_mode(dark_mode);
    }

    let radius = appearance.corner_radius.max(0.0);
    if (tokens.get_corner_radius() - radius).abs() > f32::EPSILON {
        tokens.set_corner_radius(radius);
    }

    let border_width = appearance.border_width.max(0.0);
    if (tokens.get_hud_border_width() - border_width).abs() > f32::EPSILON {
        tokens.set_hud_border_width(border_width);
    }

    let opacity = appearance.window_opacity.clamp(0.0, 1.0);
    if (tokens.get_background_opacity() - opacity).abs() > f32::EPSILON {
        tokens.set_background_opacity(opacity);
    }
}

pub fn sync_view_model(hud: &HudWindow, model: &HudViewModel) -> bool {
    let mut changed = false;
    changed |= sync_header_state(hud, model);
    changed |= sync_compact_state(hud, model);
    changed |= sync_confirm_state(hud, model);
    changed |= sync_input_state(hud, model);
    changed
}

fn set_str_if_changed(current: &str, next: &str, apply: impl FnOnce(SharedString)) -> bool {
    if current == next {
        return false;
    }
    apply(SharedString::from(next));
    true
}

fn set_bool_if_changed(current: bool, next: bool, apply: impl FnOnce(bool)) -> bool {
    if current == next {
        return false;
    }
    apply(next);
    true
}

fn sync_header_state(hud: &HudWindow, model: &HudViewModel) -> bool {
    let breadcrumb = format_breadcrumb(&model.breadcrumb);
    let mut changed = false;
    changed |= set_str_if_changed(hud.get_breadcrumb().as_str(), &breadcrumb, |v| {
        hud.set_breadcrumb(v)
    });
    changed |= set_str_if_changed(hud.get_prompt_hint().as_str(), &model.prompt_hint, |v| {
        hud.set_prompt_hint(v)
    });
    changed |= set_str_if_changed(
        hud.get_error_message().as_str(),
        &model.error_message,
        |v| hud.set_error_message(v),
    );
    changed |= set_bool_if_changed(hud.get_is_sticky(), model.is_sticky, |v| {
        hud.set_is_sticky(v)
    });
    changed |= set_bool_if_changed(hud.get_is_repeat_mode(), model.is_repeat_mode, |v| {
        hud.set_is_repeat_mode(v)
    });
    changed |= set_str_if_changed(hud.get_repeat_hint().as_str(), &model.repeat_hint, |v| {
        hud.set_repeat_hint(v)
    });
    changed
}

fn sync_compact_state(hud: &HudWindow, model: &HudViewModel) -> bool {
    let mut changed = false;
    changed |= set_bool_if_changed(hud.get_compact_indicator(), model.compact_indicator, |v| {
        hud.set_compact_indicator(v)
    });
    changed |= set_str_if_changed(hud.get_compact_keys().as_str(), &model.compact_keys, |v| {
        hud.set_compact_keys(v)
    });
    changed |= set_str_if_changed(
        hud.get_compact_label().as_str(),
        &model.compact_label,
        |v| hud.set_compact_label(v),
    );
    changed
}

fn sync_confirm_state(hud: &HudWindow, model: &HudViewModel) -> bool {
    let mut changed = false;
    changed |= set_bool_if_changed(hud.get_is_confirm_mode(), model.is_confirm_mode, |v| {
        hud.set_is_confirm_mode(v)
    });
    changed |= set_str_if_changed(
        hud.get_confirm_label().as_str(),
        &model.confirm_label,
        |v| hud.set_confirm_label(v),
    );
    changed |= set_str_if_changed(
        hud.get_confirm_command().as_str(),
        &model.confirm_command,
        |v| hud.set_confirm_command(v),
    );
    changed
}

fn sync_input_state(hud: &HudWindow, model: &HudViewModel) -> bool {
    let was_input = hud.get_is_input_mode();
    let mut changed = false;
    changed |= set_bool_if_changed(was_input, model.is_input_mode, |v| hud.set_is_input_mode(v));
    changed |= set_str_if_changed(hud.get_input_prompt().as_str(), &model.input_prompt, |v| {
        hud.set_input_prompt(v)
    });
    let preserve_typing = was_input && model.is_input_mode && model.input_value.is_empty();
    let target_value = if model.is_input_mode {
        model.input_value.as_str()
    } else {
        ""
    };
    if !preserve_typing {
        changed |= set_str_if_changed(hud.get_input_value().as_str(), target_value, |v| {
            hud.set_input_value(v)
        });
    }
    changed
}

pub fn sync_items(hud: &HudWindow, items: &[HudItem]) {
    let any_icons = items.iter().any(|item| item.icon.is_some());
    if hud.get_any_icons() != any_icons {
        hud.set_any_icons(any_icons);
    }

    let mapped: Vec<HudChordItem> = items
        .iter()
        .map(|item| HudChordItem {
            key: item.key.as_str().into(),
            label: item.label.as_str().into(),
            desc: item.desc.as_str().into(),
            is_group: item.is_group,
            active: item.active,
            icon: load_slint_image(item.icon.as_deref()),
        })
        .collect();

    hud.set_items(ModelRc::from(Rc::new(VecModel::from(mapped))));
}

pub fn clear_input_state(hud: &HudWindow) {
    if !hud.get_input_value().is_empty() {
        hud.set_input_value(SharedString::default());
    }
    if hud.get_is_input_mode() {
        hud.set_is_input_mode(false);
    }
}
