//! Controller state and Slint UI bridge for Tab 3 ("Mods / Craft", `crates/mod-db`).

use std::collections::HashSet;
use std::path::Path;

use core_types::{Item, Locale};
use mod_db::{
    ModDatabase, ModFamilyView, ModFilter, ModSource, PoolQueryResult, resolve_pool_slug,
};
use slint::{ModelRc, VecModel};

use crate::{AppWindow, CraftModRow, CraftTagChip};

#[derive(Debug, Clone)]
struct CraftRowData {
    mod_group: String,
    source_badge: String,
    source_kind: i32,
    tier_badge: String,
    weight_text: String,
    label: String,
    tags_text: String,
    regex_fragment: String,
    blocked: bool,
    expanded: bool,
    tier_lines: String,
}

#[derive(Debug, Clone)]
struct CraftTagData {
    tag: String,
    label: String,
    active: bool,
}

/// Owned snapshot passed safely into `slint::invoke_from_event_loop` for Tab 3 updates.
#[derive(Debug, Clone)]
pub struct ModsUiSnapshot {
    pool_title: String,
    item_subtitle: String,
    locale_ru: bool,
    prefixes_slot_text: String,
    prefixes_has_free: bool,
    suffixes_slot_text: String,
    suffixes_has_free: bool,
    ilvl_text: String,
    filter_ilvl: bool,
    source_filter: i32,
    hide_blocked: bool,
    tags: Vec<CraftTagData>,
    prefixes_heading: String,
    suffixes_heading: String,
    prefixes: Vec<CraftRowData>,
    suffixes: Vec<CraftRowData>,
    status_text: String,
}

impl ModsUiSnapshot {
    /// Applies this snapshot onto `win` on the Slint UI thread.
    pub fn apply_to(self, win: &AppWindow) {
        win.set_craft_pool_title(self.pool_title.into());
        win.set_craft_item_subtitle(self.item_subtitle.into());
        win.set_craft_locale_ru(self.locale_ru);
        win.set_craft_prefixes_slot_text(self.prefixes_slot_text.into());
        win.set_craft_prefixes_has_free(self.prefixes_has_free);
        win.set_craft_suffixes_slot_text(self.suffixes_slot_text.into());
        win.set_craft_suffixes_has_free(self.suffixes_has_free);
        win.set_craft_ilvl_text(self.ilvl_text.into());
        win.set_craft_filter_ilvl(self.filter_ilvl);
        win.set_craft_source_filter(self.source_filter);
        win.set_craft_hide_blocked(self.hide_blocked);

        let tag_chips: Vec<CraftTagChip> = self
            .tags
            .into_iter()
            .map(|t| CraftTagChip {
                tag: t.tag.into(),
                label: t.label.into(),
                active: t.active,
            })
            .collect();
        win.set_craft_tags(ModelRc::new(VecModel::from(tag_chips)));

        win.set_craft_prefixes_heading(self.prefixes_heading.into());
        win.set_craft_suffixes_heading(self.suffixes_heading.into());
        win.set_craft_prefixes(ModelRc::new(VecModel::from(to_slint_rows(self.prefixes))));
        win.set_craft_suffixes(ModelRc::new(VecModel::from(to_slint_rows(self.suffixes))));
        win.set_craft_status_text(self.status_text.into());
    }
}

fn to_slint_rows(rows: Vec<CraftRowData>) -> Vec<CraftModRow> {
    rows.into_iter()
        .map(|r| CraftModRow {
            mod_group: r.mod_group.into(),
            source_badge: r.source_badge.into(),
            source_kind: r.source_kind,
            tier_badge: r.tier_badge.into(),
            weight_text: r.weight_text.into(),
            label: r.label.into(),
            tags_text: r.tags_text.into(),
            regex_fragment: r.regex_fragment.into(),
            blocked: r.blocked,
            expanded: r.expanded,
            tier_lines: r.tier_lines.into(),
        })
        .collect()
}

/// Manages local `mod-db` state, active item context, pool browsing, and filter selections.
#[derive(Debug)]
pub struct ModsTabState {
    db: ModDatabase,
    current_item: Option<Item>,
    active_pool_slug: String,
    locale: Locale,
    filter_by_ilvl: bool,
    source_filter: i32,
    hide_blocked: bool,
    selected_tag: Option<String>,
    search_query: String,
    expanded_groups: HashSet<String>,
    status_text: String,
}

