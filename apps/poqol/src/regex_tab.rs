//! Controller state, catalog queries, preset persistence, and Slint bindings for Tab 2 ("Regex").

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use core_types::{CharHealth, CharHealthLevel, Locale, RegexMode, RegexPreset};
use regex_gen::ast::{AstNode, and, exclude, literal};
use regex_gen::atlas::build_atlas_regex;
use regex_gen::builder::{
    BuildSelectionOptions, TokenRangeOverride, build_ast_from_selections,
    build_mixed_ast_from_selections,
};
use regex_gen::catalog::{RegexCatalog, RegexCategoryId};
use regex_gen::compiler::{CompileOptions, compile};
use regex_gen::limits::{
    MAX_SEARCH_LENGTH, get_char_count, get_char_health, split_over_limit_regex,
};
use regex_gen::model::{
    AffixType, FamilyGroup, GameToken, SearchLogic, group_tokens_into_families,
};
use regex_gen::optimizer::optimize;
use regex_gen::vendor::VENDOR_PROPERTIES;
use regex_gen::waystone::{
    WaystoneRarity, build_waystone_rarity_node, build_waystone_tier_nodes, corrupted_fragment,
    delirious_fragment,
};
use regex_gen::yofication::apply_runtime_yofication;
use slint::{ModelRc, SharedString, VecModel};
use tracing::warn;

use crate::{AppWindow, RegexModRow, RegexPresetItem};

const MAX_RENDERED_ROWS: usize = 300;

#[derive(Debug, Default, Clone)]
struct CategorySelection {
    wanted: Vec<String>,
    optional: Vec<String>,
    excluded: Vec<String>,
    ranges: HashMap<String, (String, String)>,
    ws_tier: i32,      // 0=Any, 1=T11+, 2=T14+, 3=T15+
    ws_rarity: i32,    // 0=Any, 1=Normal, 2=Magic, 3=Rare
    ws_corrupted: i32, // 0=Any, 1=Corrupted, 2=Uncorrupted
    ws_delirious: bool,
    custom_fragments: Vec<String>,
    manual_pattern: Option<String>,
}

impl CategorySelection {
    fn clear(&mut self) {
        self.wanted.clear();
        self.optional.clear();
        self.excluded.clear();
        self.ranges.clear();
        self.ws_tier = 0;
        self.ws_rarity = 0;
        self.ws_corrupted = 0;
        self.ws_delirious = false;
        self.custom_fragments.clear();
        self.manual_pattern = None;
    }

    fn state_of(&self, id: &str) -> i32 {
        if self.wanted.iter().any(|s| s == id) {
            1
        } else if self.optional.iter().any(|s| s == id) {
            2
        } else if self.excluded.iter().any(|s| s == id) {
            3
        } else {
            0
        }
    }

    fn set_state(&mut self, id: &str, new_state: i32, aliases: &[String]) {
        self.manual_pattern = None;
        let matches = |s: &String| s == id || aliases.iter().any(|a| a == s);
        self.wanted.retain(|s| !matches(s));
        self.optional.retain(|s| !matches(s));
        self.excluded.retain(|s| !matches(s));

        match new_state {
            1 => self.wanted.push(id.to_owned()),
            2 => self.optional.push(id.to_owned()),
            3 => self.excluded.push(id.to_owned()),
            _ => {}
        }
    }

    fn active_count(&self) -> usize {
        self.wanted.len() + self.optional.len() + self.excluded.len() + self.custom_fragments.len()
    }
}

/// Owned UI snapshot produced by [`RegexTabState::snapshot`] that safely crosses threads
/// into `slint::invoke_from_event_loop`.
#[derive(Debug, Clone)]
pub struct RegexUiSnapshot {
    category: i32,
    locale_ru: bool,
    logic: i32,
    yofication: bool,
    affix_filter: i32,
    ws_tier: i32,
    ws_rarity: i32,
    ws_corrupted: i32,
    ws_delirious: bool,
    output: String,
    split_parts: Vec<String>,
    active_part: i32,
    char_count: i32,
    char_health: i32,
    status_text: String,
    presets: Vec<(String, String, String, bool)>,
    rows: Option<(Vec<RegexRowData>, String)>,
}

#[derive(Debug, Clone)]
struct RegexRowData {
    id: String,
    label: String,
    meta_text: String,
    affix_badge: String,
    state: i32,
    has_range: bool,
    min_text: String,
    max_text: String,
    allow_opt: bool,
    allow_exclude: bool,
}

