//! CLI entrypoint for `data-etl`: fetches or imports PoE 2 modifier regex bundles and
//! validates all generated JSON catalogs against PoE 2 regex dialect constraints.

mod build_mod_db;
mod compute_regex;
mod normalize;
mod parse_mods_view;
mod parse_tables;

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use core_types::Locale;
use regex_gen::limits::get_char_count;
use regex_gen::matcher::has_unsupported_optional;
use regex_gen::model::{AffixType, AtlasJewelCategoryData, CategoryData, ModOrigin};
use tracing::{info, warn};

use crate::compute_regex::{compute_optimization_table, compute_regexes_for_tokens};
use crate::parse_mods_view::parse_type_b_page;
use crate::parse_tables::parse_type_a_page;

const USER_AGENT: &str = "PoQoL-ETL/0.1.0 (https://github.com/MixailStormRage/POQOL)";

#[derive(Debug, Clone, Copy)]
enum TableKind {
    TypeA {
        tab_id_ru: Option<&'static str>,
        tab_id_en: Option<&'static str>,
        origin: ModOrigin,
    },
    TypeB,
}

struct CategorySpec {
    name: &'static str,
    slug_ru: &'static str,
    slug_en: &'static str,
    kind: TableKind,
}

const SPECS: &[CategorySpec] = &[
    CategorySpec {
        name: "waystone",
        slug_ru: "Waystones",
        slug_en: "Waystones",
        kind: TableKind::TypeA {
            tab_id_ru: Some("ПутевыекамниMods"),
            tab_id_en: Some("WaystonesMods"),
            origin: ModOrigin::Normal,
        },
    },
    CategorySpec {
        name: "waystone-desecrated",
        slug_ru: "Waystones",
        slug_en: "Waystones",
        kind: TableKind::TypeA {
            tab_id_ru: Some("DesecratedWaystoneMods"),
            tab_id_en: Some("DesecratedWaystoneMods"),
            origin: ModOrigin::Desecrated,
        },
    },
    CategorySpec {
        name: "tablet",
        slug_ru: "Tablet",
        slug_en: "Tablet",
        kind: TableKind::TypeA {
            tab_id_ru: Some("БашниПредтечMods"),
            tab_id_en: Some("PrecursorTowersMods"),
            origin: ModOrigin::Normal,
        },
    },
    CategorySpec {
        name: "jewel",
        slug_ru: "Jewels",
        slug_en: "Jewels",
        kind: TableKind::TypeA {
            tab_id_ru: Some("JewelMods"),
            tab_id_en: Some("JewelMods"),
            origin: ModOrigin::Normal,
        },
    },
    CategorySpec {
        name: "jewel-desecrated",
        slug_ru: "Jewels",
        slug_en: "Jewels",
        kind: TableKind::TypeA {
            tab_id_ru: Some("JewelsDesecratedMods"),
            tab_id_en: Some("JewelsDesecratedMods"),
            origin: ModOrigin::Desecrated,
        },
    },
    CategorySpec {
        name: "jewel-corrupted",
        slug_ru: "Jewels",
        slug_en: "Jewels",
        kind: TableKind::TypeA {
            tab_id_ru: Some("JewelCorruptMods"),
            tab_id_en: Some("JewelCorruptMods"),
            origin: ModOrigin::Corrupted,
        },
    },
    CategorySpec {
        name: "relic",
        slug_ru: "Urn_Relic",
        slug_en: "Urn_Relic",
        kind: TableKind::TypeA {
            tab_id_ru: Some("RelicMods"),
            tab_id_en: Some("RelicMods"),
            origin: ModOrigin::Normal,
        },
    },
    CategorySpec {
        name: "belt",
        slug_ru: "Belts",
        slug_en: "Belts",
        kind: TableKind::TypeB,
    },
    CategorySpec {
        name: "ring",
        slug_ru: "Rings",
        slug_en: "Rings",
        kind: TableKind::TypeB,
    },
    CategorySpec {
        name: "amulet",
        slug_ru: "Amulets",
        slug_en: "Amulets",
        kind: TableKind::TypeB,
    },
];

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .without_time()
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("verify");

    match cmd {
        "fetch" => {
            let out_dir = PathBuf::from(arg_value(&args, "--out").unwrap_or("data/regex"));
            let cache_dir = PathBuf::from(arg_value(&args, "--cache").unwrap_or(".etl-cache"));
            let fresh = args.iter().any(|a| a == "--fresh");
            let locale = arg_value(&args, "--locale").unwrap_or("both");
            run_fetch(&out_dir, &cache_dir, locale, fresh).await
        }
        "import-ref" => {
            let from_dir = PathBuf::from(
                arg_value(&args, "--from").unwrap_or("Others/poe2-regex-ru-main/public/generated"),
            );
            let out_dir = PathBuf::from(arg_value(&args, "--out").unwrap_or("data/regex"));
            let cache_dir = PathBuf::from(arg_value(&args, "--cache").unwrap_or(".etl-cache"));
            let enrich_en = args.iter().any(|a| a == "--enrich-en");
            run_import_ref(&from_dir, &out_dir, &cache_dir, enrich_en).await
        }
        "verify" => {
            let dir = PathBuf::from(arg_value(&args, "--dir").unwrap_or("data/regex"));
            run_verify(&dir)
        }
        "build-mod-db" => {
            let out = PathBuf::from(arg_value(&args, "--out").unwrap_or("data/mods/data.bin.zst"));
            let cache_dir =
                PathBuf::from(arg_value(&args, "--cache").unwrap_or(".etl-cache/mod-db"));
            let fresh = args.iter().any(|a| a == "--fresh");
            build_mod_db::run_build_mod_db(&out, &cache_dir, fresh).await
        }
        "verify-mod-db" => {
            let file =
                PathBuf::from(arg_value(&args, "--file").unwrap_or("data/mods/data.bin.zst"));
            build_mod_db::run_verify_mod_db(&file)
        }
        _ => {
            bail!(
                "Unknown subcommand '{cmd}'. Usage: data-etl [fetch|import-ref|verify|build-mod-db|verify-mod-db]"
            );
        }
    }
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find_map(|w| (w[0] == flag).then_some(w[1].as_str()))
}

