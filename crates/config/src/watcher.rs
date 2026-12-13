use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::channel,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use arc_swap::{ArcSwap, Guard};
use notify::{Config as NotifyConfig, RecommendedWatcher, RecursiveMode, Watcher};

use crate::{
    error::ConfigError,
    model::Config,
    validate::{Diagnostic, validate},
};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(200);

pub type HealthCallback = Arc<dyn Fn(ConfigHealth) + Send + Sync>;

#[derive(Debug, Clone)]
pub enum ConfigHealth {
    Valid,
    ValidWithWarnings(Vec<Diagnostic>),
    Invalid {
        error: Arc<ConfigError>,
        using_fallback: bool,
    },
}

pub struct ConfigManager {
    config: ArcSwap<Config>,
    path: String,
    health: Mutex<ConfigHealth>,
    last_hash: Mutex<Option<u64>>,
    on_health_change: Mutex<Option<HealthCallback>>,
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn health_from_warnings(warnings: Vec<Diagnostic>) -> ConfigHealth {
    if warnings.is_empty() {
        ConfigHealth::Valid
    } else {
        ConfigHealth::ValidWithWarnings(warnings)
    }
}

impl ConfigManager {
    fn from_parts(
        path: &str,
        config: Config,
        health: ConfigHealth,
        last_hash: Option<u64>,
    ) -> Self {
        Self {
            config: ArcSwap::from_pointee(config),
            path: path.into(),
            health: Mutex::new(health),
            last_hash: Mutex::new(last_hash),
            on_health_change: Mutex::new(None),
        }
    }

    pub fn new(path: &str) -> Result<Self, ConfigError> {
        let (config, warnings, hash) = Self::load_from_file(path)?;
        Ok(Self::from_parts(
            path,
            config,
            health_from_warnings(warnings),
            Some(hash),
        ))
    }

    pub fn new_or_fallback(path: &str) -> Self {
        if !Path::new(path).exists() {
            return Self::from_parts(path, Config::default(), ConfigHealth::Valid, None);
        }

        Self::new(path).unwrap_or_else(|err| {
            Self::from_parts(
                path,
                Config::default(),
                ConfigHealth::Invalid {
                    error: Arc::new(err),
                    using_fallback: true,
                },
                None,
            )
        })
    }

    fn load_from_file(path: &str) -> Result<(Config, Vec<Diagnostic>, u64), ConfigError> {
        let content = fs::read_to_string(path)?;
        let hash = hash_bytes(content.as_bytes());
        let config: Config =
            toml::from_str(&content).map_err(|e| ConfigError::from_toml(e, &content))?;
        let report = validate(&config);
        if !report.errors.is_empty() {
            return Err(ConfigError::Validation(report.errors));
        }
        Ok((config, report.warnings, hash))
    }

