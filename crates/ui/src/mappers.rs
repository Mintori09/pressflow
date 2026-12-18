use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::Path;

use crate::bridge::{DesktopAppDto, FlatChordRow, HudItemDto};
use crate::{DesktopAppItem, HudChordItem, TreeNodeItem};

const MAX_IMAGE_CACHE_ENTRIES: usize = 512;

struct ImageCache {
    map: HashMap<String, Option<slint::Image>>,
    order: VecDeque<String>,
}

impl ImageCache {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }

    fn insert(&mut self, key: String, img: Option<slint::Image>) {
        if let Some(existing) = self.map.get_mut(&key) {
            *existing = img;
            return;
        }
        while self.map.len() >= MAX_IMAGE_CACHE_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, img);
    }
}

thread_local! {
    static IMAGE_CACHE: RefCell<ImageCache> = RefCell::new(ImageCache::new());
}

pub fn clear_image_cache() {
    IMAGE_CACHE.with(|cache| cache.borrow_mut().clear());
}

pub fn load_slint_image(path: Option<&str>) -> slint::Image {
    let Some(raw) = path.map(str::trim).filter(|s| !s.is_empty()) else {
        return slint::Image::default();
    };

    IMAGE_CACHE.with(|cache| {
        if let Some(cached) = cache.borrow().map.get(raw) {
            return cached.clone().unwrap_or_default();
        }

        let path = Path::new(raw);
        let loaded = if !path.is_file() {
            None
        } else {
            match slint::Image::load_from_path(path) {
                Ok(img) => Some(img),
                Err(err) => {
                    #[cfg(debug_assertions)]
                    eprintln!("[ui] failed to load icon '{raw}': {err}");
                    None
                }
            }
        };

        cache.borrow_mut().insert(raw.to_string(), loaded.clone());
        loaded.unwrap_or_default()
    })
}

pub fn hud_item_to_slint(dto: &HudItemDto) -> HudChordItem {
    let icon = load_slint_image(dto.icon_path.as_deref());
    HudChordItem {
        key: dto.key.as_str().into(),
        label: dto.label.as_str().into(),
        desc: dto.desc.as_str().into(),
        is_group: dto.is_group,
        active: dto.active,
        icon,
    }
}

pub fn desktop_app_to_slint(dto: &DesktopAppDto) -> DesktopAppItem {
    let icon = load_slint_image(dto.icon_path.as_deref());
    DesktopAppItem {
        name: dto.name.as_str().into(),
        exec: dto.exec.as_str().into(),
        icon,
        is_terminal: dto.is_terminal,
    }
}

fn strip_command_prefix(command: &str) -> &str {
    if let Some(rest) = command.strip_prefix("volume:") {
        return rest.split(':').next().unwrap_or(rest);
    }
    ["app:", "cmd:", "key:", "snippet:", "wm:", "media:"]
        .into_iter()
        .find_map(|prefix| command.strip_prefix(prefix))
        .unwrap_or(command)
}

