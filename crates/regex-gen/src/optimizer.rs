//! 4-phase AST optimizer ported from `poe2-regex-ru-main`:
//! 1. Deduplicate identical regex values inside `OR` groups (`dedup:...`)
//! 2. Apply optimization table entries (including strict-subset FP guard & Path D rules)
//! 3. Safe end-of-suffix word truncation (`TRUNCATED_TAILS_SAFE` / `BLACKLIST`)
//! 4. Surgical removal of conflicting `EXCLUDE` leaves inside `OR` siblings

use std::collections::{BTreeMap, HashMap, HashSet};

use core_types::Locale;

use crate::ast::{AstNode, exclude, literal, or};
use crate::limits::get_char_count;
use crate::model::OptimizationEntry;

/// Verified-safe end-of-suffix word truncations (Russian stems).
pub const TRUNCATED_TAILS_SAFE: &[(&str, &str)] = &[
    ("эффективность монстров", "эффективн"),
    ("эффективность", "эффективн"),
    ("приспешников", "приспешник"),
    ("приспешника", "приспешник"),
    ("оглушения", "оглушен"),
    ("монстров", "монстр"),
    ("путевого", "путев"),
    ("путевые", "путев"),
    ("путевом", "путев"),
    ("глубина", "глубин"),
    ("глубины", "глубин"),
    ("флакона", "флакон"),
    ("бездны", "бездн"),
    ("бездна", "бездн"),
    ("хаосу", "хаос"),
];

/// Blacklisted substrings known to trigger false positives against item rarity labels/etc.
pub const TRUNCATED_TAILS_BLACKLIST: &[&str] = &["редкост", "редк", "провал"];

/// Runs all 4 optimization phases on `ast`.
#[must_use]
pub fn optimize(
    ast: &AstNode,
    optimization_table: &HashMap<String, OptimizationEntry>,
    locale: Locale,
) -> AstNode {
    let p1 = deduplicate_or_groups(ast);
    let p2 = apply_optimization_table(&p1, optimization_table, locale);
    let p3 = truncate_suffixes(&p2);
    remove_conflicting_excludes(&p3)
}

/// Truncates the end of `suffix` if it matches an entry in [`TRUNCATED_TAILS_SAFE`] and is
/// not in [`TRUNCATED_TAILS_BLACKLIST`].
#[must_use]
pub fn truncate_suffix(suffix: &str) -> String {
    for &(full, trunc) in TRUNCATED_TAILS_SAFE {
        if suffix == full && !TRUNCATED_TAILS_BLACKLIST.contains(&trunc) {
            return trunc.to_owned();
        }
    }

    // Sort longest first so "эффективность монстров" takes priority over "эффективность".
    let mut sorted = TRUNCATED_TAILS_SAFE.to_vec();
    sorted.sort_by_key(|(a, _)| std::cmp::Reverse(a.len()));

    for (full, trunc) in sorted {
        if !TRUNCATED_TAILS_BLACKLIST.contains(&trunc)
            && let Some(prefix) = suffix.strip_suffix(full)
        {
            return format!("{prefix}{trunc}");
        }
    }

    suffix.to_owned()
}

/// Returns `true` if `truncated` is in [`TRUNCATED_TAILS_SAFE`] and not blacklisted.
#[must_use]
pub fn is_truncation_safe(truncated: &str) -> bool {
    !TRUNCATED_TAILS_BLACKLIST.contains(&truncated)
        && TRUNCATED_TAILS_SAFE.iter().any(|&(_, t)| t == truncated)
}