impl RegexUiSnapshot {
    /// Applies this snapshot onto `win` on the Slint UI thread.
    pub fn apply_to(self, win: &AppWindow) {
        win.set_regex_category(self.category);
        win.set_regex_locale_ru(self.locale_ru);
        win.set_regex_logic(self.logic);
        win.set_regex_yofication(self.yofication);
        win.set_regex_affix_filter(self.affix_filter);
        win.set_regex_ws_tier(self.ws_tier);
        win.set_regex_ws_rarity(self.ws_rarity);
        win.set_regex_ws_corrupted(self.ws_corrupted);
        win.set_regex_ws_delirious(self.ws_delirious);

        win.set_regex_output(self.output.into());
        win.set_regex_char_count(self.char_count);
        win.set_regex_char_health(self.char_health);
        win.set_regex_active_part(self.active_part);
        let parts_model: Vec<SharedString> = self
            .split_parts
            .into_iter()
            .map(SharedString::from)
            .collect();
        win.set_regex_split_parts(ModelRc::new(VecModel::from(parts_model)));
        win.set_regex_status_text(self.status_text.into());

        let presets_model: Vec<RegexPresetItem> = self
            .presets
            .into_iter()
            .map(|(id, name, category, builtin)| RegexPresetItem {
                id: id.into(),
                name: name.into(),
                category: category.into(),
                builtin,
            })
            .collect();
        win.set_regex_presets(ModelRc::new(VecModel::from(presets_model)));

        if let Some((row_data, summary)) = self.rows {
            let rows_model: Vec<RegexModRow> = row_data
                .into_iter()
                .map(|r| RegexModRow {
                    id: r.id.into(),
                    label: r.label.into(),
                    meta_text: r.meta_text.into(),
                    affix_badge: r.affix_badge.into(),
                    state: r.state,
                    has_range: r.has_range,
                    min_text: r.min_text.into(),
                    max_text: r.max_text.into(),
                    allow_opt: r.allow_opt,
                    allow_exclude: r.allow_exclude,
                })
                .collect();
            win.set_regex_rows(ModelRc::new(VecModel::from(rows_model)));
            win.set_regex_rows_summary(summary.into());
        }
    }
}

/// Manages UI state, AST compilation, 250-char split parts, and saved presets for Tab 2.
#[derive(Debug)]
pub struct RegexTabState {
    catalog: RegexCatalog,
    presets_path: PathBuf,
    user_presets: Vec<RegexPreset>,
    next_preset_seq: u64,
    category: RegexCategoryId,
    locale: Locale,
    mode: RegexMode,
    affix_filter: i32,
    yofication: bool,
    search_query: String,
    selections: HashMap<RegexCategoryId, CategorySelection>,
    output: String,
    split_parts: Vec<String>,
    active_part: usize,
    char_count: usize,
    char_health: CharHealth,
    status_text: String,
}

impl RegexTabState {
    /// Creates a new Regex tab state backed by embedded/override catalog JSONs and user presets.
    #[must_use]
    pub fn new(initial_locale: Locale, data_dir: &Path, presets_path: PathBuf) -> Self {
        let override_dir = data_dir.join("regex");
        let catalog = RegexCatalog::load_with_override(Some(&override_dir));
        let user_presets = load_presets_file(&presets_path);
        let next_preset_seq = user_presets.len() as u64 + 1;

        let mut state = Self {
            catalog,
            presets_path,
            user_presets,
            next_preset_seq,
            category: RegexCategoryId::Waystone,
            locale: initial_locale,
            mode: RegexMode::RequireAll,
            affix_filter: 0,
            yofication: true,
            search_query: String::new(),
            selections: HashMap::new(),
            output: String::new(),
            split_parts: Vec::new(),
            active_part: 0,
            char_count: 0,
            char_health: get_char_health(""),
            status_text: String::new(),
        };
        state.recompile();
        state
    }

    /// Returns the currently active ready-to-paste PoE 2 search regex (respecting split part tabs).
    #[must_use]
    pub fn active_pattern(&self) -> String {
        if self.split_parts.len() > 1 {
            self.split_parts
                .get(self.active_part)
                .cloned()
                .unwrap_or_else(|| self.output.clone())
        } else {
            self.output.clone()
        }
    }

    pub fn select_category(&mut self, index: i32) {
        self.category = RegexCategoryId::from_index(index);
        if self.affix_filter == 1 || self.affix_filter == 2 {
            // Reset affix-only filters cleanly when changing categories.
            if matches!(
                self.category,
                RegexCategoryId::Atlas | RegexCategoryId::Vendor
            ) {
                self.affix_filter = 0;
            }
        }
        self.status_text.clear();
        self.recompile();
    }

    pub fn toggle_locale(&mut self) {
        self.locale = match self.locale {
            Locale::Ru => Locale::En,
            Locale::En => Locale::Ru,
        };
        self.status_text.clear();
        self.recompile();
    }

    pub fn select_logic(&mut self, index: i32) {
        self.mode = index_to_mode(index);
        self.selections
            .entry(self.category)
            .or_default()
            .manual_pattern = None;
        self.status_text.clear();
        self.recompile();
    }

    pub fn toggle_yofication(&mut self) {
        self.yofication = !self.yofication;
        self.status_text.clear();
        self.recompile();
    }

    pub fn select_affix_filter(&mut self, index: i32) {
        self.affix_filter = index.clamp(0, 3);
    }

    pub fn set_search_query(&mut self, query: String) {
        self.search_query = query;
    }

    pub fn set_row_state(&mut self, row_id: &str, state: i32) {
        let clamped = state.clamp(0, 3);
        let aliases = self.family_aliases_for(self.category, row_id);
        let is_vendor_numeric = self.category == RegexCategoryId::Vendor
            && VENDOR_PROPERTIES
                .iter()
                .any(|p| p.id == row_id && p.has_numeric_input);

        let sel = self.selections.entry(self.category).or_default();
        sel.set_state(row_id, clamped, &aliases);
        if clamped == 1 && is_vendor_numeric && !sel.ranges.contains_key(row_id) {
            sel.ranges
                .insert(row_id.to_owned(), ("82".to_owned(), String::new()));
        }
        self.status_text.clear();
        self.recompile();
    }

    pub fn edit_min(&mut self, row_id: &str, min_text: String) {
        let sel = self.selections.entry(self.category).or_default();
        sel.manual_pattern = None;
        let entry = sel.ranges.entry(row_id.to_owned()).or_default();
        entry.0 = min_text;
        self.recompile();
    }

