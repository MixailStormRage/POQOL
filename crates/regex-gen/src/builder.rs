//! High-level AST builders converting user modifier selections, numeric overrides, excludes,
//! and MIXED optional alternatives into optimized [`AstNode`] trees.

use std::collections::{BTreeMap, HashMap, HashSet};

use core_types::Locale;

use crate::ast::{
    AstNode, MixedOrOptions, MultiRangeSlot, SignPrefix, and, exclude, literal, literal_with_id,
    mixed_or, multi_range, or,
};
use crate::model::{AffixType, GameToken, SearchLogic};

/// Optional `min`/`max` override for one placeholder slot.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SlotRangeOverride {
    pub min: Option<u32>,
    pub max: Option<u32>,
}

/// Numeric filter overrides attached to a token ID.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TokenRangeOverride {
    pub min: Option<u32>,
    pub max: Option<u32>,
    pub filter_slot_index: usize,
    pub slot_overrides: HashMap<usize, SlotRangeOverride>,
}

/// Options controlling AST construction from selected tokens.
#[derive(Debug, Clone)]
pub struct BuildSelectionOptions<'a> {
    pub excluded_ids: &'a HashSet<String>,
    pub global_min: Option<u32>,
    pub global_max: Option<u32>,
    pub round10: bool,
    pub locale: Locale,
    pub per_token_ranges: &'a HashMap<String, TokenRangeOverride>,
    pub search_logic: SearchLogic,
    pub threshold_enabled: bool,
}

/// Builds an [`AstNode`] from selected modifier tokens (handling `AND` / `OR`, family pooling,
/// `RANGE` / `MULTI_RANGE`, `regexPrefixContext`, and suppressed conflicting excludes).
#[must_use]
pub fn build_ast_from_selections(
    selected_tokens: &[GameToken],
    opts: &BuildSelectionOptions<'_>,
) -> Option<AstNode> {
    if selected_tokens.is_empty() {
        return None;
    }

    let want_all: Vec<&GameToken> = selected_tokens
        .iter()
        .filter(|t| !opts.excluded_ids.contains(&t.id))
        .collect();
    let suppressed_excludes = compute_suppressed_excludes(&want_all, opts.locale);

    let mut ranged_tokens = Vec::new();
    let mut non_ranged_tokens = Vec::new();
    for token in selected_tokens {
        if token.has_numeric_filter(opts.locale) {
            ranged_tokens.push(token);
        } else {
            non_ranged_tokens.push(token);
        }
    }

    let mut and_children = Vec::new();
    let mut or_children = Vec::new();
    let mut excluded_range_children = Vec::new();

    if !non_ranged_tokens.is_empty() {
        let want: Vec<&GameToken> = non_ranged_tokens
            .iter()
            .copied()
            .filter(|t| !opts.excluded_ids.contains(&t.id))
            .collect();
        let excl: Vec<&GameToken> = non_ranged_tokens
            .iter()
            .copied()
            .filter(|t| opts.excluded_ids.contains(&t.id))
            .collect();

        if !want.is_empty() {
            let lits: Vec<AstNode> = want
                .iter()
                .map(|t| build_literal_node(t, opts.locale, false, Some(&suppressed_excludes)))
                .collect();
            push_literals_with_family_logic(
                &want,
                lits,
                opts.locale,
                opts.search_logic,
                false,
                &mut and_children,
                &mut or_children,
            );
        }
        if !excl.is_empty() {
            let lits: Vec<AstNode> = excl
                .iter()
                .map(|t| build_literal_node(t, opts.locale, true, None))
                .collect();
            push_literals_with_family_logic(
                &excl,
                lits,
                opts.locale,
                opts.search_logic,
                true,
                &mut and_children,
                &mut or_children,
            );
        }
    }

    if !ranged_tokens.is_empty() {
        let propagated =
            propagate_family_ranges(&ranged_tokens, opts.per_token_ranges, opts.locale);
        let tokens_with_slots: Vec<(&GameToken, Vec<EffectiveSlot>)> = ranged_tokens
            .iter()
            .copied()
            .map(|t| {
                let slots =
                    get_effective_range_per_slot(t, opts.global_min, opts.global_max, &propagated);
                (t, slots)
            })
            .collect();

        let any_has_range = tokens_with_slots.iter().any(|(_, slots)| {
            slots
                .iter()
                .any(|s| s.min.is_some_and(|v| v > 0) || s.max.is_some_and(|v| v > 0))
        });

        if any_has_range {
            let mut handled_ids = HashSet::new();
            build_ranged_nodes(
                &tokens_with_slots,
                opts,
                &propagated,
                &suppressed_excludes,
                &mut handled_ids,
                &mut and_children,
                &mut or_children,
                &mut excluded_range_children,
            );

            let orphans: Vec<&GameToken> = ranged_tokens
                .iter()
                .copied()
                .filter(|t| !handled_ids.contains(&t.id))
                .collect();
            push_ranged_as_literals(
                &orphans,
                opts.excluded_ids,
                opts.locale,
                opts.search_logic,
                &suppressed_excludes,
                &mut and_children,
                &mut or_children,
            );
        } else {
            push_ranged_as_literals(
                &ranged_tokens,
                opts.excluded_ids,
                opts.locale,
                opts.search_logic,
                &suppressed_excludes,
                &mut and_children,
                &mut or_children,
            );
        }
    }

    if !or_children.is_empty() {
        if opts.search_logic == SearchLogic::Or {
            if or_children.len() == 1 {
                and_children.push(or_children.pop().unwrap());
            } else {
                and_children.push(or(or_children));
            }
        } else {
            and_children.extend(or_children);
        }
    }

    if !excluded_range_children.is_empty() {
        let excl_inner = if excluded_range_children.len() == 1 {
            excluded_range_children.pop().unwrap()
        } else {
            or(excluded_range_children)
        };
        and_children.push(exclude(excl_inner));
    }

    match and_children.len() {
        0 => None,
        1 => and_children.pop(),
        _ => Some(and(and_children)),
    }
}

