use core_types::{Item, ItemRarity, ModGeneration, ModKind, ModScope, StatMod};
use slint::{Color, ModelRc, SharedString, VecModel};

use crate::ui::{AppWindow, ParsedModRow};

/// View-model projection of a parsed PoE 2 item ready to push to the Slint UI thread.
#[derive(Debug, Clone)]
pub struct InspectorView {
    pub status_text: String,
    pub title: String,
    pub subtitle: String,
    pub rarity_color: Color,
    pub meta_line: String,
    pub stats_line: String,
    pub flags_line: String,
    pub affix_summary: String,
    pub mod_rows: Vec<ModRowData>,
}

/// Thread-safe data for a single modifier row before converting to Slint `ParsedModRow`.
#[derive(Debug, Clone)]
pub struct ModRowData {
    pub badge: String,
    pub tier_text: String,
    pub text: String,
    pub meta_text: String,
    pub is_special: bool,
    pub is_local: bool,
}

impl InspectorView {
    /// Builds a formatted UI view from a parsed [`Item`] and capture source summary.
    #[must_use]
    pub fn from_item(item: &Item, status_text: String) -> Self {
        let title = item.display_name();
        let trade_cat = item.category.trade_category_id().unwrap_or("—");
        let subtitle = format!(
            "{} • {} ({trade_cat}) • {}",
            item.rarity.label(),
            item.category.label(),
            item.locale.code().to_uppercase(),
        );

        let rarity_color = rarity_color(item.rarity);
        let meta_line = build_meta_line(item);
        let stats_line = build_stats_line(item);
        let flags_line = build_flags_line(item);
        let affix_summary = build_affix_summary(item);
        let mod_rows = item.mods.iter().map(build_mod_row).collect();

        Self {
            status_text,
            title,
            subtitle,
            rarity_color,
            meta_line,
            stats_line,
            flags_line,
            affix_summary,
            mod_rows,
        }
    }

    /// Applies this view onto a live [`AppWindow`] (must be called on the Slint UI thread).
    pub fn apply_to(self, win: &AppWindow) {
        let rows: Vec<ParsedModRow> = self
            .mod_rows
            .into_iter()
            .map(|r| ParsedModRow {
                badge: SharedString::from(r.badge),
                tier_text: SharedString::from(r.tier_text),
                text: SharedString::from(r.text),
                meta_text: SharedString::from(r.meta_text),
                is_special: r.is_special,
                is_local: r.is_local,
            })
            .collect();

        win.set_has_parsed_item(true);
        win.set_capture_has_error(false);
        win.set_capture_status_text(self.status_text.into());
        win.set_item_title(self.title.into());
        win.set_item_subtitle(self.subtitle.into());
        win.set_item_rarity_color(self.rarity_color);
        win.set_item_meta_line(self.meta_line.into());
        win.set_item_stats_line(self.stats_line.into());
        win.set_item_flags_line(self.flags_line.into());
        win.set_item_affix_summary(self.affix_summary.into());
        win.set_parsed_mods(ModelRc::new(VecModel::from(rows)));
        win.set_active_tab(1);
    }
}

fn rarity_color(rarity: ItemRarity) -> Color {
    match rarity {
        ItemRarity::Normal => Color::from_rgb_u8(0xD8, 0xD8, 0xD8),
        ItemRarity::Magic => Color::from_rgb_u8(0x88, 0x88, 0xFF),
        ItemRarity::Rare => Color::from_rgb_u8(0xFF, 0xFF, 0x77),
        ItemRarity::Unique => Color::from_rgb_u8(0xAF, 0x60, 0x25),
        ItemRarity::Currency => Color::from_rgb_u8(0xAA, 0x9E, 0x82),
        ItemRarity::Gem => Color::from_rgb_u8(0x1B, 0xA2, 0x9B),
        ItemRarity::DivinationCard => Color::from_rgb_u8(0x0E, 0xBA, 0xFF),
        ItemRarity::Quest => Color::from_rgb_u8(0x4A, 0xE6, 0x3A),
        ItemRarity::Unknown => Color::from_rgb_u8(0xDF, 0xCF, 0x99),
    }
}

