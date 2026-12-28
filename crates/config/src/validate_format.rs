use std::io::{self, IsTerminal};

use super::Diagnostic;

#[derive(Default)]
pub struct Colors {
    pub red: &'static str,
    pub yellow: &'static str,
    pub green: &'static str,
    pub cyan: &'static str,
    pub bold: &'static str,
    pub dim: &'static str,
    pub reset: &'static str,
}

const ANSI: Colors = Colors {
    red: "\x1b[1;31m",
    yellow: "\x1b[1;33m",
    green: "\x1b[1;32m",
    cyan: "\x1b[36m",
    bold: "\x1b[1m",
    dim: "\x1b[2m",
    reset: "\x1b[0m",
};

impl Colors {
    pub fn new(enabled: bool) -> Self {
        if enabled { ANSI } else { Self::default() }
    }

    pub fn detect() -> Self {
        Self::new(io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none())
    }

    pub fn detect_stdout() -> Self {
        Self::new(io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none())
    }
}

pub(super) fn find_key_span(content: &str, key_path: &str) -> Option<(usize, usize)> {
    let (target_section, target_key) = key_path.rsplit_once('.')?;
    let mut current_section = "";

    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(section) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current_section = section.trim();
            continue;
        }
        if current_section == target_section
            && let Some(eq_pos) = line.find('=')
            && line[..eq_pos].trim() == target_key
        {
            return Some((idx + 1, line.find(target_key)? + 1));
        }
    }
    None
}

pub(super) fn print_diagnostic(is_error: bool, diag: &Diagnostic, content: &str, c: &Colors) {
    let (badge, color) = if is_error {
        ("×", c.red)
    } else {
        ("⚠", c.yellow)
    };

    let loc = find_key_span(content, &diag.key)
        .map(|(line_no, col)| format!("{}[{line_no}:{col}]{} ", c.dim, c.reset))
        .unwrap_or_default();

    eprintln!(
        "  {color}{badge}{} {loc}{}{}{}",
        c.reset, c.bold, diag.message, c.reset
    );

    if let Some(help) = &diag.help {
        eprintln!("    {}help:{} {}{help}{}", c.cyan, c.reset, c.dim, c.reset);
    }
}
