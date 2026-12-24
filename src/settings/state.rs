use std::collections::HashSet;

use config::key_binding::KeyBinding;
use config::model::{
    ActionNode, ActionOptions, CheatsheetIdleMode, ChordNode, ColorScheme, Config, GroupNode,
    HeaderMode, HudAnchor, LayoutMode,
};
use config::watcher::ConfigHealth;
use indexmap::IndexMap;
use ui::bridge::FlatChordRow;

#[derive(Debug, Clone)]
pub struct NodeEntry {
    pub path: Vec<usize>,
    pub is_group_footer: bool,
    #[allow(dead_code)]
    pub footer_group_idx: i32,
}

#[derive(Debug, Clone)]
pub struct SettingsState {
    pub config: Config,
    pub config_path: String,
    pub config_invalid: bool,
    pub config_error_summary: String,
    pub config_error_location: String,
    pub validation_warnings: Vec<String>,
    pub has_unsaved_changes: bool,
    pub search_query: String,
    pub expanded_paths: HashSet<Vec<KeyBinding>>,
    pub flat_rows: Vec<FlatChordRow>,
    pub entries: Vec<NodeEntry>,
    pub duplicate_count: i32,
    pub drag_src_idx: Option<usize>,
}

#[path = "state_crud.rs"]
mod state_crud;
#[cfg(test)]
#[path = "state_tests.rs"]
mod state_tests;
#[path = "state_tree.rs"]
mod state_tree;

impl SettingsState {
    pub fn from_config(config: &Config, health: ConfigHealth, warnings: Vec<String>) -> Self {
        let (config_invalid, config_error_summary, config_error_location) = match health {
            ConfigHealth::Valid | ConfigHealth::ValidWithWarnings(_) => {
                (false, String::new(), String::new())
            }
            ConfigHealth::Invalid { error, .. } => (true, error.to_string(), String::new()),
        };

        let mut state = Self {
            config: config.clone(),
            config_path: String::new(),
            config_invalid,
            config_error_summary,
            config_error_location,
            validation_warnings: warnings,
            has_unsaved_changes: false,
            search_query: String::new(),
            expanded_paths: HashSet::new(),
            flat_rows: Vec::new(),
            entries: Vec::new(),
            duplicate_count: 0,
            drag_src_idx: None,
        };
        state.rebuild_flat_rows();
        state
    }

