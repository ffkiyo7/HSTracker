//! 把 [`RawEntity`] 按旧版 `Database.swift`（`load` / `apply(tag:)` / `apply(localized:)` / `finish`）
//! 的语义解释成卡牌记录。规则逐条对齐旧版，行号以 12-06 核实的 `Database.swift` 为准。
//!
//! `apply(tag:)` 的每个 `case` 都在 [`dispatch_table`] 里有对应项：要么落到 [`Card`] 字段，
//! 要么标成 [`Action::Ignore`] 并写明“战棋/佣兵专用，不迁”。Swift `switch` 先匹配先赢，
//! 这里按同样顺序建表、先插入者优先。

use std::collections::{BTreeMap, HashMap};

use super::swift::SwiftEnums;
use super::xml::{RawEntity, RawTag};

/// 一张进入卡库的卡（旧版 `Card` 中构筑侧用得到的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Card {
    pub(crate) card_id: String,
    pub(crate) dbf_id: i32,
    pub(crate) cost: i32,
    pub(crate) attack: i32,
    pub(crate) health: i32,
    pub(crate) overload: i32,
    pub(crate) cost_blood: i32,
    pub(crate) cost_frost: i32,
    pub(crate) cost_unholy: i32,
    pub(crate) multiple_classes: i32,
    pub(crate) tourist: i32,
    pub(crate) hero_power_dbf_id: i32,
    /// `CARD_SET` 原值（`CardSetInt` rawValue）；`None` = 没有 `CARD_SET` 标签（旧版 `set == nil`）
    pub(crate) set: Option<u32>,
    /// `CardType` rawValue
    pub(crate) card_type: u16,
    /// 阵营标签号（`faction: GameTag?`），0 = 无
    pub(crate) faction: u16,
    /// 以下四个是 Swift `allCases` 下标
    pub(crate) rarity: u8,
    pub(crate) class: u8,
    pub(crate) race: u8,
    pub(crate) multi_class_group: u8,
    /// `SpellSchool` rawValue
    pub(crate) spell_school: u8,
    pub(crate) collectible: bool,
    pub(crate) is_standard: bool,
    pub(crate) hide_stats: bool,
    pub(crate) zilliax_functional_module: bool,
    pub(crate) zilliax_cosmetic_module: bool,
    pub(crate) is_old_god: bool,
    pub(crate) hide_cost: bool,
    /// Race 下标，文档顺序（`CARDRACE` 与种族标签混排，同旧版 `races.append`）
    pub(crate) races: Vec<u32>,
    /// 种族标签号（旧版 `raceTags`）
    pub(crate) race_tags: Vec<u32>,
    /// 机制标签号，文档顺序，可重复（旧版 `mechanics.append`）
    pub(crate) mechanics: Vec<u32>,
    pub(crate) name_zh: String,
    pub(crate) name_en: String,
    pub(crate) text_zh: String,
    pub(crate) text_en: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Health,
    Atk,
    Cost,
    Overload,
    Rarity,
    Collectible,
    HideStats,
    CardType,
    Class,
    CardRace,
    MultiClassGroup,
    Tourist,
    CardSet,
    ZilliaxFunctional,
    ZilliaxCosmetic,
    RaceTag,
    Mechanic,
    CostBlood,
    CostFrost,
    CostUnholy,
    OldGod,
    MultipleClasses,
    HideCost,
    HeroPower,
    Faction,
    SpellSchool,
    /// 战棋/佣兵专用，不迁（仍占住标签号，保持 Swift `switch` 先匹配先赢的语义）
    Ignore,
}

