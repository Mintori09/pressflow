use config::key_binding::KeyBinding;
use config::model::ChordNode;

use super::{SettingsState, default_action_node, default_group_node};

impl SettingsState {
    pub fn apply_desktop_app(&mut self, row_idx: i32, name: &str, exec: &str, is_terminal: bool) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        a.label = name.to_string();
        a.command = if exec.starts_with("app:") {
            exec.to_string()
        } else {
            format!("app:{exec}")
        };
        a.options.terminal = is_terminal;
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
    }

    pub fn update_key(&mut self, row_idx: i32, new_key: &str) -> Result<(), &'static str> {
        let Some(path) = self.path_for_row(row_idx) else {
            return Ok(());
        };
        let Some((&idx, parent)) = path.split_last() else {
            return Ok(());
        };
        let Ok(parsed) = KeyBinding::parse(new_key.trim()) else {
            return Err("Invalid key binding");
        };
        let old_key_path = self.key_path_for_index_path(&path);
        let Some(map) = self.map_at_parent_mut(parent) else {
            return Ok(());
        };
        if idx >= map.len() {
            return Ok(());
        }
        if let Some((existing_idx, _, _)) = map.get_full(&parsed) {
            if existing_idx == idx {
                return Ok(());
            }
            return Err("Key already exists in this group");
        }
        let mut entries: Vec<(KeyBinding, ChordNode)> = map.drain(..).collect();
        entries[idx].0 = parsed.clone();
        map.extend(entries);
        if let Some(old_kp) = old_key_path {
            let mut updated = Vec::new();
            self.expanded_paths.retain(|p| {
                if p.starts_with(&old_kp) {
                    let mut new_p = p.clone();
                    new_p[old_kp.len() - 1] = parsed.clone();
                    updated.push(new_p);
                    false
                } else {
                    true
                }
            });
            self.expanded_paths.extend(updated);
        }
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
        Ok(())
    }

    pub fn set_type(&mut self, row_idx: i32, action_type: &str) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };

        match action_type {
            "URL" if !a.command.starts_with("http://") && !a.command.starts_with("https://") => {
                a.command = "https://".to_string();
            }
            "Application" if !a.command.starts_with("app:") => a.command = "app:".to_string(),
            "Media" if !a.command.starts_with("media:") => a.command = "media:".to_string(),
            "Volume" if !a.command.starts_with("volume:") => a.command = "volume:up:5".to_string(),
            "Key" if !a.command.starts_with("key:") => a.command = "key:".to_string(),
            "Snippet" if !a.command.starts_with("snippet:") => a.command = "snippet:".to_string(),
            "WM" if !a.command.starts_with("wm:") => a.command = "wm:".to_string(),
            "Command" => {
                if super::infer_action_type(&a.command) == "Command" {
                    return;
                }
                a.command.clear();
            }
            _ => return,
        }
        let cmd = a.command.clone();
        let has_input = a.has_input();
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| {
            row.command = cmd.clone();
            row.input = has_input;
            row.volume_step = super::infer_volume_step(&cmd);
            row.action_type = super::infer_action_type(&cmd).to_string();
        });
    }

    fn refresh_flat_row_or_rebuild(
        &mut self,
        row_idx: i32,
        update: impl FnOnce(&mut crate::settings::state::FlatChordRow),
    ) {
        if self.search_query.trim().is_empty()
            && let Ok(idx) = usize::try_from(row_idx)
            && let Some(row) = self.flat_rows.get_mut(idx)
        {
            update(row);
        } else {
            self.rebuild_flat_rows();
        }
    }

    pub fn update_label(&mut self, row_idx: i32, label: &str) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(node) = self.node_mut(&path) else {
            return;
        };
        match node {
            ChordNode::Action(a) => a.label = label.to_string(),
            ChordNode::Group(g) => g.label = label.to_string(),
        }
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| row.label = label.to_string());
    }

    pub fn update_command(&mut self, row_idx: i32, cmd: &str) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        let full_cmd = if let Some(prefix) = [
            "app:", "cmd:", "key:", "snippet:", "wm:", "media:", "volume:",
        ]
        .iter()
        .find(|p| a.command.starts_with(*p))
        {
            if cmd.starts_with(prefix) {
                cmd.to_string()
            } else if *prefix == "volume:" && matches!(cmd, "up" | "down" | "set") {
                let step = super::infer_volume_step(&a.command);
                format!("volume:{cmd}:{step}")
            } else {
                format!("{prefix}{cmd}")
            }
        } else {
            match super::infer_action_type(&a.command) {
                "Media" if !cmd.contains(char::is_whitespace) => format!("media:{cmd}"),
                "Volume" if matches!(cmd, "up" | "down" | "set") => {
                    let step = super::infer_volume_step(&a.command);
                    format!("volume:{cmd}:{step}")
                }
                "Volume" if matches!(cmd, "mute" | "unmute" | "toggle_mute") => {
                    format!("volume:{cmd}")
                }
                _ => cmd.to_string(),
            }
        };
        a.command = full_cmd.clone();
        let has_input = a.has_input();
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| {
            row.command = full_cmd.clone();
            row.input = has_input;
            row.volume_step = super::infer_volume_step(&full_cmd);
            row.action_type = super::infer_action_type(&full_cmd).to_string();
        });
    }

    pub fn update_volume_step(&mut self, row_idx: i32, step: &str) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        let clean = step
            .trim()
            .trim_end_matches('%')
            .trim_start_matches(['+', '-']);
        if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) {
            let sub = a
                .command
                .strip_prefix("volume:")
                .and_then(|rest| rest.split(':').next())
                .filter(|s| matches!(*s, "up" | "down" | "set"))
                .unwrap_or("up");
            let cmd = format!("volume:{sub}:{clean}");
            let vol_step = clean.to_string();
            a.command = cmd.clone();
            let has_input = a.has_input();
            self.has_unsaved_changes = true;
            self.refresh_flat_row_or_rebuild(row_idx, |row| {
                row.command = cmd.clone();
                row.volume_step = vol_step;
                row.action_type = super::infer_action_type(&cmd).to_string();
                row.input = has_input;
            });
        }
    }

    pub fn toggle_focus_app(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        a.options.focus = !a.options.focus;
        let focus = a.options.focus;
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| row.focus_app = focus);
    }

    pub fn toggle_repeat_mode(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        a.options.repeatable = !a.options.repeatable;
        let repeatable = a.options.repeatable;
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| row.repeat_mode = repeatable);
    }

    pub fn toggle_input(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        if a.has_input() {
            a.command = a.command.replace("{input}", "").trim().to_string();
        } else if a.command.is_empty() {
            a.command = "{input}".to_string();
        } else {
            a.command = format!("{} {{input}}", a.command.trim_end());
        }
        let cmd = a.command.clone();
        let has_input = a.has_input();
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| {
            row.command = cmd;
            row.input = has_input;
        });
    }

    pub fn toggle_ask(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        a.options.ask = !a.options.ask;
        let ask = a.options.ask;
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| row.ask = ask);
    }

    pub fn toggle_terminal(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(ChordNode::Action(a)) = self.node_mut(&path) else {
            return;
        };
        a.options.terminal = !a.options.terminal;
        let terminal = a.options.terminal;
        self.has_unsaved_changes = true;
        self.refresh_flat_row_or_rebuild(row_idx, |row| row.is_terminal = terminal);
    }

    pub fn add_action(&mut self) {
        let Some(key) = Self::next_free_key(&self.config.keys, "a") else {
            return;
        };
        self.config.keys.insert(key, default_action_node());
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
    }

    pub fn add_group(&mut self) {
        let Some(key) = Self::next_free_key(&self.config.keys, "g") else {
            return;
        };
        self.config.keys.insert(key.clone(), default_group_node());
        self.expanded_paths.insert(vec![key]);
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
    }

    pub fn add_child_action(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let kp = self.key_path_for_index_path(&path);
        let Some(ChordNode::Group(g)) = self.node_mut(&path) else {
            return;
        };
        let Some(key) = Self::next_free_key(&g.children, "a") else {
            return;
        };
        g.children.insert(key, default_action_node());
        if let Some(kp) = kp {
            self.expanded_paths.insert(kp);
        }
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
    }

    pub fn add_child_group(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let parent_kp = self.key_path_for_index_path(&path);
        let Some(ChordNode::Group(g)) = self.node_mut(&path) else {
            return;
        };
        let Some(key) = Self::next_free_key(&g.children, "g") else {
            return;
        };
        g.children.insert(key.clone(), default_group_node());
        if let Some(mut kp) = parent_kp {
            self.expanded_paths.insert(kp.clone());
            kp.push(key);
            self.expanded_paths.insert(kp);
        }
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
    }

    pub fn duplicate_node(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some((&idx, parent)) = path.split_last() else {
            return;
        };
        let Some(map) = self.map_at_parent_mut(parent) else {
            return;
        };
        let Some((_, node)) = map.get_index(idx) else {
            return;
        };
        let cloned = node.clone();
        let Some(key) = Self::next_free_key(map, "d") else {
            return;
        };
        map.insert(key, cloned);
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
    }

    pub fn delete_node(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let kp = self.key_path_for_index_path(&path);
        let Some((&idx, parent)) = path.split_last() else {
            return;
        };
        let Some(map) = self.map_at_parent_mut(parent) else {
            return;
        };
        if idx < map.len() {
            map.shift_remove_index(idx);
            if let Some(kp) = kp {
                self.expanded_paths.retain(|p| !p.starts_with(&kp));
            }
            self.has_unsaved_changes = true;
            self.rebuild_flat_rows();
        }
    }
}