    pub fn header_mode_str(&self) -> &'static str {
        match self.config.appearance.header_mode {
            HeaderMode::System => "system",
            HeaderMode::Integrated => "integrated",
        }
    }

    pub fn color_scheme_str(&self) -> &'static str {
        match self.config.appearance.color_scheme {
            ColorScheme::System => "system",
            ColorScheme::Light => "light",
            ColorScheme::Dark => "dark",
        }
    }

    pub fn hud_layout_str(&self) -> &'static str {
        match self.config.appearance.layout {
            LayoutMode::Classic => "classic",
            LayoutMode::WhichKey => "which-key",
            LayoutMode::Compact => "compact",
        }
    }

    pub fn hud_anchor_str(&self) -> &'static str {
        match self.config.appearance.hud_anchor {
            HudAnchor::Top => "top",
            HudAnchor::Bottom => "bottom",
            HudAnchor::Left => "left",
            HudAnchor::Right => "right",
            HudAnchor::Center => "center",
            HudAnchor::TopLeft => "top-left",
            HudAnchor::TopRight => "top-right",
            HudAnchor::BottomLeft => "bottom-left",
            HudAnchor::BottomRight => "bottom-right",
        }
    }

    pub fn cheatsheet_idle_mode_str(&self) -> &'static str {
        match self.config.behavior.cheatsheet_idle_mode {
            CheatsheetIdleMode::Indicator => "indicator",
            CheatsheetIdleMode::Invisible => "invisible",
        }
    }

    fn path_for_row(&self, row_idx: i32) -> Option<Vec<usize>> {
        let idx = usize::try_from(row_idx).ok()?;
        let entry = self.entries.get(idx)?;
        if entry.is_group_footer {
            None
        } else {
            Some(entry.path.clone())
        }
    }

    fn map_at_parent_mut(
        &mut self,
        parent_path: &[usize],
    ) -> Option<&mut IndexMap<KeyBinding, ChordNode>> {
        let mut current = &mut self.config.keys;
        for &idx in parent_path {
            let (_, node) = current.get_index_mut(idx)?;
            match node {
                ChordNode::Group(g) => current = &mut g.children,
                ChordNode::Action(_) => return None,
            }
        }
        Some(current)
    }

    pub(super) fn key_path_for_index_path(&self, path: &[usize]) -> Option<Vec<KeyBinding>> {
        let mut current = &self.config.keys;
        let mut out = Vec::with_capacity(path.len());
        for (pos, &idx) in path.iter().enumerate() {
            let (k, node) = current.get_index(idx)?;
            out.push(k.clone());
            let is_last = pos + 1 == path.len();
            match node {
                ChordNode::Group(g) => current = &g.children,
                ChordNode::Action(_) if is_last => {}
                ChordNode::Action(_) => return None,
            }
        }
        Some(out)
    }

    pub fn node_with_key_for_row(&self, row_idx: i32) -> Option<(&KeyBinding, &ChordNode)> {
        let path = self.path_for_row(row_idx)?;
        let (&last, parent) = path.split_last()?;
        let mut current = &self.config.keys;
        for &idx in parent {
            match current.get_index(idx)?.1 {
                ChordNode::Group(g) => current = &g.children,
                ChordNode::Action(_) => return None,
            }
        }
        current.get_index(last)
    }

    pub(super) fn next_free_key(
        map: &IndexMap<KeyBinding, ChordNode>,
        preferred: &str,
    ) -> Option<KeyBinding> {
        if let Ok(kb) = KeyBinding::parse(preferred)
            && !map.contains_key(&kb)
        {
            return Some(kb);
        }
        for c in b'a'..=b'z' {
            let s = (c as char).to_string();
            if let Ok(kb) = KeyBinding::parse(&s)
                && !map.contains_key(&kb)
            {
                return Some(kb);
            }
        }
        for i in 1..=99 {
            let s = format!("f{i}");
            if let Ok(kb) = KeyBinding::parse(&s)
                && !map.contains_key(&kb)
            {
                return Some(kb);
            }
        }
        None
    }

    fn node_mut(&mut self, path: &[usize]) -> Option<&mut ChordNode> {
        let (&last, parent) = path.split_last()?;
        let map = self.map_at_parent_mut(parent)?;
        map.get_index_mut(last).map(|(_, n)| n)
    }

    #[allow(dead_code)]
    pub fn visible_row_to_flat_idx(&self, visual_idx: usize) -> Option<i32> {
        let (flat_idx, row) = self
            .flat_rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.visible)
            .nth(visual_idx)?;
        if row.is_group_footer {
            None
        } else {
            Some(flat_idx as i32)
        }
    }
}

pub fn default_action_node() -> ChordNode {
    ChordNode::Action(ActionNode {
        command: String::new(),
        label: "New Action".to_string(),
        options: ActionOptions::default(),
    })
}

pub fn default_group_node() -> ChordNode {
    ChordNode::Group(GroupNode {
        label: "New Group".to_string(),
        children: IndexMap::new(),
    })
}

pub fn infer_action_type(command: &str) -> &'static str {
    let trimmed = command.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        "URL"
    } else if trimmed.starts_with("media:") || trimmed.starts_with("playerctl ") {
        "Media"
    } else if trimmed.starts_with("volume:")
        || trimmed.starts_with("wpctl ")
        || trimmed.starts_with("pactl ")
    {
        "Volume"
    } else if trimmed.starts_with("key:") {
        "Key"
    } else if trimmed.starts_with("snippet:") {
        "Snippet"
    } else if trimmed.starts_with("wm:") {
        "WM"
    } else if trimmed.starts_with("app:") {
        "Application"
    } else {
        "Command"
    }
}

fn infer_volume_step(command: &str) -> String {
    if let Some(rest) = command.trim().strip_prefix("volume:")
        && let Some(first_tok) = rest.split_whitespace().next()
        && let Some(val) = first_tok.rsplit(':').next()
    {
        let clean = val.trim_end_matches('%').trim_start_matches(['+', '-']);
        if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) {
            return clean.to_string();
        }
    }
    for token in command.split_whitespace() {
        let trimmed = token.trim_end_matches(['+', '-']);
        if let Some(pct) = trimmed.strip_suffix('%') {
            let clean = pct.trim_start_matches(['+', '-']);
            if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) {
                return clean.to_string();
            }
        }
    }
    "5".to_string()
}
