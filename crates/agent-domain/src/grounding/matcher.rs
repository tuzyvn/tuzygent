use std::collections::BTreeSet;

fn normalize_for_similarity(s: &str) -> Vec<char> {
    let lower = s.to_lowercase();
    let collapsed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().collect()
}

/// Unicode-safe normalized Levenshtein similarity in `[0.0, 1.0]` after case/whitespace folding.
pub fn normalized_levenshtein_similarity(a: &str, b: &str) -> f64 {
    let ca = normalize_for_similarity(a);
    let cb = normalize_for_similarity(b);
    if ca.is_empty() && cb.is_empty() {
        return 1.0;
    }
    if ca.is_empty() || cb.is_empty() {
        return 0.0;
    }

    let max_len = ca.len().max(cb.len());
    let mut prev: Vec<usize> = (0..=cb.len()).collect();
    let mut curr = vec![0usize; cb.len() + 1];

    for (i, ch_a) in ca.iter().enumerate() {
        curr[0] = i + 1;
        for (j, ch_b) in cb.iter().enumerate() {
            let cost = usize::from(ch_a != ch_b);
            let del = prev[j + 1] + 1;
            let ins = curr[j] + 1;
            let sub = prev[j] + cost;
            curr[j + 1] = del.min(ins).min(sub);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let dist = prev[cb.len()];
    1.0 - (dist as f64) / (max_len as f64)
}

fn is_valid_ref_key_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':' | '/')
}

fn extract_bracket_refs(inner: &str, out: &mut BTreeSet<String>) {
    let trimmed = inner.trim();
    if trimmed.len() >= 4 && trimmed[..4].eq_ignore_ascii_case("ref:") {
        for part in trimmed[4..].split([',', ';']) {
            let key = part.trim();
            if !key.is_empty() {
                out.insert(key.to_string());
            }
        }
        return;
    }

    if trimmed.starts_with('@') {
        for part in trimmed.split([';', ',']) {
            let seg = part.trim();
            if let Some(after_at) = seg.strip_prefix('@') {
                let key: String = after_at
                    .chars()
                    .take_while(|&c| is_valid_ref_key_char(c))
                    .collect();
                if !key.is_empty() {
                    out.insert(key);
                }
            }
        }
    }
}

/// Extract Pandoc `[@k1; @k2]`, `[ref:key]`, and LaTeX `\cite{...}` / `\citep[...]{...}` keys.
pub fn extract_reference_keys(text: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(rel_end) = text[i + 1..].find(']') {
                let inner = &text[i + 1..i + 1 + rel_end];
                if !inner.contains('\n') {
                    extract_bracket_refs(inner, &mut keys);
                }
                i += rel_end + 2;
                continue;
            }
        } else if text[i..].starts_with("\\cite")
            || text[i..].starts_with("\\parencite")
            || text[i..].starts_with("\\textcite")
        {
            let mut cursor = i + 1;
            while cursor < bytes.len() && bytes[cursor].is_ascii_alphabetic() {
                cursor += 1;
            }
            while cursor < bytes.len() {
                while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                if cursor < bytes.len() && bytes[cursor] == b'[' {
                    if let Some(opt_end) = text[cursor + 1..].find(']') {
                        cursor += opt_end + 2;
                        continue;
                    }
                }
                break;
            }
            if cursor < bytes.len() && bytes[cursor] == b'{' {
                if let Some(brace_end) = text[cursor + 1..].find('}') {
                    let cite_body = &text[cursor + 1..cursor + 1 + brace_end];
                    for raw_key in cite_body.split(',') {
                        let k = raw_key.trim();
                        if !k.is_empty() {
                            keys.insert(k.to_string());
                        }
                    }
                    i = cursor + brace_end + 2;
                    continue;
                }
            }
        }
        let step = text[i..].chars().next().map_or(1, char::len_utf8);
        i += step;
    }

    keys
}
