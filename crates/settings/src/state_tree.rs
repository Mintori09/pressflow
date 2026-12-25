use std::collections::{HashMap, HashSet};

use config::key_binding::KeyBinding;
use config::model::ChordNode;
use indexmap::IndexMap;
use ui::bridge::FlatChordRow;

use super::{NodeEntry, SettingsState, infer_action_type, infer_volume_step};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DropPlacement {
    #[default]
    None,
    Before,
    After,
    IntoGroup,
    FirstChild,
}

#[derive(Debug, Clone, Copy)]
pub struct DropPreview {
    pub indicator_y: f32,
    pub indicator_x: f32,
    pub drop_into_idx: i32,
    pub placement: DropPlacement,
}

impl Default for DropPreview {
    fn default() -> Self {
        Self {
            indicator_y: -1.0,
            indicator_x: 0.0,
            drop_into_idx: -1,
            placement: DropPlacement::None,
        }
    }
}

impl SettingsState {
    pub fn rebuild_flat_rows(&mut self) {
        self.flat_rows.clear();
        self.entries.clear();
        self.duplicate_count = 0;

        let query = self.search_query.trim().to_ascii_lowercase();
        let mut total_dups = 0i32;

        flatten_map(
            &self.config.keys,
            &[],
            &[],
            0,
            true,
            &query,
            &self.expanded_paths,
            &mut self.flat_rows,
            &mut self.entries,
            &mut total_dups,
        );

        self.duplicate_count = total_dups;
    }

    pub fn toggle_expand(&mut self, row_idx: i32) {
        let Some(path) = self.path_for_row(row_idx) else {
            return;
        };
        let Some(kp) = self.key_path_for_index_path(&path) else {
            return;
        };
        if !self.expanded_paths.remove(&kp) {
            self.expanded_paths.insert(kp);
        }
        self.rebuild_flat_rows();
    }

    pub fn expand_all(&mut self) {
        fn collect(
            map: &IndexMap<KeyBinding, ChordNode>,
            parent: &[KeyBinding],
            out: &mut HashSet<Vec<KeyBinding>>,
        ) {
            for (k, node) in map.iter() {
                if let ChordNode::Group(g) = node {
                    let mut p = parent.to_vec();
                    p.push(k.clone());
                    out.insert(p.clone());
                    collect(&g.children, &p, out);
                }
            }
        }
        self.expanded_paths.clear();
        let mut all = HashSet::new();
        collect(&self.config.keys, &[], &mut all);
        self.expanded_paths = all;
        self.rebuild_flat_rows();
    }

    pub fn collapse_all(&mut self) {
        self.expanded_paths.clear();
        self.rebuild_flat_rows();
    }

    pub fn filter_nodes(&mut self, query: &str) {
        self.search_query = query.to_string();
        self.rebuild_flat_rows();
    }

    pub fn sort_tree(&mut self, mode: &str) {
        fn sort_map(map: &mut IndexMap<KeyBinding, ChordNode>, by_label: bool, desc: bool) {
            let mut items: Vec<(String, String, KeyBinding, ChordNode)> = map
                .drain(..)
                .map(|(k, v)| {
                    let label_lower = if by_label {
                        match &v {
                            ChordNode::Action(a) => a.label.to_ascii_lowercase(),
                            ChordNode::Group(g) => g.label.to_ascii_lowercase(),
                        }
                    } else {
                        String::new()
                    };
                    let key_str = k.to_string();
                    (label_lower, key_str, k, v)
                })
                .collect();
            items.sort_by(|(la, ka, _, _), (lb, kb, _, _)| {
                let ord = if by_label {
                    la.cmp(lb).then_with(|| ka.cmp(kb))
                } else {
                    ka.cmp(kb)
                };
                if desc { ord.reverse() } else { ord }
            });
            for (_, _, k, mut node) in items {
                if let ChordNode::Group(g) = &mut node {
                    sort_map(&mut g.children, by_label, desc);
                }
                map.insert(k, node);
            }
        }
        let by_label = mode.starts_with("Label") || mode == "label";
        let desc = mode.ends_with("Z-A");
        sort_map(&mut self.config.keys, by_label, desc);
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
    }

    pub fn drag_start(&mut self, src_idx: i32) {
        if let Ok(idx) = usize::try_from(src_idx)
            && idx < self.entries.len()
            && !self.entries[idx].is_group_footer
        {
            self.drag_src_idx = Some(idx);
        }
    }

    pub fn drag_cancel(&mut self) {
        self.drag_src_idx = None;
    }

    pub fn drag_src_end(&self, src_idx: i32) -> i32 {
        let Some(src_path) = self.path_for_row(src_idx) else {
            return src_idx + 1;
        };
        let mut end = src_idx + 1;
        while let Ok(i) = usize::try_from(end)
            && i < self.entries.len()
            && self.entries[i].path.starts_with(&src_path)
        {
            end += 1;
        }
        end
    }