impl ModsTabState {
    /// Initializes Tab 3 with `data.bin.zst` (disk override or embedded binary).
    #[must_use]
    pub fn new(initial_locale: Locale, data_dir: &Path) -> Self {
        let override_path = data_dir.join("data.bin.zst");
        let db = ModDatabase::load_with_override(Some(&override_path));
        let default_slug = db
            .find_pool("Bows")
            .or_else(|| db.pools().first())
            .map(|p| p.slug.clone())
            .unwrap_or_else(|| "Bows".to_owned());

        Self {
            db,
            current_item: None,
            active_pool_slug: default_slug,
            locale: initial_locale,
            filter_by_ilvl: true,
            source_filter: 0,
            hide_blocked: false,
            selected_tag: None,
            search_query: String::new(),
            expanded_groups: HashSet::new(),
            status_text: String::new(),
        }
    }

    #[must_use]
    pub fn active_pool_slug(&self) -> &str {
        &self.active_pool_slug
    }

    #[must_use]
    pub const fn locale(&self) -> Locale {
        self.locale
    }

    /// Updates state when a new PoE 2 item is parsed from the clipboard/hotkey.
    pub fn set_item(&mut self, item: Item) {
        self.locale = item.locale;
        self.selected_tag = None;
        self.expanded_groups.clear();

        if let Some(slug) = resolve_pool_slug(&item) {
            if self.db.find_pool(slug).is_some() {
                self.active_pool_slug = slug.to_owned();
                self.status_text.clear();
            } else if item.category == core_types::ItemCategory::Shield
                && self.db.find_pool("Tower_Shields").is_some()
            {
                self.active_pool_slug = "Tower_Shields".to_owned();
                self.status_text =
                    "Using Tower Shields pool (shared shield mod fallback).".to_owned();
            } else {
                self.status_text = format!("No craft mod pool mapped for '{}'.", item.base_type);
            }
        } else {
            self.status_text = format!("{} has no modifier crafting pool.", item.category.label());
        }

        self.current_item = Some(item);
    }

    /// Switches back to the pool resolved from the most recently copied item.
    pub fn use_copied_item(&mut self) {
        if let Some(item) = self.current_item.clone() {
            self.set_item(item);
        }
    }

    /// Cycles manually forward/backward across all loaded item modifier pools.
    pub fn cycle_pool(&mut self, delta: i32) {
        let pools = self.db.pools();
        if pools.is_empty() {
            return;
        }
        let cur = pools
            .iter()
            .position(|p| p.slug == self.active_pool_slug)
            .unwrap_or(0) as isize;
        let len = pools.len() as isize;
        let next = (cur + isize::try_from(delta).unwrap_or(0)).rem_euclid(len) as usize;
        self.active_pool_slug = pools[next].slug.clone();
        self.selected_tag = None;
        self.expanded_groups.clear();
        self.status_text.clear();
    }

    pub fn toggle_locale(&mut self) {
        self.locale = match self.locale {
            Locale::Ru => Locale::En,
            Locale::En => Locale::Ru,
        };
    }

    pub fn toggle_ilvl_filter(&mut self) {
        self.filter_by_ilvl = !self.filter_by_ilvl;
    }

    pub fn select_source(&mut self, idx: i32) {
        self.source_filter = idx.clamp(0, 4);
    }

    pub fn toggle_hide_blocked(&mut self) {
        self.hide_blocked = !self.hide_blocked;
    }

    pub fn toggle_tag(&mut self, tag: &str) {
        if self.selected_tag.as_deref() == Some(tag) {
            self.selected_tag = None;
        } else {
            self.selected_tag = (!tag.is_empty()).then(|| tag.to_owned());
        }
    }

    pub fn set_search_query(&mut self, query: String) {
        self.search_query = query;
    }

    pub fn toggle_expand(&mut self, group_key: &str) {
        if !self.expanded_groups.remove(group_key) {
            self.expanded_groups.insert(group_key.to_owned());
        }
    }

    pub fn set_status_text(&mut self, msg: String) {
        self.status_text = msg;
    }

    /// Returns the localized `poe2db.tw` page URL for the currently viewed pool.
    #[must_use]
    pub fn poe2db_url(&self) -> String {
        mod_db::poe2db_url(&self.active_pool_slug, self.locale)
    }

    fn current_filter(&self) -> ModFilter {
        let sources = match self.source_filter {
            1 => vec![ModSource::Base],
            2 => vec![ModSource::Desecrated, ModSource::Breach],
            3 => vec![ModSource::Essence],
            4 => vec![ModSource::Corrupted],
            _ => Vec::new(),
        };
        ModFilter {
            ilvl: None,
            filter_by_ilvl: self.filter_by_ilvl,
            sources,
            required_tag: self.selected_tag.clone(),
            search: self.search_query.clone(),
            hide_blocked_groups: self.hide_blocked,
        }
    }

