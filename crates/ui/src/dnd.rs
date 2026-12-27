use crate::bridge::FlatChordRow;

pub const LAYOUT_PADDING_TOP: f32 = 8.0;
pub const ROW_HEIGHT: f32 = 34.0;
pub const FOOTER_HEIGHT: f32 = 28.0;
pub const INDENT_STEP: f32 = 20.0;
pub const MAX_VISUAL_INDENT: i32 = 3;
pub const ZONE_BEFORE_RATIO: f32 = 0.28;
pub const ZONE_AFTER_RATIO: f32 = 0.72;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropZone {
    Before,
    Into,
    After,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropTarget {
    pub target_idx: usize,
    pub zone: DropZone,
    pub target_indent: i32,
    pub indicator_y: f32,
    pub indicator_x: f32,
    pub drop_into_idx: i32,
}

impl DropTarget {
    fn new(target_idx: usize, zone: DropZone, target_indent: i32, indicator_y: f32) -> Self {
        Self {
            target_idx,
            zone,
            target_indent,
            indicator_y,
            indicator_x: indicator_x_for_indent(target_indent),
            drop_into_idx: if zone == DropZone::Into {
                target_idx as i32
            } else {
                -1
            },
        }
    }
}

pub fn subtree_range(rows: &[FlatChordRow], src_idx: usize) -> (usize, usize) {
    if src_idx >= rows.len() || rows[src_idx].is_group_footer {
        return (src_idx, src_idx);
    }
    if !rows[src_idx].is_group {
        return (src_idx, src_idx + 1);
    }

    let base_indent = rows[src_idx].indent;
    let mut end = src_idx + 1;
    while end < rows.len() {
        let row = &rows[end];
        if row.indent > base_indent
            || (row.is_group_footer && row.footer_group_idx == src_idx as i32)
        {
            end += 1;
        } else {
            break;
        }
    }
    (src_idx, end)
}

fn indicator_x_for_indent(indent: i32) -> f32 {
    LAYOUT_PADDING_TOP + (indent.clamp(0, MAX_VISUAL_INDENT) as f32) * INDENT_STEP
}

fn outdent_by_pointer_x(base_indent: i32, pointer_x: f32) -> i32 {
    let mut indent = base_indent.clamp(0, MAX_VISUAL_INDENT);
    while indent > 0 {
        let boundary_x = LAYOUT_PADDING_TOP + (indent as f32) * INDENT_STEP;
        if pointer_x < boundary_x {
            indent -= 1;
        } else {
            break;
        }
    }
    indent
}

pub fn compute_drop_target(
    rows: &[FlatChordRow],
    src_idx: usize,
    pointer_x: f32,
    pointer_y: f32,
) -> Option<DropTarget> {
    let (src_start, src_end) = subtree_range(rows, src_idx);
    if src_start == src_end {
        return None;
    }

    let mut visible_rects: Vec<(usize, f32, f32)> = Vec::new();
    let mut y = LAYOUT_PADDING_TOP;
    for (idx, row) in rows.iter().enumerate() {
        if row.visible && row.matches_filter {
            let h = if row.is_group_footer {
                FOOTER_HEIGHT
            } else {
                ROW_HEIGHT
            };
            visible_rects.push((idx, y, h));
            y += h;
        }
    }

    if visible_rects.is_empty() {
        return None;
    }

    let in_src = |idx: usize| (src_start..src_end).contains(&idx);

    let &(first_idx, first_y, _) = visible_rects.first()?;
    if pointer_y < first_y {
        if in_src(first_idx) {
            return None;
        }
        return Some(DropTarget::new(
            first_idx,
            DropZone::Before,
            rows[first_idx].indent,
            first_y,
        ));
    }

    let &(last_idx, last_y, last_h) = visible_rects.last()?;
    let last_bottom = last_y + last_h;
    if pointer_y >= last_bottom {
        if in_src(last_idx) {
            return None;
        }
        let target_indent = outdent_by_pointer_x(rows[last_idx].indent, pointer_x);
        return Some(DropTarget::new(
            last_idx,
            DropZone::After,
            target_indent,
            last_bottom,
        ));
    }

    let (hit_pos, &(hit_idx, y_top, height)) = visible_rects
        .iter()
        .enumerate()
        .find(|&(_, &(_, top, h))| pointer_y >= top && pointer_y < top + h)?;

    if in_src(hit_idx) {
        return None;
    }

    let row = &rows[hit_idx];
    let rel = (pointer_y - y_top) / height;

    if row.is_group_footer {
        let target_indent = outdent_by_pointer_x(row.indent, pointer_x);
        return Some(DropTarget::new(
            hit_idx,
            DropZone::After,
            target_indent,
            y_top + height,
        ));
    }

    if row.is_group {
        if rel < ZONE_BEFORE_RATIO {
            return Some(DropTarget::new(
                hit_idx,
                DropZone::Before,
                row.indent,
                y_top,
            ));
        } else if rel <= ZONE_AFTER_RATIO {
            let target_indent = (row.indent + 1).min(MAX_VISUAL_INDENT);
            return Some(DropTarget::new(
                hit_idx,
                DropZone::Into,
                target_indent,
                -1.0,
            ));
        } else {
            return Some(DropTarget::new(
                hit_idx,
                DropZone::After,
                row.indent,
                y_top + height,
            ));
        }
    }

    // Regular action row
    if rel < 0.5 {
        Some(DropTarget::new(
            hit_idx,
            DropZone::Before,
            row.indent,
            y_top,
        ))
    } else {
        let next_visible_indent = visible_rects
            .get(hit_pos + 1)
            .map(|&(next_idx, _, _)| rows[next_idx].indent);

        let allow_outdent = next_visible_indent.is_none_or(|ni| ni < row.indent);
        let target_indent = if allow_outdent {
            outdent_by_pointer_x(row.indent, pointer_x)
        } else {
            row.indent
        };
        Some(DropTarget::new(
            hit_idx,
            DropZone::After,
            target_indent,
            y_top + height,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_action(indent: i32, visible: bool) -> FlatChordRow {
        FlatChordRow {
            indent,
            visible,
            matches_filter: true,
            ..Default::default()
        }
    }

    fn make_group(indent: i32, visible: bool, expanded: bool) -> FlatChordRow {
        FlatChordRow {
            is_group: true,
            expanded,
            indent,
            visible,
            matches_filter: true,
            ..Default::default()
        }
    }

    fn make_footer(indent: i32, group_idx: i32, visible: bool) -> FlatChordRow {
        FlatChordRow {
            is_group_footer: true,
            footer_group_idx: group_idx,
            indent,
            visible,
            matches_filter: true,
            ..Default::default()
        }
    }

    #[test]
    fn subtree_range_covers_action_expanded_collapsed_and_nested_groups() {
        let rows = vec![
            make_action(0, true),       // 0: action
            make_group(0, true, true),  // 1: outer group
            make_group(1, true, false), // 2: inner collapsed group
            make_action(2, false),      // 3: hidden child of inner group
            make_footer(1, 2, false),   // 4: inner footer
            make_action(1, true),       // 5: child of outer group
            make_footer(0, 1, true),    // 6: outer footer
            make_action(0, true),       // 7: trailing action
        ];

        assert_eq!(subtree_range(&rows, 0), (0, 1));
        assert_eq!(subtree_range(&rows, 1), (1, 7));
        assert_eq!(subtree_range(&rows, 2), (2, 5));
        assert_eq!(subtree_range(&rows, 6), (6, 6));
        assert_eq!(subtree_range(&rows, 99), (99, 99));
    }

    #[test]
    fn compute_drop_target_three_zones_on_group() {
        let rows = vec![
            make_action(0, true),      // 0: y = 8..42
            make_group(0, true, true), // 1: y = 42..76
            make_footer(0, 1, true),   // 2: y = 76..104
        ];

        // Before (< 0.28 of 34 = 9.52 -> 42 + 4 = 46)
        let before = compute_drop_target(&rows, 0, 20.0, 46.0).unwrap();
        assert_eq!(before.target_idx, 1);
        assert_eq!(before.zone, DropZone::Before);
        assert_eq!(before.indicator_y, 42.0);
        assert_eq!(before.drop_into_idx, -1);

        // Into (0.28..=0.72 -> 42 + 17 = 59)
        let into = compute_drop_target(&rows, 0, 20.0, 59.0).unwrap();
        assert_eq!(into.target_idx, 1);
        assert_eq!(into.zone, DropZone::Into);
        assert_eq!(into.indicator_y, -1.0);
        assert_eq!(into.drop_into_idx, 1);
        assert_eq!(into.target_indent, 1);

        // After (> 0.72 -> 42 + 30 = 72)
        let after = compute_drop_target(&rows, 0, 20.0, 72.0).unwrap();
        assert_eq!(after.target_idx, 1);
        assert_eq!(after.zone, DropZone::After);
        assert_eq!(after.indicator_y, 76.0);
        assert_eq!(after.drop_into_idx, -1);
    }

    #[test]
    fn compute_drop_target_rejects_self_and_descendant() {
        let rows = vec![
            make_group(0, true, true), // 0: y = 8..42
            make_action(1, true),      // 1: y = 42..76
            make_footer(0, 0, true),   // 2: y = 76..104
            make_action(0, true),      // 3: y = 104..138
        ];

        assert_eq!(compute_drop_target(&rows, 0, 20.0, 20.0), None);
        assert_eq!(compute_drop_target(&rows, 0, 20.0, 55.0), None);
        assert_eq!(compute_drop_target(&rows, 0, 20.0, 85.0), None);
        assert!(compute_drop_target(&rows, 0, 20.0, 120.0).is_some());
    }

    #[test]
    fn compute_drop_target_outdent_by_pointer_x_and_boundaries() {
        let rows = vec![
            make_action(0, true),      // 0: y = 8..42
            make_group(0, true, true), // 1: y = 42..76
            make_action(1, true),      // 2: y = 76..110
            make_footer(1, 1, true),   // 3: y = 110..138
        ];

        // Footer outdent when pointer_x < 8 + 20 = 28
        let footer_outdent = compute_drop_target(&rows, 0, 12.0, 120.0).unwrap();
        assert_eq!(footer_outdent.target_idx, 3);
        assert_eq!(footer_outdent.zone, DropZone::After);
        assert_eq!(footer_outdent.target_indent, 0);
        assert_eq!(footer_outdent.indicator_x, 8.0);

        // Top boundary (< 8.0)
        let top = compute_drop_target(&rows, 2, 20.0, 2.0).unwrap();
        assert_eq!(top.target_idx, 0);
        assert_eq!(top.zone, DropZone::Before);
        assert_eq!(top.indicator_y, 8.0);

        // Bottom boundary (>= 138.0)
        let bottom = compute_drop_target(&rows, 0, 10.0, 200.0).unwrap();
        assert_eq!(bottom.target_idx, 3);
        assert_eq!(bottom.zone, DropZone::After);
        assert_eq!(bottom.indicator_y, 138.0);
        assert_eq!(bottom.target_indent, 0);

        // Empty list
        assert_eq!(compute_drop_target(&[], 0, 10.0, 10.0), None);
    }
}