    pub(super) const ROW_H: f32 = 34.0;
    pub(super) const FOOTER_H: f32 = 28.0;
    pub(super) const TOP_PAD: f32 = 8.0;

    pub fn compute_drop_preview(&self, src_idx: i32, target_idx: i32, y_px: f32) -> DropPreview {
        const ROW_H: f32 = SettingsState::ROW_H;
        const FOOTER_H: f32 = SettingsState::FOOTER_H;
        const TOP_PAD: f32 = SettingsState::TOP_PAD;
        let Ok(t_idx) = usize::try_from(target_idx) else {
            return DropPreview::default();
        };
        if t_idx >= self.flat_rows.len() || t_idx >= self.entries.len() {
            return DropPreview::default();
        }
        let Some(src_path) = self.path_for_row(src_idx) else {
            return DropPreview::default();
        };
        if self.entries[t_idx].is_group_footer || self.entries[t_idx].path.starts_with(&src_path) {
            return DropPreview::default();
        }

        let mut row_top = TOP_PAD;
        for (r, e) in self.flat_rows[..t_idx]
            .iter()
            .zip(self.entries[..t_idx].iter())
        {
            if r.visible && r.matches_filter {
                row_top += if e.is_group_footer { FOOTER_H } else { ROW_H };
            }
        }
        let y_in_row = (y_px - row_top).clamp(0.0, ROW_H);
        let target_row = &self.flat_rows[t_idx];
        let base_x = 12.0 + (target_row.indent as f32) * 20.0;

        if target_row.is_group {
            if y_in_row < ROW_H * 0.25 {
                DropPreview {
                    indicator_y: row_top,
                    indicator_x: base_x,
                    drop_into_idx: -1,
                    placement: DropPlacement::Before,
                }
            } else if y_in_row <= ROW_H * 0.75 {
                DropPreview {
                    indicator_y: -1.0,
                    indicator_x: 0.0,
                    drop_into_idx: target_idx,
                    placement: DropPlacement::IntoGroup,
                }
            } else if target_row.expanded {
                DropPreview {
                    indicator_y: row_top + ROW_H,
                    indicator_x: 12.0 + ((target_row.indent + 1) as f32) * 20.0,
                    drop_into_idx: -1,
                    placement: DropPlacement::FirstChild,
                }
            } else {
                DropPreview {
                    indicator_y: row_top + ROW_H,
                    indicator_x: base_x,
                    drop_into_idx: -1,
                    placement: DropPlacement::After,
                }
            }
        } else if y_in_row < ROW_H * 0.5 {
            DropPreview {
                indicator_y: row_top,
                indicator_x: base_x,
                drop_into_idx: -1,
                placement: DropPlacement::Before,
            }
        } else {
            DropPreview {
                indicator_y: row_top + ROW_H,
                indicator_x: base_x,
                drop_into_idx: -1,
                placement: DropPlacement::After,
            }
        }
    }

    pub fn drag_drop_at(&mut self, src_idx: i32, target_idx: i32, y_px: f32) -> bool {
        let preview = self.compute_drop_preview(src_idx, target_idx, y_px);
        if preview.placement == DropPlacement::None {
            self.drag_src_idx = None;
            return false;
        }
        let Some(src_path) = self.path_for_row(src_idx) else {
            self.drag_src_idx = None;
            return false;
        };
        let Some(dst_path) = self.path_for_row(target_idx) else {
            self.drag_src_idx = None;
            return false;
        };

        let (dst_parent_path, insert_idx) = match preview.placement {
            DropPlacement::IntoGroup => (dst_path.clone(), usize::MAX),
            DropPlacement::FirstChild => (dst_path.clone(), 0),
            DropPlacement::Before => {
                let Some((&d_idx, d_parent)) = dst_path.split_last() else {
                    self.drag_src_idx = None;
                    return false;
                };
                (d_parent.to_vec(), d_idx)
            }
            DropPlacement::After => {
                let Some((&d_idx, d_parent)) = dst_path.split_last() else {
                    self.drag_src_idx = None;
                    return false;
                };
                (d_parent.to_vec(), d_idx + 1)
            }
            DropPlacement::None => unreachable!(),
        };

        let moved = self.move_node_to_parent(&src_path, &dst_parent_path, insert_idx);
        self.drag_src_idx = None;
        moved
    }

