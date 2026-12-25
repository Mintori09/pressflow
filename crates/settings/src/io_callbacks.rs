use super::tree_callbacks::apply_tree_mutation;
use config::key_binding::KeyBinding;
use config::model::ChordNode;
use indexmap::IndexMap;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak as RcWeak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::state::SettingsState;
use super::{desktop_scan, toml_io};

const MAX_IMPORT_FILE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportConflictMode {
    Skip,
    Overwrite,
    Rename,
}

impl ImportConflictMode {
    fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Overwrite,
            2 => Self::Rename,
            _ => Self::Skip,
        }
    }
}

struct CachedDesktopApp {
    name_lower: String,
    exec_lower: String,
    item: ui::DesktopAppItem,
}

static NEXT_SCAN_SLOT_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static PENDING_APP_CACHES: RefCell<HashMap<u64, RcWeak<RefCell<Vec<CachedDesktopApp>>>>> =
        RefCell::new(HashMap::new());
}

fn path_from_dialog_stdout(stdout: &[u8]) -> Option<PathBuf> {
    let mut trimmed = stdout;
    while let Some((&last, rest)) = trimmed.split_last() {
        if last == b'\n' || last == b'\r' {
            trimmed = rest;
        } else {
            break;
        }
    }
    if trimmed.is_empty() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(OsStr::from_bytes(trimmed)))
    }
    #[cfg(not(unix))]
    {
        let s = String::from_utf8_lossy(trimmed);
        Some(PathBuf::from(s.as_ref()))
    }
}

fn pick_import_file() -> Result<Option<PathBuf>, &'static str> {
    match std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--title=Import TOML",
            "--file-filter=*.toml",
        ])
        .output()
    {
        Ok(o) => Ok(o
            .status
            .success()
            .then(|| path_from_dialog_stdout(&o.stdout))
            .flatten()),
        Err(_) => {
            let start_dir = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            match std::process::Command::new("kdialog")
                .args(["--getopenfilename", &start_dir, "*.toml"])
                .output()
            {
                Ok(o) => Ok(o
                    .status
                    .success()
                    .then(|| path_from_dialog_stdout(&o.stdout))
                    .flatten()),
                Err(_) => Err("No file dialog found (install zenity or kdialog)"),
            }
        }
    }
}

fn read_import_file(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|err| format!("Failed to read file: {err}"))?;
    if let Ok(meta) = file.metadata()
        && meta.is_file()
        && meta.len() > MAX_IMPORT_FILE_BYTES
    {
        return Err("File too large (max 5 MB)".to_string());
    }
    let mut buf = Vec::new();
    file.take(MAX_IMPORT_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|err| format!("Failed to read file: {err}"))?;
    if buf.len() as u64 > MAX_IMPORT_FILE_BYTES {
        return Err("File too large (max 5 MB)".to_string());
    }
    String::from_utf8(buf).map_err(|err| format!("File is not valid UTF-8: {err}"))
}

fn merge_imported_keys(
    state: &mut SettingsState,
    imported: IndexMap<KeyBinding, ChordNode>,
    conflict_mode: ImportConflictMode,
) -> usize {
    let mut skipped_no_key = 0usize;
    let mut changed = false;

    if conflict_mode == ImportConflictMode::Rename {
        let mut staged = state.config.keys.clone();
        let mut conflicts = Vec::new();
        for (k, v) in imported {
            if !staged.contains_key(&k) {
                staged.insert(k, v);
                changed = true;
            } else {
                conflicts.push(v);
            }
        }
        for v in conflicts {
            if let Some(free_key) = SettingsState::next_free_key(&staged, "a") {
                staged.insert(free_key, v);
                changed = true;
            } else {
                skipped_no_key += 1;
            }
        }
        if skipped_no_key > 0 {
            return skipped_no_key;
        }
        if changed {
            state.config.keys = staged;
        }
    } else {
        for (k, v) in imported {
            match conflict_mode {
                ImportConflictMode::Skip => {
                    if !state.config.keys.contains_key(&k) {
                        state.config.keys.insert(k, v);
                        changed = true;
                    }
                }
                ImportConflictMode::Overwrite => {
                    state.config.keys.insert(k, v);
                    changed = true;
                }
                ImportConflictMode::Rename => unreachable!(),
            }
        }
    }

    if changed {
        state.has_unsaved_changes = true;
        state.rebuild_flat_rows();
    }
    skipped_no_key
}

