//! `winnow`-based parsers for structured lines in Path of Exile 2 clipboard item text.

use core_types::{DamageRange, ItemRequirements, ModGeneration, ModKind, StackSize, StatValue};
use winnow::ModalResult;
use winnow::Parser;
use winnow::ascii::{digit1, space0};
use winnow::combinator::{alt, delimited, opt, preceded, separated};
use winnow::token::{any, take_until, take_while};

use crate::locale_strings::ClientStrings;

/// Element tag optionally attached to a damage range (`(fire)`, `(cold)`, `(lightning)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageElement {
    Fire,
    Cold,
    Lightning,
    Chaos,
}

/// Parsed metadata from an advanced `Ctrl+Alt+C` header line `{ ... }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModHeaderInfo {
    pub kind_override: Option<ModKind>,
    pub generation: Option<ModGeneration>,
    pub affix_name: Option<String>,
    pub tier: Option<u32>,
    pub rank: Option<u32>,
    pub tags: Vec<String>,
    pub forgemarked: bool,
}

/// Strips PoE localization markup tags (`<<set:...>>` and `<if:...>{text}`) using `winnow`.
#[must_use]
pub fn clean_markup(input: &str) -> String {
    if !input.contains('<') {
        return input.trim().to_owned();
    }

    let mut rest = input;
    let mut out = String::with_capacity(input.len());

    while !rest.is_empty() {
        if rest.starts_with("<<")
            && let Ok((after, _)) = delimited::<_, _, _, _, winnow::error::ContextError, _, _, _>(
                "<<",
                take_until(0.., ">>"),
                ">>",
            )
            .parse_peek(rest)
        {
            rest = after;
            continue;
        }

        if rest.starts_with('<')
            && let Ok((after, (cond, body))) = (
                delimited::<_, _, _, _, winnow::error::ContextError, _, _, _>(
                    '<',
                    take_until(1.., '>'),
                    '>',
                ),
                delimited('{', take_until(0.., '}'), '}'),
            )
                .parse_peek(rest)
        {
            if cond.starts_with("if:") {
                out.push_str(body);
            }
            rest = after;
            continue;
        }

        if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }

    out.trim().to_owned()
}

/// Parses an unsigned integer that may contain thousands separators (`,`, space, NBSP).
fn grouped_uint_str<'i>(input: &mut &'i str) -> ModalResult<&'i str> {
    let start = *input;
    digit1.parse_next(input)?;
    loop {
        let checkpoint = *input;
        let sep = opt(alt((",", " ", "\u{00a0}"))).parse_next(input)?;
        if sep.is_some() {
            if let Ok(group) = digit1::<_, winnow::error::ContextError>.parse_next(input)
                && group.len() == 3
            {
                continue;
            }
            *input = checkpoint;
            break;
        }
        break;
    }
    let consumed = start.len() - input.len();
    Ok(&start[..consumed])
}

fn parse_grouped_u32_inner(input: &mut &str) -> ModalResult<u32> {
    let raw = grouped_uint_str.parse_next(input)?;
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    digits
        .parse::<u32>()
        .map_err(|_| winnow::error::ErrMode::Backtrack(winnow::error::ContextError::new()))
}

fn parse_signed_f64_inner(input: &mut &str) -> ModalResult<f64> {
    let sign = opt(alt(('+', '-'))).parse_next(input)?;
    let int_part = grouped_uint_str.parse_next(input)?;
    let frac_part = opt(preceded('.', digit1)).parse_next(input)?;

    let mut buf = String::with_capacity(int_part.len() + 8);
    if sign == Some('-') {
        buf.push('-');
    }
    for ch in int_part.chars() {
        if ch.is_ascii_digit() {
            buf.push(ch);
        }
    }
    if let Some(frac) = frac_part {
        buf.push('.');
        buf.push_str(frac);
    }

    buf.parse::<f64>()
        .map_err(|_| winnow::error::ErrMode::Backtrack(winnow::error::ContextError::new()))
}