async fn run_fetch(out_dir: &Path, cache_dir: &Path, locale_opt: &str, fresh: bool) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    fs::create_dir_all(cache_dir)?;

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()?;

    let mut page_cache: HashMap<String, String> = HashMap::new();
    for spec in SPECS {
        let mut merged_tokens = Vec::new();
        let locales: &[Locale] = match locale_opt {
            "ru" => &[Locale::Ru],
            "en" => &[Locale::En],
            _ => &[Locale::Ru, Locale::En],
        };

        for &loc in locales {
            let (base, slug) = match loc {
                Locale::Ru => ("https://poe2db.tw/ru", spec.slug_ru),
                Locale::En => ("https://poe2db.tw/us", spec.slug_en),
            };
            let url = format!("{base}/{slug}");
            let html = if let Some(cached) = page_cache.get(&url) {
                cached.clone()
            } else {
                let text = fetch_cached_page(&client, cache_dir, &url, fresh).await?;
                page_cache.insert(url, text.clone());
                text
            };

            let mut loc_tokens = match spec.kind {
                TableKind::TypeA {
                    tab_id_ru,
                    tab_id_en,
                    origin,
                } => {
                    let effective_tab = if loc == Locale::En {
                        tab_id_en
                    } else {
                        tab_id_ru
                    };
                    parse_type_a_page(&html, spec.name, effective_tab, origin, loc)
                }
                TableKind::TypeB => parse_type_b_page(&html, spec.name, loc),
            };

            compute_regexes_for_tokens(&mut loc_tokens, spec.name, loc);
            if merged_tokens.is_empty() {
                merged_tokens = loc_tokens;
            } else {
                merge_locale_tokens(&mut merged_tokens, loc_tokens, loc);
            }
        }

        let opt_table = compute_optimization_table(&merged_tokens, Locale::Ru);
        let data = CategoryData {
            version: "poqol-etl-1.0".to_owned(),
            category: spec.name.to_owned(),
            source: "poe2db.tw".to_owned(),
            source_hash: None,
            tokens: merged_tokens,
            optimization_table: opt_table,
        };

        let out_path = out_dir.join(format!("{}.json", spec.name));
        fs::write(&out_path, serde_json::to_string(&data)?)?;
        info!(
            category = spec.name,
            tokens = data.tokens.len(),
            "Wrote category JSON"
        );
    }

    Ok(())
}