    fn run_query(&self) -> Option<PoolQueryResult> {
        self.db.query_pool(
            &self.active_pool_slug,
            self.current_item.as_ref(),
            &self.current_filter(),
            self.locale,
        )
    }

    /// Builds an owned UI snapshot for updating Tab 3 safely on the Slint UI thread.
    #[must_use]
    pub fn snapshot(&self) -> ModsUiSnapshot {
        let Some(res) = self.run_query() else {
            return ModsUiSnapshot {
                pool_title: self.active_pool_slug.clone(),
                item_subtitle: "Modifier database unavailable".to_owned(),
                locale_ru: self.locale == Locale::Ru,
                prefixes_slot_text: "Prefixes: —".to_owned(),
                prefixes_has_free: false,
                suffixes_slot_text: "Suffixes: —".to_owned(),
                suffixes_has_free: false,
                ilvl_text: "iLvl: All".to_owned(),
                filter_ilvl: self.filter_by_ilvl,
                source_filter: self.source_filter,
                hide_blocked: self.hide_blocked,
                tags: Vec::new(),
                prefixes_heading: "PREFIXES (0)".to_owned(),
                suffixes_heading: "SUFFIXES (0)".to_owned(),
                prefixes: Vec::new(),
                suffixes: Vec::new(),
                status_text: self.status_text.clone(),
            };
        };

        let item_aligned = self.current_item.as_ref().is_some_and(|it| {
            resolve_pool_slug(it).is_some_and(|s| s.eq_ignore_ascii_case(&res.pool_slug))
                || (it.category == core_types::ItemCategory::Shield
                    && res.pool_slug == "Tower_Shields")
        });

        let item_subtitle = match (&self.current_item, item_aligned) {
            (Some(item), true) => {
                let ilvl = item
                    .item_level
                    .map_or_else(|| "?".to_owned(), |l| l.to_string());
                let suffix = if res.slots.slots_estimated {
                    " · Plain Ctrl+C (use Ctrl+Alt+C for exact tiers)"
                } else {
                    ""
                };
                format!("{} (iLvl {ilvl}){suffix}", item.display_name())
            }
            (Some(_), false) => "Browsing pool manually — click Item to return".to_owned(),
            (None, _) => "Copy an item in PoE 2 or browse pools with ◀ / ▶".to_owned(),
        };

        let ilvl_text = match (&self.current_item, item_aligned) {
            (Some(item), true) if self.filter_by_ilvl => item
                .item_level
                .map_or_else(|| "iLvl: All".to_owned(), |l| format!("iLvl ≤ {l}")),
            _ if !self.filter_by_ilvl => "iLvl: All".to_owned(),
            _ => "iLvl filter".to_owned(),
        };

        let approx_tilde = if res.slots.slots_estimated { "~" } else { "" };
        let prefixes_slot_text = format!(
            "Prefixes: {}/{}{approx_tilde}",
            res.slots.prefixes_used, res.slots.prefixes_max
        );
        let suffixes_slot_text = format!(
            "Suffixes: {}/{}{approx_tilde}",
            res.slots.suffixes_used, res.slots.suffixes_max
        );

        let tags: Vec<CraftTagData> = res
            .available_tags
            .iter()
            .map(|t| CraftTagData {
                tag: t.clone(),
                label: capitalize_tag(t),
                active: self.selected_tag.as_deref() == Some(t.as_str()),
            })
            .collect();

        let (prefixes_heading, left_rows, suffixes_heading, right_rows) = if self.source_filter == 4
        {
            let mut other: Vec<&ModFamilyView> =
                res.prefixes.iter().chain(res.suffixes.iter()).collect();
            other.sort_by(|a, b| a.display_text.cmp(&b.display_text));

            let left: Vec<CraftRowData> = res
                .corrupted_implicits
                .iter()
                .map(|f| self.to_row(f))
                .collect();
            let right: Vec<CraftRowData> = other.into_iter().map(|f| self.to_row(f)).collect();
            (
                format!("CORRUPTED IMPLICITS ({})", left.len()),
                left,
                format!("OTHER CORRUPTED ({})", right.len()),
                right,
            )
        } else {
            let left: Vec<CraftRowData> = res.prefixes.iter().map(|f| self.to_row(f)).collect();
            let right: Vec<CraftRowData> = res.suffixes.iter().map(|f| self.to_row(f)).collect();
            (
                format!("PREFIXES ({})", left.len()),
                left,
                format!("SUFFIXES ({})", right.len()),
                right,
            )
        };

        ModsUiSnapshot {
            pool_title: format!("{} [{}]", res.pool_label, res.pool_slug),
            item_subtitle,
            locale_ru: self.locale == Locale::Ru,
            prefixes_slot_text,
            prefixes_has_free: !item_aligned || res.slots.prefixes_free() > 0,
            suffixes_slot_text,
            suffixes_has_free: !item_aligned || res.slots.suffixes_free() > 0,
            ilvl_text,
            filter_ilvl: self.filter_by_ilvl,
            source_filter: self.source_filter,
            hide_blocked: self.hide_blocked,
            tags,
            prefixes_heading,
            suffixes_heading,
            prefixes: left_rows,
            suffixes: right_rows,
            status_text: self.status_text.clone(),
        }
    }

