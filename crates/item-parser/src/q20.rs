//! PoE 2 Q20 (Quality 20%) weapon DPS / armour defence recalculation and Local vs Global
//! modifier scope classification.

use core_types::{ArmourStats, ItemCategory, ItemFlags, ModScope, StatMod, WeaponStats};

/// Classifies a modifier as [`ModScope::Local`] or [`ModScope::Global`] based on item category
/// and modifier text (EN + RU).
#[must_use]
pub fn classify_mod_scope(category: ItemCategory, template: &str) -> ModScope {
    let lower = template.to_lowercase();

    if category.is_weapon() {
        // Explicitly global phrases on weapons
        if lower.contains("with attacks")
            || lower.contains("to attacks")
            || lower.contains("for spells")
            || lower.contains("spell ")
            || lower.contains("global ")
            || lower.contains("allies in your presence")
            || lower.contains("minions ")
            || lower.contains("к атакам")
            || lower.contains("для чар")
            || lower.contains("чарами")
            || lower.contains("союзники")
            || lower.contains("приспешник")
            || lower.contains("глобальн")
        {
            return ModScope::Global;
        }

        // Local weapon modifiers: flat/increased physical, elemental, chaos damage, attack speed,
        // crit chance, accuracy, reload speed, base spirit on sceptres.
        let is_local_weapon = lower.contains("increased physical damage")
            || lower.contains("adds # to # physical damage")
            || lower.contains("adds # to # fire damage")
            || lower.contains("adds # to # cold damage")
            || lower.contains("adds # to # lightning damage")
            || lower.contains("adds # to # chaos damage")
            || lower.contains("increased attack speed")
            || lower.contains("to critical hit chance")
            || lower.contains("increased critical hit chance")
            || lower.contains("to accuracy rating")
            || lower.contains("increased spirit")
            || lower.contains("увеличение физического урона")
            || lower.contains("добавляет от # до # физического урона")
            || lower.contains("добавляет от # до # урона от огня")
            || lower.contains("добавляет от # до # урона от холода")
            || lower.contains("добавляет от # до # урона от молнии")
            || lower.contains("добавляет от # до # урона хаосом")
            || lower.contains("повышение скорости атаки")
            || lower.contains("к шансу критического попадания")
            || lower.contains("к шансу крит.")
            || lower.contains("к меткости")
            || lower.contains("увеличение духа");

        if is_local_weapon {
            return ModScope::Local;
        }
    }

    if category.is_armour() {
        if lower.contains("global ") || lower.contains("глобальн") {
            return ModScope::Global;
        }

        let is_local_armour = lower.contains("to armour")
            || lower.contains("increased armour")
            || lower.contains("to evasion rating")
            || lower.contains("increased evasion")
            || lower.contains("to maximum energy shield")
            || lower.contains("increased energy shield")
            || lower.contains("to maximum runic ward")
            || lower.contains("increased runic ward")
            || lower.contains("increased block chance")
            || lower.contains("к броне")
            || lower.contains("увеличение брони")
            || lower.contains("к уклонению")
            || lower.contains("увеличение уклонения")
            || lower.contains("к максимуму энергетического щита")
            || lower.contains("увеличение энергетического щита")
            || lower.contains("к шансу блока");

        if is_local_armour {
            return ModScope::Local;
        }
    }

    ModScope::Global
}