/// `Database.mechanics`（`Database.swift:12`）：标签名 → 机制字符串。
pub(crate) const MECHANICS: &[(&str, &str)] = &[
    ("windfury", "WINDFURY"),
    ("taunt", "TAUNT"),
    ("stealth", "STEALTH"),
    ("spellpower", "SPELLPOWER"),
    ("divine_shield", "DIVINE_SHIELD"),
    ("charge", "CHARGE"),
    ("freeze", "FREEZE"),
    ("enraged", "ENRAGE"),
    ("deathrattle", "DEATHRATTLE"),
    ("battlecry", "BATTLECRY"),
    ("secret", "SECRET"),
    ("combo", "COMBO"),
    ("silence", "SILENCE"),
    ("immunetospellpower", "ImmuneToSpellpower"),
    ("poisonous", "POISONOUS"),
    ("lifesteal", "LIFESTEAL"),
    ("outcast", "OUTCAST"),
    ("rush", "RUSH"),
    ("overkill", "OVERKILL"),
    ("trigger_visual", "TRIGGER_VISUAL"),
    ("honorable_kill", "HONORABLE_KILL"),
    ("immune", "IMMUNE"),
    ("dormant", "DORMANT"),
    ("discover", "DISCOVER"),
    ("recruit", "RECRUIT"),
    ("venomous", "VENOMOUS"),
    ("choose_one", "CHOOSE_ONE"),
    ("protoss", "PROTOSS"),
    ("paladin_aura", "PALADIN_AURA"),
    ("imp", "IMP"),
    ("kindred", "KINDRED"),
    ("elite", "ELITE"),
    ("reborn", "REBORN"),
    ("modular", "MODULAR"),
    ("avenge", "AVENGE"),
    ("bacon_rally", "BACON_RALLY"),
    ("start_of_combat", "START_OF_COMBAT"),
    ("end_of_turn_trigger", "END_OF_TURN_TRIGGER"),
    ("bacon_activate_tooltip", "BACON_ACTIVATE_TOOLTIP"),
    ("rewind", "REWIND"),
    ("quest", "QUEST"),
    ("questline", "QUESTLINE"),
    ("titan", "TITAN"),
    ("colossal", "COLOSSAL"),
    ("excavate", "EXCAVATE"),
    ("sideboard_type", "SIDEBOARD_TYPE"),
    ("galakrond", "GALAKROND"),
    ("imbue", "IMBUE"),
    ("fabled", "FABLED"),
    ("fabled_plus", "FABLED_PLUS"),
    ("herald", "HERALD"),
    ("quickdraw", "QUICKDRAW"),
];

/// `apply(tag:)` 里“普通标签也记机制”的那条 `case`（注意：`recruit`、`protoss` 不在其中，
/// 只能经 `<ReferencedTag>` 记机制；`protoss` 的普通标签走阵营分支）。
const MECHANIC_TAG_CASES: &[&str] = &[
    "windfury",
    "taunt",
    "stealth",
    "spellpower",
    "divine_shield",
    "charge",
    "freeze",
    "enraged",
    "deathrattle",
    "battlecry",
    "secret",
    "combo",
    "silence",
    "immunetospellpower",
    "poisonous",
    "lifesteal",
    "outcast",
    "rush",
    "overkill",
    "trigger_visual",
    "honorable_kill",
    "immune",
    "dormant",
    "discover",
    "venomous",
    "choose_one",
    "paladin_aura",
    "imp",
    "kindred",
    "elite",
    "reborn",
    "modular",
    "avenge",
    "bacon_rally",
    "start_of_combat",
    "end_of_turn_trigger",
    "bacon_activate_tooltip",
    "quest",
    "questline",
    "titan",
    "colossal",
    "excavate",
    "sideboard_type",
    "galakrond",
    "imbue",
    "fabled",
    "fabled_plus",
    "herald",
    "rewind",
    "quickdraw",
];

/// `apply(tag:)` 种族标签那条 `case` 的字面量列表（照抄；注意没有 2535 worgen，
/// 所以 2535 落到 `default`，不记种族）。
const RACE_TAG_CASES: &[i64] = &[
    2524, 2525, 2526, 2527, 2528, 2529, 2530, 2531, 2532, 2533, 2534, 2536, 2537, 2538, 2539, 2540,
    2541, 2542, 2543, 2544, 2522, 2523, 2545, 2546, 2547, 2548, 2549, 2550, 2551, 2552, 2553, 2554,
    2555, 2556, 2584, 2585, 2586, 2587, 2588, 4756,
];

/// `Database.multiClassBrawlHeroes`：多职业乱斗英雄没有 CLASS 标签，`finish()` 里补职业。
const MULTI_CLASS_BRAWL_HEROES: &[(&str, &str)] = &[
    ("TB_MultiClass_Hero_Lich_King", "deathknight"),
    ("TB_MultiClass_Hero_Illidan", "demonhunter"),
    ("TB_MultiClass_Hero_Garrosh", "warrior"),
    ("TB_MultiClass_Hero_Thrall", "shaman"),
    ("TB_MultiClass_Hero_Valeera", "rogue"),
    ("TB_MultiClass_Hero_Uther", "paladin"),
    ("TB_MultiClass_Hero_Rexxar", "hunter"),
    ("TB_MultiClass_Hero_Malfurion", "druid"),
    ("TB_MultiClass_Hero_Guldan", "warlock"),
    ("TB_MultiClass_Hero_Jaina", "mage"),
    ("TB_MultiClass_Hero_Anduin", "priest"),
];