/// Builds a MIXED-mode AST (`"!BAD" "MUST1" "OPT1|OPT2"`) with `anchor_first_alt_only` enabled.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_mixed_ast_from_selections(
    must_tokens: &[GameToken],
    opt_tokens: &[GameToken],
    exclude_tokens: &[GameToken],
    excluded_ids: &HashSet<String>,
    global_min: Option<u32>,
    global_max: Option<u32>,
    locale: Locale,
    per_token_ranges: &HashMap<String, TokenRangeOverride>,
    threshold_enabled: bool,
) -> Option<AstNode> {
    let must_want: Vec<GameToken> = must_tokens
        .iter()
        .filter(|t| !excluded_ids.contains(&t.id))
        .cloned()
        .collect();
    let opt_want: Vec<GameToken> = opt_tokens
        .iter()
        .filter(|t| !excluded_ids.contains(&t.id))
        .cloned()
        .collect();

    let mut seen_excl = HashSet::new();
    let mut excluded = Vec::new();
    for t in must_tokens
        .iter()
        .chain(opt_tokens.iter())
        .filter(|t| excluded_ids.contains(&t.id))
        .chain(exclude_tokens.iter())
    {
        if seen_excl.insert(t.id.clone()) {
            excluded.push(t.clone());
        }
    }

    if must_want.is_empty() && opt_want.is_empty() && excluded.is_empty() {
        return None;
    }

    let mut and_children = Vec::new();

    if !excluded.is_empty() {
        let lits: Vec<AstNode> = excluded
            .iter()
            .map(|t| build_literal_node(t, locale, true, None))
            .collect();
        if lits.len() == 1 {
            and_children.push(exclude(lits.into_iter().next().unwrap()));
        } else {
            and_children.push(exclude(or(lits)));
        }
    }

    let empty_set = HashSet::new();
    if !must_want.is_empty() {
        let must_opts = BuildSelectionOptions {
            excluded_ids: &empty_set,
            global_min,
            global_max,
            round10: true,
            locale,
            per_token_ranges,
            search_logic: SearchLogic::And,
            threshold_enabled,
        };
        if let Some(must_ast) = build_ast_from_selections(&must_want, &must_opts) {
            if let AstNode::And(children) = must_ast {
                and_children.extend(children);
            } else {
                and_children.push(must_ast);
            }
        }
    }

    if !opt_want.is_empty() {
        let opt_opts = BuildSelectionOptions {
            excluded_ids: &empty_set,
            global_min,
            global_max,
            round10: true,
            locale,
            per_token_ranges,
            search_logic: SearchLogic::Or,
            threshold_enabled,
        };
        if let Some(opt_ast) = build_ast_from_selections(&opt_want, &opt_opts) {
            let opt_children = match opt_ast {
                AstNode::Or(children) => children,
                other => vec![other],
            };
            and_children.push(mixed_or(
                opt_children,
                MixedOrOptions {
                    anchor_first_alt_only: true,
                },
            ));
        }
    }

    match and_children.len() {
        0 => None,
        1 => and_children.pop(),
        _ => Some(and(and_children)),
    }
}

