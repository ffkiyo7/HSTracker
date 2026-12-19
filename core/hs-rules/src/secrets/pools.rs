//! 奥秘候选要用到的两类来源卡：
//!
//! - **生成器**（旧版 `ICardGenerator`）：凭空造出奥秘的牌，候选收窄到它能造出的范围；
//! - **导师**（旧版 `ISpellSchoolTutor`）：从牌库里抽指定派系法术的牌，候选收窄到那些派系。
//!
//! 只迁 `isInGeneratorPool` 与 `tutoredSpellSchools`。写成数据表，T3-05 建 `predicates.toml` 时直接吸收；
//! 高亮与关联卡不在这里。类清单与谓词由 `tests/secrets_swift.rs` 对照 Swift 源码。
//!
//! 旧版一部分谓词拿的是 `Card(id:)`——只有 id、不查卡库的空卡，派系 / 类型 / 系列都是空的，恒不成立。
//! 这里一律查卡库的真实值；赛制合法性沿用 `legal` 入参，`None` 时同旧版离线，全当不合法。

use std::collections::BTreeSet;

use hs_carddb::{CardClass, CardIdx, CardSet, CardType, GameTag, SpellSchool, cards, db};

use super::table::{SecretId, SecretSet};
use crate::counters::group_has_class;

/// 生成器能造出什么（旧版 `isInGeneratorPool`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pool {
    /// 当前赛制的法术：派系取其一；职业为空表示不限，否则取其一。
    Spell {
        /// 派系。
        schools: &'static [SpellSchool],
        /// 职业。
        classes: &'static [CardClass],
    },
    /// 当前赛制里这个职业的奥秘。
    SecretOf(CardClass),
    /// 「来自过去」的法术：不看赛制合法性，只要已经退环境；全部版本都得符合。
    PastSpell {
        /// 派系；`None` 不限。
        school: Option<SpellSchool>,
        /// 职业；`None` 不限。
        class: Option<CardClass>,
    },
    /// 「来自过去」的奥秘：全部版本都得符合。
    PastSecret,
}

impl Pool {
    /// 这种奥秘造得出来吗。
    pub fn allows(self, secret: SecretId, legal: Option<&BTreeSet<CardIdx>>) -> bool {
        let legal = |c: CardIdx| legal.is_some_and(|l| l.contains(&c));
        let mut ids = secret.ids().iter().copied();
        match self {
            Self::Spell { schools, classes } => ids.any(|c| {
                let card = db().card(c);
                card.card_type() == CardType::Spell
                    && schools.contains(&card.spell_school())
                    && (classes.is_empty() || classes.iter().any(|&k| is_class(c, k)))
                    && legal(c)
            }),
            Self::SecretOf(class) => ids.any(|c| {
                db().card(c).has_mechanic(GameTag::Secret) && is_class(c, class) && legal(c)
            }),
            Self::PastSpell { school, class } => ids.all(|c| {
                let card = db().card(c);
                card.card_type() == CardType::Spell
                    && school.is_none_or(|s| card.spell_school() == s)
                    && class.is_none_or(|k| is_class(c, k))
                    && is_past(c)
            }),
            Self::PastSecret => {
                ids.all(|c| db().card(c).has_mechanic(GameTag::Secret) && is_past(c))
            }
        }
    }

    /// 造得出来的全部奥秘。
    pub fn secrets(self, legal: Option<&BTreeSet<CardIdx>>) -> SecretSet {
        let mut out = SecretSet::EMPTY;
        for &s in SecretId::all() {
            if self.allows(s, legal) {
                out.add(s);
            }
        }
        out
    }
}

/// `card.isClass(cardClass:)`：含双职业。
fn is_class(card: CardIdx, class: CardClass) -> bool {
    let c = db().card(card);
    c.class() == class || group_has_class(c.multi_class_group(), class)
}

/// 已经退出标准，或属于原版系列。
fn is_past(card: CardIdx) -> bool {
    db().card(card)
        .set()
        .is_some_and(|s: CardSet| s.is_wild_set() || s.is_classic_set())
}

