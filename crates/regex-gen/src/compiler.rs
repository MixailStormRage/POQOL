//! AST normalizer and PoE 2 regex dialect compiler.

use core_types::Locale;

use crate::ast::{AstNode, SignPrefix};
use crate::number_regex::{
    MAX_ENUMERATE_RANGE, generate_enumerated_range_regex, generate_max_number_regex,
    generate_number_regex,
};
use crate::path_d::distribute_alternation;

/// Compilation options passed to [`compile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompileOptions {
    pub locale: Locale,
    pub round10: bool,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            locale: Locale::Ru,
            round10: true,
        }
    }
}

/// Normalizes an [`AstNode`] prior to code emission (flattens nested `AND`, expands wide
/// ranges, and rewrites `AND`-in-`OR` patterns into same-block bridges/lookaheads).
#[must_use]
pub fn normalize_ast(node: &AstNode) -> AstNode {
    match node {
        AstNode::And(children) => {
            let mut flat = Vec::new();
            for child in children {
                let normalized = normalize_ast(child);
                if let AstNode::And(inner) = normalized {
                    flat.extend(inner);
                } else {
                    flat.push(normalized);
                }
            }
            AstNode::And(flat)
        }
        AstNode::Or(children) => AstNode::Or(normalize_or_children(children)),
        AstNode::MixedOr { children, options } => AstNode::MixedOr {
            children: normalize_or_children(children),
            options: *options,
        },
        AstNode::Exclude(child) => AstNode::Exclude(Box::new(normalize_ast(child))),
        AstNode::Range {
            min: Some(min),
            max: Some(max),
            suffix,
            prefix,
            exact,
            anchor_start,
            anchor_end,
            reversed,
            colon_anchor,
            threshold,
            sign_prefix,
        } => {
            if *threshold {
                return AstNode::Range {
                    min: Some(*min),
                    max: None,
                    suffix: suffix.clone(),
                    prefix: prefix.clone(),
                    exact: *exact,
                    anchor_start: *anchor_start,
                    anchor_end: anchor_end.clone(),
                    reversed: *reversed,
                    colon_anchor: *colon_anchor,
                    threshold: false,
                    sign_prefix: *sign_prefix,
                };
            }
            if max >= min && (max - min + 1) <= MAX_ENUMERATE_RANGE {
                return node.clone();
            }
            AstNode::And(vec![
                AstNode::Range {
                    min: Some(*min),
                    max: None,
                    suffix: suffix.clone(),
                    prefix: prefix.clone(),
                    exact: *exact,
                    anchor_start: *anchor_start,
                    anchor_end: anchor_end.clone(),
                    reversed: *reversed,
                    colon_anchor: *colon_anchor,
                    threshold: false,
                    sign_prefix: *sign_prefix,
                },
                AstNode::Range {
                    min: None,
                    max: Some(*max),
                    suffix: suffix.clone(),
                    prefix: prefix.clone(),
                    exact: *exact,
                    anchor_start: *anchor_start,
                    anchor_end: anchor_end.clone(),
                    reversed: *reversed,
                    colon_anchor: *colon_anchor,
                    threshold: false,
                    sign_prefix: *sign_prefix,
                },
            ])
        }
        AstNode::MultiRange {
            slots,
            suffix,
            exact,
            threshold,
        } => {
            let adjusted = slots
                .iter()
                .map(|slot| {
                    let mut next = slot.clone();
                    if *threshold {
                        next.max = None;
                    } else if let (Some(lo), Some(hi)) = (next.min, next.max)
                        && hi >= lo
                        && (hi - lo + 1) > MAX_ENUMERATE_RANGE
                    {
                        next.max = None;
                    }
                    next
                })
                .collect();
            AstNode::MultiRange {
                slots: adjusted,
                suffix: suffix.clone(),
                exact: *exact,
                threshold: *threshold,
            }
        }
        other => other.clone(),
    }
}

fn normalize_or_children(children: &[AstNode]) -> Vec<AstNode> {
    children
        .iter()
        .map(normalize_ast)
        .map(transform_and_inside_or)
        .collect()
}