fn build_meta_line(item: &Item) -> String {
    let mut parts = Vec::new();
    if let Some(ilvl) = item.item_level {
        parts.push(format!("iLvl {ilvl}"));
    }
    if let Some(q) = item.quality {
        match &item.quality_type {
            Some(qt) => parts.push(format!("Quality +{q}% ({qt})")),
            None => parts.push(format!("Quality +{q}%")),
        }
    }
    if let Some(glvl) = item.gem_level {
        parts.push(format!("Gem Level {glvl}"));
    }
    if let Some(alvl) = item.area_level {
        parts.push(format!("Area Level {alvl}"));
    }
    if let Some(uses) = item.uses_remaining {
        parts.push(format!("Uses: {uses}"));
    }
    if let Some(stack) = item.stack_size {
        parts.push(format!("Stack: {}/{}", stack.count, stack.max));
    }
    if let Some(ref sockets) = item.sockets {
        if sockets.augment_sockets > 0 {
            parts.push(format!("Sockets: {}S", sockets.augment_sockets));
        } else if sockets.gem_sockets > 0 {
            parts.push(format!("Gem Sockets: {}", sockets.gem_sockets));
        }
    }
    if let Some(req) = item.requirements {
        let mut req_parts = Vec::new();
        if let Some(lvl) = req.level {
            req_parts.push(format!("Lv{lvl}"));
        }
        if let Some(v) = req.str {
            req_parts.push(format!("{v} Str"));
        }
        if let Some(v) = req.dex {
            req_parts.push(format!("{v} Dex"));
        }
        if let Some(v) = req.int {
            req_parts.push(format!("{v} Int"));
        }
        if !req_parts.is_empty() {
            parts.push(format!("Req: {}", req_parts.join(", ")));
        }
    }
    if let Some(ref note) = item.price_note {
        parts.push(format!("Note: {note}"));
    }
    parts.join(" • ")
}

fn build_stats_line(item: &Item) -> String {
    let mut parts = Vec::new();

    if let Some(ref w) = item.weapon {
        if let Some(total) = w.total_dps {
            if let Some(q20) = w.total_dps_q20
                && (q20 - total).abs() >= 0.05
            {
                parts.push(format!("DPS: {total:.1} (Q20: {q20:.1})"));
            } else {
                parts.push(format!("DPS: {total:.1}"));
            }
        }
        if let Some(pdps) = w.pdps {
            if let Some(pq20) = w.pdps_q20
                && (pq20 - pdps).abs() >= 0.05
            {
                parts.push(format!("pDPS: {pdps:.1} (Q20: {pq20:.1})"));
            } else {
                parts.push(format!("pDPS: {pdps:.1}"));
            }
        }
        if let Some(edps) = w.edps {
            parts.push(format!("eDPS: {edps:.1}"));
        }
        if let Some(aps) = w.attacks_per_second {
            parts.push(format!("APS: {aps:.2}"));
        }
        if let Some(crit) = w.crit_chance {
            parts.push(format!("Crit: {crit:.2}%"));
        }
        if let Some(reload) = w.reload_time {
            parts.push(format!("Reload: {reload:.2}s"));
        }
        if let Some(spirit) = w.spirit {
            parts.push(format!("Spirit: {spirit}"));
        }
    }

    if let Some(ref a) = item.armour {
        if let Some(ar) = a.armour {
            match a.armour_q20 {
                Some(q20) if q20 != ar => parts.push(format!("AR: {ar} (Q20: {q20})")),
                _ => parts.push(format!("AR: {ar}")),
            }
        }
        if let Some(ev) = a.evasion {
            match a.evasion_q20 {
                Some(q20) if q20 != ev => parts.push(format!("EV: {ev} (Q20: {q20})")),
                _ => parts.push(format!("EV: {ev}")),
            }
        }
        if let Some(es) = a.energy_shield {
            match a.energy_shield_q20 {
                Some(q20) if q20 != es => parts.push(format!("ES: {es} (Q20: {q20})")),
                _ => parts.push(format!("ES: {es}")),
            }
        }
        if let Some(block) = a.block_chance {
            parts.push(format!("Block: {block}%"));
        }
    }

    if let Some(ref ws) = item.waystone {
        if let Some(t) = ws.tier {
            parts.push(format!("Tier {t}"));
        }
        if let Some(r) = ws.revives {
            parts.push(format!("Revives: {r}"));
        }
        if let Some(p) = ws.pack_size {
            parts.push(format!("Pack: {p:+}%"));
        }
        if let Some(r) = ws.item_rarity {
            parts.push(format!("Rarity: {r:+}%"));
        }
        if let Some(d) = ws.waystone_drop_chance {
            parts.push(format!("Drop: {d:+}%"));
        }
    }

    parts.join(" • ")
}