/// Collects token IDs collapsed into `opt:...` optimization entries for UI indicators.
#[must_use]
pub fn collect_collapsed_token_ids(
    node: &AstNode,
    optimization_table: &HashMap<String, OptimizationEntry>,
) -> HashSet<String> {
    fn walk(n: &AstNode, table: &HashMap<String, OptimizationEntry>, out: &mut HashSet<String>) {
        match n {
            AstNode::And(children) | AstNode::Or(children) | AstNode::MixedOr { children, .. } => {
                for c in children {
                    walk(c, table, out);
                }
            }
            AstNode::Exclude(child) => walk(child, table, out),
            AstNode::Literal {
                value,
                token_id: Some(tid),
            } if tid.starts_with("opt:") => {
                for entry in table.values() {
                    if entry.regex.ru == *value || entry.regex.en == *value {
                        out.extend(entry.ids.iter().cloned());
                        break;
                    }
                }
            }
            AstNode::Literal { .. } | AstNode::Range { .. } | AstNode::MultiRange { .. } => {}
        }
    }

    let mut out = HashSet::new();
    walk(node, optimization_table, &mut out);
    out
}

/// Expands `"dedup:id1:id2"` into its constituent token IDs, ignoring `"opt:..."`.
#[must_use]
pub fn expand_token_id(token_id: Option<&str>) -> Vec<String> {
    let Some(id) = token_id else {
        return Vec::new();
    };
    if let Some(rest) = id.strip_prefix("dedup:") {
        rest.split('|').map(str::to_owned).collect()
    } else if id.starts_with("opt:") {
        Vec::new()
    } else {
        vec![id.to_owned()]
    }
}

/// Canonical structural key identifying whether two AST nodes compile identically.
#[must_use]
pub fn get_value_key(node: &AstNode) -> String {
    match node {
        AstNode::Literal { value, .. } => format!("L:{value}"),
        AstNode::Range {
            min,
            max,
            suffix,
            prefix,
            exact,
            anchor_start,
            anchor_end,
            reversed,
            colon_anchor,
            threshold,
            sign_prefix,
        } => format!(
            "R:{}:{}:{}:{}:{}:{:?}:{}:{}:{}:{}:{}",
            min.map_or_else(String::new, |v| v.to_string()),
            max.map_or_else(String::new, |v| v.to_string()),
            suffix.as_deref().unwrap_or(""),
            prefix.as_deref().unwrap_or(""),
            exact.map_or_else(String::new, |b| b.to_string()),
            sign_prefix,
            if *anchor_start { "^" } else { "" },
            anchor_end.as_deref().unwrap_or(""),
            if *reversed { "rv" } else { "" },
            if *colon_anchor { "ca" } else { "" },
            if *threshold { "th" } else { "" }
        ),
        AstNode::MultiRange {
            slots,
            suffix,
            exact,
            ..
        } => {
            let s = slots
                .iter()
                .map(|sl| {
                    format!(
                        "{}:{}:{}",
                        sl.min.map_or_else(String::new, |v| v.to_string()),
                        sl.max.map_or_else(String::new, |v| v.to_string()),
                        sl.prefix
                    )
                })
                .collect::<Vec<_>>()
                .join("|");
            format!(
                "MR:{s}:{suffix}:{}",
                exact.map_or_else(String::new, |b| b.to_string())
            )
        }
        AstNode::Or(children) => {
            let parts: Vec<String> = children.iter().map(get_value_key).collect();
            format!("O:{}", parts.join("|"))
        }
        AstNode::MixedOr { children, .. } => {
            let parts: Vec<String> = children.iter().map(get_value_key).collect();
            format!("MO:{}", parts.join("|"))
        }
        AstNode::And(children) => {
            let parts: Vec<String> = children.iter().map(get_value_key).collect();
            format!("A:{}", parts.join("|"))
        }
        AstNode::Exclude(child) => format!("E:{}", get_value_key(child)),
    }
}

/// Phase 1: Deduplicates nodes inside `OR` / `MIXED_OR` that compile to the same pattern.
#[must_use]
pub fn deduplicate_or_groups(node: &AstNode) -> AstNode {
    match node {
        AstNode::Or(children) => {
            let collapsed = collapse_or_children(children);
            if collapsed.len() == 1 {
                collapsed.into_iter().next().unwrap()
            } else {
                AstNode::Or(collapsed)
            }
        }
        AstNode::MixedOr { children, options } => AstNode::MixedOr {
            children: collapse_or_children(children),
            options: *options,
        },
        AstNode::And(children) => {
            AstNode::And(children.iter().map(deduplicate_or_groups).collect())
        }
        AstNode::Exclude(child) => AstNode::Exclude(Box::new(deduplicate_or_groups(child))),
        other => other.clone(),
    }
}