    fn move_node_to_parent(
        &mut self,
        src_path: &[usize],
        dst_parent_path: &[usize],
        insert_idx: usize,
    ) -> bool {
        let Some((&s_idx, s_parent)) = src_path.split_last() else {
            return false;
        };
        if dst_parent_path.starts_with(src_path) {
            return false;
        }

        if s_parent == dst_parent_path {
            return self.move_within_parent(s_parent, s_idx, insert_idx);
        }

        let old_key_path = self.key_path_for_index_path(src_path);
        let dst_parent_key_path = self.key_path_for_index_path(dst_parent_path);

        let mut adj_dst_parent = dst_parent_path.to_vec();
        if adj_dst_parent.len() > s_parent.len()
            && adj_dst_parent[..s_parent.len()] == *s_parent
            && adj_dst_parent[s_parent.len()] > s_idx
        {
            adj_dst_parent[s_parent.len()] -= 1;
        }

        let Some(src_map) = self.map_at_parent_mut(s_parent) else {
            return false;
        };
        let Some((key, node)) = src_map.shift_remove_index(s_idx) else {
            return false;
        };

        let Some(dst_map) = self.map_at_parent_mut(&adj_dst_parent) else {
            if let Some(src_map) = self.map_at_parent_mut(s_parent) {
                src_map.shift_insert(s_idx, key, node);
            }
            return false;
        };

        if dst_map.contains_key(&key) {
            if let Some(src_map) = self.map_at_parent_mut(s_parent) {
                src_map.shift_insert(s_idx, key, node);
            }
            return false;
        }

        let pos = insert_idx.min(dst_map.len());
        dst_map.shift_insert(pos, key.clone(), node);

        if let (Some(old_prefix), Some(mut new_prefix)) = (old_key_path, dst_parent_key_path) {
            new_prefix.push(key);
            self.rewrite_expanded_paths_prefix(&old_prefix, &new_prefix);
        }

        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
        true
    }

    fn move_within_parent(&mut self, parent: &[usize], s_idx: usize, insert_idx: usize) -> bool {
        let Some(map) = self.map_at_parent_mut(parent) else {
            return false;
        };
        if s_idx >= map.len() {
            return false;
        }
        let target = if insert_idx == usize::MAX {
            map.len() - 1
        } else if insert_idx > s_idx {
            (insert_idx - 1).min(map.len() - 1)
        } else {
            insert_idx.min(map.len() - 1)
        };
        if s_idx == target {
            return false;
        }
        map.move_index(s_idx, target);
        self.has_unsaved_changes = true;
        self.rebuild_flat_rows();
        true
    }

    fn rewrite_expanded_paths_prefix(
        &mut self,
        old_prefix: &[KeyBinding],
        new_prefix: &[KeyBinding],
    ) {
        let mut updated = Vec::new();
        self.expanded_paths.retain(|p| {
            if p.starts_with(old_prefix) {
                let mut np = new_prefix.to_vec();
                np.extend_from_slice(&p[old_prefix.len()..]);
                updated.push(np);
                false
            } else {
                true
            }
        });
        self.expanded_paths.extend(updated);
    }

    #[cfg(test)]
    pub fn drag_drop_to_row(&mut self, src_idx: i32, target_idx: i32) -> bool {
        let Some(src_path) = self.path_for_row(src_idx) else {
            self.drag_src_idx = None;
            return false;
        };
        let Some(dst_path) = self.path_for_row(target_idx) else {
            self.drag_src_idx = None;
            return false;
        };
        if dst_path.starts_with(&src_path) {
            self.drag_src_idx = None;
            return false;
        }
        let Some((&s_idx, s_parent)) = src_path.split_last() else {
            self.drag_src_idx = None;
            return false;
        };
        let Some((&d_idx, d_parent)) = dst_path.split_last() else {
            self.drag_src_idx = None;
            return false;
        };
        if s_parent != d_parent || s_idx == d_idx {
            self.drag_src_idx = None;
            return false;
        }
        let mut moved = false;
        if let Some(map) = self.map_at_parent_mut(s_parent)
            && s_idx < map.len()
            && d_idx < map.len()
        {
            map.move_index(s_idx, d_idx);
            self.has_unsaved_changes = true;
            self.rebuild_flat_rows();
            moved = true;
        }
        self.drag_src_idx = None;
        moved
    }
}

#[allow(clippy::too_many_arguments)]
fn push_action_row(
    key_str: String,
    action: &config::model::ActionNode,
    path: Vec<usize>,
    indent: i32,
    parent_visible: bool,
    query: &str,
    has_dup: bool,
    out_rows: &mut Vec<FlatChordRow>,
    out_entries: &mut Vec<NodeEntry>,
) -> bool {
    let matches = query.is_empty()
        || key_str.to_ascii_lowercase().contains(query)
        || action.label.to_ascii_lowercase().contains(query)
        || action.command.to_ascii_lowercase().contains(query);
    let visible = parent_visible && (query.is_empty() || matches);
    out_rows.push(FlatChordRow {
        key: key_str,
        label: action.label.clone(),
        action_type: infer_action_type(&action.command).to_string(),
        command: action.command.clone(),
        icon_path: None,
        is_group: false,
        expanded: false,
        visible,
        indent,
        focus_app: action.options.focus,
        has_duplicate_key: has_dup,
        matches_filter: matches,
        repeat_mode: action.options.repeatable,
        input: action.has_input(),
        ask: action.options.ask,
        is_terminal: action.options.terminal,
        volume_step: infer_volume_step(&action.command),
        is_group_footer: false,
        footer_group_idx: -1,
        child_count: 0,
    });
    out_entries.push(NodeEntry {
        path,
        is_group_footer: false,
        footer_group_idx: -1,
    });
    matches
}