    pub fn edit_max(&mut self, row_id: &str, max_text: String) {
        let sel = self.selections.entry(self.category).or_default();
        sel.manual_pattern = None;
        let entry = sel.ranges.entry(row_id.to_owned()).or_default();
        entry.1 = max_text;
        self.recompile();
    }

    pub fn set_ws_tier(&mut self, tier: i32) {
        let sel = self
            .selections
            .entry(RegexCategoryId::Waystone)
            .or_default();
        sel.manual_pattern = None;
        sel.ws_tier = tier.clamp(0, 3);
        self.status_text.clear();
        self.recompile();
    }

    pub fn set_ws_rarity(&mut self, rarity: i32) {
        let sel = self
            .selections
            .entry(RegexCategoryId::Waystone)
            .or_default();
        sel.manual_pattern = None;
        sel.ws_rarity = rarity.clamp(0, 3);
        self.status_text.clear();
        self.recompile();
    }

    pub fn set_ws_corrupted(&mut self, corrupted: i32) {
        let sel = self
            .selections
            .entry(RegexCategoryId::Waystone)
            .or_default();
        sel.manual_pattern = None;
        sel.ws_corrupted = corrupted.clamp(0, 2);
        self.status_text.clear();
        self.recompile();
    }

    pub fn toggle_ws_delirious(&mut self) {
        let sel = self
            .selections
            .entry(RegexCategoryId::Waystone)
            .or_default();
        sel.manual_pattern = None;
        sel.ws_delirious = !sel.ws_delirious;
        self.status_text.clear();
        self.recompile();
    }

    pub fn select_part(&mut self, idx: i32) {
        if let Ok(i) = usize::try_from(idx)
            && i < self.split_parts.len()
        {
            self.active_part = i;
            self.refresh_char_metrics();
        }
    }

    pub fn clear_current(&mut self) {
        if let Some(sel) = self.selections.get_mut(&self.category) {
            sel.clear();
        }
        self.status_text = "Cleared active filters.".to_owned();
        self.recompile();
    }

    pub fn set_status_text(&mut self, status: String) {
        self.status_text = status;
    }

    /// Imports a regex fragment from Stage 5 (`Mods / Craft`) into the matching regex category.
    pub fn add_from_mod_db(
        &mut self,
        pool_slug: &str,
        regex_fragment: &str,
        label: &str,
        locale: Locale,
    ) {
        let trimmed = regex_fragment.trim();
        if trimmed.is_empty() {
            self.status_text = "Modifier has no PoE 2 search regex fragment.".to_owned();
            return;
        }

        self.locale = locale;
        self.affix_filter = 0;
        let target_cat = mod_db::regex_category_for_pool(pool_slug)
            .map(category_from_slug)
            .unwrap_or(RegexCategoryId::Vendor);
        self.category = target_cat;

        // Prefer selecting an existing catalog family when an exact regex preview matches.
        let matched_native_id = self.catalog.category_data(target_cat).and_then(|data| {
            let families = group_tokens_into_families(&data.tokens, locale);
            families
                .into_iter()
                .find(|fam| fam.regex_preview.eq_ignore_ascii_case(trimmed))
                .map(|fam| {
                    let aliases = fam.member_ids.clone();
                    (canonical_family_id(&fam), aliases)
                })
        });

        let sel = self.selections.entry(target_cat).or_default();
        sel.manual_pattern = None;
        if let Some((native_id, aliases)) = matched_native_id {
            sel.set_state(&native_id, 1, &aliases);
        } else if !sel
            .custom_fragments
            .iter()
            .any(|f| f.eq_ignore_ascii_case(trimmed))
        {
            sel.custom_fragments.push(trimmed.to_owned());
        }

        self.recompile();
        let short_label: String = label.replace('\n', " / ").chars().take(48).collect();
        self.status_text = format!(
            "Added '{}' from Mods / Craft ({}).",
            short_label,
            target_cat.label(locale)
        );
    }

    /// Saves the active category configuration and compiled pattern to `regex_presets.json`.
    pub fn save_current_preset(&mut self) {
        let sel = self
            .selections
            .get(&self.category)
            .cloned()
            .unwrap_or_default();
        let active_pat = self.active_pattern();
        let active_count = sel.active_count();
        if active_pat.is_empty() && active_count == 0 {
            self.status_text = "Select modifiers or conditions before saving a preset.".to_owned();
            return;
        }

        let seq = self.next_preset_seq;
        self.next_preset_seq += 1;
        let id = format!("user-{}-{seq}", self.category.slug());
        let label = self.category.label(Locale::En);
        let name = if active_count > 0 {
            format!("{label} #{seq} ({active_count})")
        } else {
            format!("{label} #{seq} (quick)")
        };

        let preset = RegexPreset {
            id,
            name: name.clone(),
            category: self.category.slug().to_owned(),
            pattern: active_pat,
            locale: self.locale,
            mode: self.mode,
            selected_ids: sel.wanted,
            optional_ids: sel.optional,
            excluded_ids: sel.excluded,
            builtin: false,
        };
        self.user_presets.push(preset);
        if let Err(err) = save_presets_file(&self.presets_path, &self.user_presets) {
            warn!(error = %err, "Failed to persist regex_presets.json");
            self.status_text = format!("Saved in memory (disk error: {err})");
        } else {
            self.status_text = format!("Saved preset '{name}'");
        }
    }