fn transform_and_inside_or(node: AstNode) -> AstNode {
    let AstNode::And(ref children) = node else {
        return node;
    };

    let literals: Vec<(String, Option<String>)> = children
        .iter()
        .filter_map(|c| match c {
            AstNode::Literal { value, token_id } => Some((value.clone(), token_id.clone())),
            _ => None,
        })
        .collect();
    let excludes: Vec<&AstNode> = children
        .iter()
        .filter(|c| matches!(c, AstNode::Exclude(_)))
        .collect();

    if excludes.is_empty() {
        if literals.len() == children.len() {
            if literals.len() == 1 {
                return AstNode::Literal {
                    value: literals[0].0.clone(),
                    token_id: literals[0].1.clone(),
                };
            }
            if literals.len() >= 2 {
                let merged = literals
                    .iter()
                    .map(|(v, _)| v.as_str())
                    .collect::<Vec<_>>()
                    .join(".*");
                let token_id = literals.iter().find_map(|(_, id)| id.clone());
                return AstNode::Literal {
                    value: merged,
                    token_id,
                };
            }
        }
        return node;
    }

    if literals.is_empty()
        || excludes.len() != 1
        || literals.len() + excludes.len() != children.len()
    {
        return node;
    }

    let AstNode::Exclude(inner_box) = excludes[0] else {
        return node;
    };

    let exclude_values: Vec<String> = match inner_box.as_ref() {
        AstNode::Literal { value, .. } => vec![value.clone()],
        AstNode::Or(or_children) => {
            let mut vals = Vec::with_capacity(or_children.len());
            for child in or_children {
                if let AstNode::Literal { value, .. } = child {
                    vals.push(value.clone());
                } else {
                    return node;
                }
            }
            vals
        }
        _ => return node,
    };

    if exclude_values.is_empty() {
        return node;
    }

    let lookaheads: String = exclude_values
        .iter()
        .map(|v| format!("(?!.*{v})"))
        .collect();
    let merged_literals = literals
        .iter()
        .map(|(v, _)| v.as_str())
        .collect::<Vec<_>>()
        .join(".*");
    let token_id = literals.iter().find_map(|(_, id)| id.clone());

    AstNode::Literal {
        value: format!("^{lookaheads}.*{merged_literals}"),
        token_id,
    }
}

/// Compiles an [`AstNode`] into a PoE 2 search regex string.
#[must_use]
pub fn compile(ast: &AstNode, options: CompileOptions) -> String {
    let normalized = normalize_ast(ast);
    let inner = compile_inner(&normalized, options);
    if inner.is_empty() {
        return String::new();
    }
    if matches!(normalized, AstNode::And(_)) {
        inner
    } else {
        format!("\"{inner}\"")
    }
}

