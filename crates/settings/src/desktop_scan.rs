use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use ui::bridge::DesktopAppDto;

pub struct TerminalSpec {
    pub bin: &'static str,
    #[allow(dead_code)]
    pub exec_args: &'static [&'static str],
}

pub const KNOWN_TERMINALS: &[TerminalSpec] = &[
    TerminalSpec {
        bin: "ptyxis",
        exec_args: &["--"],
    },
    TerminalSpec {
        bin: "kgx",
        exec_args: &["--"],
    },
    TerminalSpec {
        bin: "gnome-terminal",
        exec_args: &["--"],
    },
    TerminalSpec {
        bin: "wezterm",
        exec_args: &["start", "--"],
    },
    TerminalSpec {
        bin: "xfce4-terminal",
        exec_args: &["-x"],
    },
    TerminalSpec {
        bin: "terminator",
        exec_args: &["-x"],
    },
    TerminalSpec {
        bin: "ghostty",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "kitty",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "alacritty",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "foot",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "konsole",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "cosmic-term",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "tilix",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "st",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "urxvt",
        exec_args: &["-e"],
    },
    TerminalSpec {
        bin: "xterm",
        exec_args: &["-e"],
    },
];

#[derive(Default)]
struct ActionSection {
    id: String,
    name: Option<String>,
    exec: Option<String>,
    icon: Option<String>,
}

pub fn parse_desktop_entries(content: &str) -> Vec<DesktopAppDto> {
    enum Section {
        None,
        DesktopEntry,
        DesktopAction(usize),
    }

    let mut section = Section::None;
    let mut entry_type: Option<String> = None;
    let mut name = None;
    let mut exec = None;
    let mut icon = None;
    let mut terminal = false;
    let mut no_display = false;
    let mut declared_actions: Option<HashSet<String>> = None;
    let mut actions: Vec<ActionSection> = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = if line == "[Desktop Entry]" {
                Section::DesktopEntry
            } else if let Some(id) = line
                .strip_prefix("[Desktop Action ")
                .and_then(|s| s.strip_suffix(']'))
            {
                actions.push(ActionSection {
                    id: id.trim().to_string(),
                    ..Default::default()
                });
                Section::DesktopAction(actions.len() - 1)
            } else {
                Section::None
            };
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match section {
            Section::None => {}
            Section::DesktopEntry => match key {
                "Type" if entry_type.is_none() => entry_type = Some(val.to_string()),
                "Name" if name.is_none() => name = Some(val.to_string()),
                "Exec" if exec.is_none() => {
                    exec = Some(clean_exec(val)).filter(|s| !s.is_empty());
                }
                "Icon" if icon.is_none() => icon = Some(val.to_string()),
                "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
                "NoDisplay" | "Hidden" if val.eq_ignore_ascii_case("true") => {
                    no_display = true;
                }
                "Actions" if declared_actions.is_none() => {
                    let set: HashSet<String> = val
                        .split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                    declared_actions = Some(set);
                }
                _ => {}
            },
            Section::DesktopAction(idx) => {
                let act = &mut actions[idx];
                match key {
                    "Name" if act.name.is_none() => act.name = Some(val.to_string()),
                    "Exec" if act.exec.is_none() => {
                        act.exec = Some(clean_exec(val)).filter(|s| !s.is_empty());
                    }
                    "Icon" if act.icon.is_none() => act.icon = Some(val.to_string()),
                    _ => {}
                }
            }
        }
    }

    if no_display {
        return Vec::new();
    }
    if let Some(t) = entry_type.as_deref()
        && t != "Application"
    {
        return Vec::new();
    }
    let (Some(main_name), Some(main_exec)) = (name, exec) else {
        return Vec::new();
    };

    let mut out = vec![DesktopAppDto {
        name: main_name.clone(),
        exec: main_exec,
        icon_path: icon.clone(),
        is_terminal: terminal,
    }];

    for act in actions {
        if let Some(ref allowed) = declared_actions
            && !allowed.contains(&act.id)
        {
            continue;
        }
        if let (Some(act_name), Some(act_exec)) = (act.name, act.exec) {
            out.push(DesktopAppDto {
                name: format!("{main_name}: {act_name}"),
                exec: act_exec,
                icon_path: act.icon.or_else(|| icon.clone()),
                is_terminal: terminal,
            });
        }
    }

    out
}

#[cfg(test)]
pub fn parse_desktop_entry(content: &str) -> Option<DesktopAppDto> {
    parse_desktop_entries(content).into_iter().next()
}