    /// Applies a built-in or user preset by `preset_id`.
    pub fn apply_preset(&mut self, preset_id: &str) {
        let Some(preset) = self
            .catalog
            .builtin_presets
            .iter()
            .chain(self.user_presets.iter())
            .find(|p| p.id == preset_id)
            .cloned()
        else {
            return;
        };

        self.category = category_from_slug(&preset.category);
        self.locale = preset.locale;
        self.mode = match preset.mode {
            RegexMode::Exclude => RegexMode::RequireAll,
            other => other,
        };
        self.affix_filter = 0;

        let sel = self.selections.entry(self.category).or_default();
        sel.clear();
        sel.wanted = preset.selected_ids.clone();
        sel.optional = preset.optional_ids.clone();
        sel.excluded = preset.excluded_ids.clone();
        if sel.wanted.is_empty()
            && sel.optional.is_empty()
            && sel.excluded.is_empty()
            && !preset.pattern.is_empty()
        {
            sel.manual_pattern = Some(preset.pattern.clone());
        }

        self.status_text = format!("Applied preset '{}'", preset.name);
        self.recompile();
    }

    /// Deletes a non-built-in user preset and updates `regex_presets.json`.
    pub fn delete_preset(&mut self, preset_id: &str) {
        let before = self.user_presets.len();
        self.user_presets.retain(|p| p.id != preset_id);
        if self.user_presets.len() != before {
            if let Err(err) = save_presets_file(&self.presets_path, &self.user_presets) {
                warn!(error = %err, "Failed to update regex_presets.json after delete");
            }
            self.status_text = "Deleted saved preset.".to_owned();
        }
    }

    /// Recomputes compiled PoE 2 regex, split parts, and 250-char health for the active category.
    pub fn recompile(&mut self) {
        self.split_parts.clear();
        self.active_part = 0;

        let sel = self
            .selections
            .get(&self.category)
            .cloned()
            .unwrap_or_default();

        if let Some(manual) = sel.manual_pattern {
            self.output = manual;
            self.refresh_char_metrics();
            return;
        }

        match self.category {
            RegexCategoryId::Atlas => {
                let names = self.collect_selected_atlas_names(&sel);
                let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let res = build_atlas_regex(&name_refs);
                self.output = res.regex;
                if res.is_overflow && res.regex_parts.len() > 1 {
                    self.split_parts = res.regex_parts;
                }
            }
            RegexCategoryId::Vendor => {
                self.output = self.compile_vendor(&sel);
                self.compute_split_parts_if_needed();
            }
            _ => {
                self.output = self.compile_catalog_category(&sel);
                self.compute_split_parts_if_needed();
            }
        }

        self.refresh_char_metrics();
    }

    fn compute_split_parts_if_needed(&mut self) {
        if get_char_count(&self.output) > MAX_SEARCH_LENGTH {
            let inner_parts = split_over_limit_regex(&self.output);
            if inner_parts.len() > 1 {
                self.split_parts = inner_parts
                    .into_iter()
                    .map(|p| format!("\"{p}\""))
                    .collect();
            }
        }
    }

    fn refresh_char_metrics(&mut self) {
        let active = self.active_pattern();
        self.char_health = get_char_health(&active);
        self.char_count = self.char_health.count;
    }

    fn collect_selected_atlas_names(&self, sel: &CategorySelection) -> Vec<String> {
        let mut names = Vec::new();
        for jewel in &self.catalog.atlas.jewels {
            for node in &jewel.nodes {
                if sel.wanted.iter().any(|id| id == &node.id)
                    || sel.optional.iter().any(|id| id == &node.id)
                {
                    let name = node.name.get(self.locale).trim();
                    if !name.is_empty() {
                        names.push(name.to_owned());
                    }
                }
            }
        }
        names
    }

    fn compile_vendor(&self, sel: &CategorySelection) -> String {
        let mut want_nodes = Vec::new();
        let mut opt_nodes = Vec::new();
        let mut excl_nodes = Vec::new();

        for prop in VENDOR_PROPERTIES {
            let state = sel.state_of(prop.id);
            if state == 0 {
                continue;
            }
            let min_val = sel
                .ranges
                .get(prop.id)
                .and_then(|(min_s, _)| min_s.trim().parse::<u32>().ok());
            let is_excl = state == 3;
            let Some(node) = prop.to_ast_node(self.locale, min_val, is_excl) else {
                continue;
            };
            match state {
                1 => want_nodes.push(node),
                2 => opt_nodes.push(node),
                3 => excl_nodes.push(node),
                _ => {}
            }
        }

        for frag in &sel.custom_fragments {
            if !frag.trim().is_empty() {
                want_nodes.push(literal(frag));
            }
        }

        let ast = build_vendor_combined_ast(self.mode, want_nodes, opt_nodes, excl_nodes);
        ast.map_or_else(String::new, |node| {
            compile(
                &node,
                CompileOptions {
                    locale: self.locale,
                    round10: true,
                },
            )
        })
    }