/// Computes `pdps`, `edps`, `cdps`, `total_dps`, and Q20-projected `pdps_q20` / `total_dps_q20`.
///
/// In Path of Exile 2, weapon quality acts as a multiplicative (`more`) physical damage scalar:
/// `phys_total = (base + flat) * (1 + incr/100) * (1 + quality/100)`.
/// Therefore projecting a modifiable item from `current_q` to `target_q = max(20, current_q)` is:
/// `pdps_q20 = pdps * (1 + target_q / 100) / (1 + current_q / 100)`.
pub fn compute_weapon_dps(weapon: &mut WeaponStats, quality: Option<u32>, flags: &ItemFlags) {
    let Some(aps) = weapon.attacks_per_second else {
        return;
    };

    let phys_avg = weapon.physical.map(|r| r.average()).unwrap_or(0.0);
    let elem_avg = weapon.elemental_avg.unwrap_or_else(|| {
        weapon.fire.map(|r| r.average()).unwrap_or(0.0)
            + weapon.cold.map(|r| r.average()).unwrap_or(0.0)
            + weapon.lightning.map(|r| r.average()).unwrap_or(0.0)
    });
    let chaos_avg = weapon.chaos.map(|r| r.average()).unwrap_or(0.0);

    let pdps = (phys_avg > 0.0).then_some(round2(phys_avg * aps));
    let edps = (elem_avg > 0.0).then_some(round2(elem_avg * aps));
    let cdps = (chaos_avg > 0.0).then_some(round2(chaos_avg * aps));

    let total_raw = (phys_avg + elem_avg + chaos_avg) * aps;
    let total_dps = (total_raw > 0.0).then_some(round2(total_raw));

    weapon.pdps = pdps;
    weapon.edps = edps;
    weapon.cdps = cdps;
    weapon.total_dps = total_dps;

    let current_q = quality.unwrap_or(0);
    let target_q = if flags.is_modifiable() {
        current_q.max(20)
    } else {
        current_q
    };

    if let Some(p_raw) = (phys_avg > 0.0).then_some(phys_avg * aps) {
        let scale = (1.0 + f64::from(target_q) / 100.0) / (1.0 + f64::from(current_q) / 100.0);
        let p_q20 = p_raw * scale;
        weapon.pdps_q20 = Some(round2(p_q20));
        weapon.total_dps_q20 = Some(round2(p_q20 + (elem_avg + chaos_avg) * aps));
    } else {
        weapon.total_dps_q20 = total_dps;
    }
}

/// Computes Q20-projected armour, evasion, energy shield, and runic ward values.
///
/// In Path of Exile 2, armour quality is multiplicative (`more`), so:
/// `def_q20 = round(def * (1 + target_q / 100) / (1 + current_q / 100))`.
pub fn compute_armour_q20(armour: &mut ArmourStats, quality: Option<u32>, flags: &ItemFlags) {
    let current_q = quality.unwrap_or(0);
    let target_q = if flags.is_modifiable() {
        current_q.max(20)
    } else {
        current_q
    };

    let scale = (1.0 + f64::from(target_q) / 100.0) / (1.0 + f64::from(current_q) / 100.0);

    armour.armour_q20 = armour.armour.map(|v| scale_u32(v, scale));
    armour.evasion_q20 = armour.evasion.map(|v| scale_u32(v, scale));
    armour.energy_shield_q20 = armour.energy_shield.map(|v| scale_u32(v, scale));
    armour.runic_ward_q20 = armour.runic_ward.map(|v| scale_u32(v, scale));
}

/// Assigns [`ModScope::Local`] or [`ModScope::Global`] to all parsed mods on the item.
pub fn annotate_mod_scopes(category: ItemCategory, mods: &mut [StatMod]) {
    for stat_mod in mods {
        stat_mod.scope = classify_mod_scope(category, &stat_mod.template);
    }
}

#[inline]
fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

#[inline]
fn scale_u32(val: u32, scale: f64) -> u32 {
    (f64::from(val) * scale).round().max(0.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::DamageRange;

    #[test]
    fn weapon_q20_scales_modifiable_and_preserves_corrupted() {
        let mut w = WeaponStats {
            physical: Some(DamageRange {
                min: 100.0,
                max: 200.0,
            }),
            attacks_per_second: Some(1.5),
            ..Default::default()
        };
        compute_weapon_dps(&mut w, Some(0), &ItemFlags::default());
        assert_eq!(w.pdps, Some(225.0));
        assert_eq!(w.pdps_q20, Some(270.0));

        let mut corrupted = WeaponStats {
            physical: Some(DamageRange {
                min: 100.0,
                max: 200.0,
            }),
            attacks_per_second: Some(1.5),
            ..Default::default()
        };
        let flags = ItemFlags {
            corrupted: true,
            ..Default::default()
        };
        compute_weapon_dps(&mut corrupted, Some(0), &flags);
        assert_eq!(corrupted.pdps_q20, Some(225.0));
    }

    #[test]
    fn armour_q20_scales_multiplicatively() {
        let mut a = ArmourStats {
            armour: Some(1000),
            energy_shield: Some(200),
            ..Default::default()
        };
        compute_armour_q20(&mut a, Some(10), &ItemFlags::default());
        // 1000 * 1.2 / 1.1 = 1090.9 -> 1091
        assert_eq!(a.armour_q20, Some(1091));
        assert_eq!(a.energy_shield_q20, Some(218));
    }
}