fn filter_cached_apps(cached: &[CachedDesktopApp], query: &str) -> Vec<ui::DesktopAppItem> {
    cached
        .iter()
        .filter(|a| {
            query.is_empty() || a.name_lower.contains(query) || a.exec_lower.contains(query)
        })
        .map(|a| a.item.clone())
        .collect()
}

pub(super) fn wire_import_export(
    prefs: &ui::PreferencesWindow,
    state: Rc<RefCell<SettingsState>>,
    tree_model: Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    let modal_gen = Arc::new(AtomicU64::new(0));

    let weak = prefs.as_weak();
    let gen_open = Arc::clone(&modal_gen);
    prefs.on_open_import_modal(move || {
        gen_open.fetch_add(1, Ordering::AcqRel);
        if let Some(win) = weak.upgrade() {
            win.set_import_error_text("".into());
            win.set_import_modal_open(true);
        }
    });

    let weak = prefs.as_weak();
    let gen_close = Arc::clone(&modal_gen);
    prefs.on_close_import_modal(move || {
        gen_close.fetch_add(1, Ordering::AcqRel);
        if let Some(win) = weak.upgrade() {
            win.set_import_modal_open(false);
        }
    });

    let weak = prefs.as_weak();
    let dialog_open = Arc::new(AtomicBool::new(false));
    let gen_load = Arc::clone(&modal_gen);
    prefs.on_load_import_file(move || {
        if weak.upgrade().is_none() {
            return;
        }
        if dialog_open
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let expected_gen = gen_load.load(Ordering::Acquire);
        let weak_cb = weak.clone();
        let dialog_flag = Arc::clone(&dialog_open);
        let gen_cb = Arc::clone(&gen_load);
        std::thread::spawn(move || {
            struct ResetFlag(Arc<AtomicBool>);
            impl Drop for ResetFlag {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::Release);
                }
            }
            let _reset = ResetFlag(dialog_flag);

            let chosen = match pick_import_file() {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(msg) => {
                    let _ = weak_cb.upgrade_in_event_loop(move |w| {
                        if gen_cb.load(Ordering::Acquire) != expected_gen {
                            return;
                        }
                        w.set_import_error_text(msg.into());
                    });
                    return;
                }
            };
            let res = read_import_file(&chosen);
            let _ = weak_cb.upgrade_in_event_loop(move |w| {
                if gen_cb.load(Ordering::Acquire) != expected_gen {
                    return;
                }
                match res {
                    Ok(content) => {
                        w.set_import_toml_text(content.into());
                        w.set_import_error_text("".into());
                    }
                    Err(msg) => {
                        w.set_import_error_text(msg.into());
                    }
                }
            });
        });
    });

    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    let tm = Rc::clone(&tree_model);
    prefs.on_apply_import_modal(move || {
        let Some(win) = weak.upgrade() else { return };
        let raw = win.get_import_toml_text().to_string();
        let conflict_mode = ImportConflictMode::from_index(win.get_import_conflict_index());
        match toml_io::parse_import_toml(&raw) {
            Ok(imported) => {
                let mut skipped_no_key = 0usize;
                apply_tree_mutation(&weak, &st, &tm, |s| {
                    skipped_no_key = merge_imported_keys(s, imported, conflict_mode);
                });
                if skipped_no_key > 0 {
                    win.set_import_error_text(
                        format!(
                            "Could not import {skipped_no_key} binding(s): no free keys available"
                        )
                        .into(),
                    );
                } else {
                    win.set_import_error_text("".into());
                    win.set_import_modal_open(false);
                }
            }
            Err(err) => {
                win.set_import_error_text(err.into());
            }
        }
    });

    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    let gen_export_all = Arc::clone(&modal_gen);
    prefs.on_export_all(move || {
        gen_export_all.fetch_add(1, Ordering::AcqRel);
        let Some(win) = weak.upgrade() else { return };
        let res = {
            let s = st.borrow();
            toml_io::export_all_toml(&s.config)
        };
        match res {
            Ok(exported) => {
                win.set_import_toml_text(exported.into());
                win.set_import_error_text("".into());
            }
            Err(err) => {
                win.set_import_error_text(err.into());
            }
        }
        win.set_import_modal_open(true);
    });

    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    let gen_export_node = Arc::clone(&modal_gen);
    prefs.on_export_node(move |row_idx| {
        gen_export_node.fetch_add(1, Ordering::AcqRel);
        let Some(win) = weak.upgrade() else { return };
        let res = {
            let s = st.borrow();
            s.node_with_key_for_row(row_idx)
                .map(|(k, node)| toml_io::export_node_toml(k, node))
        };
        if let Some(res) = res {
            match res {
                Ok(exported) => {
                    win.set_import_toml_text(exported.into());
                    win.set_import_error_text("".into());
                }
                Err(err) => {
                    win.set_import_error_text(err.into());
                }
            }
            win.set_import_modal_open(true);
        }
    });
}