async fn run_import_ref(
    from_dir: &Path,
    out_dir: &Path,
    cache_dir: &Path,
    enrich_en: bool,
) -> Result<()> {
    if !from_dir.exists() {
        bail!("Reference directory not found: {}", from_dir.display());
    }
    fs::create_dir_all(out_dir)?;

    let client = if enrich_en {
        fs::create_dir_all(cache_dir)?;
        Some(
            reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(Duration::from_secs(12))
                .build()?,
        )
    } else {
        None
    };

    let mut en_cache: HashMap<String, Vec<regex_gen::model::GameToken>> = HashMap::new();

    for entry in fs::read_dir(from_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("invalid UTF-8 file name")?;
        let raw = fs::read_to_string(&path)?;
        let out_path = out_dir.join(file_name);

        if file_name == "timeless-jewel.json" {
            let mut atlas: AtlasJewelCategoryData = serde_json::from_str(&raw)
                .with_context(|| format!("failed to parse {}", path.display()))?;
            enrich_atlas_en_names(&mut atlas);
            fs::write(&out_path, serde_json::to_string(&atlas)?)?;
            info!(
                file = file_name,
                jewels = atlas.jewels.len(),
                "Imported atlas JSON"
            );
            continue;
        }

        let mut data: CategoryData = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse {}", path.display()))?;

        if let Some(ref http) = client
            && let Some(spec) = SPECS
                .iter()
                .find(|s| format!("{}.json", s.name) == file_name)
        {
            if !en_cache.contains_key(spec.name) {
                let url = format!("https://poe2db.tw/us/{}", spec.slug_en);
                match fetch_cached_page(http, cache_dir, &url, false).await {
                    Ok(html) => {
                        let mut en_tokens = match spec.kind {
                            TableKind::TypeA {
                                tab_id_en, origin, ..
                            } => parse_type_a_page(&html, spec.name, tab_id_en, origin, Locale::En),
                            TableKind::TypeB => parse_type_b_page(&html, spec.name, Locale::En),
                        };
                        compute_regexes_for_tokens(&mut en_tokens, spec.name, Locale::En);
                        info!(
                            category = spec.name,
                            en_count = en_tokens.len(),
                            "Enriched EN translations"
                        );
                        en_cache.insert(spec.name.to_owned(), en_tokens);
                    }
                    Err(err) => {
                        warn!(category = spec.name, error = %err, "poe2db EN fetch skipped (offline/blocked fallback)");
                        en_cache.insert(spec.name.to_owned(), Vec::new());
                    }
                }
            }
            if let Some(en_tokens) = en_cache.get(spec.name)
                && !en_tokens.is_empty()
            {
                merge_locale_tokens(&mut data.tokens, en_tokens.clone(), Locale::En);
            }
        }

        fs::write(&out_path, serde_json::to_string(&data)?)?;
        info!(
            file = file_name,
            tokens = data.tokens.len(),
            "Imported regex bundle"
        );
    }

    run_verify(out_dir)
}

