//! 计数器数值的中文渲染。译文与旧版 `Translations/macOS/Localizable.xcstrings` 的 zh-Hans 一致，
//! 由 `hs-oracle/tests/counter_text.rs` 逐条核对（`hs-rules` 没有 JSON 依赖）。

use hs_carddb::{Race, SpellSchool};

use super::value::CounterValue;

/// 用到的译文：`(xcstrings 的 key, zh-Hans)`。
pub const TERMS: &[(&str, &str)] = &[
    ("Counter_AnimalCompanionCost", "%@ 费"),
    ("Counter_AsteroidDamage_Damage", "%@ 点伤害"),
    ("Counter_Excavate_Tier0", "普通"),
    ("Counter_Excavate_Tier1", "稀有"),
    ("Counter_Excavate_Tier2", "史诗"),
    ("Counter_Excavate_Tier3", "传说"),
    ("Counter_MuradinLastStand", "费用：%@"),
    ("Counter_Spell_School_None", "无"),
    ("Spell_School_Arcane", "奥术"),
    ("Spell_School_Fel", "邪能"),
    ("Spell_School_Fire", "火焰"),
    ("Spell_School_Frost", "冰霜"),
    ("Spell_School_Holy", "神圣"),
    ("Spell_School_Nature", "自然"),
    ("Spell_School_Physical_Combat", "无"),
    ("Spell_School_Shadow", "暗影"),
    ("all", "全部"),
    ("beast", "野兽"),
    ("demon", "恶魔"),
    ("draenei", "德莱尼"),
    ("dragon", "龙"),
    ("elemental", "元素"),
    ("mechanical", "机械"),
    ("murloc", "鱼人"),
    ("naga", "纳迦"),
    ("pirate", "海盗"),
    ("quilboar", "野猪人"),
    ("totem", "图腾"),
    ("undead", "亡灵"),
];

fn term(key: &str) -> &'static str {
    TERMS
        .binary_search_by(|(k, _)| (*k).cmp(key))
        .map_or("", |i| TERMS[i].1)
}

fn format(key: &str, arg: &str) -> String {
    term(key).replace("%@", arg)
}

fn school_name(school: SpellSchool) -> &'static str {
    term(match school {
        SpellSchool::Arcane => "Spell_School_Arcane",
        SpellSchool::Fire => "Spell_School_Fire",
        SpellSchool::Frost => "Spell_School_Frost",
        SpellSchool::Nature => "Spell_School_Nature",
        SpellSchool::Holy => "Spell_School_Holy",
        SpellSchool::Shadow => "Spell_School_Shadow",
        SpellSchool::Fel => "Spell_School_Fel",
        SpellSchool::PhysicalCombat => "Spell_School_Physical_Combat",
        SpellSchool::None | SpellSchool::Other(_) => return "",
    })
}

/// 种族的中文名（旧版 `raceName(_:)`：key 就是 Swift 的 case 名）；不会出现的种族为空串。
pub fn race_name(race: Race) -> &'static str {
    race.swift_name().map_or("", term)
}

/// 渲染成旧版界面上的文字。多项并列时按渲染后的文字排序，同旧版。
pub fn render(value: &CounterValue) -> String {
    match value {
        CounterValue::Empty => String::new(),
        CounterValue::Nothing => term("Counter_Spell_School_None").to_owned(),
        CounterValue::Number(n) => n.to_string(),
        CounterValue::Stats(a, h) => format!("{a}/{h}"),
        CounterValue::Buff(a, h) => format!("+{a} / +{h}"),
        CounterValue::Turns { done, of } => format!("{done} / {of}"),
        CounterValue::Progress { done, of } => format!("{done}/{of}"),
        CounterValue::Cost(n) => format("Counter_AnimalCompanionCost", &n.to_string()),
        CounterValue::CostNow(n) => format("Counter_MuradinLastStand", &n.to_string()),
        CounterValue::Damage(n) => format("Counter_AsteroidDamage_Damage", &n.to_string()),
        CounterValue::DoubleDamage(n) => {
            format("Counter_AsteroidDamage_Damage", &format!("2x {n}"))
        }
        CounterValue::ExcavateTier(n) => match n {
            0 => term("Counter_Excavate_Tier0").to_owned(),
            1 => term("Counter_Excavate_Tier1").to_owned(),
            2 => term("Counter_Excavate_Tier2").to_owned(),
            3 => term("Counter_Excavate_Tier3").to_owned(),
            _ => (n + 1).to_string(),
        },
        CounterValue::ImbueWithHamuul {
            imbued,
            toward_next,
        } => format!("{imbued} {toward_next}/3"),
        CounterValue::SpellSchools(mask) => {
            let mut names: Vec<&str> = (1..16)
                .filter(|v| mask & (1 << v) != 0)
                .map(|v| school_name(SpellSchool::from_u32(v)))
                .collect();
            names.sort_unstable();
            names.join(", ")
        }
        CounterValue::MinionTypes {
            count,
            definite,
            flexible,
        } => {
            let mut definite: Vec<&str> = definite.iter().map(|&r| race_name(r)).collect();
            definite.sort_unstable();
            let mut flexible: Vec<String> = flexible
                .iter()
                .map(|types| {
                    let names: Vec<&str> = types.iter().map(|&r| race_name(r)).collect();
                    names.join("/")
                })
                .collect();
            flexible.sort_unstable();
            let all: Vec<&str> = definite
                .into_iter()
                .chain(flexible.iter().map(String::as_str))
                .collect();
            format!("{count} - {}", all.join(", "))
        }
    }
}
