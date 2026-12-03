use std::collections::BTreeSet;

use super::policy::normalize_command_str;

/// Return true when `pattern_expr` matches `command` as shell words, not a raw substring.
///
/// `pattern_expr` keeps the existing policy syntax: alternatives separated by `|`.
/// Matching is case-insensitive, collapses whitespace, strips quotes, and treats
/// short flag clusters and well-known long flags as the same option set.
pub(crate) fn command_matches_pattern(command: &str, pattern_expr: &str) -> bool {
    pattern_expr.split('|').any(|alternative| {
        let alternative = alternative.trim();
        !alternative.is_empty() && alternative_matches(command, alternative)
    })
}

fn alternative_matches(command: &str, pattern: &str) -> bool {
    if let Some(kind) = pattern.strip_prefix("struct:") {
        return structural_rule(command, kind);
    }
    if form_matches(command, pattern) {
        return true;
    }
    // Base64 is case-sensitive, so decode the original token before shell normalization.
    for token in command.split_whitespace() {
        let token = token.trim_matches(|ch: char| matches!(ch, '\'' | '"' | '`'));
        if let Some(decoded) = decode_base64_token(token) {
            if form_matches(&decoded, pattern) {
                return true;
            }
        }
    }
    false
}

fn structural_rule(command: &str, kind: &str) -> bool {
    match kind {
        "decode-to-shell" => decodes_into_shell(command),
        _ => false,
    }
}

fn form_matches(command: &str, pattern: &str) -> bool {
    let command = normalize_shell(command);
    let pattern = normalize_shell(pattern);
    if pattern.is_empty() {
        return false;
    }
    let pattern_words = tokenize(&pattern);
    if pattern_words.is_empty() {
        return false;
    }
    split_segments(&command).into_iter().any(|segment| {
        let words = tokenize(&segment);
        contains_in_order(&words, &pattern_words)
            || flag_cover(&words, &pattern_words)
            || bounded_phrase(segment.trim(), pattern.trim())
    })
}

fn decodes_into_shell(command: &str) -> bool {
    let segments: Vec<Vec<String>> = split_segments(&normalize_shell(command))
        .into_iter()
        .map(|segment| tokenize(&segment))
        .collect();
    let decodes = segments.iter().any(|segment| {
        segment.first().is_some_and(|argv0| argv0 == "base64")
            && segment
                .iter()
                .any(|word| word == "-d" || word == "--decode")
    });
    let shells = ["sh", "bash", "zsh", "dash", "ksh", "ash", "eval"];
    let into_shell = segments.iter().any(|segment| {
        segment
            .first()
            .is_some_and(|argv0| shells.contains(&argv0.as_str()))
    });
    decodes && into_shell
}

fn normalize_shell(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut cleaned = String::with_capacity(raw.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if matches!(ch, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}') {
            index += 1;
            continue;
        }
        if ch == '$' && consume_ifs(&chars, &mut index) {
            cleaned.push(' ');
            continue;
        }
        if matches!(ch, '\'' | '"' | '`' | '(' | ')') {
            cleaned.push(' ');
            index += 1;
            continue;
        }
        cleaned.push(ch);
        index += 1;
    }
    normalize_command_str(&cleaned)
}

fn consume_ifs(chars: &[char], index: &mut usize) -> bool {
    let rest: String = chars[*index + 1..].iter().collect();
    let lower = rest.to_ascii_lowercase();
    if lower.starts_with("{ifs}") {
        *index += 6;
        return true;
    }
    if lower.starts_with("ifs") {
        let boundary = chars.get(*index + 4).copied();
        if boundary.is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_') {
            *index += 4;
            return true;
        }
    }
    false
}

fn split_segments(command: &str) -> Vec<String> {
    let bytes = command.as_bytes();
    let mut segments = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        let width = operator_width(bytes, index);
        if width == 0 {
            index += 1;
            continue;
        }
        segments.push(command[start..index].to_string());
        index += width;
        start = index;
    }
    segments.push(command[start..].to_string());
    segments
}

fn operator_width(bytes: &[u8], index: usize) -> usize {
    match bytes[index] {
        b'\n' | b';' => 1,
        b'&' if bytes.get(index + 1) == Some(&b'&') => 2,
        b'|' if bytes.get(index + 1) == Some(&b'|') => 2,
        b'|' => 1,
        _ => 0,
    }
}