    fn compile_catalog_category(&self, sel: &CategorySelection) -> String {
        let Some(data) = self.catalog.category_data(self.category) else {
            return self.compile_waystone_conditions_only(sel);
        };

        let families = group_tokens_into_families(&data.tokens, self.locale);
        let token_by_id: HashMap<&str, &GameToken> =
            data.tokens.iter().map(|t| (t.id.as_str(), t)).collect();

        let mut want_tokens = Vec::new();
        let mut opt_tokens = Vec::new();
        let mut excl_tokens = Vec::new();
        let mut excluded_ids = HashSet::new();
        let mut per_token_ranges: HashMap<String, TokenRangeOverride> = HashMap::new();

        for fam in &families {
            let Some(state) = resolve_family_state(sel, fam) else {
                continue;
            };
            let range_override = resolve_family_range(sel, fam);

            let mut pushed = false;
            for mid in &fam.member_ids {
                let Some(&tok) = token_by_id.get(mid.as_str()) else {
                    continue;
                };
                if let Some(ref ov) = range_override {
                    per_token_ranges.insert(tok.id.clone(), ov.clone());
                }
                match state {
                    1 => {
                        want_tokens.push(tok.clone());
                        pushed = true;
                    }
                    2 => {
                        opt_tokens.push(tok.clone());
                        pushed = true;
                    }
                    3 => {
                        excluded_ids.insert(tok.id.clone());
                        excl_tokens.push(tok.clone());
                        pushed = true;
                    }
                    _ => {}
                }
            }
            let _ = pushed;
        }

        let mod_ast = match self.mode {
            RegexMode::Mixed => build_mixed_ast_from_selections(
                &want_tokens,
                &opt_tokens,
                &excl_tokens,
                &excluded_ids,
                None,
                None,
                self.locale,
                &per_token_ranges,
                false,
            ),
            _ => {
                let mut combined = want_tokens.clone();
                combined.extend(excl_tokens.iter().cloned());
                build_ast_from_selections(
                    &combined,
                    &BuildSelectionOptions {
                        excluded_ids: &excluded_ids,
                        global_min: None,
                        global_max: None,
                        round10: true,
                        locale: self.locale,
                        per_token_ranges: &per_token_ranges,
                        search_logic: mode_to_logic(self.mode),
                        threshold_enabled: false,
                    },
                )
            }
        }
        .map(|raw_ast| optimize(&raw_ast, &data.optimization_table, self.locale));

        let mut root_parts = Vec::new();
        if self.category == RegexCategoryId::Waystone {
            root_parts.extend(waystone_condition_nodes(sel, self.locale));
        }

        let custom_literals: Vec<AstNode> = sel
            .custom_fragments
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(literal)
            .collect();

        if self.mode == RegexMode::MatchAny && !custom_literals.is_empty() {
            let mut or_items = custom_literals;
            if let Some(ast) = mod_ast {
                match ast {
                    AstNode::Or(children) => or_items.extend(children),
                    other => or_items.push(other),
                }
            }
            if or_items.len() == 1 {
                root_parts.push(or_items.pop().unwrap());
            } else {
                root_parts.push(regex_gen::ast::or(or_items));
            }
        } else {
            if let Some(ast) = mod_ast {
                root_parts.push(ast);
            }
            root_parts.extend(custom_literals);
        }

        let combined_ast = match root_parts.len() {
            0 => return String::new(),
            1 => root_parts.pop().unwrap(),
            _ => and(root_parts),
        };

        let compiled = compile(
            &combined_ast,
            CompileOptions {
                locale: self.locale,
                round10: true,
            },
        );

        if self.locale == Locale::Ru && self.yofication {
            let mut involved = want_tokens;
            involved.extend(opt_tokens);
            involved.extend(excl_tokens);
            apply_runtime_yofication(&compiled, &involved, Locale::Ru)
        } else {
            compiled
        }
    }

    fn compile_waystone_conditions_only(&self, sel: &CategorySelection) -> String {
        if self.category != RegexCategoryId::Waystone {
            return String::new();
        }
        let nodes = waystone_condition_nodes(sel, self.locale);
        if nodes.is_empty() {
            return String::new();
        }
        let ast = if nodes.len() == 1 {
            nodes.into_iter().next().unwrap()
        } else {
            and(nodes)
        };
        compile(
            &ast,
            CompileOptions {
                locale: self.locale,
                round10: true,
            },
        )
    }

    fn family_aliases_for(&self, cat: RegexCategoryId, row_id: &str) -> Vec<String> {
        let Some(data) = self.catalog.category_data(cat) else {
            return Vec::new();
        };
        let families = group_tokens_into_families(&data.tokens, self.locale);
        for fam in families {
            if fam.key == row_id || fam.member_ids.iter().any(|m| m == row_id) {
                let mut aliases = fam.member_ids;
                aliases.push(fam.key);
                return aliases;
            }
        }
        Vec::new()
    }

