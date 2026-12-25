use super::*;

fn empty_state() -> SettingsState {
    let mut config = Config::default();
    config.keys.clear();
    SettingsState::from_config(&config, ConfigHealth::Valid, vec![])
}

    #[test]
    fn test_settings_state_hydrates_appearance_behavior_and_keys() {
        let config = Config::default();
        let state = SettingsState::from_config(&config, ConfigHealth::Valid, vec!["warn1".into()]);
        assert!(!state.config_invalid);
        assert_eq!(state.validation_warnings, vec!["warn1"]);
        assert_eq!(state.flat_rows.len(), config.keys.len());
    }

    #[test]
    fn test_save_detects_external_conflict_and_force_overwrites() {
        struct TempFileGuard(std::path::PathBuf);
        impl Drop for TempFileGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!(
            "pressflow-conflict-test-{}-{:?}.toml",
            std::process::id(),
            std::thread::current().id()
        ));
        let _guard = TempFileGuard(path.clone());
        let path_str = path.to_string_lossy().into_owned();
        let initial = Config::default();
        std::fs::write(&path, toml::to_string_pretty(&initial).unwrap()).unwrap();

        let manager = config::watcher::ConfigManager::new(&path_str).expect("load manager");
        let mut modified_external = initial.clone();
        modified_external.appearance.columns = 6;
        std::fs::write(&path, toml::to_string_pretty(&modified_external).unwrap()).unwrap();

        let mut local = initial;
        local.appearance.columns = 5;
        let err = manager.save(&local, false).unwrap_err();
        assert!(matches!(err, config::error::ConfigError::Conflict));

        manager.save(&local, true).expect("force overwrite");
        let reloaded = manager.get();
        assert_eq!(reloaded.appearance.columns, 5);
    }

    #[test]
    fn test_chord_tree_crud_operations() {
        let mut state = empty_state();
        assert_eq!(state.flat_rows.len(), 0);

        state.add_action();
        assert_eq!(state.flat_rows.len(), 1);
        state.update_label(0, "Terminal");
        state.update_command(0, "volume:+10%");
        assert_eq!(state.flat_rows[0].volume_step, "10");
        assert!(state.update_key(0, "t").is_ok());
        assert_eq!(state.flat_rows[0].label, "Terminal");
        assert_eq!(state.flat_rows[0].key, "t");

        state.add_action();
        assert!(state.update_key(1, "t").is_err());
        assert_eq!(state.config.keys.len(), 2);

        state.apply_desktop_app(0, "Foot", "foot", true);
        assert_eq!(state.flat_rows[0].label, "Foot");
        assert_eq!(state.flat_rows[0].command, "app:foot");
        assert!(state.flat_rows[0].is_terminal);

        state.apply_desktop_app(0, "Firefox", "firefox", false);
        assert!(!state.flat_rows[0].is_terminal);

        state.toggle_focus_app(0);
        state.toggle_repeat_mode(0);
        state.toggle_ask(0);
        state.toggle_terminal(0);
        state.toggle_input(0);
        assert!(state.flat_rows[0].focus_app);
        assert!(state.flat_rows[0].repeat_mode);
        assert!(state.flat_rows[0].ask);
        assert!(state.flat_rows[0].is_terminal);
        assert!(state.flat_rows[0].input);

        state.add_group();
        let group_idx = state.flat_rows.iter().position(|r| r.is_group).unwrap() as i32;
        state.add_child_action(group_idx);
        assert!(state.node_with_key_for_row(group_idx + 1).is_some());
        assert!(state.flat_rows.len() >= 4);

        state.duplicate_node(0);
        assert_eq!(state.config.keys.len(), 4);

        state.delete_node(0);
        assert_eq!(state.config.keys.len(), 3);
    }

    #[test]
    fn test_tree_filter_sort_duplicates_and_drag_drop_cycle_guard() {
        let mut state = empty_state();

        state.add_action();
        assert!(state.update_key(0, "z").is_ok());
        state.update_label(0, "Zebra");

        state.add_action();
        assert!(state.update_key(1, "a").is_ok());
        state.update_label(1, "Alpha");

        state.sort_tree("key");
        assert_eq!(state.flat_rows[0].key, "a");
        assert_eq!(state.flat_rows[1].key, "z");

        state.filter_nodes("zebra");
        assert!(!state.flat_rows[0].visible);
        assert!(state.flat_rows[1].visible);
        state.filter_nodes("");

        state.add_group();
        let g_idx = state.flat_rows.iter().position(|r| r.is_group).unwrap() as i32;
        state.add_child_action(g_idx);
        let child_idx = g_idx + 1;
        let len_before = state.flat_rows.len();
        // Dropping a group onto its own descendant must be rejected safely.
        assert!(!state.drag_drop_to_row(g_idx, child_idx));
        assert_eq!(state.flat_rows.len(), len_before);
        assert!(state.flat_rows[g_idx as usize].is_group);
    }

    #[test]
    fn test_drag_group_into_following_sibling_preserves_expanded_paths() {
        let mut state = empty_state();

        // Create Group A (key "a") and Group B (key "b"), both expanded.
        state.add_group();
        assert!(state.update_key(0, "a").is_ok());
        state.add_group();
        let b_idx = state
            .flat_rows
            .iter()
            .position(|r| r.is_group && r.key != "a")
            .unwrap() as i32;
        assert!(state.update_key(b_idx, "b").is_ok());

        // Collapse Group B so Group A's footer and Group B's row positions are simple.
        let b_row = state
            .flat_rows
            .iter()
            .position(|r| r.is_group && r.key == "b")
            .unwrap() as i32;
        state.toggle_expand(b_row);

        // Compute y in the middle of Group B row to trigger DropPlacement::IntoGroup.
        let y_mid_b = SettingsState::TOP_PAD
            + SettingsState::ROW_H
            + SettingsState::FOOTER_H
            + SettingsState::ROW_H / 2.0;
        let moved = state.drag_drop_at(0, b_row, y_mid_b);
        assert!(moved);

        let key_a = KeyBinding::parse("a").unwrap();
        let key_b = KeyBinding::parse("b").unwrap();
        assert!(
            state.expanded_paths.contains(&vec![key_b, key_a.clone()]),
            "expected expanded_paths to contain [b, a], got {:?}",
            state.expanded_paths
        );
        assert!(!state.expanded_paths.contains(&vec![key_a]));
    }

    #[test]
    fn test_key_path_for_index_path_rejects_action_before_end() {
        let mut state = empty_state();
        state.add_action();
        assert!(state.key_path_for_index_path(&[0]).is_some());
        assert!(state.key_path_for_index_path(&[0, 0]).is_none());
    }

    #[test]
    fn test_update_key_and_set_type_same_value_are_noops() {
        let mut state = empty_state();
        state.add_action();
        assert!(state.update_key(0, "k").is_ok());
        state.update_command(0, "echo hi");
        state.has_unsaved_changes = false;

        assert!(state.update_key(0, "k").is_ok());
        assert!(!state.has_unsaved_changes);

        state.set_type(0, "Command");
        assert!(!state.has_unsaved_changes);
    }

    #[test]
    fn test_move_node_to_parent_rejects_duplicate_key_and_preserves_state() {
        let mut config = Config::default();
        config.keys.clear();
        let ka = KeyBinding::parse("a").unwrap();
        let kb = KeyBinding::parse("b").unwrap();
        let kx = KeyBinding::parse("x").unwrap();

        let make_action = |label: &str| {
            ChordNode::Action(ActionNode {
                command: format!("echo {label}"),
                label: label.to_string(),
                options: ActionOptions::default(),
            })
        };

        let mut group_a = indexmap::IndexMap::new();
        group_a.insert(kx.clone(), make_action("FromA"));
        let mut group_b = indexmap::IndexMap::new();
        group_b.insert(kx.clone(), make_action("InB"));

        config.keys.insert(
            ka.clone(),
            ChordNode::Group(config::model::GroupNode {
                label: "GroupA".to_string(),
                children: group_a,
            }),
        );
        config.keys.insert(
            kb.clone(),
            ChordNode::Group(config::model::GroupNode {
                label: "GroupB".to_string(),
                children: group_b,
            }),
        );

        let mut state = SettingsState::from_config(&config, ConfigHealth::Valid, vec![]);
        let expanded_before = state.expanded_paths.clone();

        let src_row = state
            .flat_rows
            .iter()
            .position(|r| !r.is_group && r.label == "FromA")
            .unwrap() as i32;
        let b_row = state
            .flat_rows
            .iter()
            .position(|r| r.is_group && r.key == "b")
            .unwrap() as i32;

        let b_row_top: f32 = SettingsState::TOP_PAD
            + state.flat_rows[..b_row as usize]
                .iter()
                .filter(|r| r.visible && r.matches_filter)
                .map(|r| {
                    if r.is_group_footer {
                        SettingsState::FOOTER_H
                    } else {
                        SettingsState::ROW_H
                    }
                })
                .sum::<f32>();
        let y_mid_b = b_row_top + SettingsState::ROW_H / 2.0;
        let moved = state.drag_drop_at(src_row, b_row, y_mid_b);
        assert!(!moved, "duplicate key in destination group must fail");
        assert_eq!(state.expanded_paths, expanded_before);

        match state.config.keys.get(&ka) {
            Some(ChordNode::Group(g)) => assert!(g.children.contains_key(&kx)),
            _ => panic!("expected GroupA"),
        }
        match state.config.keys.get(&kb) {
            Some(ChordNode::Group(g)) => match g.children.get(&kx) {
                Some(ChordNode::Action(a)) => assert_eq!(a.label, "InB"),
                _ => panic!("expected InB action"),
            },
            _ => panic!("expected GroupB"),
        }
    }
