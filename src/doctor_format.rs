pub(crate) use config::Colors;

use super::{CheckResult, CheckStatus, Section};

fn status_color(c: &Colors, status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Ok => c.green,
        CheckStatus::Warn => c.yellow,
        CheckStatus::Fail => c.red,
    }
}

fn glyph(status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Ok => "✓",
        CheckStatus::Warn => "!",
        CheckStatus::Fail => "×",
    }
}

fn section_title(section: Section) -> &'static str {
    match section {
        Section::Environment => "Environment",
        Section::RuntimeTools => "Runtime Tools",
    }
}

const CATEGORY_WIDTH: usize = 10;
const STATUS_PREFIX: &str = "  ";
const STATUS_GAP: &str = "  ";
const HINT_INDENT_WIDTH: usize = STATUS_PREFIX.len() + 1 + STATUS_GAP.len() + CATEGORY_WIDTH + 1;

pub(crate) fn format_result(r: &CheckResult, c: &Colors) -> String {
    let color = status_color(c, r.status);
    let mut out = format!(
        "{STATUS_PREFIX}{color}{}{reset}{STATUS_GAP}{:<CATEGORY_WIDTH$} {}",
        glyph(r.status),
        r.category,
        r.summary,
        reset = c.reset,
    );
    if let Some(hint) = &r.hint {
        let indent = " ".repeat(HINT_INDENT_WIDTH);
        out.push_str(&format!("\n{indent}{}↳ {hint}{}", c.dim, c.reset));
    }
    out
}

/// Prints the doctor report and returns the number of failed checks.
pub(crate) fn print_report(results: &[CheckResult]) -> usize {
    let c = Colors::detect_stdout();
    let mut passed = 0usize;
    let mut warned = 0usize;
    let mut failed = 0usize;
    let mut current_section = "";

    println!("{}pressflow doctor{}\n", c.bold, c.reset);

    for r in results {
        let section = section_title(r.section);
        if section != current_section {
            if !current_section.is_empty() {
                println!();
            }
            println!("{}{}{}", c.bold, section, c.reset);
            current_section = section;
        }

        match r.status {
            CheckStatus::Ok => passed += 1,
            CheckStatus::Warn => warned += 1,
            CheckStatus::Fail => failed += 1,
        }
        println!("{}", format_result(r, &c));
    }

    println!(
        "\n{}Summary:{} {}{} passed{}, {}{} warning{}{}, {}{} failed{}",
        c.bold,
        c.reset,
        c.green,
        passed,
        c.reset,
        c.yellow,
        warned,
        if warned == 1 { "" } else { "s" },
        c.reset,
        c.red,
        failed,
        c.reset,
    );

    failed
}
