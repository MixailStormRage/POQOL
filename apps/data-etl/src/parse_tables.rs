//! Type A `poe2db.tw` HTML `<table>` parser for Waystones, Tablets, Jewels, and Relics.

use core_types::Locale;
use regex_gen::model::{AffixType, GameToken, ModOrigin};
use scraper::{ElementRef, Html, Selector};

use crate::normalize::{TokenBuildParams, build_token, extract_segments_from_html, short_id_hash};

/// Parses a static `poe2db.tw` mod table inside tab container `tab_id` (or first filters table
/// when `tab_id` is `None`).
#[must_use]
pub fn parse_type_a_page(
    html: &str,
    category: &str,
    tab_id: Option<&str>,
    default_origin: ModOrigin,
    locale: Locale,
) -> Vec<GameToken> {
    let doc = Html::parse_document(html);
    let table_selector = Selector::parse("table.filters, table.table").unwrap();
    let tab_table = tab_id.and_then(|id| {
        let sel_str = format!("#{id} table");
        Selector::parse(&sel_str)
            .ok()
            .and_then(|sel| doc.select(&sel).next())
    });

    let Some(table) = tab_table.or_else(|| doc.select(&table_selector).next()) else {
        return Vec::new();
    };

    let layout = detect_column_layout(table);
    let tr_sel = Selector::parse("tbody tr").unwrap();
    let td_sel = Selector::parse("td").unwrap();
    let tag_sel = Selector::parse("[data-tag]").unwrap();
    let hover_sel = Selector::parse("[data-hover]").unwrap();

    let mut tokens = Vec::new();
    for row in table.select(&tr_sel) {
        let cells: Vec<ElementRef<'_>> = row.select(&td_sel).collect();
        if cells.is_empty() {
            continue;
        }

        let desc_idx = layout
            .description
            .unwrap_or_else(|| cells.len().saturating_sub(1));
        let Some(&desc_cell) = cells.get(desc_idx) else {
            continue;
        };

        let level = layout
            .level
            .and_then(|i| cells.get(i))
            .and_then(|c| c.text().collect::<String>().trim().parse::<u32>().ok())
            .unwrap_or(1);

        let (affix, row_origin) = layout
            .affix
            .and_then(|i| cells.get(i))
            .map(|c| parse_affix_and_origin(*c, default_origin))
            .unwrap_or((AffixType::Suffix, default_origin));

        let mut tags = Vec::new();
        for cell in &cells {
            for el in cell.select(&tag_sel) {
                if let Some(tag) = el.value().attr("data-tag")
                    && !tags.iter().any(|t| t == tag)
                {
                    tags.push(tag.to_owned());
                }
            }
        }

        let mod_code = row
            .select(&hover_sel)
            .filter_map(|el| el.value().attr("data-hover"))
            .find_map(extract_code_from_hover);

        let desc_html = desc_cell.inner_html();
        let segments = extract_segments_from_html(&desc_html);
        let seg_count = segments.len();

        for seg in segments {
            let base_id = match mod_code.as_deref() {
                Some(code) => format!("{category}.mod_{code}"),
                None => format!("{category}.mod_{}", short_id_hash(&seg.raw_text)),
            };
            let id = if seg_count > 1 {
                format!("{base_id}.{}", short_id_hash(&seg.raw_text))
            } else {
                base_id
            };

            tokens.push(build_token(
                TokenBuildParams {
                    id,
                    category,
                    origin: row_origin,
                    affix,
                    level,
                    tags: tags.clone(),
                    locale,
                },
                seg,
            ));
        }
    }

    tokens
}

#[derive(Default)]
struct ColumnLayout {
    level: Option<usize>,
    affix: Option<usize>,
    description: Option<usize>,
}

fn detect_column_layout(table: ElementRef<'_>) -> ColumnLayout {
    let mut layout = ColumnLayout::default();
    let th_sel = Selector::parse("thead th").unwrap();
    for (idx, th) in table.select(&th_sel).enumerate() {
        let lower = th.text().collect::<String>().trim().to_lowercase();
        if lower.contains("уровень") || lower.contains("level") {
            layout.level = Some(idx);
        } else if lower.contains("pre") || lower.contains("suf") || lower.contains("affix") {
            layout.affix = Some(idx);
        } else if lower.contains("описан") || lower.contains("description") || lower.contains("mod")
        {
            layout.description = Some(idx);
        }
    }
    layout
}

fn parse_affix_and_origin(
    cell: ElementRef<'_>,
    default_origin: ModOrigin,
) -> (AffixType, ModOrigin) {
    let text = cell.text().collect::<String>().trim().to_lowercase();
    if text.contains("corrupt") || text.contains("оскверн") {
        return (AffixType::Suffix, ModOrigin::Corrupted);
    }
    if text.contains("префикс") || text.contains("prefix") || text == "pre" {
        return (AffixType::Prefix, default_origin);
    }
    (AffixType::Suffix, default_origin)
}

fn extract_code_from_hover(hover: &str) -> Option<String> {
    let after = hover
        .split_once("Mods%2F")
        .or_else(|| hover.split_once("Mods/"))
        .map(|(_, r)| r)?;
    let code = after.split(['&', '\'', '"', '#']).next()?.trim();
    (!code.is_empty()).then_some(code.to_owned())
}