    /// Computes filtered UI rows (`RegexRowData`) and summary line without touching Slint.
    fn build_ui_rows(&self) -> (Vec<RegexRowData>, String) {
        let sel = self
            .selections
            .get(&self.category)
            .cloned()
            .unwrap_or_default();
        let query = self.search_query.trim().to_lowercase();
        let allow_opt = self.mode == RegexMode::Mixed && self.category != RegexCategoryId::Atlas;

        let mut total_count = 0usize;
        let mut active_count = 0usize;
        let mut rows = Vec::new();

        match self.category {
            RegexCategoryId::Atlas => {
                for jewel in &self.catalog.atlas.jewels {
                    let jewel_name = jewel.name.get(self.locale);
                    for node in &jewel.nodes {
                        total_count += 1;
                        let st = sel.state_of(&node.id);
                        if st != 0 {
                            active_count += 1;
                        }
                        if self.affix_filter == 3 && st == 0 {
                            continue;
                        }
                        let title = node.name.get(self.locale);
                        let desc = node.description.get(self.locale);
                        if !query.is_empty()
                            && !title.to_lowercase().contains(&query)
                            && !desc.to_lowercase().contains(&query)
                            && !jewel_name.to_lowercase().contains(&query)
                        {
                            continue;
                        }
                        if rows.len() < MAX_RENDERED_ROWS {
                            rows.push(RegexRowData {
                                id: node.id.clone(),
                                label: title.to_owned(),
                                meta_text: format!("{jewel_name} — {desc}"),
                                affix_badge: "NODE".to_owned(),
                                state: st,
                                has_range: false,
                                min_text: String::new(),
                                max_text: String::new(),
                                allow_opt: false,
                                allow_exclude: false,
                            });
                        }
                    }
                }
            }
            RegexCategoryId::Vendor => {
                for prop in VENDOR_PROPERTIES {
                    total_count += 1;
                    let st = sel.state_of(prop.id);
                    if st != 0 {
                        active_count += 1;
                    }
                    if self.affix_filter == 3 && st == 0 {
                        continue;
                    }
                    let label = prop.label(self.locale);
                    let group = prop.group(self.locale);
                    if !query.is_empty()
                        && !label.to_lowercase().contains(&query)
                        && !group.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    let (min_text, max_text) = sel.ranges.get(prop.id).cloned().unwrap_or_default();
                    rows.push(RegexRowData {
                        id: prop.id.to_owned(),
                        label: label.to_owned(),
                        meta_text: group.to_owned(),
                        affix_badge: if prop.has_numeric_input { "NUM" } else { "TAG" }.to_owned(),
                        state: st,
                        has_range: prop.has_numeric_input,
                        min_text,
                        max_text,
                        allow_opt,
                        allow_exclude: true,
                    });
                }
            }
            cat => {
                if let Some(data) = self.catalog.category_data(cat) {
                    let families = group_tokens_into_families(&data.tokens, self.locale);
                    for fam in &families {
                        total_count += 1;
                        let st = resolve_family_state(&sel, fam).unwrap_or(0);
                        if st != 0 {
                            active_count += 1;
                        }

                        match self.affix_filter {
                            1 if fam.affix != AffixType::Prefix => continue,
                            2 if fam.affix != AffixType::Suffix => continue,
                            3 if st == 0 => continue,
                            _ => {}
                        }

                        if !query.is_empty()
                            && !fam.display_text.to_lowercase().contains(&query)
                            && !fam.regex_preview.to_lowercase().contains(&query)
                        {
                            continue;
                        }

                        if rows.len() < MAX_RENDERED_ROWS {
                            let row_id = canonical_family_id(fam);
                            let (min_text, max_text) = find_range_texts(&sel, fam);
                            let meta_text = if fam.member_ids.len() > 1 {
                                format!("{} tiers · /{}/", fam.member_ids.len(), fam.regex_preview)
                            } else {
                                format!("/{}/", fam.regex_preview)
                            };
                            rows.push(RegexRowData {
                                id: row_id,
                                label: fam.display_text.clone(),
                                meta_text,
                                affix_badge: fam.affix.short_label().to_owned(),
                                state: st,
                                has_range: fam.has_numeric,
                                min_text,
                                max_text,
                                allow_opt,
                                allow_exclude: true,
                            });
                        }
                    }
                }
            }
        }

        let summary = format!(
            "{} — {} shown / {} total ({} active)",
            self.category.label(self.locale),
            rows.len(),
            total_count,
            active_count
        );
        (rows, summary)
    }

    /// Creates a thread-safe snapshot of the current UI state. Pass `update_rows = false` when
    /// handling inline `min`/`max` text edits so `ListView` delegates keep focus while typing.
    #[must_use]
    pub fn snapshot(&self, update_rows: bool) -> RegexUiSnapshot {
        let ws_sel = self
            .selections
            .get(&RegexCategoryId::Waystone)
            .cloned()
            .unwrap_or_default();

        let active_slug = self.category.slug();
        let mut presets: Vec<(String, String, String, bool)> = self
            .user_presets
            .iter()
            .chain(self.catalog.builtin_presets.iter())
            .map(|p| (p.id.clone(), p.name.clone(), p.category.clone(), p.builtin))
            .collect();
        presets.sort_by_key(|(_, _, cat, _)| usize::from(cat.as_str() != active_slug));

        RegexUiSnapshot {
            category: self.category.to_index(),
            locale_ru: self.locale == Locale::Ru,
            logic: logic_to_index(self.mode),
            yofication: self.yofication,
            affix_filter: self.affix_filter,
            ws_tier: ws_sel.ws_tier,
            ws_rarity: ws_sel.ws_rarity,
            ws_corrupted: ws_sel.ws_corrupted,
            ws_delirious: ws_sel.ws_delirious,
            output: self.active_pattern(),
            split_parts: self.split_parts.clone(),
            active_part: self.active_part as i32,
            char_count: self.char_count as i32,
            char_health: match self.char_health.level {
                CharHealthLevel::Green => 0,
                CharHealthLevel::Yellow => 1,
                CharHealthLevel::Red => 2,
            },
            status_text: self.status_text.clone(),
            presets,
            rows: update_rows.then(|| self.build_ui_rows()),
        }
    }

    /// Applies current state directly into `win` on the Slint UI thread.
    pub fn apply_to(&self, win: &AppWindow, update_rows: bool) {
        self.snapshot(update_rows).apply_to(win);
    }