fn clean_exec(raw: &str) -> String {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => {
                cur.push(ch);
                escaped = true;
            }
            '"' => {
                in_quotes = !in_quotes;
                cur.push(ch);
            }
            '%' => match chars.peek().copied() {
                Some('%') => {
                    chars.next();
                    cur.push('%');
                }
                Some(c) if c.is_ascii_alphabetic() => {
                    chars.next();
                }
                _ => cur.push('%'),
            },
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    let trimmed = cur.trim_matches('"');
                    if !trimmed.is_empty() && !trimmed.ends_with('=') {
                        out.push(std::mem::take(&mut cur));
                    } else {
                        cur.clear();
                    }
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('"');
        if !trimmed.is_empty() && !trimmed.ends_with('=') {
            out.push(cur);
        }
    }
    out.join(" ")
}

fn xdg_data_dirs(subdir: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(data_home) = std::env::var("XDG_DATA_HOME")
        && !data_home.is_empty()
    {
        dirs.push(Path::new(&data_home).join(subdir));
    } else if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        dirs.push(Path::new(&home).join(".local/share").join(subdir));
    }

    if let Ok(xdg_dirs) = std::env::var("XDG_DATA_DIRS") {
        for d in xdg_dirs.split(':').filter(|s| !s.is_empty()) {
            dirs.push(Path::new(d).join(subdir));
        }
    } else {
        dirs.push(PathBuf::from("/usr/local/share").join(subdir));
        dirs.push(PathBuf::from("/usr/share").join(subdir));
    }
    dirs
}

pub fn scan_desktop_apps() -> Vec<DesktopAppDto> {
    let dirs = xdg_data_dirs("applications");

    let icon_index = build_icon_index();
    let mut apps = Vec::new();
    let mut seen_files = HashSet::new();
    let mut seen = HashSet::new();

    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(file_name) = path.file_name().and_then(|n| n.to_str())
                && !seen_files.insert(file_name.to_string())
            {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            for mut app in parse_desktop_entries(&content) {
                if seen.insert(app.name.clone()) {
                    app.icon_path = app
                        .icon_path
                        .as_deref()
                        .and_then(|raw| resolve_icon_path(raw, &icon_index));
                    apps.push(app);
                }
            }
        }
    }

    apps.sort_by_key(|a| a.name.to_ascii_lowercase());
    apps
}

fn build_icon_index() -> HashMap<String, PathBuf> {
    let mut index = HashMap::new();
    let icon_dirs = xdg_data_dirs("icons");

    const SUBDIRS: &[&str] = &[
        "hicolor/scalable/apps",
        "hicolor/256x256/apps",
        "hicolor/128x128/apps",
        "hicolor/64x64/apps",
        "hicolor/48x48/apps",
        "hicolor/32x32/apps",
    ];

    for base in &icon_dirs {
        for sub in SUBDIRS {
            index_icon_dir(&base.join(sub), &mut index);
        }
    }
    index_icon_dir(Path::new("/usr/share/pixmaps"), &mut index);

    const THEME_SUBDIRS: &[&str] = &[
        "scalable/apps",
        "apps/scalable",
        "256x256/apps",
        "128x128/apps",
        "64x64/apps",
        "48x48/apps",
        "32x32/apps",
    ];
    for base in &icon_dirs {
        let Ok(themes) = std::fs::read_dir(base) else {
            continue;
        };
        for theme in themes.flatten() {
            let theme_path = theme.path();
            if !theme_path.is_dir() {
                continue;
            }
            let Some(name) = theme_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name == "hicolor" || name == "default" || name.contains("cursor") {
                continue;
            }
            for sub in THEME_SUBDIRS {
                index_icon_dir(&theme_path.join(sub), &mut index);
            }
        }
    }
    index
}

fn index_icon_dir(dir: &Path, index: &mut HashMap<String, PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !matches!(ext, "png" | "svg") {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let lower = stem.to_ascii_lowercase();
            if lower != stem {
                index.entry(lower).or_insert_with(|| path.clone());
            }
            index.entry(stem.to_string()).or_insert(path);
        }
    }
}

fn resolve_icon_path(raw: &str, index: &HashMap<String, PathBuf>) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return p.is_file().then(|| trimmed.to_string());
    }
    let stem = trimmed
        .strip_suffix(".png")
        .or_else(|| trimmed.strip_suffix(".svg"))
        .or_else(|| trimmed.strip_suffix(".xpm"))
        .unwrap_or(trimmed);
    index
        .get(stem)
        .or_else(|| index.get(trimmed))
        .or_else(|| index.get(&stem.to_ascii_lowercase()))
        .map(|resolved| resolved.to_string_lossy().into_owned())
}

