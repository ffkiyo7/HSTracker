//! 计数器逻辑里用到的单张卡（不含 [`super::registry`] 里的关联卡与图标卡）。
//! 名字同旧版 `CardIds`，注释写归属的计数器。

use hs_carddb::{CardIdx, cards};

/// 深渊诅咒（`SirakessCultist_AbyssalCurseToken`）。
pub(super) const ABYSSAL_CURSE: CardIdx = cards::TSC_955t;
/// `Anachronos_TimeTravelEnchantment`
pub(super) const ANACHRONOS_ENCHANTMENT: CardIdx = cards::RLK_919e;
/// `HufferLegacy` / `LeokkLegacy` / `MishaLegacy`：动物伙伴的初始三只。
pub(super) const DEFAULT_COMPANIONS: [CardIdx; 3] =
    [cards::NEW1_034, cards::NEW1_033, cards::NEW1_032];
/// `TamePet`
pub(super) const TAME_PET: CardIdx = cards::MEND_300;
/// `MigratingElekk`
pub(super) const MIGRATING_ELEKK: CardIdx = cards::MEND_303;
/// `RoamFree`
pub(super) const ROAM_FREE: CardIdx = cards::MEND_307;
/// `SpiritoftheMountain_PerfectEvolutionToken`
pub(super) const PERFECT_EVOLUTION: CardIdx = cards::TLC_229t14e;
/// `AstralAutomaton_DefenseMatrixOnlineEnchantment`
pub(super) const DEFENSE_MATRIX_ONLINE: CardIdx = cards::TTN_401e;
/// `AvianaElunesChosen_MoonCycleToken`
pub(super) const MOON_CYCLE: CardIdx = cards::EDR_895t;
/// `Mothership`（能造出巨像）。
pub(super) const MOTHERSHIP: CardIdx = cards::SC_762;
/// 克苏恩的四个技能，按 `CTHUN_ABILITY1…4_USED` 的次序。
pub(super) const CTHUN_ABILITIES: [CardIdx; 4] = [
    cards::BE_013t1, // WrathOfCthun
    cards::BE_013t2, // DomainOfCthun
    cards::BE_013t3, // GlareOfCthun
    cards::BE_013t4, // ServantsOfCthun
];
/// `Ultraxion_UltraxionHeraldedEnchantment`
pub(super) const ULTRAXION_HERALDED: CardIdx = cards::CATA_497e;
/// `MalorneTheWaywatcher`
pub(super) const MALORNE: CardIdx = cards::EDR_888;
/// `Aessina`
pub(super) const AESSINA: CardIdx = cards::EDR_430;
/// 在我方牌库里就该显示**对手**疲劳的牌：`EncroachingInsanity`、`CurseOfAgony`。
pub(super) const FATIGUE_FOR_OPPONENT: [CardIdx; 2] = [cards::YOG_301, cards::ONY_034];
/// `HamuulRunetotem`
pub(super) const HAMUUL: CardIdx = cards::EDR_845;
/// `DreamboundDisciple_BlessingOfTheGolem`
pub(super) const BLESSING_OF_THE_GOLEM: CardIdx = cards::EDR_847p;
/// `JadeDisplay_JadeSalesEnchantment`
pub(super) const JADE_SALES: CardIdx = cards::TOY_803e;
/// `LeyWalker_UnblockLeylineToken`
pub(super) const UNBLOCK_LEYLINE: CardIdx = cards::MEND_501t2e;
/// 圣契减费附魔与每次减的费用：`AldorAttendant`、`AldorTruthseeker`、`InterstellarStarslicer`。
pub(super) const LIBRAM_ENCHANTMENTS: [(CardIdx, i64); 3] = [
    (cards::BT_020e, 1),
    (cards::BT_026e, 2),
    (cards::GDB_726e, 1),
];
/// 追求平衡任务当场施放的两个衍生任务，只算一个法术。
pub(super) const REACH_EQUILIBRIUM_TOKENS: [CardIdx; 2] = [cards::TLC_817t2, cards::TLC_817t];
/// `ConstructPylons_PsionicPowerEnchantment`
pub(super) const PSIONIC_POWER: CardIdx = cards::SC_755e;
/// `Artanis`（一次减 2）。
pub(super) const ARTANIS: CardIdx = cards::SC_754;
/// `EmboldeningBlade_EmboldenedEnchantment1`
pub(super) const EMBOLDENED: CardIdx = cards::MEND_803e;
/// `BrashBattlemaster_RecruitsMightEnchantment`
pub(super) const RECRUITS_MIGHT: CardIdx = cards::MEND_800e;
/// `ResilientSavior_RecruitsResilienceEnchantment`
pub(super) const RECRUITS_RESILIENCE: CardIdx = cards::MEND_801e;
/// 九张拉法姆衍生物（旧版 `rafaams`）。
pub(super) const RAFAAMS: [CardIdx; 9] = [
    cards::TIME_005t1,
    cards::TIME_005t2,
    cards::TIME_005t8,
    cards::TIME_005t3,
    cards::TIME_005t4,
    cards::TIME_005t6,
    cards::TIME_005t5,
    cards::TIME_005t7,
    cards::TIME_005t9,
];
/// `Tyrande_PullOfTheMoonEnchantment`
pub(super) const PULL_OF_THE_MOON: CardIdx = cards::EDR_464e2;
/// `WheelofDEATH_WheelOfDeathCounterEnchantment`
pub(super) const WHEEL_OF_DEATH_COUNTER: CardIdx = cards::TOY_529e1;

/// 发掘奖励（旧版 `getExcavateRewards`），按档位 0…3。
pub(super) const EXCAVATE_REWARDS: [&[CardIdx]; 4] = [
    &[
        cards::WW_001t4,
        cards::WW_001t3,
        cards::DEEP_999t1,
        cards::WW_001t18,
        cards::WW_001t,
        cards::WW_001t2,
    ],
    &[
        cards::WW_001t9,
        cards::WW_001t7,
        cards::DEEP_999t2,
        cards::WW_001t5,
        cards::WW_001t8,
        cards::WW_001t16,
    ],
    &[
        cards::WW_001t14,
        cards::WW_001t12,
        cards::WW_001t17,
        cards::WW_001t11,
        cards::WW_001t13,
        cards::DEEP_999t3,
    ],
    &[
        cards::DEEP_999t4,
        cards::WW_001t24,
        cards::WW_001t25,
        cards::WW_001t27,
        cards::WW_001t23,
        cards::DEEP_999t5,
        cards::WW_001t26,
    ],
];