    #[cfg(test)]
    fn test_category_data(&self, cat: RegexCategoryId) -> Option<&regex_gen::model::CategoryData> {
        self.catalog.category_data(cat)
    }
}

fn canonical_family_id(fam: &FamilyGroup) -> String {
    fam.member_ids
        .first()
        .cloned()
        .unwrap_or_else(|| fam.key.clone())
}

fn resolve_family_state(sel: &CategorySelection, fam: &FamilyGroup) -> Option<i32> {
    let matches = |list: &[String]| {
        list.iter()
            .any(|id| id == &fam.key || fam.member_ids.iter().any(|m| m == id))
    };
    if matches(&sel.wanted) {
        Some(1)
    } else if matches(&sel.optional) {
        Some(2)
    } else if matches(&sel.excluded) {
        Some(3)
    } else {
        None
    }
}

fn find_range_texts(sel: &CategorySelection, fam: &FamilyGroup) -> (String, String) {
    if let Some(pair) = sel.ranges.get(&fam.key) {
        return pair.clone();
    }
    for mid in &fam.member_ids {
        if let Some(pair) = sel.ranges.get(mid) {
            return pair.clone();
        }
    }
    (String::new(), String::new())
}

fn resolve_family_range(sel: &CategorySelection, fam: &FamilyGroup) -> Option<TokenRangeOverride> {
    let (min_s, max_s) = find_range_texts(sel, fam);
    let min = min_s.trim().parse::<u32>().ok();
    let max = max_s.trim().parse::<u32>().ok();
    if min.is_none() && max.is_none() {
        return None;
    }
    Some(TokenRangeOverride {
        min,
        max,
        filter_slot_index: 0,
        slot_overrides: HashMap::new(),
    })
}

fn waystone_condition_nodes(sel: &CategorySelection, locale: Locale) -> Vec<AstNode> {
    let mut nodes = Vec::new();
    let min_tier = match sel.ws_tier {
        1 => Some(11),
        2 => Some(14),
        3 => Some(15),
        _ => None,
    };
    if min_tier.is_some() {
        nodes.extend(build_waystone_tier_nodes(min_tier, None, locale));
    }

    let mut rarities = HashSet::new();
    match sel.ws_rarity {
        1 => {
            rarities.insert(WaystoneRarity::Normal);
        }
        2 => {
            rarities.insert(WaystoneRarity::Magic);
        }
        3 => {
            rarities.insert(WaystoneRarity::Rare);
        }
        _ => {}
    }
    if let Some(rarity_node) = build_waystone_rarity_node(&rarities, locale) {
        nodes.push(rarity_node);
    }

    match sel.ws_corrupted {
        1 => nodes.push(literal(corrupted_fragment(locale))),
        2 => nodes.push(exclude(literal(corrupted_fragment(locale)))),
        _ => {}
    }

    if sel.ws_delirious {
        nodes.push(literal(delirious_fragment(locale)));
    }
    nodes
}

fn build_vendor_combined_ast(
    mode: RegexMode,
    want: Vec<AstNode>,
    opt: Vec<AstNode>,
    excl: Vec<AstNode>,
) -> Option<AstNode> {
    use regex_gen::ast::{MixedOrOptions, mixed_or, or};

    let mut top = Vec::new();
    for ex in excl {
        top.push(ex);
    }

    match mode {
        RegexMode::MatchAny => {
            let mut combined = want;
            combined.extend(opt);
            match combined.len() {
                0 => {}
                1 => top.push(combined.into_iter().next().unwrap()),
                _ => top.push(or(combined)),
            }
        }
        RegexMode::Mixed => {
            top.extend(want);
            if opt.len() == 1 {
                top.push(opt.into_iter().next().unwrap());
            } else if opt.len() > 1 {
                top.push(mixed_or(
                    opt,
                    MixedOrOptions {
                        anchor_first_alt_only: true,
                    },
                ));
            }
        }
        RegexMode::RequireAll | RegexMode::Exclude => {
            top.extend(want);
        }
    }

    match top.len() {
        0 => None,
        1 => top.pop(),
        _ => Some(and(top)),
    }
}

fn mode_to_logic(mode: RegexMode) -> SearchLogic {
    match mode {
        RegexMode::MatchAny => SearchLogic::Or,
        RegexMode::Mixed => SearchLogic::Mixed,
        RegexMode::RequireAll | RegexMode::Exclude => SearchLogic::And,
    }
}

fn logic_to_index(mode: RegexMode) -> i32 {
    match mode {
        RegexMode::MatchAny => 1,
        RegexMode::Mixed => 2,
        RegexMode::RequireAll | RegexMode::Exclude => 0,
    }
}

fn index_to_mode(idx: i32) -> RegexMode {
    match idx {
        1 => RegexMode::MatchAny,
        2 => RegexMode::Mixed,
        _ => RegexMode::RequireAll,
    }
}

fn category_from_slug(slug: &str) -> RegexCategoryId {
    RegexCategoryId::ALL
        .iter()
        .copied()
        .find(|c| c.slug().eq_ignore_ascii_case(slug))
        .unwrap_or(RegexCategoryId::Waystone)
}

fn load_presets_file(path: &Path) -> Vec<RegexPreset> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<RegexPreset>>(&raw).unwrap_or_default()
}