#[allow(clippy::too_many_arguments)]
fn push_group_footer(
    path: Vec<usize>,
    indent: i32,
    visible: bool,
    matches: bool,
    group_row_idx: i32,
    out_rows: &mut Vec<FlatChordRow>,
    out_entries: &mut Vec<NodeEntry>,
) {
    out_rows.push(FlatChordRow {
        key: String::new(),
        label: String::new(),
        action_type: String::new(),
        command: String::new(),
        icon_path: None,
        is_group: false,
        expanded: false,
        visible,
        indent,
        focus_app: false,
        has_duplicate_key: false,
        matches_filter: matches,
        repeat_mode: false,
        input: false,
        ask: false,
        is_terminal: false,
        volume_step: String::new(),
        is_group_footer: true,
        footer_group_idx: group_row_idx,
        child_count: 0,
    });
    out_entries.push(NodeEntry {
        path,
        is_group_footer: true,
        footer_group_idx: group_row_idx,
    });
}

#[allow(clippy::too_many_arguments)]
fn flatten_map(
    map: &IndexMap<KeyBinding, ChordNode>,
    parent_path: &[usize],
    parent_key_path: &[KeyBinding],
    indent: i32,
    parent_visible: bool,
    query: &str,
    expanded_paths: &HashSet<Vec<KeyBinding>>,
    out_rows: &mut Vec<FlatChordRow>,
    out_entries: &mut Vec<NodeEntry>,
    total_dups: &mut i32,
) -> bool {
    let mut key_counts: HashMap<&KeyBinding, usize> = HashMap::with_capacity(map.len());
    for k in map.keys() {
        *key_counts.entry(k).or_insert(0) += 1;
    }

    let mut any_match = false;
    for (idx, (key, node)) in map.iter().enumerate() {
        let mut path = parent_path.to_vec();
        path.push(idx);
        let mut key_path = parent_key_path.to_vec();
        key_path.push(key.clone());
        let key_str = key.to_string();
        let has_dup = key_counts.get(key).copied().unwrap_or(0) > 1;
        if has_dup {
            *total_dups += 1;
        }

        match node {
            ChordNode::Action(action) => {
                if push_action_row(
                    key_str,
                    action,
                    path,
                    indent,
                    parent_visible,
                    query,
                    has_dup,
                    out_rows,
                    out_entries,
                ) {
                    any_match = true;
                }
            }
            ChordNode::Group(group) => {
                let expanded = if query.is_empty() {
                    expanded_paths.contains(&key_path)
                } else {
                    true
                };
                let self_matches = query.is_empty()
                    || key_str.to_ascii_lowercase().contains(query)
                    || group.label.to_ascii_lowercase().contains(query);
                let group_row_idx = out_rows.len();

                out_rows.push(FlatChordRow {
                    key: key_str,
                    label: group.label.clone(),
                    action_type: "Group".to_string(),
                    command: String::new(),
                    icon_path: None,
                    is_group: true,
                    expanded,
                    visible: parent_visible && (query.is_empty() || self_matches),
                    indent,
                    focus_app: false,
                    has_duplicate_key: has_dup,
                    matches_filter: self_matches,
                    repeat_mode: false,
                    input: false,
                    ask: false,
                    is_terminal: false,
                    volume_step: String::new(),
                    is_group_footer: false,
                    footer_group_idx: -1,
                    child_count: group.children.len() as i32,
                });
                out_entries.push(NodeEntry {
                    path: path.clone(),
                    is_group_footer: false,
                    footer_group_idx: -1,
                });

                let child_matched = flatten_map(
                    &group.children,
                    &path,
                    &key_path,
                    indent + 1,
                    parent_visible && expanded,
                    query,
                    expanded_paths,
                    out_rows,
                    out_entries,
                    total_dups,
                );

                let matches = self_matches || child_matched;
                if matches {
                    any_match = true;
                }
                let visible = parent_visible && (query.is_empty() || matches);
                out_rows[group_row_idx].matches_filter = matches;
                out_rows[group_row_idx].visible = visible;

                push_group_footer(
                    path,
                    indent + 1,
                    visible && expanded,
                    matches,
                    group_row_idx as i32,
                    out_rows,
                    out_entries,
                );
            }
        }
    }
    any_match
}