fn collapse_or_children(children: &[AstNode]) -> Vec<AstNode> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, (Vec<AstNode>, Vec<String>)> = HashMap::new();

    for child in children {
        let deduped = deduplicate_or_groups(child);
        let key = get_value_key(&deduped);
        let entry = groups.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            (Vec::new(), Vec::new())
        });
        collect_token_ids_from_node(&deduped, &mut entry.1);
        entry.0.push(deduped);
    }

    let mut out = Vec::with_capacity(order.len());
    for key in order {
        let (mut nodes, token_ids) = groups.remove(&key).unwrap();
        if nodes.len() == 1 {
            out.push(nodes.pop().unwrap());
        } else {
            let first = nodes.into_iter().next().unwrap();
            let dedup_id =
                (!token_ids.is_empty()).then(|| format!("dedup:{}", token_ids.join("|")));
            match first {
                AstNode::Literal { value, .. } => out.push(AstNode::Literal {
                    value,
                    token_id: dedup_id,
                }),
                other => out.push(update_dedup_token_id(other, dedup_id.as_deref())),
            }
        }
    }
    out
}

fn collect_token_ids_from_node(node: &AstNode, ids: &mut Vec<String>) {
    match node {
        AstNode::Literal {
            token_id: Some(tid),
            ..
        } => ids.extend(expand_token_id(Some(tid))),
        AstNode::And(children) => {
            for c in children {
                collect_token_ids_from_node(c, ids);
            }
        }
        _ => {}
    }
}

fn update_dedup_token_id(node: AstNode, dedup_id: Option<&str>) -> AstNode {
    let Some(did) = dedup_id else {
        return node;
    };
    if let AstNode::And(children) = node {
        let updated = children
            .into_iter()
            .map(|c| match c {
                AstNode::Literal {
                    value,
                    token_id: Some(_),
                } => AstNode::Literal {
                    value,
                    token_id: Some(did.to_owned()),
                },
                other => other,
            })
            .collect();
        AstNode::And(updated)
    } else {
        node
    }
}

/// Phase 2: Applies shared `optimizationTable` entries greedily by character savings.
#[must_use]
pub fn apply_optimization_table(
    ast: &AstNode,
    optimization_table: &HashMap<String, OptimizationEntry>,
    locale: Locale,
) -> AstNode {
    if optimization_table.is_empty() {
        return ast.clone();
    }

    let mut token_lengths: HashMap<String, usize> = HashMap::new();
    find_literals_in_or(ast, &mut token_lengths);
    if token_lengths.is_empty() {
        return ast.clone();
    }

    // Iterate entries in sorted key order so tie-breaking is completely deterministic.
    let sorted_table: BTreeMap<&String, &OptimizationEntry> = optimization_table.iter().collect();
    let selected_ids: HashSet<String> = token_lengths.keys().cloned().collect();

    struct Candidate<'a> {
        entry: &'a OptimizationEntry,
        savings: isize,
        matched_ids: HashSet<String>,
    }

    let mut candidates: Vec<Candidate<'_>> = Vec::new();
    for entry in sorted_table.values() {
        let mut matched_ids = HashSet::new();
        for id in &entry.ids {
            if selected_ids.contains(id) {
                matched_ids.insert(id.clone());
            }
        }
        if matched_ids.len() < 2 {
            continue;
        }

        let Some(shared_regex) = entry.regex.get_exact(locale) else {
            continue;
        };
        let is_strict_subset = matched_ids.len() < entry.ids.len();
        let is_path_d = has_top_level_alternation(shared_regex);
        if is_strict_subset && is_path_d {
            continue;
        }

        let opt_node = build_optimized_node(shared_regex, "temp", entry, locale);
        let optimized_len = approx_compiled_length(&opt_node) as isize;
        let individual_len: usize = matched_ids
            .iter()
            .filter_map(|id| token_lengths.get(id))
            .sum();
        let sep_saved = matched_ids.len().saturating_sub(1);
        let savings = (individual_len + sep_saved) as isize - optimized_len;

        if savings > 0 || is_path_d {
            let sort_savings = if is_path_d && savings <= 0 {
                0
            } else {
                savings
            };
            candidates.push(Candidate {
                entry,
                savings: sort_savings,
                matched_ids,
            });
        }
    }

    if candidates.is_empty() {
        return ast.clone();
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.savings));

    let mut used_ids: HashSet<String> = HashSet::new();
    let mut applied: Vec<(&OptimizationEntry, HashSet<String>)> = Vec::new();
    for cand in candidates {
        if cand.matched_ids.iter().any(|id| used_ids.contains(id)) {
            continue;
        }
        used_ids.extend(cand.matched_ids.iter().cloned());
        applied.push((cand.entry, cand.matched_ids));
    }

    let mut result = ast.clone();
    for (entry, matched_ids) in applied {
        let Some(opt_regex) = entry.regex.get_exact(locale) else {
            continue;
        };
        let mut keys: Vec<&str> = matched_ids.iter().map(String::as_str).collect();
        keys.sort_unstable();
        let opt_key = keys.join(":");
        result = replace_with_optimized(&result, &opt_key, &matched_ids, opt_regex, entry, locale);
    }

    result
}

