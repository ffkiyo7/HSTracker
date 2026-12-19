//! 66 种构筑计数器的静态注册表（旧版 `HSTracker/Hearthstone/CounterSystem/Counters/`，每个文件一种）。
//!
//! 编译期静态注册，不做运行时反射：[`CounterId`] 是枚举，[`SPECS`] 按枚举序放静态数据。枚举按旧版类名
//! 升序排（Oracle 的 `counterId` 升序），所以 [`CounterId::ALL`] 的顺序就是投影顺序。
//!
//! 关联卡、图标卡由 `tests/counters_swift.rs` 逐个解析 Swift 源码核对（含顺序）；订阅标签同一测试核对不少于
//! 旧代码会响应的集合。

use hs_carddb::{CardIdx, GameTag, cards};

/// 计数器种数。
pub const COUNTER_COUNT: usize = 66;

/// 计数器（旧版类名去掉 `Counter` 后缀）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum CounterId {
    /// `AbyssalCurseCounter`
    AbyssalCurse,
    /// `AmountHealedThisGameCounter`
    AmountHealedThisGame,
    /// `AnachronosTurnCounter`
    AnachronosTurn,
    /// `AnimalCompanionCounter`
    AnimalCompanion,
    /// `AshalonRidgeGuardianCounter`
    AshalonRidgeGuardian,
    /// `AsteroidExtraDamageCounter`
    AsteroidExtraDamage,
    /// `AstralAutomatonCounter`
    AstralAutomaton,
    /// `AvianaElunesChosenTurnCounter`
    AvianaElunesChosenTurn,
    /// `BeastsSummonedThisGameCounter`
    BeastsSummonedThisGame,
    /// `BloodRunesPlayedCounter`
    BloodRunesPlayed,
    /// `CapturedArchmageCounter`
    CapturedArchmage,
    /// `CardsDrawnThisGameCounter`
    CardsDrawnThisGame,
    /// `CardsDrawnThisTurnCounter`
    CardsDrawnThisTurn,
    /// `CardsPlayedFor2ManaCounter`
    CardsPlayedFor2Mana,
    /// `CardsPlayedThisTurnCounter`
    CardsPlayedThisTurn,
    /// `CardsThatDidntStartInDeckPlayedCounter`
    CardsThatDidntStartInDeckPlayed,
    /// `ChaoticTendrilCounter`
    ChaoticTendril,
    /// `ColossusCounter`
    Colossus,
    /// `CthunAbilitiesTriggeredCounter`
    CthunAbilitiesTriggered,
    /// `CthunCounter`
    Cthun,
    /// `DeathrattleMinionsSummonedThisGameCounter`
    DeathrattleMinionsSummonedThisGame,
    /// `DeathwingDiscount`
    DeathwingDiscount,
    /// `DiscoversThisGameCounter`
    DiscoversThisGame,
    /// `DiveTheGolakkaDepthsBuffCounter`
    DiveTheGolakkaDepthsBuff,
    /// `ElementalTurnSequenceCounter`
    ElementalTurnSequence,
    /// `ElwynnBoarCounter`
    ElwynnBoar,
    /// `ExcavateTierCounter`
    ExcavateTier,
    /// `ExpensiveSpellsPlayedCounter`
    ExpensiveSpellsPlayed,
    /// `ExtraAnimalCompanionCounter`
    ExtraAnimalCompanion,
    /// `FatigueCounter`
    Fatigue,
    /// `FriendlyAttacksThisGameCounter`
    FriendlyAttacksThisGame,
    /// `FriendlyMinionsDiedThisGameCounter`
    FriendlyMinionsDiedThisGame,
    /// `GalakrondCounter`
    Galakrond,
    /// `HeraldCounter`
    Herald,
    /// `HeroPowersThisGameCounter`
    HeroPowersThisGame,
    /// `HolySpellsPlayedCounter`
    HolySpellsPlayed,
    /// `ImbueCounter`
    Imbue,
    /// `InfestTheSculleryCounter`
    InfestTheScullery,
    /// `JadeDisplayCounter`
    JadeDisplay,
    /// `JadeGolemCounter`
    JadeGolem,
    /// `KiljaedenCounter`
    Kiljaeden,
    /// `LeylineCostReductionCounter`
    LeylineCostReduction,
    /// `LeylineEffectIncreaseCounter`
    LeylineEffectIncrease,
    /// `LeylineExtraTriggerCounter`
    LeylineExtraTrigger,
    /// `LibramCostReductionCounter`
    LibramCostReduction,
    /// `ManaSpentOnMinionsThisGameCounter`
    ManaSpentOnMinionsThisGame,
    /// `MinionTypesPlayedThisGameCounter`
    MinionTypesPlayedThisGame,
    /// `MinionsDiedThisGameCounter`
    MinionsDiedThisGame,
    /// `MinionsDiedThisTurnCounter`
    MinionsDiedThisTurn,
    /// `OverloadThisGameCounter`
    OverloadThisGame,
    /// `PaladinCardsPlayedCounter`
    PaladinCardsPlayed,
    /// `PlayedDragonsCounter`
    PlayedDragons,
    /// `PlayedSpellSchoolsCounter`
    PlayedSpellSchools,
    /// `PlayedSpellsCounter`
    PlayedSpells,
    /// `PogoHopperCounter`
    PogoHopper,
    /// `ProtossMinionCostReductionCounter`
    ProtossMinionCostReduction,
    /// `SelfDamageCounter`
    SelfDamage,
    /// `SilverHandRecruitBuffCounter`
    SilverHandRecruitBuff,
    /// `SpellsPlayedInCharactersCounter`
    SpellsPlayedInCharacters,
    /// `SummonedDragonsCounter`
    SummonedDragons,
    /// `TheCeaselessExpanseCounter`
    TheCeaselessExpanse,
    /// `TimethiefRafaamCounter`
    TimethiefRafaam,
    /// `TyrandeSpellsPlayedCounter`
    TyrandeSpellsPlayed,
    /// `VoidSoulCounter`
    VoidSoul,
    /// `WheelOfDeathTurnsCounter`
    WheelOfDeathTurns,
    /// `YsondreCounter`
    Ysondre,
}