fn build_flags_line(item: &Item) -> String {
    let mut flags = Vec::new();
    if item.flags.unidentified {
        match item.flags.unidentified_tier {
            Some(t) => flags.push(format!("Unidentified (Tier {t})")),
            None => flags.push("Unidentified".to_owned()),
        }
    }
    if item.flags.twice_corrupted {
        flags.push("Twice Corrupted".to_owned());
    } else if item.flags.corrupted {
        flags.push("Corrupted".to_owned());
    }
    if item.flags.unmodifiable {
        flags.push("Unmodifiable".to_owned());
    }
    if item.flags.mirrored {
        flags.push("Mirrored".to_owned());
    }
    if item.flags.sanctified {
        flags.push("Sanctified".to_owned());
    }
    if item.flags.fractured {
        flags.push("Fractured".to_owned());
    }
    if item.flags.desecrated {
        flags.push("Desecrated".to_owned());
    }
    if item.flags.forgemarked {
        flags.push("Forgemarked".to_owned());
    }
    if item.flags.foil {
        flags.push("Foil Unique".to_owned());
    }
    if item.flags.cannot_use {
        flags.push("Cannot Use".to_owned());
    }
    flags.join(" • ")
}

fn build_affix_summary(item: &Item) -> String {
    let total = item.mods.len();
    if item.has_advanced_mod_desc {
        format!(
            "{total} mods ({}P / {}S • Ctrl+Alt+C)",
            item.prefix_count(),
            item.suffix_count()
        )
    } else {
        format!("{total} mods (Ctrl+C)")
    }
}

fn build_mod_row(stat_mod: &StatMod) -> ModRowData {
    let badge = match (stat_mod.kind, stat_mod.generation) {
        (ModKind::Fractured, Some(ModGeneration::Prefix)) => "FRAC P".to_owned(),
        (ModKind::Fractured, Some(ModGeneration::Suffix)) => "FRAC S".to_owned(),
        (ModKind::Desecrated, Some(ModGeneration::Prefix)) => "DESC P".to_owned(),
        (ModKind::Desecrated, Some(ModGeneration::Suffix)) => "DESC S".to_owned(),
        (ModKind::Explicit, Some(ModGeneration::Prefix)) => "PREFIX".to_owned(),
        (ModKind::Explicit, Some(ModGeneration::Suffix)) => "SUFFIX".to_owned(),
        (ModKind::Explicit, Some(ModGeneration::Unique)) => "UNIQUE".to_owned(),
        (ModKind::Explicit, Some(ModGeneration::VaalUnique)) => "VAAL".to_owned(),
        _ => stat_mod.kind.badge().to_owned(),
    };

    let tier_text = match stat_mod.tier {
        Some(t) => format!("T{t}"),
        None => String::new(),
    };

    let mut meta_parts = Vec::new();
    if let Some(ref name) = stat_mod.affix_name {
        meta_parts.push(format!("\"{name}\""));
    }
    if !stat_mod.tags.is_empty() {
        meta_parts.push(stat_mod.tags.join(", "));
    }
    if stat_mod.forgemarked {
        meta_parts.push("Forgemarked".to_owned());
    }
    if stat_mod.unscalable {
        meta_parts.push("Unscalable".to_owned());
    }

    let is_special = matches!(
        stat_mod.kind,
        ModKind::Fractured
            | ModKind::Desecrated
            | ModKind::Enchant
            | ModKind::Augment
            | ModKind::Veiled
    ) || stat_mod.forgemarked;

    ModRowData {
        badge,
        tier_text,
        text: stat_mod.raw_text.clone(),
        meta_text: meta_parts.join(" • "),
        is_special,
        is_local: stat_mod.scope == ModScope::Local,
    }
}
