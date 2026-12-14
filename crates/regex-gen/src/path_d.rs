//! Path D transformations flattening `(...)` alternations into PoE 2-compatible top-level `|`
//! bridges (`"prefix.*A|prefix.*B"`).

/// Returns `true` when `regex` contains a `(...)` group containing `|` outside `[...]` classes.
#[must_use]
pub fn has_path_d_group(regex: &str) -> bool {
    let chars: Vec<char> = regex.chars().collect();
    let mut depth = 0i32;
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '[' {
            i += 1;
            while i < chars.len() && chars[i] != ']' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }

        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
        }

        if ch == '|' && depth > 0 {
            return true;
        }

        if ch == '\\' {
            i += 1;
        }
        i += 1;
    }

    false
}

/// Splits `regex` by top-level `|` (depth 0 outside `(...)` and `[...]`).
#[must_use]
pub fn split_top_level_alternation(regex: &str) -> Vec<String> {
    let chars: Vec<char> = regex.chars().collect();
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];

        if ch == '[' {
            current.push(ch);
            i += 1;
            while i < chars.len() && chars[i] != ']' {
                current.push(chars[i]);
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    current.push(chars[i]);
                }
                i += 1;
            }
            if i < chars.len() {
                current.push(chars[i]);
                i += 1;
            }
            continue;
        }

        if ch == '\\' {
            current.push(ch);
            if i + 1 < chars.len() {
                i += 1;
                current.push(chars[i]);
            }
            i += 1;
            continue;
        }

        if ch == '(' {
            depth += 1;
            current.push(ch);
            i += 1;
            continue;
        }
        if ch == ')' {
            depth -= 1;
            current.push(ch);
            i += 1;
            continue;
        }

        if ch == '|' && depth == 0 {
            parts.push(std::mem::take(&mut current));
            i += 1;
            continue;
        }

        current.push(ch);
        i += 1;
    }

    parts.push(current);
    parts
}

/// Flattens `prefix(A|B|C)suffix` groups into top-level `prefix.*A.*suffix|...` chains.
///
/// Preserves character classes like `[её]` and single-alternative groups like `pack(s)`.
/// Empty alternatives like `(ь|)` concatenate without adding `.*`.
#[must_use]
pub fn path_d_transform(regex: &str) -> String {
    let Some((prefix, group_contents, suffix)) = find_first_alternation_group(regex) else {
        return regex.to_owned();
    };

    let raw_alts = split_top_level_alternation(&group_contents);
    let mut transformed_alts = Vec::new();
    for alt in raw_alts {
        let nested = path_d_transform(&alt);
        transformed_alts.extend(split_top_level_alternation(&nested));
    }

    let transformed_suffix = path_d_transform(&suffix);
    let suffix_parts = split_top_level_alternation(&transformed_suffix);

    let mut out = Vec::new();
    for alt in &transformed_alts {
        for suf in &suffix_parts {
            out.push(combine_with_bridges(&prefix, alt, suf));
        }
    }

    out.join("|")
}

/// Distributes `prefix` and `end_anchor` into every top-level alternative of an outer-parenthesized
/// numeric alternation (`iter 125` fix: PoE 2 ignores `(A|B)` when placed after a `.*` bridge).
#[must_use]
pub fn distribute_alternation(prefix: &str, num_regex: &str, end_anchor: &str) -> String {
    if !num_regex.starts_with('(') || !num_regex.ends_with(')') {
        return format!("{prefix}{num_regex}{end_anchor}");
    }

    let chars: Vec<char> = num_regex.chars().collect();
    let mut depth = 0i32;
    let mut is_outer = true;
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 && idx + 1 != chars.len() {
                is_outer = false;
                break;
            }
        }
    }

    if !is_outer {
        return format!("{prefix}{num_regex}{end_anchor}");
    }

    let inner: String = chars[1..chars.len() - 1].iter().collect();
    let alts = split_top_level_alternation(&inner);
    if alts.len() <= 1 {
        return format!("{prefix}{num_regex}{end_anchor}");
    }

    alts.into_iter()
        .map(|alt| format!("{prefix}{alt}{end_anchor}"))
        .collect::<Vec<_>>()
        .join("|")
}

fn find_first_alternation_group(regex: &str) -> Option<(String, String, String)> {
    let chars: Vec<char> = regex.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '[' {
            i += 1;
            while i < chars.len() && chars[i] != ']' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }

        if ch == '(' {
            let mut depth = 1i32;
            let mut j = i + 1;
            while j < chars.len() && depth > 0 {
                let c = chars[j];
                if c == '[' {
                    j += 1;
                    while j < chars.len() && chars[j] != ']' {
                        if chars[j] == '\\' {
                            j += 1;
                        }
                        j += 1;
                    }
                    j += 1;
                    continue;
                }
                if c == '(' {
                    depth += 1;
                } else if c == ')' {
                    depth -= 1;
                } else if c == '\\' {
                    j += 1;
                }
                if depth > 0 {
                    j += 1;
                }
            }

            if depth != 0 {
                i += 1;
                continue;
            }

            let group_contents: String = chars[i + 1..j].iter().collect();
            let alts = split_top_level_alternation(&group_contents);
            if alts.len() < 2 {
                i = j + 1;
                continue;
            }

            let prefix: String = chars[..i].iter().collect();
            let suffix: String = chars[j + 1..].iter().collect();
            return Some((prefix, group_contents, suffix));
        }

        if ch == '\\' {
            i += 1;
        }
        i += 1;
    }

    None
}

fn combine_with_bridges(prefix: &str, alt: &str, suffix: &str) -> String {
    if alt.is_empty() {
        return format!("{prefix}{suffix}");
    }

    let mut result = alt.to_owned();
    if !prefix.is_empty() {
        let trimmed = prefix.trim_end();
        result = format!("{trimmed}.*{result}");
    }
    if !suffix.is_empty() {
        let trimmed = suffix.trim_start();
        result = format!("{result}.*{trimmed}");
    }
    result
}