/// 计数器订阅的标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subscription {
    /// 只有这些标签会改变它（空表 = 不看标签，只看抉择）。
    Tags(&'static [GameTag]),
    /// 旧版不过滤标签、只认实体的卡：这张卡的实体上任何标签变化都送。
    AnyTagOf(CardIdx),
}

/// 一种计数器的静态数据。
#[derive(Debug, Clone, Copy)]
pub struct CounterSpec {
    /// 自己是谁。
    pub counter: CounterId,
    /// 旧版类名（Oracle 的 `id`，用户可见性覆盖也以它为键）。
    pub id: &'static str,
    /// 图标卡（旧版 `cardIdToShowInUI`）。`Imbue` 会随状态换成另一张，见
    /// [`super::Counters::display_card`]。
    pub display_card: CardIdx,
    /// 关联卡（旧版 `relatedCards`，保持顺序）。
    pub related: &'static [CardIdx],
    /// 订阅的标签。
    pub subscription: Subscription,
}

impl CounterId {
    /// 全部计数器，按 [`CounterSpec::id`] 升序。
    pub const ALL: [Self; COUNTER_COUNT] = [
        Self::AbyssalCurse,
        Self::AmountHealedThisGame,
        Self::AnachronosTurn,
        Self::AnimalCompanion,
        Self::AshalonRidgeGuardian,
        Self::AsteroidExtraDamage,
        Self::AstralAutomaton,
        Self::AvianaElunesChosenTurn,
        Self::BeastsSummonedThisGame,
        Self::BloodRunesPlayed,
        Self::CapturedArchmage,
        Self::CardsDrawnThisGame,
        Self::CardsDrawnThisTurn,
        Self::CardsPlayedFor2Mana,
        Self::CardsPlayedThisTurn,
        Self::CardsThatDidntStartInDeckPlayed,
        Self::ChaoticTendril,
        Self::Colossus,
        Self::CthunAbilitiesTriggered,
        Self::Cthun,
        Self::DeathrattleMinionsSummonedThisGame,
        Self::DeathwingDiscount,
        Self::DiscoversThisGame,
        Self::DiveTheGolakkaDepthsBuff,
        Self::ElementalTurnSequence,
        Self::ElwynnBoar,
        Self::ExcavateTier,
        Self::ExpensiveSpellsPlayed,
        Self::ExtraAnimalCompanion,
        Self::Fatigue,
        Self::FriendlyAttacksThisGame,
        Self::FriendlyMinionsDiedThisGame,
        Self::Galakrond,
        Self::Herald,
        Self::HeroPowersThisGame,
        Self::HolySpellsPlayed,
        Self::Imbue,
        Self::InfestTheScullery,
        Self::JadeDisplay,
        Self::JadeGolem,
        Self::Kiljaeden,
        Self::LeylineCostReduction,
        Self::LeylineEffectIncrease,
        Self::LeylineExtraTrigger,
        Self::LibramCostReduction,
        Self::ManaSpentOnMinionsThisGame,
        Self::MinionTypesPlayedThisGame,
        Self::MinionsDiedThisGame,
        Self::MinionsDiedThisTurn,
        Self::OverloadThisGame,
        Self::PaladinCardsPlayed,
        Self::PlayedDragons,
        Self::PlayedSpellSchools,
        Self::PlayedSpells,
        Self::PogoHopper,
        Self::ProtossMinionCostReduction,
        Self::SelfDamage,
        Self::SilverHandRecruitBuff,
        Self::SpellsPlayedInCharacters,
        Self::SummonedDragons,
        Self::TheCeaselessExpanse,
        Self::TimethiefRafaam,
        Self::TyrandeSpellsPlayed,
        Self::VoidSoul,
        Self::WheelOfDeathTurns,
        Self::Ysondre,
    ];