    pub fn get(&self) -> Guard<Arc<Config>> {
        self.config.load()
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn health(&self) -> ConfigHealth {
        lock(&self.health).clone()
    }

    pub fn set_on_health_change(&self, cb: HealthCallback) {
        *lock(&self.on_health_change) = Some(cb);
    }

    fn set_health(&self, new_health: ConfigHealth) {
        *lock(&self.health) = new_health.clone();
        if let Some(cb) = lock(&self.on_health_change).as_ref().cloned() {
            cb(new_health);
        }
    }

    fn is_using_fallback(&self) -> bool {
        matches!(
            *lock(&self.health),
            ConfigHealth::Invalid {
                using_fallback: true,
                ..
            }
        )
    }

    fn apply_state(&self, config: Config, hash: u64, health: ConfigHealth) {
        self.config.store(Arc::new(config));
        *lock(&self.last_hash) = Some(hash);
        self.set_health(health);
    }

    pub fn reload(&self) -> Result<(), Arc<ConfigError>> {
        match Self::load_from_file(&self.path) {
            Ok((new_config, warnings, hash)) => {
                self.apply_state(new_config, hash, health_from_warnings(warnings));
                Ok(())
            }
            Err(err) => {
                let err_arc = Arc::new(err);
                self.set_health(ConfigHealth::Invalid {
                    error: err_arc.clone(),
                    using_fallback: self.is_using_fallback(),
                });
                Err(err_arc)
            }
        }
    }

    fn disk_matches_last_hash(&self) -> Option<bool> {
        let bytes = fs::read(&self.path).ok()?;
        Some(*lock(&self.last_hash) == Some(hash_bytes(&bytes)))
    }

    pub fn save(&self, new_config: &Config, force: bool) -> Result<(), ConfigError> {
        if self.is_using_fallback() {
            return Err(ConfigError::WriteLocked);
        }

        if !force && self.disk_matches_last_hash() == Some(false) {
            return Err(ConfigError::Conflict);
        }

        let report = validate(new_config);
        if !report.errors.is_empty() {
            return Err(ConfigError::Validation(report.errors));
        }

        self.write_and_apply(new_config.clone(), health_from_warnings(report.warnings))
    }

    pub fn backup_and_reset(&self) -> Result<(), ConfigError> {
        let path = Path::new(&self.path);
        if path.exists() {
            let mut backup_path = PathBuf::from(format!("{}.bak", self.path));
            if backup_path.exists() {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                backup_path = PathBuf::from(format!("{}.{ts}.bak", self.path));
            }
            fs::copy(path, &backup_path)?;
        }

        self.write_and_apply(Config::default(), ConfigHealth::Valid)
    }

    fn write_and_apply(&self, config: Config, health: ConfigHealth) -> Result<(), ConfigError> {
        let toml_str = toml::to_string_pretty(&config)
            .map_err(|e| ConfigError::Io(std::io::Error::other(e)))?;
        let new_hash = hash_bytes(toml_str.as_bytes());
        Self::atomic_write(Path::new(&self.path), toml_str.as_bytes())?;
        self.apply_state(config, new_hash, health);
        Ok(())
    }

    fn parent_dir(path: &Path) -> &Path {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    }

    fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
        let parent = Self::parent_dir(target);
        fs::create_dir_all(parent)?;

        let file_name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.toml");
        static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));

        {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        fs::rename(&tmp_path, target)?;
        Ok(())
    }

    pub fn watch_for_changes(manager: Arc<ConfigManager>) -> Result<(), ConfigError> {
        let (tx, rx) = channel();

        let mut watcher = RecommendedWatcher::new(
            move |res| {
                if let Ok(event) = res {
                    let _ = tx.send(event);
                }
            },
            NotifyConfig::default().with_poll_interval(POLL_INTERVAL),
        )?;

        let target_path = PathBuf::from(&manager.path);
        let watch_dir = Self::parent_dir(&target_path).to_path_buf();
        let target_name = target_path.file_name().map(|n| n.to_os_string());

        fs::create_dir_all(&watch_dir)?;
        watcher.watch(&watch_dir, RecursiveMode::NonRecursive)?;

        std::thread::spawn(move || {
            let _watcher = watcher;

            while let Ok(event) = rx.recv() {
                let matches_target = target_name.as_ref().is_some_and(|name| {
                    event
                        .paths
                        .iter()
                        .any(|p| p.file_name() == Some(name.as_os_str()))
                });
                if !matches_target
                    || !(event.kind.is_modify() || event.kind.is_create() || event.kind.is_remove())
                {
                    continue;
                }

                while rx.recv_timeout(DEBOUNCE_WINDOW).is_ok() {}

                if !manager.get().behavior.auto_reload_config {
                    continue;
                }

                if manager.disk_matches_last_hash() == Some(true) {
                    continue;
                }

                match manager.reload() {
                    Ok(()) => println!("Configuration reloaded successfully."),
                    Err(e) => eprintln!("Failed to reload config: {e}"),
                }
            }
        });

        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("config manager lock poisoned")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_file(content: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        fs::write(&path, content).expect("write initial");
        (dir, path)
    }

    fn setup_manager(content: &str) -> (tempfile::TempDir, PathBuf, ConfigManager) {
        let (dir, path) = setup_file(content);
        let manager =
            ConfigManager::new(path.to_str().unwrap()).expect("initial config should load");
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
        let (_dir, path, manager) =
            setup_manager("[appearance]\ncolumns = 3\nwindow_opacity = 0.9\n");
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
}