fn tokenize(command: &str) -> Vec<String> {
    command.split_whitespace().map(str::to_string).collect()
}

fn bounded_phrase(command: &str, pattern: &str) -> bool {
    if pattern.is_empty() || command.len() < pattern.len() {
        return false;
    }
    let command_bytes = command.as_bytes();
    let mut start = 0;
    while let Some(relative) = command[start..].find(pattern) {
        let index = start + relative;
        let end = index + pattern.len();
        if left_boundary(command_bytes, index) && right_boundary(command_bytes, end) {
            return true;
        }
        let step = command[index..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
        start = index + step;
    }
    false
}

fn left_boundary(bytes: &[u8], index: usize) -> bool {
    index == 0 || !bytes[index - 1].is_ascii_alphanumeric()
}

fn right_boundary(bytes: &[u8], index: usize) -> bool {
    index == bytes.len() || !bytes[index].is_ascii_alphanumeric()
}

fn contains_in_order(haystack: &[String], needle: &[String]) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut matched = 0;
    for word in haystack {
        if word == &needle[matched] {
            matched += 1;
            if matched == needle.len() {
                return true;
            }
        }
    }
    false
}

fn flag_cover(haystack: &[String], pattern: &[String]) -> bool {
    let Some((argv0, pattern_rest)) = pattern.split_first() else {
        return false;
    };
    let Some(position) = haystack.iter().position(|word| word == argv0) else {
        return false;
    };
    let (command_flags, command_positionals) = split_argv(argv0, &haystack[position + 1..]);
    let (pattern_flags, pattern_positionals) = split_argv(argv0, pattern_rest);
    pattern_flags.is_subset(&command_flags)
        && positionals_covered(&command_positionals, &pattern_positionals)
}

fn positionals_covered(haystack: &[String], needle: &[String]) -> bool {
    needle.is_empty() || contains_in_order(haystack, needle)
}

fn split_argv(argv0: &str, words: &[String]) -> (BTreeSet<String>, Vec<String>) {
    let mut flags = BTreeSet::new();
    let mut positionals = Vec::new();
    for word in words {
        if let Some(expanded) = expand_flag(argv0, word) {
            flags.extend(expanded);
        } else {
            positionals.push(word.clone());
        }
    }
    (flags, positionals)
}

fn expand_flag(argv0: &str, word: &str) -> Option<Vec<String>> {
    if word == "-" || !word.starts_with('-') {
        return None;
    }
    if let Some(body) = word.strip_prefix("--") {
        if body.is_empty() {
            return Some(vec!["--".to_string()]);
        }
        return Some(vec![canonical_flag(argv0, word)]);
    }
    let body = &word[1..];
    if (2..=3).contains(&body.len()) && body.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Some(
            body.chars()
                .map(|ch| canonical_flag(argv0, &format!("-{ch}")))
                .collect(),
        );
    }
    Some(vec![canonical_flag(argv0, word)])
}

fn canonical_flag(argv0: &str, flag: &str) -> String {
    match (argv0, flag) {
        ("rm" | "unlink", "--recursive" | "-r" | "-R") => "-r".to_string(),
        ("rm" | "unlink", "--force" | "-f") => "-f".to_string(),
        ("chmod" | "chown", "--recursive" | "-r" | "-R") => "-R".to_string(),
        ("base64", "--decode" | "-d") => "-d".to_string(),
        _ => flag.to_string(),
    }
}

fn decode_base64_token(token: &str) -> Option<String> {
    let bytes = token.as_bytes();
    if bytes.len() < 8 || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut decoded = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let (first, second, third, fourth) = (chunk[0], chunk[1], chunk[2], chunk[3]);
        if third == b'=' && fourth != b'=' {
            return None;
        }
        let a = base64_value(first)?;
        let b = base64_value(second)?;
        decoded.push((a << 2) | (b >> 4));
        if third != b'=' {
            let c = base64_value(third)?;
            decoded.push((b << 4) | (c >> 2));
            if fourth != b'=' {
                let d = base64_value(fourth)?;
                decoded.push((c << 6) | d);
            }
        }
    }
    let text = String::from_utf8(decoded).ok()?;
    let printable = text
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || (ch.is_ascii() && !ch.is_control()))
        .count();
    if text.chars().count() < 4 || printable * 5 < text.chars().count() * 4 {
        return None;
    }
    Some(text)
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        b'=' => None,
        _ => None,
    }
}