/// 解释卡牌所需的全部查表结果。
#[derive(Debug)]
pub(crate) struct Interpreter<'a> {
    enums: &'a SwiftEnums,
    dispatch: HashMap<i64, Action>,
    mechanic_ids: BTreeMap<i64, &'static str>,
    cardname: i64,
    cardtext: i64,
    default_rarity: u8,
    default_class: u8,
    neutral_class: u8,
    brawl_heroes: HashMap<&'static str, u8>,
}

fn small<T: TryFrom<i64>>(v: i64, what: &str) -> Result<T, String> {
    T::try_from(v).map_err(|_| format!("{what} 的值 {v} 超出存储宽度"))
}

impl<'a> Interpreter<'a> {
    pub(crate) fn new(enums: &'a SwiftEnums) -> Result<Self, String> {
        let gt = &enums.game_tag;
        let tag = |name: &str| gt.value_of(name);
        let mut dispatch = HashMap::new();
        let mut add = |ids: &[i64], action: Action| {
            for &id in ids {
                dispatch.entry(id).or_insert(action);
            }
        };
        // 下面的顺序 = Database.swift `apply(tag:)` 的 case 顺序。
        add(&[tag("health")?], Action::Health);
        add(&[tag("atk")?], Action::Atk);
        add(&[tag("cost")?], Action::Cost);
        add(&[tag("overload")?], Action::Overload);
        add(&[tag("rarity")?], Action::Rarity);
        add(&[tag("collectible")?], Action::Collectible);
        // tech_level / is_bacon_pool_minion / is_bacon_duos_exclusive / bacon_skin_parent_id：战棋专用，不迁
        add(&[tag("tech_level")?], Action::Ignore);
        add(&[tag("is_bacon_pool_minion")?], Action::Ignore);
        add(&[tag("is_bacon_duos_exclusive")?], Action::Ignore);
        add(&[tag("bacon_skin_parent_id")?], Action::Ignore);
        add(&[tag("hide_stats")?], Action::HideStats);
        add(&[tag("cardtype")?], Action::CardType);
        add(&[tag("class")?], Action::Class);
        add(&[tag("cardrace")?], Action::CardRace);
        add(&[tag("multi_class_group")?], Action::MultiClassGroup);
        // lettuce_cooldown_config：佣兵专用，不迁
        add(&[tag("lettuce_cooldown_config")?], Action::Ignore);
        add(&[tag("tourist")?], Action::Tourist);
        add(&[tag("card_set")?], Action::CardSet);
        add(
            &[tag("zilliax_customizable_functionalmodule")?],
            Action::ZilliaxFunctional,
        );
        add(
            &[tag("zilliax_customizable_cosmeticmodule")?],
            Action::ZilliaxCosmetic,
        );
        add(RACE_TAG_CASES, Action::RaceTag);
        // is_bacon_pool_spell：战棋专用，不迁
        add(&[tag("is_bacon_pool_spell")?], Action::Ignore);
        let mech: Vec<i64> = MECHANIC_TAG_CASES
            .iter()
            .map(|n| tag(n))
            .collect::<Result<_, _>>()?;
        add(&mech, Action::Mechanic);
        add(&[tag("cost_blood")?], Action::CostBlood);
        add(&[tag("cost_frost")?], Action::CostFrost);
        add(&[tag("cost_unholy")?], Action::CostUnholy);
        add(&[tag("old_god")?], Action::OldGod);
        add(&[tag("multiple_classes")?], Action::MultipleClasses);
        // bacon_triple_upgrade_minion_id：战棋专用，不迁
        add(&[tag("bacon_triple_upgrade_minion_id")?], Action::Ignore);
        add(&[tag("hide_cost")?], Action::HideCost);
        // bacon_buddy / bacon_tripled_base_minion_id / only_gold_in_guide / bacon_evolution_card_id：战棋专用，不迁
        add(&[tag("bacon_buddy")?], Action::Ignore);
        add(&[tag("bacon_tripled_base_minion_id")?], Action::Ignore);
        add(&[tag("only_gold_in_guide")?], Action::Ignore);
        add(&[tag("bacon_evolution_card_id")?], Action::Ignore);
        // bacon_subset_*：战棋专用，不迁
        let subsets: Vec<i64> = [
            "bacon_subset_beast",
            "bacon_subset_demon",
            "bacon_subset_dragon",
            "bacon_subset_elementals",
            "bacon_subset_mech",
            "bacon_subset_murloc",
            "bacon_subset_naga",
            "bacon_subset_pirate",
            "bacon_subset_quillboar",
            "bacon_subset_undead",
            "bacon_subset_aberration",
        ]
        .iter()
        .map(|n| tag(n))
        .collect::<Result<_, _>>()?;
        add(&subsets, Action::Ignore);
        // bacon_heropower_base_hero_id：战棋专用，不迁
        add(&[tag("bacon_heropower_base_hero_id")?], Action::Ignore);
        add(&[tag("hero_power")?], Action::HeroPower);
        let factions: Vec<i64> = [
            "kabal",
            "grimy_goons",
            "jade_lotus",
            "protoss",
            "terran",
            "zerg",
        ]
        .iter()
        .map(|n| tag(n))
        .collect::<Result<_, _>>()?;
        add(&factions, Action::Faction);
        add(&[tag("spell_school")?], Action::SpellSchool);

        let mut mechanic_ids = BTreeMap::new();
        for (name, mechanic) in MECHANICS {
            mechanic_ids.insert(tag(name)?, *mechanic);
        }

        let mut brawl_heroes = HashMap::new();
        for (id, class) in MULTI_CLASS_BRAWL_HEROES {
            brawl_heroes.insert(*id, small(enums.card_class.value_of(class)?, "CardClass")?);
        }
        for (k, race) in &enums.tag_race_map {
            if !enums.race.contains(race) {
                return Err(format!("tagRaceMap[{k}] = Race.{race} 不在 Race 枚举里"));
            }
        }

        Ok(Self {
            enums,
            dispatch,
            mechanic_ids,
            cardname: tag("cardname")?,
            cardtext: tag("cardtext")?,
            default_rarity: small(enums.rarity.value_of("free")?, "Rarity")?,
            default_class: small(enums.card_class.value_of("neutral")?, "CardClass")?,
            neutral_class: small(enums.card_class.value_of("neutral")?, "CardClass")?,
            brawl_heroes,
        })
    }

