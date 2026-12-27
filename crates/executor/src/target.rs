fn strip_input_placeholder(after: &str) -> Option<&str> {
    if let Some(tail) = after.strip_prefix('}') {
        Some(tail)
    } else if let Some(after_colon) = after.strip_prefix(':')
        && let Some(end) = after_colon.find('}')
    {
        Some(&after_colon[end + 1..])
    } else {
        None
    }
}

fn update_quote_state(
    prefix: &str,
    in_single: &mut bool,
    in_double: &mut bool,
    escaped: &mut bool,
) {
    for ch in prefix.chars() {
        if *escaped {
            *escaped = false;
            continue;
        }
        match ch {
            '\\' if !*in_single => *escaped = true,
            '\'' if !*in_double => *in_single = !*in_single,
            '"' if !*in_single => *in_double = !*in_double,
            _ => {}
        }
    }
}

pub fn interpolate_shell_param(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    let mut rest = command;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    while let Some(start) = rest.find("{input") {
        let prefix = &rest[..start];
        update_quote_state(prefix, &mut in_single, &mut in_double, &mut escaped);
        out.push_str(prefix);

        let after = &rest[start + "{input".len()..];
        if !escaped && let Some(tail) = strip_input_placeholder(after) {
            if in_single {
                out.push_str("'\"${1}\"'");
            } else if in_double {
                out.push_str("${1}");
            } else {
                out.push_str("\"${1}\"");
            }
            rest = tail;
        } else {
            escaped = false;
            out.push_str("{input");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn percent_encode(input: &str) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char);
            }
            _ => {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
    encoded
}

pub fn interpolate_plain(template: &str, input: &str) -> String {
    let mut out = String::with_capacity(template.len() + input.len());
    let mut rest = template;

    while let Some(start) = rest.find("{input") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "{input".len()..];
        if let Some(tail) = strip_input_placeholder(after) {
            out.push_str(input);
            rest = tail;
        } else {
            out.push_str("{input");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

pub fn interpolate_url(url: &str, input: &str) -> String {
    let encoded = percent_encode(input);
    interpolate_plain(url, &encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolate_shell_param_replaces_both_placeholders_with_positional_arg() {
        assert_eq!(
            interpolate_shell_param("echo {input:Name}-{input}"),
            "echo \"${1}\"-\"${1}\""
        );
        assert_eq!(interpolate_shell_param("echo {input:Msg}"), "echo \"${1}\"");
        assert_eq!(
            interpolate_shell_param(r#"xdg-open "https://example.com/?q={input:Search}""#),
            r#"xdg-open "https://example.com/?q=${1}""#
        );
        assert_eq!(
            interpolate_shell_param("echo '{input}'"),
            "echo ''\"${1}\"''"
        );
        assert_eq!(
            interpolate_shell_param(r#"echo \{input}"#),
            r#"echo \{input}"#
        );
        assert_eq!(
            interpolate_shell_param(r#"echo "\{input}""#),
            r#"echo "\{input}""#
        );
    }

    #[test]
    fn interpolate_plain_replaces_placeholders_verbatim() {
        assert_eq!(
            interpolate_plain("Xin chào {input:Tên} ({input})!", "Minh & An"),
            "Xin chào Minh & An (Minh & An)!"
        );
        assert_eq!(
            interpolate_plain("no placeholder", "ignored"),
            "no placeholder"
        );
        assert_eq!(
            interpolate_plain("broken {input", "ignored"),
            "broken {input"
        );
    }

    #[test]
    fn interpolate_url_replaces_placeholders_with_percent_encoded_input() {
        assert_eq!(
            interpolate_url(
                "https://www.google.com/search?q={input:Search Google}",
                "rust & tokio + 100%"
            ),
            "https://www.google.com/search?q=rust%20%26%20tokio%20%2B%20100%25"
        );
        assert_eq!(
            interpolate_url("https://example.com/{input}?q={input:Query}", "a/b c"),
            "https://example.com/a%2Fb%20c?q=a%2Fb%20c"
        );
        assert_eq!(
            interpolate_url("https://example.com/?q={input", "ignored"),
            "https://example.com/?q={input"
        );
    }
}