pub(super) fn wire_desktop_and_terminals(
    prefs: &ui::PreferencesWindow,
    state: Rc<RefCell<SettingsState>>,
    tree_model: Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    let cached_apps: Rc<RefCell<Vec<CachedDesktopApp>>> = Rc::new(RefCell::new(Vec::new()));
    let slot_id = NEXT_SCAN_SLOT_ID.fetch_add(1, Ordering::Relaxed);
    PENDING_APP_CACHES.with(|slots| {
        let mut map = slots.borrow_mut();
        map.retain(|_, w| w.strong_count() > 0);
        map.insert(slot_id, Rc::downgrade(&cached_apps));
    });

    let app_filter_query: Arc<std::sync::Mutex<String>> =
        Arc::new(std::sync::Mutex::new(String::new()));
    let apps_model = Rc::new(slint::VecModel::from(Vec::<ui::DesktopAppItem>::new()));
    prefs.set_desktop_apps(slint::ModelRc::from(Rc::clone(&apps_model)));

    let weak = prefs.as_weak();
    let query_store = Arc::clone(&app_filter_query);
    std::thread::spawn(move || {
        let mut decoded_cache: HashMap<String, Option<ui::mappers::DecodedIcon>> = HashMap::new();
        let mut decode_cached = |path: Option<&str>| -> Option<ui::mappers::DecodedIcon> {
            let key = path.map(str::trim).filter(|s| !s.is_empty())?;
            if let Some(existing) = decoded_cache.get(key) {
                return existing.clone();
            }
            let decoded = ui::mappers::decode_icon_off_ui(Some(key));
            decoded_cache.insert(key.to_string(), decoded.clone());
            decoded
        };

        let terminals: Vec<(String, Option<String>, Option<ui::mappers::DecodedIcon>)> =
            desktop_scan::scan_installed_terminals_with_icons()
                .into_iter()
                .map(|(label, icon_path)| {
                    let decoded = decode_cached(icon_path.as_deref());
                    (label, icon_path, decoded)
                })
                .collect();

        let scanned_apps: Vec<(
            String,
            String,
            ui::bridge::DesktopAppDto,
            Option<ui::mappers::DecodedIcon>,
        )> = desktop_scan::scan_desktop_apps()
            .into_iter()
            .map(|dto| {
                let name_lower = dto.name.to_lowercase();
                let exec_lower = dto.exec.to_lowercase();
                let decoded = decode_cached(dto.icon_path.as_deref());
                (name_lower, exec_lower, dto, decoded)
            })
            .collect();

        let _ = weak.upgrade_in_event_loop(move |win| {
            use slint::Model;
            let mut term_items = Vec::with_capacity(terminals.len());
            let mut term_icons = Vec::with_capacity(terminals.len());
            for (label, icon_path, decoded) in terminals {
                term_items.push(slint::SharedString::from(label));
                term_icons.push(ui::mappers::cache_and_wrap_decoded_icon(
                    icon_path.as_deref(),
                    decoded,
                ));
            }
            let current_term = win.get_default_terminal();
            if let Some(idx) = term_items.iter().position(|t| t == &current_term) {
                win.set_behavior_terminal_current_icon(term_icons[idx].clone());
            } else {
                win.set_behavior_terminal_current_icon(slint::Image::default());
            }
            win.set_behavior_terminal_options(slint::ModelRc::new(slint::VecModel::from(
                term_items,
            )));
            win.set_behavior_terminal_option_icons(slint::ModelRc::new(slint::VecModel::from(
                term_icons,
            )));

            let cached: Vec<CachedDesktopApp> = scanned_apps
                .into_iter()
                .map(|(name_lower, exec_lower, dto, decoded)| {
                    let icon =
                        ui::mappers::cache_and_wrap_decoded_icon(dto.icon_path.as_deref(), decoded);
                    CachedDesktopApp {
                        name_lower,
                        exec_lower,
                        item: ui::mappers::desktop_app_to_slint_with_icon(&dto, icon),
                    }
                })
                .collect();
            let q = query_store.lock().map(|g| g.clone()).unwrap_or_default();
            let app_items = filter_cached_apps(&cached, &q);
            if let Some(cache_rc) = PENDING_APP_CACHES
                .with(|slots| slots.borrow_mut().remove(&slot_id))
                .and_then(|w| w.upgrade())
            {
                *cache_rc.borrow_mut() = cached;
            }
            let model_rc = win.get_desktop_apps();
            if let Some(vec_model) = model_rc
                .as_any()
                .downcast_ref::<slint::VecModel<ui::DesktopAppItem>>()
            {
                vec_model.set_vec(app_items);
            }
        });
    });

    let query_for_filter = Arc::clone(&app_filter_query);
    let apps_model_filter = Rc::clone(&apps_model);
    let cache_for_filter = Rc::clone(&cached_apps);
    prefs.on_filter_apps(move |query| {
        let q = query.trim().to_lowercase();
        if let Ok(mut guard) = query_for_filter.lock() {
            *guard = q.clone();
        }
        let filtered = filter_cached_apps(&cache_for_filter.borrow(), &q);
        apps_model_filter.set_vec(filtered);
    });

    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    let tm = Rc::clone(&tree_model);
    prefs.on_select_app(move |row_idx, name, exec, _icon, is_terminal| {
        apply_tree_mutation(&weak, &st, &tm, |s| {
            s.apply_desktop_app(row_idx, name.as_str(), exec.as_str(), is_terminal);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::model::{ActionNode, ActionOptions, Config};
    use config::watcher::ConfigHealth;

    fn sample_action(label: &str) -> ChordNode {
        ChordNode::Action(ActionNode {
            command: "echo test".to_string(),
            label: label.to_string(),
            options: ActionOptions::default(),
        })
    }

    #[test]
    fn merge_imported_keys_skip_noop_keeps_clean() {
        let mut config = Config::default();
        config.keys.clear();
        let k = KeyBinding::parse("a").unwrap();
        config.keys.insert(k.clone(), sample_action("Existing"));
        let mut state = SettingsState::from_config(&config, ConfigHealth::Valid, vec![]);

        let mut incoming = IndexMap::new();
        incoming.insert(k, sample_action("Incoming"));
        let skipped = merge_imported_keys(&mut state, incoming, ImportConflictMode::Skip);
        assert_eq!(skipped, 0);
        assert!(!state.has_unsaved_changes);
        assert_eq!(state.flat_rows[0].label, "Existing");
    }

    #[test]
    fn merge_imported_keys_rename_uses_next_free_key() {
        let mut config = Config::default();
        config.keys.clear();
        let k = KeyBinding::parse("a").unwrap();
        config.keys.insert(k.clone(), sample_action("Existing"));
        let mut state = SettingsState::from_config(&config, ConfigHealth::Valid, vec![]);

        let mut incoming = IndexMap::new();
        incoming.insert(k, sample_action("Renamed"));
        let skipped = merge_imported_keys(&mut state, incoming, ImportConflictMode::Rename);
        assert_eq!(skipped, 0);
        assert!(state.has_unsaved_changes);
        assert_eq!(state.config.keys.len(), 2);
        assert!(
            state
                .config
                .keys
                .contains_key(&KeyBinding::parse("b").unwrap())
        );
    }

    #[test]
    fn merge_imported_keys_overwrite_replaces_existing() {
        let mut config = Config::default();
        config.keys.clear();
        let k = KeyBinding::parse("a").unwrap();
        config.keys.insert(k.clone(), sample_action("Existing"));
        let mut state = SettingsState::from_config(&config, ConfigHealth::Valid, vec![]);

        let mut incoming = IndexMap::new();
        incoming.insert(k, sample_action("Replaced"));
        let skipped = merge_imported_keys(&mut state, incoming, ImportConflictMode::Overwrite);
        assert_eq!(skipped, 0);
        assert!(state.has_unsaved_changes);
        assert_eq!(state.flat_rows[0].label, "Replaced");
    }

    #[test]
    fn conflict_mode_from_index_falls_back_safely_to_skip() {
        assert_eq!(ImportConflictMode::from_index(0), ImportConflictMode::Skip);
        assert_eq!(
            ImportConflictMode::from_index(1),
            ImportConflictMode::Overwrite
        );
        assert_eq!(
            ImportConflictMode::from_index(2),
            ImportConflictMode::Rename
        );
        assert_eq!(ImportConflictMode::from_index(-1), ImportConflictMode::Skip);
        assert_eq!(ImportConflictMode::from_index(99), ImportConflictMode::Skip);
    }

    #[test]
    fn merge_imported_keys_rename_avoids_domino_displacement() {
        let mut config = Config::default();
        config.keys.clear();
        let ka = KeyBinding::parse("a").unwrap();
        let kb = KeyBinding::parse("b").unwrap();
        let kc = KeyBinding::parse("c").unwrap();
        config.keys.insert(ka.clone(), sample_action("ExistingA"));
        let mut state = SettingsState::from_config(&config, ConfigHealth::Valid, vec![]);

        let mut incoming = IndexMap::new();
        incoming.insert(ka.clone(), sample_action("ImportedA"));
        incoming.insert(kb.clone(), sample_action("ImportedB"));

        let skipped = merge_imported_keys(&mut state, incoming, ImportConflictMode::Rename);
        assert_eq!(skipped, 0);
        assert_eq!(state.config.keys.len(), 3);
        let label_of = |k: &KeyBinding| match state.config.keys.get(k) {
            Some(ChordNode::Action(a)) => a.label.as_str(),
            _ => panic!("expected action"),
        };
        assert_eq!(label_of(&ka), "ExistingA");
        assert_eq!(label_of(&kb), "ImportedB");
        assert_eq!(label_of(&kc), "ImportedA");
    }

    #[test]
    fn merge_imported_keys_rename_is_all_or_nothing_when_full() {
        let mut config = Config::default();
        config.keys.clear();
        for c in b'a'..=b'z' {
            let k = KeyBinding::parse(&(c as char).to_string()).unwrap();
            config.keys.insert(k, sample_action("Full"));
        }
        for i in 1..=99 {
            if let Ok(k) = KeyBinding::parse(&format!("f{i}")) {
                config.keys.insert(k, sample_action("Full"));
            }
        }
        let mut state = SettingsState::from_config(&config, ConfigHealth::Valid, vec![]);
        let before_len = state.config.keys.len();

        let mut incoming = IndexMap::new();
        incoming.insert(KeyBinding::parse("a").unwrap(), sample_action("DupA"));
        incoming.insert(KeyBinding::parse("0").unwrap(), sample_action("NewZero"));

        let skipped = merge_imported_keys(&mut state, incoming, ImportConflictMode::Rename);
        assert_eq!(skipped, 1);
        assert_eq!(state.config.keys.len(), before_len);
        assert!(!state.has_unsaved_changes);
    }

    #[test]
    fn read_import_file_reads_valid_utf8_and_enforces_limit() {
        let dir = std::env::temp_dir();
        let ok_path = dir.join(format!("pressflow-import-ok-{}.toml", std::process::id()));
        let big_path = dir.join(format!("pressflow-import-big-{}.toml", std::process::id()));

        std::fs::write(&ok_path, "[keys]\n").unwrap();
        let content = read_import_file(&ok_path).unwrap();
        assert_eq!(content, "[keys]\n");

        let oversized = vec![b'a'; (MAX_IMPORT_FILE_BYTES + 1) as usize];
        std::fs::write(&big_path, oversized).unwrap();
        let err = read_import_file(&big_path).unwrap_err();
        assert!(err.contains("too large"), "unexpected error: {err}");

        let _ = std::fs::remove_file(&ok_path);
        let _ = std::fs::remove_file(&big_path);
    }

    #[test]
    fn read_import_file_rejects_invalid_utf8() {
        let dir = std::env::temp_dir();
        let bad_path = dir.join(format!("pressflow-import-bad-{}.toml", std::process::id()));
        std::fs::write(&bad_path, [0xff, 0xfe, 0x00]).unwrap();
        let err = read_import_file(&bad_path).unwrap_err();
        assert!(err.contains("not valid UTF-8"), "unexpected error: {err}");
        let _ = std::fs::remove_file(&bad_path);
    }

    #[test]
    fn filter_cached_apps_supports_unicode_lowercase() {
        let cached = vec![CachedDesktopApp {
            name_lower: "Trình quản lý Ảnh".to_lowercase(),
            exec_lower: "photo-manager".to_lowercase(),
            item: ui::DesktopAppItem {
                name: "Trình quản lý Ảnh".into(),
                exec: "photo-manager".into(),
                icon: slint::Image::default(),
                is_terminal: false,
            },
        }];
        let q = "ảnh".to_lowercase();
        let matches = filter_cached_apps(&cached, &q);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name.as_str(), "Trình quản lý Ảnh");
    }
}