    /// `Database.mechanics` 按标签号排序，供生成代码。
    pub(crate) fn mechanic_table(&self) -> &BTreeMap<i64, &'static str> {
        &self.mechanic_ids
    }

    fn set_is_standard(&self, set_name: &str) -> bool {
        !self.enums.wild_sets.contains(set_name) && !self.enums.classic_sets.contains(set_name)
    }

    /// `allCases[safeIndex:] ?? .invalid`；`.invalid` 都是下标 0。
    fn index_or_invalid(len: usize, v: i32) -> u8 {
        match usize::try_from(v) {
            Ok(i) if i < len => u8::try_from(i).unwrap_or(0),
            _ => 0,
        }
    }

    /// 旧版 `load(entity)` + `finish()`：返回 `None` 表示整张被丢（`currentCard = nil`）。
    pub(crate) fn interpret(&self, e: &RawEntity) -> Result<Option<Card>, String> {
        let en = self.enums;
        let mut c = Card {
            card_id: e.card_id.clone(),
            dbf_id: e.dbf_id,
            cost: 0,
            attack: 0,
            health: 0,
            overload: 0,
            cost_blood: 0,
            cost_frost: 0,
            cost_unholy: 0,
            multiple_classes: 0,
            tourist: 0,
            hero_power_dbf_id: 0,
            set: None,
            card_type: 0,
            faction: 0,
            rarity: self.default_rarity,
            class: self.default_class,
            race: 0,
            multi_class_group: 0,
            spell_school: 0,
            collectible: false,
            is_standard: false,
            hide_stats: false,
            zilliax_functional_module: false,
            zilliax_cosmetic_module: false,
            is_old_god: false,
            hide_cost: false,
            races: Vec::new(),
            race_tags: Vec::new(),
            mechanics: Vec::new(),
            name_zh: "unknown".to_owned(),
            name_en: String::new(),
            text_zh: String::new(),
            text_en: String::new(),
        };
        for t in &e.tags {
            let (id, v) = match *t {
                RawTag::Referenced { id } => {
                    if self.mechanic_ids.contains_key(&i64::from(id)) {
                        c.mechanics.push(id as u32);
                    }
                    continue;
                }
                RawTag::Tag { id, value } => (id, value),
            };
            let Some(action) = self.dispatch.get(&i64::from(id)) else {
                continue;
            };
            match action {
                Action::Health => c.health = v,
                Action::Atk => c.attack = v,
                Action::Cost => c.cost = v,
                Action::Overload => c.overload = v,
                Action::Rarity => c.rarity = Self::index_or_invalid(en.rarity.cases.len(), v),
                Action::Collectible => c.collectible = v > 0,
                Action::HideStats => c.hide_stats = v > 0,
                Action::CardType => {
                    c.card_type = match en.card_type.name_of(i64::from(v)) {
                        Some(_) => small(i64::from(v), "CardType")?,
                        None => small(en.card_type.value_of("invalid")?, "CardType")?,
                    }
                }
                Action::Class => c.class = Self::index_or_invalid(en.card_class.cases.len(), v),
                Action::CardRace => {
                    let race = Self::index_or_invalid(en.race.cases.len(), v);
                    c.race = race;
                    c.races.push(u32::from(race));
                }
                Action::MultiClassGroup => {
                    c.multi_class_group = match en.multi_class_group.name_of(i64::from(v)) {
                        Some(_) => small(i64::from(v), "MultiClassGroup")?,
                        None => {
                            small(en.multi_class_group.value_of("invalid")?, "MultiClassGroup")?
                        }
                    }
                }
                Action::Tourist => c.tourist = v,
                Action::CardSet => {
                    let real = en
                        .card_set_int
                        .name_of(i64::from(v))
                        .filter(|name| en.card_set.contains(name));
                    match real {
                        Some(name) => {
                            c.set = Some(v as u32);
                            c.is_standard = self.set_is_standard(name);
                        }
                        None => return Ok(None),
                    }
                }
                Action::ZilliaxFunctional => c.zilliax_functional_module = v > 0,
                Action::ZilliaxCosmetic => c.zilliax_cosmetic_module = v > 0,
                Action::RaceTag => {
                    if let Some(race) = en.tag_race_map.get(&i64::from(id)) {
                        let race = en.race.value_of(race)?;
                        c.races.push(small(race, "Race")?);
                        c.race_tags.push(id as u32);
                    }
                }
                Action::Mechanic => {
                    if self.mechanic_ids.contains_key(&i64::from(id)) {
                        c.mechanics.push(id as u32);
                    }
                }
                Action::CostBlood => c.cost_blood = v,
                Action::CostFrost => c.cost_frost = v,
                Action::CostUnholy => c.cost_unholy = v,
                Action::OldGod => c.is_old_god = v > 0,
                Action::MultipleClasses => c.multiple_classes = v,
                Action::HideCost => c.hide_cost = v == 1,
                Action::HeroPower => c.hero_power_dbf_id = v,
                Action::Faction => {
                    if v > 0 {
                        c.faction = small(i64::from(id), "faction")?;
                    }
                }
                Action::SpellSchool => {
                    c.spell_school = match en.spell_school.name_of(i64::from(v)) {
                        Some(_) => small(i64::from(v), "SpellSchool")?,
                        None => small(en.spell_school.value_of("none")?, "SpellSchool")?,
                    }
                }
                Action::Ignore => {}
            }
        }
        // apply(localized:)：显示语言 zhCN、英文 enUS；该语言没有元素时保留默认值。
        // FLAVORTEXT 只用于展示，阶段 2 不迁。
        for slot in &e.locs {
            let id = i64::from(slot.tag_id);
            let (zh, en_) = if id == self.cardname {
                (&mut c.name_zh, &mut c.name_en)
            } else if id == self.cardtext {
                (&mut c.text_zh, &mut c.text_en)
            } else {
                continue;
            };
            if let Some(v) = &slot.zh {
                zh.clone_from(v);
            }
            if let Some(v) = &slot.en {
                en_.clone_from(v);
            }
        }
        // finish()
        if c.class == self.neutral_class
            && let Some(&class) = self.brawl_heroes.get(c.card_id.as_str())
        {
            c.class = class;
        }
        Ok(Some(c))
    }
}