fn run_verify(dir: &Path) -> Result<()> {
    if !dir.exists() {
        bail!("Catalog directory not found: {}", dir.display());
    }

    let mut files = 0usize;
    let mut total_tokens = 0usize;
    let mut unsupported_patterns = 0usize;

    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        files += 1;
        let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let raw = fs::read_to_string(&path)?;

        if file_name == "timeless-jewel.json" {
            let atlas: AtlasJewelCategoryData = serde_json::from_str(&raw)?;
            let node_count: usize = atlas.jewels.iter().map(|j| j.nodes.len()).sum();
            total_tokens += node_count;
            info!(file = file_name, nodes = node_count, "Verified atlas JSON");
            continue;
        }

        let data: CategoryData = serde_json::from_str(&raw)?;
        total_tokens += data.tokens.len();
        for tok in &data.tokens {
            for pat in [tok.regex.ru.as_str(), tok.regex.en.as_str()] {
                if !pat.is_empty() && has_unsupported_optional(pat) {
                    warn!(token = %tok.id, pattern = pat, "Unsupported `?` quantifier in regex");
                    unsupported_patterns += 1;
                }
                if get_char_count(pat) > 240 {
                    warn!(token = %tok.id, len = get_char_count(pat), "Unusually long token regex");
                }
            }
        }
        info!(
            file = file_name,
            tokens = data.tokens.len(),
            opt_entries = data.optimization_table.len(),
            "Verified regex JSON"
        );
    }

    if files == 0 {
        bail!("No JSON files found in {}", dir.display());
    }
    if unsupported_patterns > 0 {
        bail!(
            "Found {unsupported_patterns} unsupported `?` quantifier patterns in {}",
            dir.display()
        );
    }

    info!(files, total_tokens, "All regex bundles verified cleanly");
    Ok(())
}

async fn fetch_cached_page(
    client: &reqwest::Client,
    cache_dir: &Path,
    url: &str,
    fresh: bool,
) -> Result<String> {
    let key = normalize::short_id_hash(url);
    let cache_path = cache_dir.join(format!("{key}.html"));
    if !fresh && cache_path.exists() {
        return Ok(fs::read_to_string(cache_path)?);
    }

    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        bail!("HTTP {} from {url}", resp.status());
    }
    let body = resp.text().await?;
    fs::write(&cache_path, &body)?;
    Ok(body)
}

