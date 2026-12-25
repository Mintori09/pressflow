use super::*;

fn setup_file(content: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.toml");
    fs::write(&path, content).expect("write initial");
    (dir, path)
}

fn setup_manager(content: &str) -> (tempfile::TempDir, PathBuf, ConfigManager) {
    let (dir, path) = setup_file(content);
    let manager = ConfigManager::new(path.to_str().unwrap()).expect("initial config should load");
    (dir, path, manager)
}

fn assert_fallback(manager: &ConfigManager) {
    assert!(matches!(
        manager.health(),
        ConfigHealth::Invalid {
            using_fallback: true,
            ..
        }
    ));
}

#[test]
fn test_reload_updates_values() {
    let (_dir, path, manager) = setup_manager(
        "[appearance]\ncolumns = 4\nwindow_opacity = 0.85\n[behavior]\ncheatsheet_delay_ms = 1000\n",
    );
    assert_eq!(manager.get().appearance.columns, 4);
    assert!((manager.get().appearance.window_opacity - 0.85).abs() < f32::EPSILON);
    assert_eq!(manager.get().behavior.cheatsheet_delay_ms, 1000);

    fs::write(
        &path,
        "[appearance]\ncolumns = 2\nwindow_opacity = 0.5\n[behavior]\ncheatsheet_delay_ms = 250\n",
    )
    .expect("write updated");

    manager
        .reload()
        .expect("valid updated config should reload");
    assert_eq!(manager.get().appearance.columns, 2);
    assert!((manager.get().appearance.window_opacity - 0.5).abs() < f32::EPSILON);
    assert_eq!(manager.get().behavior.cheatsheet_delay_ms, 250);
}

#[test]
fn test_invalid_config_rejected() {
    let (_dir, path, manager) = setup_manager("[appearance]\ncolumns = 3\nwindow_opacity = 0.9\n");
    assert_eq!(manager.get().appearance.columns, 3);

    for bad in [
        "not valid toml = [",
        "[appearance]\ncolumns = 0\nwindow_opacity = 2.5\n",
    ] {
        fs::write(&path, bad).expect("write invalid");
        assert!(manager.reload().is_err());
        assert_eq!(manager.get().appearance.columns, 3);
        assert!((manager.get().appearance.window_opacity - 0.9).abs() < f32::EPSILON);
    }
}

fn setup_fallback(content: &str) -> (tempfile::TempDir, PathBuf, ConfigManager) {
    let (dir, path) = setup_file(content);
    let manager = ConfigManager::new_or_fallback(path.to_str().unwrap());
    assert_fallback(&manager);
    (dir, path, manager)
}

#[test]
fn test_new_or_fallback_and_write_lock() {
    let (_dir, _path, manager) = setup_fallback("invalid = [\n");
    if let ConfigHealth::Invalid { error, .. } = manager.health() {
        assert!(matches!(
            error.as_ref(),
            ConfigError::Toml {
                line: Some(1),
                col: Some(_),
                ..
            }
        ));
    }
    assert!(matches!(
        manager.save(&Config::default(), false),
        Err(ConfigError::WriteLocked)
    ));
}

#[test]
fn test_save_conflict_and_force() {
    let (_dir, path, manager) = setup_manager("[appearance]\ncolumns = 4\n");

    fs::write(&path, "[appearance]\ncolumns = 5\n").expect("write external edit");

    let mut updated = (*manager.get()).as_ref().clone();
    updated.appearance.columns = 2;

    assert!(matches!(
        manager.save(&updated, false),
        Err(ConfigError::Conflict)
    ));

    manager
        .save(&updated, true)
        .expect("forced save should succeed");
    assert_eq!(manager.get().appearance.columns, 2);

    updated.appearance.columns = 3;
    manager
        .save(&updated, false)
        .expect("subsequent save should succeed");
    assert_eq!(manager.get().appearance.columns, 3);
}

#[test]
fn test_backup_and_reset_clears_fallback() {
    let (_dir, path, manager) = setup_fallback("broken = [");
    manager
        .backup_and_reset()
        .expect("backup_and_reset should succeed");
    assert!(matches!(manager.health(), ConfigHealth::Valid));
    assert!(Path::new(&format!("{}.bak", path.display())).exists());
}

#[test]
fn test_watcher_atomic_rename_and_health_callback() {
    let (dir, path, manager) = setup_manager("[appearance]\ncolumns = 4\n");
    let manager = Arc::new(manager);

    let (tx, rx) = channel();
    manager.set_on_health_change(Arc::new(move |health| {
        let _ = tx.send(health);
    }));

    ConfigManager::watch_for_changes(manager.clone()).expect("watcher should start");

    let tmp_path = dir.path().join(".config.toml.swp_tmp");
    fs::write(&tmp_path, "[appearance]\ncolumns = 6\n").expect("write tmp");
    fs::rename(&tmp_path, &path).expect("atomic rename");

    let health = rx
        .recv_timeout(Duration::from_secs(3))
        .expect("watcher should fire health callback");
    assert!(matches!(health, ConfigHealth::Valid));
    assert_eq!(manager.get().appearance.columns, 6);
}

#[test]
fn test_reload_failure_preserves_fallback_write_lock() {
    let (_dir, path, manager) = setup_fallback("invalid = [unclosed");
    fs::write(&path, "still_invalid = [unclosed").expect("write still invalid");
    let err = manager.reload().expect_err("reload should fail");
    assert!(matches!(
        err.as_ref(),
        ConfigError::Toml { line: Some(_), .. }
    ));
    assert_fallback(&manager);
    assert!(matches!(
        manager.save(&Config::default(), false),
        Err(ConfigError::WriteLocked)
    ));
}

#[test]
fn test_save_rejects_invalid_config() {
    let initial_toml = "[appearance]\ncolumns = 4\n";
    let (_dir, path, manager) = setup_manager(initial_toml);

    let mut invalid_cfg = Config::default();
    invalid_cfg.appearance.columns = 0;

    assert!(matches!(
        manager.save(&invalid_cfg, false),
        Err(ConfigError::Validation(_))
    ));
    assert_eq!(fs::read_to_string(&path).expect("read file"), initial_toml);
    assert_eq!(manager.get().appearance.columns, 4);
}

#[test]
fn test_watch_creates_missing_parent_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let config_path = dir.path().join("nested").join("sub").join("config.toml");
    let manager = Arc::new(ConfigManager::new_or_fallback(
        config_path.to_str().unwrap(),
    ));

    ConfigManager::watch_for_changes(manager).expect("watch_for_changes should succeed");
    assert!(config_path.parent().unwrap().exists());
}

#[test]
fn test_reload_recovers_from_invalid_to_valid() {
    let (_dir, path, manager) = setup_manager("[appearance]\ncolumns = 4\n");
    assert!(matches!(manager.health(), ConfigHealth::Valid));

    fs::write(&path, "broken = [unclosed").expect("write invalid");
    assert!(manager.reload().is_err());
    assert!(matches!(manager.health(), ConfigHealth::Invalid { .. }));
    assert_eq!(manager.get().appearance.columns, 4);

    fs::write(&path, "[appearance]\ncolumns = 5\n").expect("write valid");
    manager.reload().expect("valid config should recover");
    assert!(matches!(manager.health(), ConfigHealth::Valid));
    assert_eq!(manager.get().appearance.columns, 5);
}