fn compile_inner(ast: &AstNode, options: CompileOptions) -> String {
    match ast {
        AstNode::And(children) => {
            let compiled: Vec<String> = children
                .iter()
                .map(|c| compile_inner(c, options))
                .filter(|s| !s.is_empty())
                .collect();
            compiled
                .into_iter()
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>()
                .join(" ")
        }
        AstNode::Or(children) => {
            let compiled: Vec<String> = children
                .iter()
                .map(|c| compile_inner(c, options))
                .filter(|s| !s.is_empty())
                .collect();
            compiled.join("|")
        }
        AstNode::MixedOr {
            children,
            options: mix_opts,
        } => {
            let mut compiled: Vec<String> = children
                .iter()
                .map(|c| compile_inner(c, options))
                .filter(|s| !s.is_empty())
                .collect();
            if compiled.is_empty() {
                return String::new();
            }
            if mix_opts.anchor_first_alt_only {
                for item in compiled.iter_mut().skip(1) {
                    if let Some(stripped) = item.strip_prefix('^') {
                        *item = stripped.to_owned();
                    }
                }
            }
            compiled.join("|")
        }
        AstNode::Exclude(child) => {
            let inner = compile_inner(child, options);
            if inner.is_empty() {
                String::new()
            } else {
                format!("!{inner}")
            }
        }
        AstNode::Literal { value, .. } => value.clone(),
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
            threshold: _,
            sign_prefix,
        } => {
            if min.is_none() && max.is_none() {
                return String::new();
            }

            let is_enumerated = min.is_some() && max.is_some();
            let use_round10 = !is_enumerated && *exact != Some(true) && options.round10;

            let compiled_suffix = suffix.as_ref().map(|s| {
                if s.contains('|') {
                    format!("({s})")
                } else {
                    s.clone()
                }
            });
            let anchor = if *reversed || !anchor_start { "" } else { "^" };
            let end_anchor = anchor_end.as_deref().unwrap_or("");
            let colon_prefix = if *reversed && *colon_anchor { ": " } else { "" };
            let sign = match sign_prefix {
                Some(SignPrefix::Plus) => r"\+",
                Some(SignPrefix::Minus) => "-",
                None => "",
            };

            let num_regex = match (min, max) {
                (Some(lo), Some(hi)) => match generate_enumerated_range_regex(*lo, *hi) {
                    Some(pat) => pat,
                    None => return String::new(),
                },
                (Some(lo), None) => generate_number_regex(&lo.to_string(), use_round10),
                (None, Some(hi)) => generate_max_number_regex(&hi.to_string(), use_round10),
                (None, None) => return String::new(),
            };
            if num_regex.is_empty() {
                return String::new();
            }

            format_range_pattern(
                &num_regex,
                compiled_suffix.as_deref(),
                prefix.as_deref(),
                anchor,
                end_anchor,
                *reversed,
                colon_prefix,
                sign,
            )
        }
        AstNode::MultiRange {
            slots,
            suffix,
            exact,
            threshold: _,
        } => {
            let mut parts = Vec::new();
            for slot in slots {
                if slot.min.is_none() && slot.max.is_none() {
                    continue;
                }
                let is_enumerated = slot.min.is_some() && slot.max.is_some();
                let use_round10 = !is_enumerated && *exact != Some(true) && options.round10;

                let num_regex = match (slot.min, slot.max) {
                    (Some(lo), Some(hi)) => match generate_enumerated_range_regex(lo, hi) {
                        Some(p) => p,
                        None => continue,
                    },
                    (Some(lo), None) => generate_number_regex(&lo.to_string(), use_round10),
                    (None, Some(hi)) => generate_max_number_regex(&hi.to_string(), use_round10),
                    (None, None) => continue,
                };
                if num_regex.is_empty() {
                    continue;
                }
                if slot.prefix.is_empty() {
                    parts.push(num_regex);
                } else {
                    parts.push(format!("{} {num_regex}", slot.prefix));
                }
            }

            if parts.is_empty() {
                return String::new();
            }

            let mut out = parts.join(".*");
            if !suffix.is_empty() {
                let compiled_suf = if suffix.contains('|') {
                    format!("({suffix})")
                } else {
                    suffix.clone()
                };
                out.push_str(".*");
                out.push_str(&compiled_suf);
            }
            out
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn format_range_pattern(
    num_regex: &str,
    compiled_suffix: Option<&str>,
    prefix: Option<&str>,
    anchor: &str,
    end_anchor: &str,
    reversed: bool,
    colon_prefix: &str,
    sign: &str,
) -> String {
    if let Some(suf) = compiled_suffix {
        if reversed {
            let full_prefix = format!("{suf}.*{colon_prefix}{sign}");
            return distribute_alternation(&full_prefix, num_regex, end_anchor);
        }
        if let Some(pfx) = prefix.filter(|p| !p.is_empty()) {
            return format!("{pfx} {sign}{num_regex}{end_anchor}.*{suf}");
        }
        return format!("{anchor}{sign}{num_regex}{end_anchor}.*{suf}");
    }

    if let Some(pfx) = prefix.filter(|p| !p.is_empty()) {
        format!("{pfx} {sign}{num_regex}{end_anchor}")
    } else {
        format!("{anchor}{sign}{num_regex}{end_anchor}")
    }
}