/// 一个生成器。
#[derive(Debug, Clone, Copy)]
pub struct Generator {
    /// 旧版类名。
    pub class: &'static str,
    /// 对应的牌；三个抽象基类（`FireSpellPool` 等）没有。
    pub card: Option<CardIdx>,
    /// 能造出什么。
    pub pool: Pool,
}

/// 一个导师。
#[derive(Debug, Clone, Copy)]
pub struct Tutor {
    /// 旧版类名。
    pub class: &'static str,
    /// 对应的牌。
    pub card: CardIdx,
    /// 抽哪些派系。
    pub schools: &'static [SpellSchool],
}

const fn generator(class: &'static str, card: Option<CardIdx>, pool: Pool) -> Generator {
    Generator { class, card, pool }
}

const fn tutor(class: &'static str, card: CardIdx, schools: &'static [SpellSchool]) -> Tutor {
    Tutor {
        class,
        card,
        schools,
    }
}

const fn spells(schools: &'static [SpellSchool]) -> Pool {
    Pool::Spell {
        schools,
        classes: &[],
    }
}

const fn past(school: Option<SpellSchool>, class: Option<CardClass>) -> Pool {
    Pool::PastSpell { school, class }
}

const ARCANE: Pool = spells(&[SpellSchool::Arcane]);
const FIRE: Pool = spells(&[SpellSchool::Fire]);
const FROST: Pool = spells(&[SpellSchool::Frost]);
const HOLY: Pool = spells(&[SpellSchool::Holy]);
const SHADOW: Pool = spells(&[SpellSchool::Shadow]);
const HOLY_SHADOW: Pool = spells(&[SpellSchool::Holy, SpellSchool::Shadow]);
const FIRE_MAGE_WARLOCK: Pool = Pool::Spell {
    schools: &[SpellSchool::Fire],
    classes: &[CardClass::Mage, CardClass::Warlock],
};
const MAGE_SECRETS: Pool = Pool::SecretOf(CardClass::Mage);
const PALADIN_SECRETS: Pool = Pool::SecretOf(CardClass::Paladin);
const PAST_ARCANE_MAGE: Pool = past(Some(SpellSchool::Arcane), Some(CardClass::Mage));
const PAST_MAGE: Pool = past(None, Some(CardClass::Mage));
const PAST_SPELLS: Pool = past(None, None);
const PAST_SECRETS: Pool = Pool::PastSecret;

/// 全部生成器，按类名升序。
pub static GENERATORS: &[Generator] = &[
    generator("AlterTime", Some(cards::TIME_857), PAST_ARCANE_MAGE),
    generator("ArcaneKeysmith", Some(cards::GIL_116), MAGE_SECRETS),
    generator("BattleVicar", Some(cards::ONY_022), HOLY),
    generator("BattleVicarCore", Some(cards::CORE_ONY_022), HOLY),
    generator("Blasteroid", Some(cards::GDB_303), FIRE),
    generator("DesperateMeasures", Some(cards::DAL_141), PALADIN_SECRETS),
    generator(
        "DesperateMeasuresToken",
        Some(cards::DAL_141ts),
        PALADIN_SECRETS,
    ),
    generator("DiscoAtTheEndOfTime", Some(cards::WON_040), PAST_SECRETS),
    generator("EntropicRift", Some(cards::BE_220), SHADOW),
    generator("FiddlefireImp", Some(cards::JAM_032), FIRE_MAGE_WARLOCK),
    generator("FireSpellPool", None, FIRE),
    generator("FyrakkTheBlazing", Some(cards::FIR_959), FIRE),
    generator("GalacticCrusader", Some(cards::GDB_862), HOLY),
    generator("HiddenObjects", Some(cards::TOY_037), MAGE_SECRETS),
    generator("Hydrologist", Some(cards::UNG_011), PALADIN_SECRETS),
    generator("LadyDeathwhisper", Some(cards::RLK_713), FROST),
    generator("MageSecretPool", None, MAGE_SECRETS),
    generator("PlumeOfVulcanos", Some(cards::CATA_488t), FIRE),
    generator("PlumeOfVulcanos2", Some(cards::CATA_488t2), FIRE),
    generator("Pyrotechnician", Some(cards::ETC_540), FIRE),
    generator("ReliquaryResearcher", Some(cards::WW_432), MAGE_SECRETS),
    generator("RingToss", Some(cards::DMF_105), MAGE_SECRETS),
    generator("ShadowSpellPool", None, SHADOW),
    generator("SketchArtist", Some(cards::TOY_916), SHADOW),
    generator("SootSpewerGVG", Some(cards::GVG_123), FIRE),
    generator("SootSpewerWONDERS", Some(cards::WON_033), FIRE),
    generator("SpearheartSentry", Some(cards::CATA_474), HOLY),
    generator("SubmergedSpacerock", Some(cards::TID_707), ARCANE),
    generator("Supernova", Some(cards::GDB_301), FIRE),
    generator("SweetenedSnowflurry", Some(cards::TOY_307), FROST),
    generator("SweetenedSnowflurryMini", Some(cards::TOY_307t), FROST),
    generator("TamsinRoame", Some(cards::BAR_918), SHADOW),
    generator("TearReality", Some(cards::NX2_001), PAST_MAGE),
    generator("TimelooperToki", Some(cards::TIME_861), PAST_SPELLS),
    generator("TricksyImproviser", Some(cards::JAIL_321), MAGE_SECRETS),
    generator("TwilightMender", Some(cards::TLC_814), HOLY_SHADOW),
    generator("UmbralGeist", Some(cards::RLK_914), SHADOW),
];