fn enrich_atlas_en_names(atlas: &mut AtlasJewelCategoryData) {
    for jewel in &mut atlas.jewels {
        if jewel.name.en.is_empty() && !jewel.id.is_empty() {
            jewel.name.en = jewel
                .id
                .split('-')
                .filter(|w| !w.is_empty())
                .map(|w| {
                    let mut chars = w.chars();
                    match chars.next() {
                        Some(first) => {
                            let mut s = first.to_uppercase().to_string();
                            s.push_str(chars.as_str());
                            s
                        }
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
        for node in &mut jewel.nodes {
            if node.name.en.is_empty() && !node.slug.is_empty() {
                node.name.en = node.slug.replace('_', " ");
            }
        }
    }
}

fn norm_f64_bits(v: f64) -> u64 {
    if v == 0.0 {
        0.0_f64.to_bits()
    } else {
        v.to_bits()
    }
}

fn copy_token_locale_fields(
    dst: &mut regex_gen::model::GameToken,
    src: &regex_gen::model::GameToken,
    locale: Locale,
) {
    dst.raw_text
        .set(locale, src.raw_text.get(locale).to_owned());
    dst.raw_text_template
        .set(locale, src.raw_text_template.get(locale).to_owned());
    dst.family_key
        .set(locale, src.family_key.get(locale).to_owned());
    let r = src.regex.get(locale);
    if !r.is_empty() {
        dst.regex.set(locale, r.to_owned());
    }
}

fn merge_locale_tokens(
    dst: &mut [regex_gen::model::GameToken],
    src: Vec<regex_gen::model::GameToken>,
    locale: Locale,
) {
    #[derive(Hash, PartialEq, Eq)]
    struct StrictSig {
        origin: ModOrigin,
        affix: AffixType,
        level: u32,
        ranges: Vec<Vec<u64>>,
        values: Vec<u64>,
        tags: Vec<String>,
    }

    #[derive(Hash, PartialEq, Eq)]
    struct LooseSig {
        origin: ModOrigin,
        affix: AffixType,
        ranges: Vec<Vec<u64>>,
        values: Vec<u64>,
    }

    fn strict_sig(tok: &regex_gen::model::GameToken) -> StrictSig {
        let mut tags = tok.tags.clone();
        tags.sort();
        StrictSig {
            origin: tok.origin,
            affix: tok.affix,
            level: tok.level,
            ranges: tok
                .ranges
                .iter()
                .map(|r| r.iter().copied().map(norm_f64_bits).collect())
                .collect(),
            values: tok.values.iter().copied().map(norm_f64_bits).collect(),
            tags,
        }
    }

    fn loose_sig(tok: &regex_gen::model::GameToken) -> LooseSig {
        LooseSig {
            origin: tok.origin,
            affix: tok.affix,
            ranges: tok
                .ranges
                .iter()
                .map(|r| r.iter().copied().map(norm_f64_bits).collect())
                .collect(),
            values: tok.values.iter().copied().map(norm_f64_bits).collect(),
        }
    }

    let mut used_src = vec![false; src.len()];
    let mut dst_matched = vec![false; dst.len()];
    let mut matched = 0usize;

    // Pass 1: exact ID match.
    let by_id: HashMap<&str, usize> = src
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();
    for (di, tok) in dst.iter_mut().enumerate() {
        if let Some(&si) = by_id.get(tok.id.as_str())
            && !used_src[si]
        {
            copy_token_locale_fields(tok, &src[si], locale);
            used_src[si] = true;
            dst_matched[di] = true;
            matched += 1;
        }
    }

    // Pass 2: structural signature (origin, affix, level, ranges, values, sorted tags).
    let mut by_strict: HashMap<StrictSig, VecDeque<usize>> = HashMap::new();
    for (si, tok) in src.iter().enumerate() {
        if !used_src[si] {
            by_strict.entry(strict_sig(tok)).or_default().push_back(si);
        }
    }
    for (di, tok) in dst.iter_mut().enumerate() {
        if dst_matched[di] {
            continue;
        }
        let sig = strict_sig(tok);
        if let Some(queue) = by_strict.get_mut(&sig) {
            while let Some(si) = queue.pop_front() {
                if !used_src[si] {
                    copy_token_locale_fields(tok, &src[si], locale);
                    used_src[si] = true;
                    dst_matched[di] = true;
                    matched += 1;
                    break;
                }
            }
        }
    }

    // Pass 3: relaxed signature (origin, affix, ranges, values) for tokens carrying numbers.
    let mut by_loose: HashMap<LooseSig, VecDeque<usize>> = HashMap::new();
    for (si, tok) in src.iter().enumerate() {
        if !used_src[si] && (!tok.ranges.is_empty() || !tok.values.is_empty()) {
            by_loose.entry(loose_sig(tok)).or_default().push_back(si);
        }
    }
    for (di, tok) in dst.iter_mut().enumerate() {
        if dst_matched[di] || (tok.ranges.is_empty() && tok.values.is_empty()) {
            continue;
        }
        let sig = loose_sig(tok);
        if let Some(queue) = by_loose.get_mut(&sig) {
            while let Some(si) = queue.pop_front() {
                if !used_src[si] {
                    copy_token_locale_fields(tok, &src[si], locale);
                    used_src[si] = true;
                    dst_matched[di] = true;
                    matched += 1;
                    break;
                }
            }
        }
    }

    info!(
        matched,
        total = dst.len(),
        locale = locale.code(),
        "Merged localized tokens"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_type_a_table_with_br_ranges_and_hover_code() {
        let html = r#"
        <div id="ПутевыекамниMods">
          <table class="table filters">
            <thead>
              <tr><th>Level</th><th>Affix</th><th>Description</th></tr>
            </thead>
            <tbody>
              <tr>
                <td>1</td>
                <td>Prefix</td>
                <td>
                  <i class="fas fa-info-circle" data-hover="?s=Data%5CMods%2FFireExtra1"></i>
                  Monsters deal <span class="mod-value">(5—9)</span>% extra Fire Damage<br>
                  +10% Monster Fire Resistance
                </td>
              </tr>
            </tbody>
          </table>
        </div>"#;

        let mut tokens = parse_type_a_page(
            html,
            "waystone",
            Some("ПутевыекамниMods"),
            ModOrigin::Normal,
            Locale::En,
        );
        assert_eq!(tokens.len(), 2);
        assert!(tokens[0].id.starts_with("waystone.mod_FireExtra1."));
        assert_eq!(tokens[0].ranges, vec![vec![5.0, 9.0]]);
        assert_eq!(
            tokens[0].raw_text_template.en,
            "Monsters deal ##% extra Fire Damage"
        );
        compute_regexes_for_tokens(&mut tokens, "waystone", Locale::En);
        assert!(!tokens[0].regex.en.is_empty());
        assert!(!has_unsupported_optional(&tokens[0].regex.en));
    }

    #[test]
    fn sanitizes_and_parses_type_b_mods_view_json() {
        let html = r#"
        <script>
          new ModsView({
            normal: [
              {
                Name: 'Prismatic',
                Level: '10',
                ModGenerationTypeID: '1',
                str: '+<span class="mod-value">(40-60)</span> to maximum Life',
                hover: '?s=Data%5CMods%2FLife1',
              },
            ],
            corrupted: [],
          });
        </script>"#;

        let mut tokens = parse_type_b_page(html, "ring", Locale::En);
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].id, "ring.mod_Life1");
        assert_eq!(tokens[0].level, 10);
        assert_eq!(tokens[0].ranges, vec![vec![40.0, 60.0]]);
        compute_regexes_for_tokens(&mut tokens, "ring", Locale::En);
        assert_eq!(tokens[0].regex.en, "maximum Life");
    }

    #[test]
    fn parses_mods_view_for_mod_db_weights_sources_and_tags() {
        use mod_db::{ModAffix, ModSource};

        let html = r#"
        <script>
          new ModsView({
            normal: [
              {
                Name: 'Hardened',
                Level: '45',
                ModGenerationTypeID: '1',
                ModFamilyList: ['LocalBaseArmourAndPercentage'],
                DropChance: '800',
                str: '+<span class="mod-value">(50-70)</span> to Armour<br>(30-35)% increased Armour',
                mod_no: ['<span data-tag="defences">Defences</span>'],
                fossil_no: ['default', 'defences'],
              },
            ],
            desecrated: [
              {
                Name: "Amanamu's",
                Level: '65',
                ModGenerationTypeID: '2',
                ModFamilyList: ['FlaskChargeGeneration'],
                DropChance: 1,
                str: 'Charms gain <span class="mod-value">(0.1-0.2)</span> charges per Second',
                mod_no: ['<span data-tag="charm">Charm</span>'],
                fossil_no: ['amanamu_mod', 'unveiled_mod'],
              },
            ],
            essence: [
              {
                Name: '<a href="Lesser_Essence">Lesser Essence of the Body</a>',
                Level: '16',
                ModGenerationTypeID: '1',
                ModFamilyList: ['IncreasedLife'],
                DropChance: 0,
                str: '+<span class="mod-value">(30-39)</span> to maximum Life',
                mod_no: ['<span data-tag="life">Life</span>'],
                fossil_no: ['life'],
              },
            ],
            corrupted: [
              {
                Name: 'CorruptionIncreasedLife1',
                Level: '1',
                ModGenerationTypeID: '5',
                ModFamilyList: ['IncreasedLife'],
                DropChance: 1,
                str: '+<span class="mod-value">(30-40)</span> to maximum Life',
                mod_no: [],
                fossil_no: ['life'],
              },
            ],
          });
        </script>"#;

        let parsed = build_mod_db::parse_mods_view_pool(html);
        assert_eq!(parsed.len(), 4);

        let hybrid = &parsed[0];
        assert_eq!(hybrid.affix, ModAffix::Prefix);
        assert_eq!(hybrid.source, ModSource::Base);
        assert_eq!(hybrid.mod_group, "LocalBaseArmourAndPercentage");
        assert_eq!(hybrid.weight, 800);
        assert_eq!(hybrid.ilvl, 45);
        assert!(hybrid.text.contains('\n'));
        assert_eq!(hybrid.tags, vec!["defences"]);

        let desc = &parsed[1];
        assert_eq!(desc.affix, ModAffix::Suffix);
        assert_eq!(desc.source, ModSource::Desecrated);
        assert!(desc.tags.contains(&"amanamu".to_owned()));
        assert!(!desc.tags.iter().any(|t| t == "unveiled_mod"));

        let ess = &parsed[2];
        assert_eq!(ess.source, ModSource::Essence);
        assert_eq!(ess.name, "Lesser Essence of the Body");

        let corr = &parsed[3];
        assert_eq!(corr.affix, ModAffix::CorruptedImplicit);
        assert_eq!(corr.source, ModSource::Corrupted);
    }
}