/// Parses the leading unsigned integer in a property value (e.g. `"+29% (augmented)"` -> `29`).
#[must_use]
pub fn parse_leading_u32(text: &str) -> Option<u32> {
    let mut input = text.trim();
    preceded(opt('+'), parse_grouped_u32_inner)
        .parse_next(&mut input)
        .ok()
}

fn parse_leading_i32_inner(input: &mut &str) -> ModalResult<i32> {
    let sign = opt(alt(('+', '-'))).parse_next(input)?;
    let val = parse_grouped_u32_inner.parse_next(input)?;
    let signed = i32::try_from(val)
        .map_err(|_| winnow::error::ErrMode::Backtrack(winnow::error::ContextError::new()))?;
    Ok(if sign == Some('-') { -signed } else { signed })
}

/// Parses the leading signed integer in a property value (e.g. `"+34% (augmented)"` -> `34`, `"-10%"` -> `-10`).
#[must_use]
pub fn parse_leading_i32(text: &str) -> Option<i32> {
    let mut input = text.trim();
    parse_leading_i32_inner.parse_next(&mut input).ok()
}

/// Parses the leading float in a property value (e.g. `"9.40% (augmented)"` -> `9.4`).
#[must_use]
pub fn parse_leading_f64(text: &str) -> Option<f64> {
    let mut input = text.trim();
    parse_signed_f64_inner.parse_next(&mut input).ok()
}

/// Parses a weapon damage range such as `"414-1,043 (augmented)"` -> `DamageRange { min: 414.0, max: 1043.0 }`.
#[must_use]
pub fn parse_damage_range(text: &str) -> Option<DamageRange> {
    let mut input = text.trim();
    let (min, _, max) = (
        parse_grouped_u32_inner,
        (space0, alt(('-', '–')), space0),
        parse_grouped_u32_inner,
    )
        .parse_next(&mut input)
        .ok()?;
    Some(DamageRange {
        min: f64::from(min),
        max: f64::from(max),
    })
}

/// Parses comma-separated elemental damage entries:
/// `"27-36 (fire), 9-13 (cold), 5-82 (lightning)"`.
#[must_use]
pub fn parse_elemental_damage_list(text: &str) -> Vec<(DamageRange, Option<DamageElement>)> {
    let mut out = Vec::new();
    for part in text.split(',') {
        let trimmed = part.trim();
        let Some(range) = parse_damage_range(trimmed) else {
            continue;
        };
        let lower = trimmed.to_lowercase();
        let elem = if lower.contains("(fire)") || lower.contains("(огонь)") {
            Some(DamageElement::Fire)
        } else if lower.contains("(cold)") || lower.contains("(холод)") {
            Some(DamageElement::Cold)
        } else if lower.contains("(lightning)") || lower.contains("(молния)") {
            Some(DamageElement::Lightning)
        } else if lower.contains("(chaos)") || lower.contains("(хаос)") {
            Some(DamageElement::Chaos)
        } else {
            None
        };
        out.push((range, elem));
    }
    out
}

/// Parses `Stack Size` values like `"2,448/40"` or `"1 250/20"`.
#[must_use]
pub fn parse_stack_size(text: &str) -> Option<StackSize> {
    let mut input = text.trim();
    let (count, _, max) = (
        parse_grouped_u32_inner,
        (space0, '/', space0),
        parse_grouped_u32_inner,
    )
        .parse_next(&mut input)
        .ok()?;
    Some(StackSize { count, max })
}