fn save_presets_file(path: &Path, presets: &[RegexPreset]) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(presets)?;
    fs::write(path, json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex_gen::matcher::has_unsupported_optional;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "poqol_regex_tab_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn waystone_quick_conditions_compile_in_ru_and_en() {
        let dir = temp_dir("ws");
        let mut tab = RegexTabState::new(Locale::En, &dir, dir.join("presets.json"));

        tab.set_ws_tier(3); // T15+
        tab.set_ws_rarity(3); // Rare
        tab.set_ws_corrupted(2); // Uncorrupted
        tab.toggle_ws_delirious();

        let en = tab.active_pattern();
        assert!(en.contains("tier 1[5-6]"), "got {en}");
        assert!(en.contains("ty: r"), "got {en}");
        assert!(en.contains("!corrupted"), "got {en}");
        assert!(en.contains("delirious"), "got {en}");
        assert!(!has_unsupported_optional(&en));

        tab.toggle_locale();
        let ru = tab.active_pattern();
        assert!(ru.contains(r"Ур\. 1[5-6]"), "got {ru}");
        assert!(ru.contains("ть: р"), "got {ru}");
        assert!(ru.contains("!оскверн"), "got {ru}");
        assert!(ru.contains("делириум"), "got {ru}");
        assert!(!has_unsupported_optional(&ru));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mixed_mode_vendor_and_atlas_work_in_both_locales() {
        let dir = temp_dir("mixed_vendor_atlas");
        let mut tab = RegexTabState::new(Locale::Ru, &dir, dir.join("presets.json"));

        // Mixed mode on Rings with 1 must + 2 optional + 1 excluded
        tab.select_category(RegexCategoryId::Ring.to_index());
        tab.select_logic(2); // MIXED
        let families = group_tokens_into_families(
            &tab.test_category_data(RegexCategoryId::Ring)
                .unwrap()
                .tokens,
            Locale::Ru,
        );
        assert!(families.len() >= 4);
        tab.set_row_state(&canonical_family_id(&families[0]), 1);
        tab.set_row_state(&canonical_family_id(&families[1]), 2);
        tab.set_row_state(&canonical_family_id(&families[2]), 2);
        tab.set_row_state(&canonical_family_id(&families[3]), 3);
        let mixed = tab.active_pattern();
        assert!(mixed.contains("!"), "expected exclude in {mixed}");
        assert!(
            mixed.contains('|'),
            "expected optional alternation in {mixed}"
        );

        // Vendor RU + EN
        tab.select_category(RegexCategoryId::Vendor.to_index());
        tab.select_logic(0);
        tab.set_row_state("30ms", 1);
        tab.set_row_state("atr-itemlevel", 1);
        tab.edit_min("atr-itemlevel", "82".to_owned());
        let v_ru = tab.active_pattern();
        assert!(v_ru.contains("30%"), "got {v_ru}");
        assert!(v_ru.contains("уровень предмета"), "got {v_ru}");
        tab.toggle_locale();
        let v_en = tab.active_pattern();
        assert!(v_en.contains("30%"), "got {v_en}");
        assert!(v_en.contains("item level"), "got {v_en}");

        // Atlas RU + EN
        tab.select_category(RegexCategoryId::Atlas.to_index());
        let first_node = tab.catalog.atlas.jewels[0].nodes[0].id.clone();
        let second_node = tab.catalog.atlas.jewels[0].nodes[1].id.clone();
        tab.set_row_state(&first_node, 1);
        tab.set_row_state(&second_node, 1);
        let a_en = tab.active_pattern();
        assert!(a_en.starts_with('"') && a_en.contains('|'));
        tab.toggle_locale();
        let a_ru = tab.active_pattern();
        assert!(a_ru.starts_with('"') && a_ru.contains('|'));
        assert_ne!(a_en, a_ru);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_save_load_apply_delete_and_split_parts_work() {
        let dir = temp_dir("presets_split");
        let presets_path = dir.join("regex_presets.json");

        {
            let mut tab = RegexTabState::new(Locale::En, &dir, presets_path.clone());
            tab.select_category(RegexCategoryId::Vendor.to_index());
            tab.set_row_state("30ms", 1);
            tab.save_current_preset();
            assert_eq!(tab.user_presets.len(), 1);
        }

        // Reload from disk in fresh instance
        let mut reloaded = RegexTabState::new(Locale::Ru, &dir, presets_path);
        assert_eq!(reloaded.user_presets.len(), 1);
        let saved_id = reloaded.user_presets[0].id.clone();
        reloaded.apply_preset(&saved_id);
        assert_eq!(reloaded.category, RegexCategoryId::Vendor);
        assert_eq!(reloaded.locale, Locale::En);
        assert!(reloaded.active_pattern().contains("30%"));

        reloaded.delete_preset(&saved_id);
        assert!(reloaded.user_presets.is_empty());

        // Atlas overflow split-parts check
        reloaded.select_category(RegexCategoryId::Atlas.to_index());
        for jewel in &reloaded.catalog.atlas.jewels {
            for node in jewel.nodes.iter().take(25) {
                let sel = reloaded
                    .selections
                    .entry(RegexCategoryId::Atlas)
                    .or_default();
                sel.wanted.push(node.id.clone());
            }
        }
        reloaded.recompile();
        assert!(reloaded.split_parts.len() > 1);
        let p0 = reloaded.active_pattern();
        reloaded.select_part(1);
        let p1 = reloaded.active_pattern();
        assert_ne!(p0, p1);
        assert!(get_char_count(&p0) <= MAX_SEARCH_LENGTH);
        assert!(get_char_count(&p1) <= MAX_SEARCH_LENGTH);

        let _ = fs::remove_dir_all(&dir);
    }
}