fn detect_default_terminal(installed: &[String]) -> Option<String> {
    if let Ok(term) = std::env::var("TERMINAL") {
        let trimmed = term.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    installed.first().cloned()
}

pub fn scan_installed_terminals_with_icons() -> Vec<(String, Option<String>)> {
    let terminals = scan_installed_terminals();
    let icon_index = build_icon_index();
    terminals
        .into_iter()
        .map(|label| {
            let icon_name = label
                .strip_prefix("Auto (")
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or(&label);
            let icon = resolve_icon_path(icon_name, &icon_index);
            (label, icon)
        })
        .collect()
}

pub fn scan_installed_terminals() -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;

    let path_var = std::env::var("PATH").unwrap_or_default();
    let path_dirs: Vec<&Path> = path_var.split(':').map(Path::new).collect();

    let mut installed = Vec::new();
    for spec in KNOWN_TERMINALS {
        if path_dirs.iter().any(|d| {
            let p = d.join(spec.bin);
            p.is_file()
                && p.metadata()
                    .map(|m| m.permissions().mode() & 0o111 != 0)
                    .unwrap_or(false)
        }) {
            installed.push(spec.bin.to_string());
        }
    }

    let auto_label = match detect_default_terminal(&installed) {
        Some(default_term) => format!("Auto ({default_term})"),
        None => "Auto (system default)".to_string(),
    };
    let mut out = vec![auto_label];
    out.extend(installed);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_desktop_entry_parser_and_terminal_scanner() {
        let sample = "[Desktop Entry]\nName=Foot\nExec=foot %u\nIcon=foot\nTerminal=false\n";
        let dto = parse_desktop_entry(sample).expect("valid desktop entry");
        assert_eq!(dto.name, "Foot");
        assert_eq!(dto.exec, "foot");
        assert!(!dto.is_terminal);

        let hidden = "[Desktop Entry]\nName=Hidden\nExec=true\nNoDisplay=true\n";
        assert!(parse_desktop_entry(hidden).is_none());

        let link = "[Desktop Entry]\nType=Link\nName=Site\nExec=firefox\n";
        assert!(parse_desktop_entries(link).is_empty());

        let terminals = scan_installed_terminals();
        assert!(
            terminals[0].starts_with("Auto ("),
            "unexpected auto label: {}",
            terminals[0]
        );
    }

    #[test]
    fn test_desktop_actions_filtering() {
        let sample = "\
[Desktop Entry]
Type=Application
Name=Browser
Exec=browser %U
Icon=browser
Actions=new-window;

[Desktop Action new-window]
Name=New Window
Exec=browser --new-window

[Desktop Action undeclared]
Name=Hidden Action
Exec=browser --secret
";
        let entries = parse_desktop_entries(sample);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "Browser");
        assert_eq!(entries[1].name, "Browser: New Window");
        assert_eq!(entries[1].exec, "browser --new-window");
    }

    #[test]
    fn test_clean_exec_edge_cases() {
        assert_eq!(clean_exec("app %u %F"), "app");
        assert_eq!(clean_exec("app 100%%"), "app 100%");
        assert_eq!(
            clean_exec(r#"app "%f" --name="a \"b\"""#),
            r#"app --name="a \"b\"""#
        );
        assert_eq!(clean_exec("app --url=%u"), "app");
        assert_eq!(clean_exec("%u"), "");
        assert!(parse_desktop_entries("[Desktop Entry]\nName=Empty\nExec=%u\n").is_empty());
    }

    #[test]
    fn test_resolve_icon_path_reverse_dns() {
        let mut index = HashMap::new();
        index.insert(
            "org.mozilla".to_string(),
            PathBuf::from("/usr/share/icons/org.mozilla.svg"),
        );
        index.insert(
            "org.mozilla.firefox".to_string(),
            PathBuf::from("/usr/share/icons/org.mozilla.firefox.svg"),
        );
        assert_eq!(
            resolve_icon_path("org.mozilla.firefox", &index).as_deref(),
            Some("/usr/share/icons/org.mozilla.firefox.svg")
        );
        assert_eq!(
            resolve_icon_path("org.mozilla.firefox.png", &index).as_deref(),
            Some("/usr/share/icons/org.mozilla.firefox.svg")
        );
    }
}