/// Parses a `Requires:` / `Требуется:` line into [`ItemRequirements`].
///
/// Examples:
/// - `"Requires: Level 79, 89 (unmet) Str, 89 Dex"`
/// - `"Requires: 113 Intelligence"`
/// - `"Требуется: Уровень 60, 120 (не выполнено) Сила, 80 Ловк, 50 Инт"`
#[must_use]
pub fn parse_requirements(line: &str, cs: &ClientStrings) -> Option<ItemRequirements> {
    let rest = line.strip_prefix(cs.requires)?;
    let mut req = ItemRequirements::default();
    let mut matched_any = false;

    for segment in rest.split(',') {
        let seg = segment.trim();
        if seg.is_empty() {
            continue;
        }

        // Pattern A: "Level 79" / "Level 90 (unmet)" / "Уровень 60"
        if let Some(after_lvl) = seg.strip_prefix(cs.level_word)
            && let Some(level) = extract_first_u32(after_lvl)
        {
            req.level = Some(level);
            matched_any = true;
            continue;
        }

        // Pattern B: "89 (unmet) Str" / "113 Intelligence" / "120 (не выполнено) Сила"
        if let Some(val) = parse_leading_u32(seg) {
            if cs.str_words.iter().any(|w| contains_word(seg, w)) {
                req.str = Some(val);
                matched_any = true;
            } else if cs.dex_words.iter().any(|w| contains_word(seg, w)) {
                req.dex = Some(val);
                matched_any = true;
            } else if cs.int_words.iter().any(|w| contains_word(seg, w)) {
                req.int = Some(val);
                matched_any = true;
            }
        }
    }

    matched_any.then_some(req)
}

fn contains_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !c.is_alphanumeric())
        .any(|token| token.eq_ignore_ascii_case(word) || token == word)
}

fn extract_first_u32(text: &str) -> Option<u32> {
    let mut input = text;
    let _ = take_while::<_, _, winnow::error::ContextError>(0.., |c: char| !c.is_ascii_digit())
        .parse_next(&mut input)
        .ok()?;
    parse_grouped_u32_inner.parse_next(&mut input).ok()
}

/// Parses `Unidentified` / `Unidentified (Tier 4)` / `Неопознано (Ранг 4)`.
/// Returns `Some(tier_opt)` when the line matches.
#[must_use]
pub fn parse_unidentified(line: &str, cs: &ClientStrings) -> Option<Option<u32>> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix(cs.unidentified_prefix)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return Some(None);
    }

    let mut input = rest;
    let inner = delimited::<_, _, _, _, winnow::error::ContextError, _, _, _>(
        '(',
        take_until(1.., ')'),
        ')',
    )
    .parse_next(&mut input)
    .ok()?;
    let inner = inner.trim();
    if let Some(after_word) = inner.strip_prefix(cs.unidentified_tier_word)
        && let Some(tier) = extract_first_u32(after_word)
    {
        return Some(Some(tier));
    }

    None
}

/// Extracts level or tier from parenthesized base names:
/// - `"Uncut Skill Gem (Level 19)"` -> `Some(19)`
/// - `"Неогранённый камень умений (уровень 19)"` -> `Some(19)`
/// - `"Waystone (Tier 15)"` -> `Some(15)`
/// - `"Путевой камень (Ур. 15)"` -> `Some(15)`
#[must_use]
pub fn parse_parenthesized_number(name: &str) -> Option<u32> {
    let open = name.rfind('(')?;
    let mut input = &name[open..];
    let inner = delimited::<_, _, _, _, winnow::error::ContextError, _, _, _>(
        '(',
        take_until(1.., ')'),
        ')',
    )
    .parse_next(&mut input)
    .ok()?;
    extract_first_u32(inner)
}

/// Parses tablet remaining uses: `"17 uses remaining"` or `"Осталось зарядов - 10"` / `"Осталось использований: 10"`.
#[must_use]
pub fn parse_uses_remaining(line: &str) -> Option<u32> {
    let lower = line.trim().to_lowercase();
    if lower.ends_with("uses remaining") || lower.ends_with("use remaining") {
        return parse_leading_u32(line);
    }
    if lower.starts_with("осталось зарядов") || lower.starts_with("осталось использований")
    {
        return extract_first_u32(line);
    }
    None
}