    /// 静态数据。
    pub fn spec(self) -> &'static CounterSpec {
        &SPECS[self as usize]
    }

    /// 按旧版类名取。
    pub fn from_id(id: &str) -> Option<Self> {
        SPECS
            .binary_search_by(|s| s.id.cmp(id))
            .ok()
            .map(|i| SPECS[i].counter)
    }
}

/// 静态数据，下标同 [`CounterId`]。
pub static SPECS: [CounterSpec; COUNTER_COUNT] = [
    CounterSpec {
        counter: CounterId::AbyssalCurse,
        id: "AbyssalCurseCounter",
        display_card: cards::TSC_955t, // SirakessCultist_AbyssalCurseToken
        related: &[
            cards::TSC_956, // DraggedBelow
            cards::TSC_955, // SirakessCultist
            cards::TSC_924, // AbyssalWave
            cards::TSC_959, // Zaqul
        ],
        subscription: Subscription::Tags(&[GameTag::TagScriptDataNum1]),
    },
    CounterSpec {
        counter: CounterId::AmountHealedThisGame,
        id: "AmountHealedThisGameCounter",
        display_card: cards::DAL_799, // CrystalStag
        related: &[
            cards::DAL_799, // CrystalStag
        ],
        subscription: Subscription::Tags(&[GameTag::AmountHealedThisGame]),
    },
    CounterSpec {
        counter: CounterId::AnachronosTurn,
        id: "AnachronosTurnCounter",
        display_card: cards::RLK_919, // Anachronos
        related: &[],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::TagScriptDataNum2]),
    },
    CounterSpec {
        counter: CounterId::AnimalCompanion,
        id: "AnimalCompanionCounter",
        display_card: cards::CORE_NEW1_031, // AnimalCompanionCore
        related: &[
            cards::CORE_NEW1_031, // AnimalCompanionCore
            cards::NEW1_031,      // AnimalCompanionLegacy
            cards::VAN_NEW1_031,  // AnimalCompanionVanilla
            cards::EDR_853,       // BrollBearmantle
            cards::OG_211,        // CallOfTheWild
            cards::CORE_OG_211,   // CallOfTheWildCore
            cards::DMF_123,       // OpenTheCages
            cards::TOY_353,       // PatchworkPals
            cards::MEND_307,      // RoamFree
            cards::MEND_301,      // Spiritspeaker
            cards::LOOT_217,      // ToMySide
        ],
        subscription: Subscription::Tags(&[
            GameTag::Zone,
            GameTag::HiddenScriptData4,
            GameTag::HiddenScriptData5,
            GameTag::HiddenScriptData6,
        ]),
    },
    CounterSpec {
        counter: CounterId::AshalonRidgeGuardian,
        id: "AshalonRidgeGuardianCounter",
        display_card: cards::TLC_229t14, // SpiritoftheMountain_AshalonRidgeGuardianToken
        related: &[],
        subscription: Subscription::Tags(&[GameTag::TagScriptDataNum1, GameTag::TagScriptDataNum2]),
    },
    CounterSpec {
        counter: CounterId::AsteroidExtraDamage,
        id: "AsteroidExtraDamageCounter",
        display_card: cards::GDB_430, // Asteroid
        related: &[],
        subscription: Subscription::Tags(&[GameTag::Gametag3559]),
    },
    CounterSpec {
        counter: CounterId::AstralAutomaton,
        id: "AstralAutomatonCounter",
        display_card: cards::TTN_401, // AstralAutomaton
        related: &[
            cards::TTN_401, // AstralAutomaton
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::AvianaElunesChosenTurn,
        id: "AvianaElunesChosenTurnCounter",
        display_card: cards::EDR_895, // AvianaElunesChosen
        related: &[],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::TagScriptDataNum1]),
    },
    CounterSpec {
        counter: CounterId::BeastsSummonedThisGame,
        id: "BeastsSummonedThisGameCounter",
        display_card: cards::AT_041, // KnightOfTheWild
        related: &[
            cards::AT_041,  // KnightOfTheWild
            cards::WON_003, // KnightOfTheWildWONDERS
            cards::AV_291,  // FrostsaberMatriarch
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::BloodRunesPlayed,
        id: "BloodRunesPlayedCounter",
        display_card: cards::BE_287, // Ghuun
        related: &[
            cards::BE_287, // Ghuun
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::CapturedArchmage,
        id: "CapturedArchmageCounter",
        display_card: cards::JAIL_974, // CapturedArchmage
        related: &[
            cards::JAIL_974, // CapturedArchmage
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::CardsDrawnThisGame,
        id: "CardsDrawnThisGameCounter",
        display_card: cards::TOY_530, // PlayhouseGiant
        related: &[
            cards::TOY_530, // PlayhouseGiant
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::CardsDrawnThisTurn,
        id: "CardsDrawnThisTurnCounter",
        display_card: cards::TOY_519, // EverythingMustGo
        related: &[
            cards::TOY_519, // EverythingMustGo
            cards::SW_037,  // IreboundBrute
            cards::SW_454,  // LionsFrenzy
            cards::TTN_841, // Momentum
            cards::TTN_844, // ArguniteGolem
            cards::YOG_402, // Mindbender
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::NumTurnsInPlay]),
    },
    CounterSpec {
        counter: CounterId::CardsPlayedFor2Mana,
        id: "CardsPlayedFor2ManaCounter",
        display_card: cards::JAIL_474, // JadeGuardians
        related: &[
            cards::JAIL_474, // JadeGuardians
            cards::JAIL_470, // LotusTroublemaker
        ],
        subscription: Subscription::Tags(&[GameTag::NumResourcesSpentThisGame, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::CardsPlayedThisTurn,
        id: "CardsPlayedThisTurnCounter",
        display_card: cards::EX1_613, // EdwinVancleef
        related: &[
            cards::EX1_613,      // EdwinVancleef
            cards::VAN_EX1_613,  // EdwinVancleefVanilla
            cards::DMF_519,      // PrizePlunderer
            cards::REV_750,      // SinstoneGraveyard
            cards::CORE_REV_750, // SinstoneGraveyardCorePlaceholder
            cards::YOD_017,      // ShadowSculptor
            cards::FIR_919,      // EverburningPhoenix
            cards::UNG_063,      // Biteweed
            cards::REV_940,      // NecrolordDraka
            cards::CORE_REV_940, // NecrolordDrakaCorePlaceholder
            cards::ICC_910,      // SpectralPillager
            cards::CORE_ICC_910, // SpectralPillagerCorePlaceholder
            cards::MAW_020,      // ScribblingStenographer
            cards::CORE_MAW_020, // ScribblingStenographerCorePlaceholder
            cards::AV_134,       // FrostwolfWarmaster
            cards::JAIL_909,     // DefiasWannabe
        ],
        subscription: Subscription::Tags(&[
            GameTag::Zone,
            GameTag::CantPlay,
            GameTag::NumTurnsInPlay,
        ]),
    },
    CounterSpec {
        counter: CounterId::CardsThatDidntStartInDeckPlayed,
        id: "CardsThatDidntStartInDeckPlayedCounter",
        display_card: cards::DINO_409, // Techysaurus
        related: &[
            cards::DINO_409, // Techysaurus
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::ChaoticTendril,
        id: "ChaoticTendrilCounter",
        display_card: cards::YOG_514, // ChaoticTendril
        related: &[
            cards::YOG_514, // ChaoticTendril
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::Colossus,
        id: "ColossusCounter",
        display_card: cards::SC_758, // Colossus
        related: &[
            cards::SC_758, // Colossus
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::CthunAbilitiesTriggered,
        id: "CthunAbilitiesTriggeredCounter",
        display_card: cards::BE_013, // CthunEyeOfTheEmpire
        related: &[
            cards::BE_013, // CthunEyeOfTheEmpire
        ],
        subscription: Subscription::Tags(&[
            GameTag::CthunAbility1Used,
            GameTag::CthunAbility2Used,
            GameTag::CthunAbility3Used,
            GameTag::CthunAbility4Used,
        ]),
    },
    CounterSpec {
        counter: CounterId::Cthun,
        id: "CthunCounter",
        display_card: cards::OG_280, // Cthun
        related: &[
            cards::OG_280, // Cthun
        ],
        subscription: Subscription::Tags(&[GameTag::CthunAttackBuff, GameTag::CthunHealthBuff]),
    },
    CounterSpec {
        counter: CounterId::DeathrattleMinionsSummonedThisGame,
        id: "DeathrattleMinionsSummonedThisGameCounter",
        display_card: cards::BE_017, // NzothDreamsEnd
        related: &[
            cards::BE_017, // NzothDreamsEnd
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::DeathwingDiscount,
        id: "DeathwingDiscount",
        display_card: cards::CATA_190h, // DeathwingWorldbreakerHeroic
        related: &[
            cards::CATA_497,  // Ultraxion
            cards::CATA_190h, // DeathwingWorldbreakerHeroic
        ],
        subscription: Subscription::Tags(&[GameTag::TagScriptDataNum1]),
    },
    CounterSpec {
        counter: CounterId::DiscoversThisGame,
        id: "DiscoversThisGameCounter",
        display_card: cards::GDB_237, // AlienEncounters
        related: &[
            cards::GDB_237, // AlienEncounters
        ],
        subscription: Subscription::Tags(&[]),
    },
    CounterSpec {
        counter: CounterId::DiveTheGolakkaDepthsBuff,
        id: "DiveTheGolakkaDepthsBuffCounter",
        display_card: cards::TLC_426, // DiveTheGolakkaDepths
        related: &[],
        subscription: Subscription::Tags(&[GameTag::TagScriptDataNum1]),
    },
    CounterSpec {
        counter: CounterId::ElementalTurnSequence,
        id: "ElementalTurnSequenceCounter",
        display_card: cards::WW_025, // AzeriteGiant
        related: &[
            cards::WW_025,  // AzeriteGiant
            cards::DRG_324, // ElementalAllies
            cards::WW_424,  // OverflowSurger
            cards::WW_026,  // SkarrTheCatastrophe
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CurrentPlayer]),
    },
    CounterSpec {
        counter: CounterId::ElwynnBoar,
        id: "ElwynnBoarCounter",
        display_card: cards::SW_075, // ElwynnBoar
        related: &[
            cards::SW_075, // ElwynnBoar
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::ExcavateTier,
        id: "ExcavateTierCounter",
        display_card: cards::WW_001, // KoboldMiner
        related: &[
            cards::WW_001,   // KoboldMiner
            cards::WW_002,   // BurrowBuster
            cards::WW_412,   // BloodrockCoShovel
            cards::WW_417,   // DrillyTheKid
            cards::WW_378,   // Smokestack
            cards::WW_442,   // MoargDrillfist
            cards::WW_380,   // BlastCharge
            cards::WW_334,   // ReinforcedPlating
            cards::WW_009,   // Cryopreservation
            cards::WW_426,   // BlastmageMiner
            cards::DEEP_018, // Shroomscavate
            cards::DEEP_033, // FossilizedKaleidosaur
            cards::WW_352,   // ReapWhatYouSow
            cards::WW_322,   // SkeletonCrew
            cards::DEEP_009, // DiggingStraightDown
        ],
        subscription: Subscription::Tags(&[GameTag::CurrentExcavateTier]),
    },
    CounterSpec {
        counter: CounterId::ExpensiveSpellsPlayed,
        id: "ExpensiveSpellsPlayedCounter",
        display_card: cards::LOOT_535, // DragoncallerAlanna
        related: &[
            cards::LOOT_535, // DragoncallerAlanna
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::ExtraAnimalCompanion,
        id: "ExtraAnimalCompanionCounter",
        display_card: cards::MEND_304, // TalyaEarthstrider
        related: &[
            cards::MEND_304, // TalyaEarthstrider
        ],
        subscription: Subscription::Tags(&[GameTag::Gametag4629]),
    },
    CounterSpec {
        counter: CounterId::Fatigue,
        id: "FatigueCounter",
        display_card: cards::Story_10_SkullofGuldan, // SkullOfGuldanSTORMWIND1
        related: &[
            cards::ETC_068,  // BaritoneImp
            cards::ETC_069,  // Crescendo
            cards::YOG_301,  // EncroachingInsanity
            cards::ETC_070,  // CrazedConductor
            cards::ONY_034t, // CurseofAgony_AgonyToken
        ],
        subscription: Subscription::Tags(&[GameTag::Fatigue]),
    },
    CounterSpec {
        counter: CounterId::FriendlyAttacksThisGame,
        id: "FriendlyAttacksThisGameCounter",
        display_card: cards::CATA_568, // MuradinsLastStand
        related: &[
            cards::CATA_568, // MuradinsLastStand
        ],
        subscription: Subscription::Tags(&[GameTag::Attacking]),
    },
    CounterSpec {
        counter: CounterId::FriendlyMinionsDiedThisGame,
        id: "FriendlyMinionsDiedThisGameCounter",
        display_card: cards::EDR_430, // Aessina
        related: &[
            cards::EDR_430, // Aessina
            cards::EDR_941, // Starsurge
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::Galakrond,
        id: "GalakrondCounter",
        display_card: cards::DRG_610, // GalakrondTheNightmare
        related: &[
            cards::DRG_610, // GalakrondTheNightmare
            cards::DRG_620, // GalakrondTheTempest
            cards::DRG_600, // GalakrondTheWretched
            cards::DRG_660, // GalakrondTheUnspeakable
            cards::DRG_650, // GalakrondTheUnbreakable
        ],
        subscription: Subscription::Tags(&[GameTag::InvokeCounter]),
    },
    CounterSpec {
        counter: CounterId::Herald,
        id: "HeraldCounter",
        display_card: cards::CATA_722, // EnvoyOfTheEnd
        related: &[
            cards::CATA_780,  // ObsessiveTechnician
            cards::CATA_156,  // ExperimentalAnimation
            cards::CATA_155,  // ArisenOnyxia
            cards::CATA_530,  // FelInfusion
            cards::CATA_525,  // ArmoredBloodletter
            cards::CATA_151,  // AzsharaOceanLord
            cards::CATA_785,  // RiteOfTwilight
            cards::CATA_158,  // ManiacalFollower
            cards::CATA_154,  // Sinestra
            cards::CATA_565,  // SkywallSentinel
            cards::CATA_561,  // RitualOfPower
            cards::CATA_153,  // AlakirLordOfStorms
            cards::CATA_725,  // ShadowswornDisciple
            cards::CATA_492,  // ShrineOfTwilight
            cards::CATA_726,  // ChogallMastermind
            cards::CATA_580,  // CataclysmicWarAxe
            cards::CATA_160,  // ScorchingRavager
            cards::CATA_150,  // RagnarosTheGreatFire
            cards::CATA_722,  // EnvoyOfTheEnd
            cards::CATA_497,  // Ultraxion
            cards::CATA_190h, // DeathwingWorldbreakerHeroic
        ],
        subscription: Subscription::Tags(&[GameTag::HeraldColossalAmount]),
    },
    CounterSpec {
        counter: CounterId::HeroPowersThisGame,
        id: "HeroPowersThisGameCounter",
        display_card: cards::EDR_477, // GlowrootLure
        related: &[
            cards::EDR_477, // GlowrootLure
        ],
        subscription: Subscription::Tags(&[GameTag::NumTimesHeroPowerUsedThisGame]),
    },
    CounterSpec {
        counter: CounterId::HolySpellsPlayed,
        id: "HolySpellsPlayedCounter",
        display_card: cards::MIS_918, // FlickeringLightbot
        related: &[
            cards::MIS_918, // FlickeringLightbot
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::Imbue,
        id: "ImbueCounter",
        display_card: cards::EDR_888, // MalorneTheWaywatcher
        related: &[
            cards::EDR_847p, // DreamboundDisciple_BlessingOfTheGolem
            cards::EDR_850p, // BlessingOfTheWolf
            cards::EDR_851p, // BlessingOfTheWisp
            cards::EDR_445p, // BlessingOfTheDragon
            cards::EDR_449p, // LunarwingMessenger_BlessingOfTheMoon
            cards::EDR_448p, // BlessingOfTheWind
            cards::END_003p, // Finality_BlessingOfTheInfinite
            cards::END_000p, // Eventuality_BlessingOfTheBronze
            cards::EDR_888,  // MalorneTheWaywatcher
            cards::EDR_845,  // HamuulRunetotem
        ],
        subscription: Subscription::Tags(&[
            GameTag::HasActivatePower,
            GameTag::ImbueSubCounter,
            GameTag::Gametag3527,
        ]),
    },
    CounterSpec {
        counter: CounterId::InfestTheScullery,
        id: "InfestTheSculleryCounter",
        display_card: cards::JAIL_200, // InfestTheScullery
        related: &[
            cards::JAIL_200, // InfestTheScullery
        ],
        subscription: Subscription::Tags(&[GameTag::Attacking]),
    },
    CounterSpec {
        counter: CounterId::JadeDisplay,
        id: "JadeDisplayCounter",
        display_card: cards::TOY_803, // JadeDisplay
        related: &[
            cards::TOY_803, // JadeDisplay
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::JadeGolem,
        id: "JadeGolemCounter",
        display_card: cards::CFM_712_t01, // JadeGolem1
        related: &[
            cards::CFM_602, // JadeIdol
            cards::CFM_713, // JadeBlossom
            cards::CFM_343, // JadeBehemoth
            cards::WON_303, // JadeBehemothWONDERS
            cards::CFM_691, // JadeSwarmer
            cards::WON_067, // JadeSwarmerWONDERS
            cards::WON_078, // JadeTelegram
            cards::CFM_690, // JadeShuriken
            cards::WON_070, // JadeShurikenWONDERS
            cards::CFM_717, // JadeClaws
            cards::CFM_707, // JadeLightning
            cards::WON_082, // JadeLightningWONDERS
            cards::CFM_312, // JadeChieftain
            cards::WON_084, // JadeChieftainWONDERS
            cards::CFM_715, // JadeSpirit
            cards::WON_118, // JadeSpiritWONDERS
            cards::CFM_902, // AyaBlackpaw
            cards::WON_136, // AyaBlackpawWONDERS
        ],
        subscription: Subscription::Tags(&[GameTag::JadeGolem]),
    },
    CounterSpec {
        counter: CounterId::Kiljaeden,
        id: "KiljaedenCounter",
        display_card: cards::GDB_145, // Kiljaeden
        related: &[],
        subscription: Subscription::AnyTagOf(cards::GDB_145e), // Kiljaeden_KiljaedensPortalEnchantment
    },
    CounterSpec {
        counter: CounterId::LeylineCostReduction,
        id: "LeylineCostReductionCounter",
        display_card: cards::MEND_501, // LeyWalker
        related: &[
            cards::MEND_501, // LeyWalker
            cards::MEND_505, // TheArcanomicon
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::LeylineEffectIncrease,
        id: "LeylineEffectIncreaseCounter",
        display_card: cards::MEND_506, // MysticRunesaber
        related: &[
            cards::MEND_506, // MysticRunesaber
            cards::MEND_505, // TheArcanomicon
        ],
        subscription: Subscription::Tags(&[GameTag::Gametag4288]),
    },
    CounterSpec {
        counter: CounterId::LeylineExtraTrigger,
        id: "LeylineExtraTriggerCounter",
        display_card: cards::MEND_503, // SurgeNeedle
        related: &[
            cards::MEND_503, // SurgeNeedle
            cards::MEND_505, // TheArcanomicon
        ],
        subscription: Subscription::Tags(&[GameTag::Gametag4283]),
    },
    CounterSpec {
        counter: CounterId::LibramCostReduction,
        id: "LibramCostReductionCounter",
        display_card: cards::BT_020, // AldorAttendant
        related: &[
            cards::BT_025,  // LibramOfWisdom
            cards::GDB_137, // LibramOfClarity
            cards::GDB_138, // LibramOfDivinity
            cards::BT_011,  // LibramOfJustice
            cards::GDB_139, // LibramOfFaith
            cards::YOP_011, // LibramOfJudgment
            cards::BT_024,  // LibramOfHope
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::ManaSpentOnMinionsThisGame,
        id: "ManaSpentOnMinionsThisGameCounter",
        display_card: cards::BE_784, // YshaarjTitanBane
        related: &[
            cards::BE_784, // YshaarjTitanBane
        ],
        subscription: Subscription::Tags(&[GameTag::NumResourcesSpentThisGame]),
    },
    CounterSpec {
        counter: CounterId::MinionTypesPlayedThisGame,
        id: "MinionTypesPlayedThisGameCounter",
        display_card: cards::ETC_409, // TheOneAmalgamBand
        related: &[
            cards::TLC_464, // MountainMap
            cards::TLC_229, // SpiritOfTheMountain
            cards::ETC_408, // PowerSlider
            cards::ETC_409, // TheOneAmalgamBand
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::MinionsDiedThisGame,
        id: "MinionsDiedThisGameCounter",
        display_card: cards::WW_373, // ReskaThePitBoss
        related: &[
            cards::WW_373, // ReskaThePitBoss
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::MinionsDiedThisTurn,
        id: "MinionsDiedThisTurnCounter",
        display_card: cards::END_004, // RemnantOfRage
        related: &[
            cards::END_004, // RemnantOfRage
            cards::BRM_009, // VolcanicLumberer
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::NumTurnsInPlay]),
    },
    CounterSpec {
        counter: CounterId::OverloadThisGame,
        id: "OverloadThisGameCounter",
        display_card: cards::END_030, // HaywireHornswog
        related: &[
            cards::END_030, // HaywireHornswog
        ],
        subscription: Subscription::Tags(&[GameTag::OverloadThisGame]),
    },
    CounterSpec {
        counter: CounterId::PaladinCardsPlayed,
        id: "PaladinCardsPlayedCounter",
        display_card: cards::TID_077, // Lightray
        related: &[
            cards::TID_077, // Lightray
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::PlayedDragons,
        id: "PlayedDragonsCounter",
        display_card: cards::TOY_385, // TimewinderZarimi
        related: &[
            cards::TOY_385, // TimewinderZarimi
            cards::ONY_005, // Kazakusan
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::PlayedSpellSchools,
        id: "PlayedSpellSchoolsCounter",
        display_card: cards::TTN_476, // DiscoveryOfMagic
        related: &[
            cards::DED_524, // Multicaster
            cards::VAC_308, // SirenSong
            cards::TSC_648, // CoralKeeper
            cards::VAC_301, // RazzleDazzler
            cards::TTN_476, // DiscoveryOfMagic
            cards::TTN_478, // InquisitiveCreation
            cards::TTN_085, // WisdomOfNorgannon
            cards::TTN_071, // Sif
            cards::TTN_480, // ElementalInspiration
            cards::AV_200,  // MagisterDawngrasp
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::PlayedSpells,
        id: "PlayedSpellsCounter",
        display_card: cards::OG_134, // YoggSaronHopesEnd
        related: &[
            cards::OG_134,       // YoggSaronHopesEnd
            cards::KAR_711,      // ArcaneGiant
            cards::TRL_408,      // GraveHorror
            cards::DMF_060,      // UmbralOwlDARKMOON_FAIRE
            cards::CORE_DMF_060, // UmbralOwlPLACEHOLDER_202204
            cards::DMF_004,      // YoggSaronMasterOfFate
            cards::YOG_521,      // SaroniteShambler
            cards::YOG_528,      // ContaminatedLasher
            cards::YOG_518,      // MeddlesomeServant
            cards::YOG_411,      // PrisonBreaker
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::PogoHopper,
        id: "PogoHopperCounter",
        display_card: cards::BOT_283, // PogoHopper
        related: &[
            cards::BOT_283, // PogoHopper
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::ProtossMinionCostReduction,
        id: "ProtossMinionCostReductionCounter",
        display_card: cards::SC_753, // PhotonCannon
        related: &[
            cards::SC_764, // Sentry
            cards::SC_753, // PhotonCannon
            cards::SC_754, // Artanis
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::SelfDamage,
        id: "SelfDamageCounter",
        display_card: cards::VAC_945, // PartyPlannerVona
        related: &[
            cards::VAC_945, // PartyPlannerVona
            cards::TTN_462, // ImprisonedHorror
        ],
        subscription: Subscription::Tags(&[GameTag::Predamage, GameTag::Damage]),
    },
    CounterSpec {
        counter: CounterId::SilverHandRecruitBuff,
        id: "SilverHandRecruitBuffCounter",
        display_card: cards::CS2_101t, // SilverHandRecruitLegacyToken1
        related: &[
            cards::MEND_800, // BrashBattlemaster
            cards::MEND_801, // ResilientSavior
            cards::MEND_803, // EmboldeningBlade
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::SpellsPlayedInCharacters,
        id: "SpellsPlayedInCharactersCounter",
        display_card: cards::VAC_558, // SeaShanty
        related: &[
            cards::VAC_558, // SeaShanty
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::SummonedDragons,
        id: "SummonedDragonsCounter",
        display_card: cards::WW_825, // FyeTheSettingSun
        related: &[
            cards::TOY_385, // TimewinderZarimi
            cards::WW_825,  // FyeTheSettingSun
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
    CounterSpec {
        counter: CounterId::TheCeaselessExpanse,
        id: "TheCeaselessExpanseCounter",
        display_card: cards::GDB_142, // TheCeaselessExpanse
        related: &[
            cards::GDB_142, // TheCeaselessExpanse
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::TimethiefRafaam,
        id: "TimethiefRafaamCounter",
        display_card: cards::TIME_005, // TimethiefRafaam
        related: &[
            cards::TIME_005, // TimethiefRafaam
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::TyrandeSpellsPlayed,
        id: "TyrandeSpellsPlayedCounter",
        display_card: cards::EDR_464, // Tyrande
        related: &[],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::TagScriptDataNum1]),
    },
    CounterSpec {
        counter: CounterId::VoidSoul,
        id: "VoidSoulCounter",
        display_card: cards::JAIL_732, // VoidSoul
        related: &[
            cards::JAIL_732, // VoidSoul
            cards::JAIL_891, // VoidBlast
            cards::JAIL_733, // ViciousVoidscale
            cards::JAIL_730, // StardustScythe
        ],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::CantPlay]),
    },
    CounterSpec {
        counter: CounterId::WheelOfDeathTurns,
        id: "WheelOfDeathTurnsCounter",
        display_card: cards::TOY_529, // WheelOfDeath
        related: &[],
        subscription: Subscription::Tags(&[GameTag::Zone, GameTag::TagScriptDataNum1]),
    },
    CounterSpec {
        counter: CounterId::Ysondre,
        id: "YsondreCounter",
        display_card: cards::EDR_465, // Ysondre
        related: &[
            cards::EDR_465, // Ysondre
        ],
        subscription: Subscription::Tags(&[GameTag::Zone]),
    },
];