/// 全部导师，按类名升序。
pub static TUTORS: &[Tutor] = &[
    tutor("BlazingAccretion", cards::GDB_302, &[SpellSchool::Fire]),
    tutor("Darkbomb", cards::GVG_015, &[SpellSchool::Shadow]),
    tutor("DarkbombWONDERS", cards::WON_095, &[SpellSchool::Shadow]),
    tutor("Felgorger", cards::SW_043, &[SpellSchool::Fel]),
    tutor("GroveShaper", cards::EDR_271, &[SpellSchool::Nature]),
    tutor("HarbingerOfWinter", cards::RLK_511, &[SpellSchool::Frost]),
    tutor(
        "HarbingerOfWinterCore",
        cards::RLK_Prologue_RLK_511,
        &[SpellSchool::Frost],
    ),
    tutor("HeraldOfLokholar", cards::AV_101, &[SpellSchool::Frost]),
    tutor("HiHoSilverwing", cards::WW_344, &[SpellSchool::Holy]),
    tutor("KnightOfAnointment", cards::BAR_873, &[SpellSchool::Holy]),
    tutor("LivingFlame", cards::FIR_929, &[SpellSchool::Fire]),
    tutor("SketchArtist", cards::TOY_916, &[SpellSchool::Shadow]),
    tutor(
        "SpiritGuide",
        cards::AV_328,
        &[SpellSchool::Holy, SpellSchool::Shadow],
    ),
    tutor(
        "SpiritGuideCorePlaceholder",
        cards::CORE_AV_328,
        &[SpellSchool::Holy, SpellSchool::Shadow],
    ),
    tutor("Stargazing", cards::WW_425, &[SpellSchool::Arcane]),
    tutor("TwilightDeceptor", cards::SW_444, &[SpellSchool::Shadow]),
    tutor("VolcanicThrasher", cards::TLC_223, &[SpellSchool::Fire]),
    tutor("WatercolorArtist", cards::TOY_376, &[SpellSchool::Frost]),
    tutor("WidowbloomSeedsman", cards::REV_318, &[SpellSchool::Nature]),
    tutor(
        "WidowbloomSeedsmanCore",
        cards::CORE_REV_318,
        &[SpellSchool::Nature],
    ),
];

/// `getCardGenerator(_:)`。
pub fn generator_of(card: CardIdx) -> Option<&'static Generator> {
    GENERATORS.iter().find(|g| g.card == Some(card))
}

/// `getSpellSchoolTutor(_:)`。
pub fn tutor_of(card: CardIdx) -> Option<&'static Tutor> {
    TUTORS.iter().find(|t| t.card == card)
}