/// Parses an advanced modifier description header line enclosed in `{ ... }`.
///
/// Examples:
/// - `{ Prefix Modifier "Merciless" (Tier: 1) — Damage, Physical, Attack }`
/// - `{ Fractured Suffix Modifier "of the Ice" (Tier: 2) — Elemental, Cold, Resistance }`
/// - `{ Desecrated Prefix Modifier "Razor-sharp" (Tier: 3) — Damage, Physical, Attack }`
/// - `{ Unique Modifier — Defences }`
/// - `{ Implicit Modifier }`
/// - `{ Префикс "Беспощадный" (Уровень: 1) — Урон, Физический, Атака }`
#[must_use]
pub fn parse_mod_header(line: &str, cs: &ClientStrings) -> Option<ModHeaderInfo> {
    let mut input = line.trim();
    let body = delimited::<_, _, _, _, winnow::error::ContextError, _, _, _>(
        '{',
        take_until(1.., '}'),
        '}',
    )
    .parse_next(&mut input)
    .ok()?;
    if !input.trim().is_empty() {
        return None;
    }

    let parts: Vec<&str> = body.split('\u{2014}').map(str::trim).collect();
    let head = *parts.first()?;

    let mut head_input = head;
    let raw_type = take_while::<_, _, winnow::error::ContextError>(1.., |c| c != '"' && c != '(')
        .parse_next(&mut head_input)
        .ok()?
        .trim();

    let affix_name = opt(preceded(
        space0,
        delimited::<_, _, _, _, winnow::error::ContextError, _, _, _>(
            '"',
            take_until(0.., '"'),
            '"',
        ),
    ))
    .parse_next(&mut head_input)
    .ok()
    .flatten()
    .filter(|s| !s.is_empty())
    .map(str::to_owned);

    let mut tier = None;
    let mut rank = None;
    while !head_input.trim().is_empty() {
        let _ = space0::<_, winnow::error::ContextError>.parse_next(&mut head_input);
        let Ok(paren) = delimited::<_, _, _, _, winnow::error::ContextError, _, _, _>(
            '(',
            take_until(1.., ')'),
            ')',
        )
        .parse_next(&mut head_input) else {
            break;
        };
        if let Some(after) = paren.strip_prefix(cs.tier_label) {
            tier = parse_leading_u32(after);
        } else if let Some(after) = paren.strip_prefix(cs.rank_label) {
            rank = parse_leading_u32(after);
        }
    }

    // Peel off optional modifiers prefixes: Fractured / Desecrated / Master Crafted / Crafted / Forgemarked
    let mut type_rest = raw_type;
    let mut kind_override = None;
    let mut forgemarked = false;

    loop {
        let before = type_rest;
        if let Some(after) = type_rest.strip_prefix(cs.fractured_modifier) {
            type_rest = after.trim();
            kind_override = Some(ModKind::Fractured);
        } else if let Some(after) = type_rest.strip_prefix(cs.desecrated_modifier) {
            type_rest = after.trim();
            if kind_override != Some(ModKind::Fractured) {
                kind_override = Some(ModKind::Desecrated);
            }
        } else if let Some(after) = type_rest.strip_prefix(cs.master_crafted_modifier) {
            type_rest = after.trim();
            if kind_override.is_none() {
                kind_override = Some(ModKind::Crafted);
            }
        } else if let Some(after) = type_rest.strip_prefix(cs.crafted_modifier) {
            type_rest = after.trim();
            if kind_override.is_none() {
                kind_override = Some(ModKind::Crafted);
            }
        } else if let Some(after) = type_rest.strip_prefix(cs.forgemarked_modifier) {
            type_rest = after.trim();
            forgemarked = true;
        }
        if type_rest == before {
            break;
        }
    }

    let mut generation = None;
    if type_rest == cs.prefix_modifier {
        generation = Some(ModGeneration::Prefix);
    } else if type_rest == cs.suffix_modifier {
        generation = Some(ModGeneration::Suffix);
    } else if type_rest == cs.implicit_modifier {
        generation = Some(ModGeneration::Implicit);
        kind_override.get_or_insert(ModKind::Implicit);
    } else if type_rest == cs.corrupted_modifier {
        generation = Some(ModGeneration::Corrupted);
        kind_override.get_or_insert(ModKind::Enchant);
    } else if type_rest == cs.enchant_modifier {
        generation = Some(ModGeneration::Enchant);
        kind_override.get_or_insert(ModKind::Enchant);
    } else if type_rest == cs.vaal_unique_modifier {
        generation = Some(ModGeneration::VaalUnique);
    } else if type_rest == cs.unique_modifier {
        generation = Some(ModGeneration::Unique);
    }

    // Optional second segment after em-dash: comma-separated tags (unless it's "% Increased" catalyst info).
    let mut tags = Vec::new();
    if let Some(&seg2) = parts.get(1)
        && !seg2.contains('%')
    {
        let mut tag_in = seg2;
        if let Ok(parsed_tags) = separated::<_, _, Vec<&str>, _, winnow::error::ContextError, _, _>(
            1..,
            take_while(1.., |c| c != ',').map(str::trim),
            (',', space0),
        )
        .parse_next(&mut tag_in)
        {
            tags = parsed_tags
                .into_iter()
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }

    Some(ModHeaderInfo {
        kind_override,
        generation,
        affix_name,
        tier,
        rank,
        tags,
        forgemarked,
    })
}

/// Parses a single numeric token with an optional `(min-max)` roll range using `winnow`.
///
/// Examples:
/// - `"173(170-179)"` -> `(StatValue { value: 173.0, min: Some(170.0), max: Some(179.0) }, false)`
/// - `"+4.4(3.81-4.4)"` -> `(StatValue { value: 4.4, min: Some(3.81), max: Some(4.4) }, true)`
/// - `"-11"` -> `(StatValue { value: -11.0, min: None, max: None }, false)`
fn parse_stat_value_token(input: &mut &str) -> ModalResult<(StatValue, bool)> {
    let has_plus = opt('+').parse_next(input)?.is_some();
    let value = if has_plus {
        // After an explicit '+', parse non-negative number
        let raw_int = grouped_uint_str.parse_next(input)?;
        let frac = opt(preceded('.', digit1)).parse_next(input)?;
        let mut buf: String = raw_int.chars().filter(char::is_ascii_digit).collect();
        if let Some(f) = frac {
            buf.push('.');
            buf.push_str(f);
        }
        buf.parse::<f64>()
            .map_err(|_| winnow::error::ErrMode::Backtrack(winnow::error::ContextError::new()))?
    } else {
        parse_signed_f64_inner.parse_next(input)?
    };

    let range = opt(delimited(
        '(',
        (
            parse_signed_f64_inner,
            alt(('-', '–')),
            parse_signed_f64_inner,
        ),
        ')',
    ))
    .parse_next(input)?;

    let stat_val = match range {
        Some((a, _, b)) => StatValue::with_range(value, a.min(b), a.max(b)),
        None => StatValue::plain(value),
    };

    Ok((stat_val, has_plus))
}

/// Extracts all [`StatValue`]s from a modifier line and produces a `#`-normalized template string.
///
/// Examples:
/// - `"173(170-179)% increased Physical Damage"` -> `("#% increased Physical Damage", [173 (170..179)])`
/// - `"+161(150-174) to maximum Life"` -> `("+# to maximum Life", [161 (150..174)])`
/// - `"Adds 54(37-55) to 94(63-94) Physical Damage"` -> `("Adds # to # Physical Damage", [54, 94])`
#[must_use]
pub fn parse_stat_line_values(line: &str) -> (String, Vec<StatValue>) {
    let mut input = line.trim();
    let mut template = String::with_capacity(input.len());
    let mut values = Vec::new();
    let mut prev_was_alnum = false;

    while !input.is_empty() {
        let starts_num = match input.as_bytes() {
            [b'0'..=b'9', ..] => true,
            [b'+' | b'-', b'0'..=b'9', ..] => !prev_was_alnum,
            _ => false,
        };

        if starts_num && !prev_was_alnum {
            let checkpoint = input;
            if let Ok((sv, has_plus)) = parse_stat_value_token.parse_next(&mut input) {
                if has_plus {
                    template.push('+');
                }
                template.push('#');
                values.push(sv);
                prev_was_alnum = true;
                continue;
            }
            input = checkpoint;
        }

        if let Ok(ch) = any::<_, winnow::error::ContextError>.parse_next(&mut input) {
            template.push(ch);
            prev_was_alnum = ch.is_alphanumeric();
        } else {
            break;
        }
    }

    (template, values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale_strings::{EN, RU};

    #[test]
    fn parses_grouped_damage_and_stack_sizes() {
        let dmg = parse_damage_range("414-1,043 (augmented)").expect("parse damage");
        assert_eq!(
            dmg,
            DamageRange {
                min: 414.0,
                max: 1043.0
            }
        );

        let stack = parse_stack_size("2,448/40").expect("parse stack");
        assert_eq!(
            stack,
            StackSize {
                count: 2448,
                max: 40
            }
        );

        let ru_stack = parse_stack_size("1 250/20").expect("parse ru stack");
        assert_eq!(
            ru_stack,
            StackSize {
                count: 1250,
                max: 20
            }
        );
    }

    #[test]
    fn parses_requirements_en_and_ru() {
        let en =
            parse_requirements("Requires: Level 79, 89 (unmet) Str, 89 Dex", &EN).expect("en req");
        assert_eq!(
            en,
            ItemRequirements {
                level: Some(79),
                str: Some(89),
                dex: Some(89),
                int: None,
            }
        );

        let ru = parse_requirements(
            "Требуется: Уровень 60, 120 (не выполнено) Сила, 80 Ловк, 50 Инт",
            &RU,
        )
        .expect("ru req");
        assert_eq!(
            ru,
            ItemRequirements {
                level: Some(60),
                str: Some(120),
                dex: Some(80),
                int: Some(50),
            }
        );
    }

    #[test]
    fn parses_advanced_mod_headers_en_and_ru() {
        let h = parse_mod_header(
            r#"{ Fractured Prefix Modifier "Electrocuting" (Tier: 2) — Damage, Elemental, Lightning, Attack }"#,
            &EN,
        )
        .expect("en header");
        assert_eq!(h.kind_override, Some(ModKind::Fractured));
        assert_eq!(h.generation, Some(ModGeneration::Prefix));
        assert_eq!(h.affix_name.as_deref(), Some("Electrocuting"));
        assert_eq!(h.tier, Some(2));
        assert_eq!(h.tags, vec!["Damage", "Elemental", "Lightning", "Attack"]);

        let h_ru = parse_mod_header(
            r#"{ Очернённое Суффикс "Аманаму" (Уровень: 1) — Стихии, Огонь, Хаос, Сопротивление }"#,
            &RU,
        )
        .expect("ru header");
        assert_eq!(h_ru.kind_override, Some(ModKind::Desecrated));
        assert_eq!(h_ru.generation, Some(ModGeneration::Suffix));
        assert_eq!(h_ru.affix_name.as_deref(), Some("Аманаму"));
        assert_eq!(h_ru.tier, Some(1));
        assert_eq!(h_ru.tags.len(), 4);
    }

    #[test]
    fn extracts_stat_values_and_normalizes_templates() {
        let (tpl, vals) = parse_stat_line_values("Adds 54(37-55) to 94(63-94) Physical Damage");
        assert_eq!(tpl, "Adds # to # Physical Damage");
        assert_eq!(
            vals,
            vec![
                StatValue::with_range(54.0, 37.0, 55.0),
                StatValue::with_range(94.0, 63.0, 94.0),
            ]
        );

        let (tpl2, vals2) =
            parse_stat_line_values("48(50-46)% reduced Duration of Bleeding on You");
        assert_eq!(tpl2, "#% reduced Duration of Bleeding on You");
        assert_eq!(vals2, vec![StatValue::with_range(48.0, 46.0, 50.0)]);

        let (tpl3, vals3) = parse_stat_line_values("+4.4(3.81-4.4)% to Critical Hit Chance");
        assert_eq!(tpl3, "+#% to Critical Hit Chance");
        assert_eq!(vals3, vec![StatValue::with_range(4.4, 3.81, 4.4)]);
    }

    #[test]
    fn cleans_poe_markup() {
        assert_eq!(
            clean_markup("<<set:MS>><<set:M>><if:MS>{Кольцо Разлома}<else>{Кольца Разлома}"),
            "Кольцо Разлома"
        );
    }
}