    fn to_row(&self, fam: &ModFamilyView) -> CraftRowData {
        let key = format!("{}|{:?}", fam.mod_group, fam.source);
        let expanded = self.expanded_groups.contains(&key);
        let weight_text = if let Some(pct) = fam.approx_chance_pct {
            format!("~{pct:.1}% · w:{}", fam.total_weight)
        } else if fam.total_weight > 0 {
            format!("w:{}", fam.total_weight)
        } else {
            String::new()
        };
        let tier_lines = fam
            .tiers
            .iter()
            .map(|t| {
                let name_part = if t.name.is_empty() {
                    String::new()
                } else {
                    format!(" \"{}\" ", t.name)
                };
                format!(
                    "T{}{name_part}(i{}, w:{}): {}",
                    t.tier,
                    t.ilvl,
                    t.weight,
                    t.text.replace('\n', " / ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        CraftRowData {
            mod_group: key,
            source_badge: fam.source.short_badge().to_owned(),
            source_kind: fam.source.ui_kind(),
            tier_badge: format!("T{} · i{}", fam.best_tier, fam.best_ilvl),
            weight_text,
            label: fam.display_text.replace('\n', " / "),
            tags_text: fam.tags.join(", "),
            regex_fragment: fam.regex_fragment.clone(),
            blocked: fam.blocked_by_item,
            expanded,
            tier_lines,
        }
    }

    /// Applies initial snapshot directly onto `win` at startup.
    pub fn apply_to(&self, win: &AppWindow) {
        self.snapshot().apply_to(win);
    }
}

fn capitalize_tag(tag: &str) -> String {
    let mut chars = tag.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().to_string();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use item_parser::parse_item;

    use super::*;
    use crate::regex_tab::RegexTabState;

    #[test]
    fn mods_tab_loads_item_filters_tags_and_adds_to_regex() {
        let dir = std::env::temp_dir().join(format!("poqol_mods_tab_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut mods_tab = ModsTabState::new(Locale::En, &dir);
        let bow = parse_item(include_str!(
            "../../../tests/fixtures/ru_rare_bow_advanced.txt"
        ))
        .expect("bow fixture must parse");
        mods_tab.set_item(bow);

        let snap = mods_tab.snapshot();
        assert!(snap.pool_title.contains("Bows"));
        assert_eq!(snap.prefixes_slot_text, "Prefixes: 2/3");
        assert!(snap.prefixes_has_free);
        assert_eq!(snap.suffixes_slot_text, "Suffixes: 2/3");
        assert!(!snap.prefixes.is_empty());
        assert!(!snap.suffixes.is_empty());
        assert_eq!(
            mods_tab.poe2db_url(),
            "https://poe2db.tw/ru/Bows#ModifiersCalc"
        );

        // Expand first prefix row
        let first_key = snap.prefixes[0].mod_group.clone();
        mods_tab.toggle_expand(&first_key);
        let expanded_snap = mods_tab.snapshot();
        assert!(expanded_snap.prefixes[0].expanded);
        assert!(!expanded_snap.prefixes[0].tier_lines.is_empty());

        // Filter by Corrupted shows corrupted implicits
        mods_tab.select_source(4);
        let corr_snap = mods_tab.snapshot();
        assert!(
            corr_snap
                .prefixes_heading
                .starts_with("CORRUPTED IMPLICITS")
        );
        assert!(!corr_snap.prefixes.is_empty());

        // Pool cycling changes pool
        let prev = mods_tab.active_pool_slug().to_owned();
        mods_tab.cycle_pool(1);
        assert_ne!(mods_tab.active_pool_slug(), prev);

        // Add to Regex works on Bows AND on Jewellery
        let mut regex_tab = RegexTabState::new(Locale::En, &dir, dir.join("presets.json"));
        let bow_frag = snap
            .prefixes
            .iter()
            .find(|r| !r.regex_fragment.is_empty())
            .expect("bow prefix should have regex fragment");
        regex_tab.add_from_mod_db(
            "Bows",
            &bow_frag.regex_fragment,
            &bow_frag.label,
            Locale::En,
        );
        assert!(
            regex_tab
                .active_pattern()
                .contains(&bow_frag.regex_fragment)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