fn find_literals_in_or(node: &AstNode, lengths: &mut HashMap<String, usize>) {
    match node {
        AstNode::Or(children) => {
            for child in children {
                let len = approx_compiled_length(child);
                match child {
                    AstNode::Literal {
                        token_id: Some(tid),
                        ..
                    } => {
                        for id in expand_token_id(Some(tid)) {
                            lengths.insert(id, len);
                        }
                    }
                    AstNode::And(grand) => {
                        for gc in grand {
                            if let AstNode::Literal {
                                token_id: Some(tid),
                                ..
                            } = gc
                            {
                                for id in expand_token_id(Some(tid)) {
                                    lengths.insert(id, len);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                find_literals_in_or(child, lengths);
            }
        }
        AstNode::And(children) | AstNode::MixedOr { children, .. } => {
            for c in children {
                find_literals_in_or(c, lengths);
            }
        }
        AstNode::Exclude(child) => find_literals_in_or(child, lengths),
        AstNode::Literal { .. } | AstNode::Range { .. } | AstNode::MultiRange { .. } => {}
    }
}

fn approx_compiled_length(node: &AstNode) -> usize {
    match node {
        AstNode::Literal { value, .. } => get_char_count(value) + 2,
        AstNode::And(children) => {
            let sum: usize = children.iter().map(approx_compiled_length).sum();
            sum + children.len().saturating_sub(1)
        }
        AstNode::Or(children) | AstNode::MixedOr { children, .. } => {
            let sum: usize = children.iter().map(approx_compiled_length).sum();
            sum + children.len().saturating_sub(1)
        }
        AstNode::Exclude(child) => 1 + approx_compiled_length(child),
        AstNode::Range { .. } | AstNode::MultiRange { .. } => 20,
    }
}

fn has_top_level_alternation(regex: &str) -> bool {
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
        if ch == '|' && depth == 0 {
            return true;
        }
        if ch == '\\' {
            i += 1;
        }
        i += 1;
    }
    false
}

fn build_optimized_node(
    optimized_regex: &str,
    opt_key: &str,
    entry: &OptimizationEntry,
    locale: Locale,
) -> AstNode {
    let regex_literal = AstNode::Literal {
        value: optimized_regex.to_owned(),
        token_id: Some(format!("opt:{opt_key}")),
    };

    let context = entry
        .regex_prefix_context
        .as_ref()
        .and_then(|c| c.get_exact(locale));
    let excludes = entry
        .regex_exclude
        .as_ref()
        .map(|l| l.get_exact(locale))
        .unwrap_or(&[]);

    if context.is_none() && excludes.is_empty() {
        return regex_literal;
    }

    let mut children = Vec::new();
    if let Some(ctx) = context {
        children.push(literal(ctx));
    }
    children.push(regex_literal);
    if excludes.len() == 1 {
        children.push(exclude(literal(&excludes[0])));
    } else if excludes.len() > 1 {
        children.push(exclude(or(excludes.iter().map(literal).collect())));
    }
    AstNode::And(children)
}

fn node_matches_optimization_set(node: &AstNode, ids: &HashSet<String>) -> bool {
    match node {
        AstNode::Literal {
            token_id: Some(tid),
            ..
        } => expand_token_id(Some(tid)).iter().any(|id| ids.contains(id)),
        AstNode::And(children) => children.iter().any(|c| match c {
            AstNode::Literal {
                token_id: Some(tid),
                ..
            } => expand_token_id(Some(tid)).iter().any(|id| ids.contains(id)),
            _ => false,
        }),
        _ => false,
    }
}

fn replace_with_optimized(
    ast: &AstNode,
    opt_key: &str,
    ids: &HashSet<String>,
    optimized_regex: &str,
    entry: &OptimizationEntry,
    locale: Locale,
) -> AstNode {
    match ast {
        AstNode::Or(children) => {
            let mut matched_any = false;
            let mut remaining = Vec::new();
            for child in children {
                if node_matches_optimization_set(child, ids) {
                    matched_any = true;
                } else {
                    remaining.push(child.clone());
                }
            }
            if !matched_any {
                return ast.clone();
            }
            let replacement = build_optimized_node(optimized_regex, opt_key, entry, locale);
            if remaining.is_empty() {
                replacement
            } else {
                let mut next = vec![replacement];
                next.extend(remaining);
                AstNode::Or(next)
            }
        }
        AstNode::And(children) => AstNode::And(
            children
                .iter()
                .map(|c| replace_with_optimized(c, opt_key, ids, optimized_regex, entry, locale))
                .collect(),
        ),
        AstNode::MixedOr { children, options } => AstNode::MixedOr {
            children: children
                .iter()
                .map(|c| replace_with_optimized(c, opt_key, ids, optimized_regex, entry, locale))
                .collect(),
            options: *options,
        },
        AstNode::Exclude(child) => AstNode::Exclude(Box::new(replace_with_optimized(
            child,
            opt_key,
            ids,
            optimized_regex,
            entry,
            locale,
        ))),
        other => other.clone(),
    }
}

/// Phase 3: Truncates verified-safe Russian suffixes in `Literal`, `Range`, and `MultiRange`.
#[must_use]
pub fn truncate_suffixes(node: &AstNode) -> AstNode {
    match node {
        AstNode::And(children) => AstNode::And(children.iter().map(truncate_suffixes).collect()),
        AstNode::Or(children) => AstNode::Or(children.iter().map(truncate_suffixes).collect()),
        AstNode::MixedOr { children, options } => AstNode::MixedOr {
            children: children.iter().map(truncate_suffixes).collect(),
            options: *options,
        },
        AstNode::Exclude(child) => AstNode::Exclude(Box::new(truncate_suffixes(child))),
        AstNode::Literal { value, token_id } => AstNode::Literal {
            value: truncate_suffix(value),
            token_id: token_id.clone(),
        },
        AstNode::Range {
            min,
            max,
            suffix,
            prefix,
            exact,
            anchor_start,
            anchor_end,
            reversed,
            colon_anchor,
            threshold,
            sign_prefix,
        } => AstNode::Range {
            min: *min,
            max: *max,
            suffix: suffix.as_deref().map(truncate_suffix),
            prefix: prefix.clone(),
            exact: *exact,
            anchor_start: *anchor_start,
            anchor_end: anchor_end.clone(),
            reversed: *reversed,
            colon_anchor: *colon_anchor,
            threshold: *threshold,
            sign_prefix: *sign_prefix,
        },
        AstNode::MultiRange {
            slots,
            suffix,
            exact,
            threshold,
        } => AstNode::MultiRange {
            slots: slots.clone(),
            suffix: truncate_suffix(suffix),
            exact: *exact,
            threshold: *threshold,
        },
    }
}

/// Phase 4: Surgically removes conflicting `EXCLUDE` literals inside `OR` / `MIXED_OR` siblings.
#[must_use]
pub fn remove_conflicting_excludes(node: &AstNode) -> AstNode {
    match node {
        AstNode::Or(children) => {
            let clean = clean_or_conflicts(children);
            if clean.len() == 1 {
                clean.into_iter().next().unwrap()
            } else {
                AstNode::Or(clean)
            }
        }
        AstNode::MixedOr { children, options } => AstNode::MixedOr {
            children: clean_or_conflicts(children),
            options: *options,
        },
        AstNode::And(children) => {
            AstNode::And(children.iter().map(remove_conflicting_excludes).collect())
        }
        AstNode::Exclude(child) => AstNode::Exclude(Box::new(remove_conflicting_excludes(child))),
        other => other.clone(),
    }
}

fn clean_or_conflicts(children: &[AstNode]) -> Vec<AstNode> {
    let processed: Vec<AstNode> = children.iter().map(remove_conflicting_excludes).collect();

    let mut all_literals: Vec<String> = Vec::new();
    for child in &processed {
        match child {
            AstNode::Literal { value, .. } => all_literals.push(value.clone()),
            AstNode::And(grand) => {
                for gc in grand {
                    if let AstNode::Literal { value, .. } = gc {
                        all_literals.push(value.clone());
                    }
                }
            }
            _ => {}
        }
    }

    if all_literals.is_empty() {
        return processed;
    }

    let mut out = Vec::new();
    for child in processed {
        if let AstNode::And(grand) = &child {
            let mut conflicts: HashSet<String> = HashSet::new();
            for gc in grand {
                if let AstNode::Exclude(inner) = gc {
                    for ex_val in collect_literal_values(inner) {
                        if all_literals.iter().any(|lit| lit.contains(&ex_val)) {
                            conflicts.insert(ex_val);
                        }
                    }
                }
            }

            if conflicts.is_empty() {
                out.push(child);
                continue;
            }

            let mut filtered = Vec::new();
            for gc in grand {
                if matches!(gc, AstNode::Exclude(_)) {
                    if let Some(cleaned) = remove_exclude_values(gc, &conflicts) {
                        filtered.push(cleaned);
                    }
                } else {
                    filtered.push(gc.clone());
                }
            }

            if filtered.len() == 1 {
                out.push(filtered.into_iter().next().unwrap());
            } else if !filtered.is_empty() {
                out.push(AstNode::And(filtered));
            }
        } else {
            out.push(child);
        }
    }

    out
}

fn collect_literal_values(node: &AstNode) -> Vec<String> {
    let mut vals = Vec::new();
    fn walk(n: &AstNode, vals: &mut Vec<String>) {
        match n {
            AstNode::Literal { value, .. } => vals.push(value.clone()),
            AstNode::And(c) | AstNode::Or(c) | AstNode::MixedOr { children: c, .. } => {
                for child in c {
                    walk(child, vals);
                }
            }
            AstNode::Exclude(inner) => walk(inner, vals),
            AstNode::Range { .. } | AstNode::MultiRange { .. } => {}
        }
    }
    walk(node, &mut vals);
    vals
}

fn remove_exclude_values(node: &AstNode, to_remove: &HashSet<String>) -> Option<AstNode> {
    let AstNode::Exclude(inner) = node else {
        return Some(node.clone());
    };
    match inner.as_ref() {
        AstNode::Literal { value, .. } => {
            if to_remove.contains(value) {
                None
            } else {
                Some(node.clone())
            }
        }
        AstNode::Or(children) => {
            let remaining: Vec<AstNode> = children
                .iter()
                .filter(
                    |c| !matches!(c, AstNode::Literal { value, .. } if to_remove.contains(value)),
                )
                .cloned()
                .collect();
            match remaining.len() {
                0 => None,
                1 => Some(exclude(remaining.into_iter().next().unwrap())),
                _ => Some(exclude(or(remaining))),
            }
        }
        _ => Some(node.clone()),
    }
}