/// Truncates `Literal` leaves inside `MIXED_OR` groups to at most `max_chars` Unicode characters
/// to keep combined-mode patterns inside PoE 2's 250-character budget (KI#46 mitigation).
#[must_use]
pub fn truncate_mixed_or_literals(node: &AstNode, max_chars: usize) -> AstNode {
    match node {
        AstNode::And(children) => AstNode::And(
            children
                .iter()
                .map(|c| truncate_mixed_or_literals(c, max_chars))
                .collect(),
        ),
        AstNode::Or(children) => AstNode::Or(
            children
                .iter()
                .map(|c| truncate_mixed_or_literals(c, max_chars))
                .collect(),
        ),
        AstNode::MixedOr { children, options } => {
            let trimmed = children
                .iter()
                .map(|child| match child {
                    AstNode::Literal { value, token_id } => {
                        let shortened: String = value.chars().take(max_chars).collect();
                        AstNode::Literal {
                            value: shortened,
                            token_id: token_id.clone(),
                        }
                    }
                    other => truncate_mixed_or_literals(other, max_chars),
                })
                .collect();
            AstNode::MixedOr {
                children: trimmed,
                options: *options,
            }
        }
        AstNode::Exclude(child) => {
            AstNode::Exclude(Box::new(truncate_mixed_or_literals(child, max_chars)))
        }
        other => other.clone(),
    }
}

/// Computes exclude substrings that must be suppressed because they match another wanted token.
#[must_use]
pub fn compute_suppressed_excludes(want_tokens: &[&GameToken], locale: Locale) -> HashSet<String> {
    let mut suppressed = HashSet::new();
    for (i, tok) in want_tokens.iter().enumerate() {
        let loc = tok.compile_locale(locale);
        let Some(excludes) = tok.regex_exclude.as_ref().map(|l| l.get_exact(loc)) else {
            continue;
        };
        for pat in excludes {
            for (j, other) in want_tokens.iter().enumerate() {
                if i == j {
                    continue;
                }
                let other_loc = other.compile_locale(locale);
                let other_regex = other.regex.get(other_loc);
                let other_raw = other.raw_text.get(other_loc);
                if other_regex.contains(pat.as_str()) || other_raw.contains(pat.as_str()) {
                    suppressed.insert(pat.clone());
                    break;
                }
            }
        }
    }
    suppressed
}

fn build_literal_node(
    token: &GameToken,
    preferred_locale: Locale,
    is_excluded: bool,
    suppressed: Option<&HashSet<String>>,
) -> AstNode {
    let loc = token.compile_locale(preferred_locale);
    let base = literal_with_id(token.regex.get(loc), &token.id);
    if is_excluded {
        return base;
    }

    let ctx_node = match token
        .regex_prefix_context
        .as_ref()
        .and_then(|c| c.get_exact(loc))
    {
        Some(ctx) => and(vec![literal(ctx), base]),
        None => base,
    };

    let filtered_excludes: Vec<String> = token
        .regex_exclude
        .as_ref()
        .map(|l| l.get_exact(loc))
        .unwrap_or(&[])
        .iter()
        .filter(|e| !suppressed.is_some_and(|s| s.contains(e.as_str())))
        .cloned()
        .collect();

    wrap_with_excludes(ctx_node, &filtered_excludes)
}

fn wrap_with_excludes(base: AstNode, excludes: &[String]) -> AstNode {
    match excludes.len() {
        0 => base,
        1 => and(vec![base, exclude(literal(&excludes[0]))]),
        _ => and(vec![
            base,
            exclude(or(excludes.iter().map(literal).collect())),
        ]),
    }
}