pub fn flat_chord_row_to_slint(row: &FlatChordRow) -> TreeNodeItem {
    let icon = load_slint_image(row.icon_path.as_deref());
    TreeNodeItem {
        key: row.key.as_str().into(),
        label: row.label.as_str().into(),
        action_type: row.action_type.as_str().into(),
        command: strip_command_prefix(&row.command).into(),
        icon,
        is_group: row.is_group,
        expanded: row.expanded,
        visible: row.visible,
        indent: row.indent,
        focus_app: row.focus_app,
        has_duplicate_key: row.has_duplicate_key,
        matches_filter: row.matches_filter,
        repeat_mode: row.repeat_mode,
        input: row.input,
        ask: row.ask,
        is_terminal: row.is_terminal,
        volume_step: row.volume_step.as_str().into(),
        is_group_footer: row.is_group_footer,
        footer_group_idx: row.footer_group_idx,
        child_count: row.child_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_slint_image_falls_back_when_missing() {
        assert_eq!(load_slint_image(None).size().width, 0);
        assert_eq!(load_slint_image(Some("   ")).size().width, 0);
        assert_eq!(
            load_slint_image(Some("/nonexistent/icon.svg")).size().width,
            0
        );
    }

    #[test]
    fn load_slint_image_succeeds_for_valid_svg() {
        struct TempFileGuard(std::path::PathBuf);
        impl Drop for TempFileGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let icon_path = std::env::temp_dir().join(format!(
            "pressflow-ui-test-icon-{}-{:?}.svg",
            std::process::id(),
            std::thread::current().id()
        ));
        let _guard = TempFileGuard(icon_path.clone());
        std::fs::write(
            &icon_path,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#,
        )
        .expect("write temp svg");

        let img = load_slint_image(icon_path.to_str());
        clear_image_cache();
        assert!(img.size().width > 0 && img.size().height > 0);
    }

    #[test]
    fn image_cache_insert_updates_existing_key_and_evicts_fifo() {
        let mut cache = ImageCache::new();
        for i in 0..MAX_IMAGE_CACHE_ENTRIES {
            cache.insert(format!("key-{i}"), Some(slint::Image::default()));
        }
        assert_eq!(cache.map.len(), MAX_IMAGE_CACHE_ENTRIES);

        cache.insert("key-0".to_string(), Some(slint::Image::default()));
        assert_eq!(cache.map.len(), MAX_IMAGE_CACHE_ENTRIES);
        assert!(cache.map.contains_key("key-0"));

        cache.insert("key-new".to_string(), Some(slint::Image::default()));
        assert_eq!(cache.map.len(), MAX_IMAGE_CACHE_ENTRIES);
        assert!(!cache.map.contains_key("key-0"));
        assert!(cache.map.contains_key("key-1"));
        assert!(cache.map.contains_key("key-new"));
    }

    #[test]
    fn clear_image_cache_empties_cached_entries() {
        IMAGE_CACHE.with(|cache| {
            cache.borrow_mut().insert(
                "clear-cache-test".to_string(),
                Some(slint::Image::default()),
            );
            assert!(cache.borrow().map.contains_key("clear-cache-test"));
        });
        clear_image_cache();
        IMAGE_CACHE.with(|cache| {
            assert!(cache.borrow().map.is_empty());
            assert!(cache.borrow().order.is_empty());
        });
    }

    #[test]
    fn maps_hud_item_dto_all_fields() {
        let dto = HudItemDto {
            key: "w".into(),
            label: "Window".into(),
            desc: "Window management".into(),
            is_group: true,
            active: true,
            icon_path: None,
        };

        let item = hud_item_to_slint(&dto);
        assert_eq!(item.key.as_str(), "w");
        assert_eq!(item.label.as_str(), "Window");
        assert_eq!(item.desc.as_str(), "Window management");
        assert!(item.is_group);
        assert!(item.active);
        assert_eq!(item.icon.size().width, 0);
    }

    #[test]
    fn maps_desktop_app_dto_all_fields() {
        let dto = DesktopAppDto {
            name: "Alacritty".into(),
            exec: "alacritty".into(),
            icon_path: None,
            is_terminal: true,
        };

        let item = desktop_app_to_slint(&dto);
        assert_eq!(item.name.as_str(), "Alacritty");
        assert_eq!(item.exec.as_str(), "alacritty");
        assert!(item.is_terminal);
    }

    #[test]
    fn maps_flat_chord_row_all_fields() {
        let row = FlatChordRow {
            key: "t".into(),
            label: "Terminal".into(),
            action_type: "exec".into(),
            command: "alacritty".into(),
            icon_path: None,
            is_group: false,
            expanded: true,
            visible: true,
            indent: 2,
            focus_app: true,
            has_duplicate_key: false,
            matches_filter: true,
            repeat_mode: true,
            input: false,
            ask: true,
            is_terminal: true,
            volume_step: "5%".into(),
            is_group_footer: false,
            footer_group_idx: -1,
            child_count: 0,
        };

        let item = flat_chord_row_to_slint(&row);
        assert_eq!(item.key.as_str(), "t");
        assert_eq!(item.label.as_str(), "Terminal");
        assert_eq!(item.action_type.as_str(), "exec");
        assert_eq!(item.command.as_str(), "alacritty");
        assert!(!item.is_group);
        assert!(item.expanded);
        assert!(item.visible);
        assert_eq!(item.indent, 2);
        assert!(item.focus_app);
        assert!(!item.has_duplicate_key);
        assert!(item.matches_filter);
        assert!(item.repeat_mode);
        assert!(!item.input);
        assert!(item.ask);
        assert!(item.is_terminal);
        assert_eq!(item.volume_step.as_str(), "5%");
        assert!(!item.is_group_footer);
        assert_eq!(item.footer_group_idx, -1);
        assert_eq!(item.child_count, 0);
    }

    #[test]
    fn load_slint_image_negative_caches_missing_path() {
        clear_image_cache();
        let missing = "/nonexistent/negative-cache-icon.svg";
        assert_eq!(load_slint_image(Some(missing)).size().width, 0);
        IMAGE_CACHE.with(|cache| {
            let cache = cache.borrow();
            assert_eq!(cache.map.get(missing), Some(&None));
            assert!(cache.map.len() <= MAX_IMAGE_CACHE_ENTRIES);
        });
        clear_image_cache();
    }

    #[test]
    fn strip_command_prefix_strips_known_prefixes_and_keeps_unknown() {
        assert_eq!(strip_command_prefix("app:firefox"), "firefox");
        assert_eq!(strip_command_prefix("cmd:echo hi"), "echo hi");
        assert_eq!(strip_command_prefix("key:ctrl+c"), "ctrl+c");
        assert_eq!(strip_command_prefix("snippet:hello"), "hello");
        assert_eq!(strip_command_prefix("wm:focus-left"), "focus-left");
        assert_eq!(strip_command_prefix("media:play-pause"), "play-pause");
        assert_eq!(strip_command_prefix("volume:up"), "up");
        assert_eq!(strip_command_prefix("other:value"), "other:value");
        assert_eq!(strip_command_prefix("alacritty"), "alacritty");
    }
}