fn push_literals_with_family_logic(
    tokens: &[&GameToken],
    nodes: Vec<AstNode>,
    locale: Locale,
    search_logic: SearchLogic,
    is_excluded: bool,
    and_children: &mut Vec<AstNode>,
    or_children: &mut Vec<AstNode>,
) {
    if nodes.is_empty() {
        return;
    }
    if is_excluded {
        and_children.push(exclude(or(nodes)));
        return;
    }
    if search_logic == SearchLogic::Or {
        or_children.extend(nodes);
        return;
    }

    let mut family_order = Vec::new();
    let mut families: HashMap<String, Vec<AstNode>> = HashMap::new();
    for (tok, node) in tokens.iter().zip(nodes) {
        let fkey = tok.family_key.get(tok.compile_locale(locale)).to_owned();
        families
            .entry(fkey.clone())
            .or_insert_with(|| {
                family_order.push(fkey);
                Vec::new()
            })
            .push(node);
    }

    for fkey in family_order {
        let mut group = families.remove(&fkey).unwrap();
        if group.len() == 1 {
            and_children.push(group.pop().unwrap());
        } else {
            and_children.push(or(group));
        }
    }
}

#[derive(Debug, Clone)]
struct EffectiveSlot {
    slot_index: usize,
    min: Option<u32>,
    max: Option<u32>,
}

fn get_effective_range_per_slot(
    token: &GameToken,
    global_min: Option<u32>,
    global_max: Option<u32>,
    overrides: &HashMap<String, TokenRangeOverride>,
) -> Vec<EffectiveSlot> {
    let Some(ov) = overrides.get(&token.id) else {
        if global_min.is_none() && global_max.is_none() {
            return Vec::new();
        }
        return vec![EffectiveSlot {
            slot_index: 0,
            min: global_min,
            max: global_max,
        }];
    };

    if ov.slot_overrides.is_empty() {
        let min = ov.min.or(global_min);
        let max = ov.max.or(global_max);
        if min.is_none() && max.is_none() {
            return Vec::new();
        }
        return vec![EffectiveSlot {
            slot_index: ov.filter_slot_index,
            min,
            max,
        }];
    }

    let mut out = Vec::new();
    for idx in 0..token.ranges.len() {
        let slot_ov = ov.slot_overrides.get(&idx);
        let fallback_min = if idx == ov.filter_slot_index {
            ov.min
        } else {
            None
        };
        let fallback_max = if idx == ov.filter_slot_index {
            ov.max
        } else {
            None
        };
        let min = slot_ov.and_then(|s| s.min).or(fallback_min).or(global_min);
        let max = slot_ov.and_then(|s| s.max).or(fallback_max).or(global_max);
        if min.is_some() || max.is_some() {
            out.push(EffectiveSlot {
                slot_index: idx,
                min,
                max,
            });
        }
    }
    out
}

fn propagate_family_ranges(
    tokens: &[&GameToken],
    per_token_ranges: &HashMap<String, TokenRangeOverride>,
    locale: Locale,
) -> HashMap<String, TokenRangeOverride> {
    let mut out = per_token_ranges.clone();
    let mut families: HashMap<String, Vec<&GameToken>> = HashMap::new();
    for tok in tokens {
        let fkey = tok.family_key.get(tok.compile_locale(locale)).to_owned();
        families.entry(fkey).or_default().push(tok);
    }
    for members in families.values() {
        if let Some(ov) = members.iter().find_map(|m| per_token_ranges.get(&m.id)) {
            for m in members {
                out.entry(m.id.clone()).or_insert_with(|| ov.clone());
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_ranged_nodes(
    tokens_with_slots: &[(&GameToken, Vec<EffectiveSlot>)],
    opts: &BuildSelectionOptions<'_>,
    propagated: &HashMap<String, TokenRangeOverride>,
    suppressed: &HashSet<String>,
    handled_ids: &mut HashSet<String>,
    and_children: &mut Vec<AstNode>,
    or_children: &mut Vec<AstNode>,
    excluded_range_children: &mut Vec<AstNode>,
) {
    struct MultiGroup<'a> {
        suffix: String,
        slots: Vec<MultiRangeSlot>,
        exact: bool,
        is_excluded: bool,
        tokens: Vec<&'a GameToken>,
    }

    let mut multi_groups: BTreeMap<String, MultiGroup<'_>> = BTreeMap::new();
    let mut multi_token_ids = HashSet::new();

    for &(token, ref slots) in tokens_with_slots {
        if !token.has_multi_placeholder || slots.len() < 2 {
            continue;
        }
        let loc = token.compile_locale(opts.locale);
        let is_excluded = opts.excluded_ids.contains(&token.id);
        let is_per_token = propagated.contains_key(&token.id);

        let mut suffix = token.regex.get(loc).to_owned();
        if suffix.contains(')') || suffix.contains('—') {
            let tpl = token.raw_text_template.get(loc);
            if let Some(last) = tpl.split('#').next_back() {
                let cleaned = trim_leading_non_letters(last);
                if !cleaned.is_empty() && !cleaned.contains(')') && !cleaned.contains('—') {
                    suffix = cleaned.to_owned();
                }
            }
        }

        let mut multi_slots = Vec::new();
        for s in slots {
            let min_val = s.min.filter(|&v| v > 0);
            let max_val = s.max.filter(|&v| v > 0);
            if min_val.is_none() && max_val.is_none() {
                continue;
            }
            let prefix = get_prefix_for_slot(token, loc, s.slot_index);
            multi_slots.push(MultiRangeSlot {
                min: min_val,
                max: max_val,
                prefix,
            });
        }
        if multi_slots.len() < 2 {
            continue;
        }

        let slot_key: String = multi_slots
            .iter()
            .map(|s| format!("{}::{:?}::{:?}", s.prefix, s.min, s.max))
            .collect::<Vec<_>>()
            .join("||");
        let group_key = format!("{suffix}::{slot_key}::{is_per_token}::{is_excluded}");

        multi_groups
            .entry(group_key)
            .and_modify(|g| g.tokens.push(token))
            .or_insert(MultiGroup {
                suffix,
                slots: multi_slots,
                exact: is_per_token,
                is_excluded,
                tokens: vec![token],
            });
        multi_token_ids.insert(token.id.clone());
    }

    for group in multi_groups.into_values() {
        let mr = multi_range(
            group.slots,
            group.suffix,
            group.exact.then_some(true),
            opts.threshold_enabled,
        );
        let node = wrap_range_context_and_excludes(
            mr,
            &group.tokens,
            group.is_excluded,
            opts.locale,
            suppressed,
        );
        push_range_result(
            node,
            group.is_excluded,
            opts.search_logic,
            and_children,
            or_children,
            excluded_range_children,
        );
    }

    struct RangeGroup<'a> {
        suffixes: Vec<String>,
        prefix: String,
        min: Option<u32>,
        max: Option<u32>,
        exact: bool,
        is_excluded: bool,
        sign_prefix: Option<SignPrefix>,
        tokens: Vec<&'a GameToken>,
    }

    let mut range_groups: BTreeMap<String, RangeGroup<'_>> = BTreeMap::new();
    for &(token, ref slots) in tokens_with_slots {
        if multi_token_ids.contains(&token.id) {
            handled_ids.insert(token.id.clone());
            continue;
        }
        let loc = token.compile_locale(opts.locale);
        let suffix = token.regex.get(loc).to_owned();
        let is_per_token = propagated.contains_key(&token.id);
        let is_excluded = opts.excluded_ids.contains(&token.id);

        let mut any_slot = false;
        for slot in slots {
            let min_val = slot.min.filter(|&v| v > 0);
            let max_val = slot.max.filter(|&v| v > 0);
            if min_val.is_none() && max_val.is_none() {
                continue;
            }
            any_slot = true;
            let prefix = get_prefix_for_slot(token, loc, slot.slot_index);
            let sign_prefix = get_sign_prefix(token, loc);

            let group_key = format!(
                "{prefix}::{min_val:?}::{max_val:?}::{is_per_token}::slot{}::{is_excluded}::{sign_prefix:?}",
                slot.slot_index
            );
            range_groups
                .entry(group_key)
                .and_modify(|g| {
                    g.tokens.push(token);
                    if !g.suffixes.contains(&suffix) {
                        g.suffixes.push(suffix.clone());
                    }
                })
                .or_insert(RangeGroup {
                    suffixes: vec![suffix.clone()],
                    prefix,
                    min: min_val,
                    max: max_val,
                    exact: is_per_token,
                    is_excluded,
                    sign_prefix,
                    tokens: vec![token],
                });
        }
        if any_slot {
            handled_ids.insert(token.id.clone());
        }
    }

    for group in range_groups.into_values() {
        let suffix_str = group.suffixes.join("|");
        let number_at_start = group.tokens.iter().any(|t| {
            let tpl = t.raw_text_template.get(t.compile_locale(opts.locale));
            starts_with_number_placeholder(tpl)
        });
        let is_implicit = group.tokens.iter().any(|t| t.affix == AffixType::Implicit);
        let number_at_end = !number_at_start
            && group.tokens.iter().any(|t| {
                let tpl = t.raw_text_template.get(t.compile_locale(opts.locale));
                tpl.trim_end().ends_with('#')
            });
        let reversed = is_implicit || number_at_end;

        let num_followed_by_pct = group.tokens.iter().any(|t| {
            let tpl = t.raw_text_template.get(t.compile_locale(opts.locale));
            let trimmed = tpl.trim_start_matches('+');
            trimmed.starts_with("##%") || trimmed.starts_with("#%")
        });
        let num_ends_with_pct = group.tokens.iter().any(|t| {
            let tpl = t
                .raw_text_template
                .get(t.compile_locale(opts.locale))
                .trim_end();
            tpl.ends_with("#%")
        });

        let anchor_end =
            if !number_at_start && (num_followed_by_pct || (reversed && num_ends_with_pct)) {
                Some("%".to_owned())
            } else {
                None
            };

        let colon_anchor = !is_implicit
            && reversed
            && anchor_end.is_none()
            && group.tokens.iter().any(|t| {
                let tpl = t
                    .raw_text_template
                    .get(t.compile_locale(opts.locale))
                    .trim_end();
                tpl.ends_with(": ##")
                    || tpl.ends_with(": #")
                    || tpl.ends_with(":##")
                    || tpl.ends_with(":#")
            });

        let rnode = AstNode::Range {
            min: group.min,
            max: group.max,
            suffix: Some(suffix_str),
            prefix: (!group.prefix.is_empty()).then_some(group.prefix),
            exact: group.exact.then_some(true),
            anchor_start: !reversed && number_at_start,
            anchor_end,
            reversed,
            colon_anchor,
            threshold: opts.threshold_enabled,
            sign_prefix: group.sign_prefix,
        };

        let node = wrap_range_context_and_excludes(
            rnode,
            &group.tokens,
            group.is_excluded,
            opts.locale,
            suppressed,
        );
        push_range_result(
            node,
            group.is_excluded,
            opts.search_logic,
            and_children,
            or_children,
            excluded_range_children,
        );
    }
}

fn wrap_range_context_and_excludes(
    base: AstNode,
    tokens: &[&GameToken],
    is_excluded: bool,
    preferred_locale: Locale,
    suppressed: &HashSet<String>,
) -> AstNode {
    if is_excluded {
        return base;
    }

    let contexts: HashSet<String> = tokens
        .iter()
        .filter_map(|t| {
            let loc = t.compile_locale(preferred_locale);
            t.regex_prefix_context
                .as_ref()
                .and_then(|c| c.get_exact(loc))
                .map(str::to_owned)
        })
        .collect();

    let node = if contexts.len() == 1 {
        let ctx = contexts.into_iter().next().unwrap();
        and(vec![literal(ctx), base])
    } else {
        base
    };

    let mut excludes = Vec::new();
    for t in tokens {
        let loc = t.compile_locale(preferred_locale);
        if let Some(list) = t.regex_exclude.as_ref().map(|l| l.get_exact(loc)) {
            for pat in list {
                if !suppressed.contains(pat) && !excludes.contains(pat) {
                    excludes.push(pat.clone());
                }
            }
        }
    }

    wrap_with_excludes(node, &excludes)
}

fn push_range_result(
    node: AstNode,
    is_excluded: bool,
    logic: SearchLogic,
    and_children: &mut Vec<AstNode>,
    or_children: &mut Vec<AstNode>,
    excluded_range_children: &mut Vec<AstNode>,
) {
    if is_excluded {
        excluded_range_children.push(node);
    } else if logic == SearchLogic::Or {
        or_children.push(node);
    } else {
        and_children.push(node);
    }
}

fn push_ranged_as_literals(
    tokens: &[&GameToken],
    excluded_ids: &HashSet<String>,
    locale: Locale,
    search_logic: SearchLogic,
    suppressed: &HashSet<String>,
    and_children: &mut Vec<AstNode>,
    or_children: &mut Vec<AstNode>,
) {
    if tokens.is_empty() {
        return;
    }
    let want = dedup_by_regex(
        tokens
            .iter()
            .copied()
            .filter(|t| !excluded_ids.contains(&t.id))
            .collect(),
        locale,
    );
    let excl = dedup_by_regex(
        tokens
            .iter()
            .copied()
            .filter(|t| excluded_ids.contains(&t.id))
            .collect(),
        locale,
    );

    if !want.is_empty() {
        let lits: Vec<AstNode> = want
            .iter()
            .map(|t| build_literal_node(t, locale, false, Some(suppressed)))
            .collect();
        push_literals_with_family_logic(
            &want,
            lits,
            locale,
            search_logic,
            false,
            and_children,
            or_children,
        );
    }
    if !excl.is_empty() {
        let lits: Vec<AstNode> = excl
            .iter()
            .map(|t| build_literal_node(t, locale, true, None))
            .collect();
        push_literals_with_family_logic(
            &excl,
            lits,
            locale,
            search_logic,
            true,
            and_children,
            or_children,
        );
    }
}

fn dedup_by_regex(subset: Vec<&GameToken>, locale: Locale) -> Vec<&GameToken> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for t in subset {
        let key = t.regex.get(t.compile_locale(locale)).to_owned();
        if seen.insert(key) {
            unique.push(t);
        }
    }
    unique
}

fn get_prefix_for_slot(token: &GameToken, locale: Locale, slot_index: usize) -> String {
    if slot_index == 0 {
        if let Some(pre) = token.regex_prefix.get_exact(locale) {
            return pre.to_owned();
        }
        let tpl = token.raw_text_template.get(locale);
        if tpl.is_empty() || starts_with_number_placeholder(tpl) {
            return String::new();
        }
        let Some(first_hash) = tpl.find('#') else {
            return String::new();
        };
        if first_hash == 0 {
            return String::new();
        }
        return extract_tail_words(&tpl[..first_hash]);
    }

    if !token.has_multi_placeholder {
        return token.regex_prefix.get(locale).to_owned();
    }
    let tpl = token.raw_text_template.get(locale);
    if tpl.is_empty() {
        return String::new();
    }

    // Split by contiguous `#` runs.
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_hash = false;
    for ch in tpl.chars() {
        if ch == '#' {
            if !in_hash {
                parts.push(std::mem::take(&mut cur));
                in_hash = true;
            }
        } else {
            in_hash = false;
            cur.push(ch);
        }
    }
    parts.push(cur);

    parts
        .get(slot_index)
        .map(|seg| extract_tail_words(seg))
        .unwrap_or_default()
}

fn extract_tail_words(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(|c: char| !c.is_alphabetic());
    if trimmed.chars().count() < 2 {
        return String::new();
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.len() > 3 {
        let three = words[words.len() - 3..].join(" ");
        if three.chars().count() > 25 {
            let two = words[words.len() - 2..].join(" ");
            if two.chars().count() >= 2 {
                return two;
            }
        }
        return three;
    }
    trimmed.to_owned()
}

fn get_sign_prefix(token: &GameToken, locale: Locale) -> Option<SignPrefix> {
    let tpl = token.raw_text_template.get(locale);
    let chars: Vec<char> = tpl.chars().collect();
    for i in 0..chars.len().saturating_sub(1) {
        if chars[i + 1] == '#' {
            match chars[i] {
                '+' => return Some(SignPrefix::Plus),
                '-' => return Some(SignPrefix::Minus),
                _ => {}
            }
        }
    }
    None
}

fn starts_with_number_placeholder(tpl: &str) -> bool {
    let rest = tpl.trim_start_matches(['+', '-']);
    rest.starts_with('#')
}

fn trim_leading_non_letters(s: &str) -> &str {
    let start = s
        .char_indices()
        .find(|&(_, c)| c.is_alphabetic())
        .map_or(s.len(), |(idx, _)| idx);
    s[start..].trim()
}
