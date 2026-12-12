//! `BLOCK_START` 里“这个块会生成哪几张固定的牌”的查表（`PowerGameStateParser.swift:858-1603`）。
//!
//! 只收纯数据分支；带逻辑的分支在 `card_hooks.rs`。行尾注释是旧版 `CardIds` 里的名字。
//! `card_hooks.rs` 的测试会解析旧版源码逐条对照，两边不一致就失败。

use hs_carddb::{CardIdx, cards as db};

use crate::state::DeckLocation::{self, Bottom, Unknown};

/// 固定生成的一组牌：（卡, 张数, 牌库位置）。
pub(crate) type Generated = &'static [(CardIdx, u8, DeckLocation)];

/// `TRIGGER` 块。
#[rustfmt::skip]
#[deny(unreachable_patterns)]
pub(crate) fn trigger_known(card: CardIdx) -> Option<Generated> {
    Some(match card {
        db::CFM_324 => &[(db::CFM_324t, 1, Unknown)], // WhiteEyes
        db::UNG_914 => &[(db::UNG_914t1, 1, Unknown)], // RaptorHatchling
        db::UNG_957 => &[(db::UNG_957t1, 1, Unknown)], // DirehornHatchling
        db::LOOT_144 => &[(db::GAME_005, 2, Unknown)], // HoardingDragon
        db::LOOT_534 => &[(db::GAME_005, 1, Unknown)], // GildedGargoyle
        db::LOOT_056 => &[(db::LOOT_056, 1, Unknown)], // AstralTiger
        db::LOOT_542 => &[(db::LOOT_542, 1, Unknown)], // Kingsbane
        db::CFM_095 => &[(db::CFM_095, 1, Unknown)], // WeaselTunneler
        db::BOT_102 => &[(db::BOT_102t, 2, Unknown)], // SparkDrill
        db::TRL_541t => &[(db::TRL_541t, 2, Unknown)], // HakkartheSoulflayer_CorruptedBloodToken
        db::TRL_306 => &[(db::TRL_306, 1, Unknown)], // ImmortalPrelate
        db::MIS_308 => &[(db::BOT_511t, 1, Unknown)], // Explodineer
        db::DAL_063 => &[(db::BOT_511t, 1, Unknown)], // Wrenchcalibur
        db::DRG_317 => &[(db::CS2_005, 3, Unknown)], // SecureTheDeck
        db::DRG_036 => &[(db::DRG_036t, 1, Unknown)], // Waxadred
        db::DRG_071 => &[(db::DRG_071t, 2, Unknown)], // BadLuckAlbatross
        db::BT_197 => &[(db::BT_197t, 1, Unknown)], // ReliquaryOfSouls
        db::BT_028 => &[(db::BT_028t, 1, Unknown)], // AstromancerSolarian
        db::BT_309 => &[(db::BT_309t, 1, Unknown)], // KanrethadEbonlocke
        db::BT_019 => &[(db::BT_019t, 1, Unknown)], // MurgurMurgurgle
        db::BT_713 => &[(db::BT_713t, 1, Unknown)], // Akama
        db::BT_136 => &[(db::BT_136t, 1, Unknown)], // ArchsporeMsshifn
        db::BT_109 => &[(db::BT_109t, 1, Unknown)], // LadyVashj
        db::BT_210 => &[(db::BT_210t, 1, Unknown)], // ZixorApexPredator
        db::BT_123 => &[(db::BT_123t, 1, Unknown)], // KargathBladefist
        db::SCH_708 => &[(db::SCH_708t, 1, Unknown)], // SneakyDelinquent
        db::SCH_707 => &[(db::SCH_707t, 1, Unknown)], // FishyFlyer
        db::SCH_709 => &[(db::SCH_709t, 1, Unknown)], // SmugSenior
        db::ONY_028 => &[(db::ONY_028t, 1, Unknown)], // MidaPureLight
        db::ONY_034 => &[(db::ONY_034t, 3, Unknown)], // CurseOfAgony
        db::TSC_919 => &[(db::TSC_919t, 1, Bottom)], // AzsharanSentinel
        db::TSC_913 => &[(db::TSC_913t, 1, Bottom)], // AzsharanTrident
        db::TSC_945 => &[(db::TSC_945t, 1, Bottom)], // AzsharanSaber
        db::TSC_057 => &[(db::TSC_057t, 1, Bottom)], // AzsharanDefector
        db::TSC_653 => &[(db::TSC_653, 1, Bottom)], // Bottomfeeder
        db::TSC_633 => &[(db::TSC_638, 1, Unknown)], // PiranhaPoacher
        db::REV_952 => &[(db::CS2_101t, 2, Unknown)], // SinfulSousChef
        db::NX2_034 => &[(db::NX2_034t, 1, Unknown), (db::NX2_034t1, 1, Unknown), (db::NX2_034t2, 1, Unknown)], // RivendareWarrider
        db::LOE_012 => &[(db::GAME_005, 2, Unknown)], // TombPillager
        db::CORE_LOE_012 => &[(db::GAME_005, 2, Unknown)], // TombPillagerPLACEHOLDER_202204
        db::WON_340 => &[(db::GAME_005, 2, Unknown)], // TombPillagerWONDERS
        db::SW_434 => &[(db::GAME_005, 2, Unknown)], // LoanShark
        db::TTN_921 => &[(db::GAME_005, 1, Unknown)], // CoppertailSnoop
        db::WW_041 => &[(db::WW_044t, 1, Bottom)], // DisposalAssistant
        db::WW_043 => &[(db::WW_044t, 1, Bottom)], // SludgeOnWheels
        db::VAC_958 => &[(db::VAC_958, 1, Unknown)], // AdaptiveAmalgam
        db::VAC_933 => &[(db::VAC_933t, 6, Unknown)], // PatchesThePilot
        db::WW_827 => &[(db::WW_816t, 1, Unknown)], // WhelpWrangler
        db::VAC_413 => &[(db::VAC_413t, 1, Unknown)], // RangerGilly
        db::WW_331 => &[(db::WW_331t, 1, Unknown)], // MiracleSalesman
        db::WW_813 => &[(db::CORE_DS1_185, 1, Unknown)], // Starshooter
        db::VAC_922 => &[(db::VAC_917t, 1, Unknown)], // LifesavingAura
        db::VAC_330 => &[(db::GAME_005, 1, Unknown)], // MetalDetector
        db::TIME_875t => &[(db::TIME_875t, 1, Unknown)], // GaronaHalforcen_KingLlaneToken
        db::GDB_138e2 => &[(db::GDB_138, 1, Unknown)], // LibramofDivinity_LibramOfDivinityEnchantment
        db::VAC_427e => &[(db::VAC_427, 1, Unknown)], // Corpsicle_CorpsicleEnchantment
        db::END_025e => &[(db::END_025, 1, Unknown)], // EternalFirebolt_EternalFireboltEnchantment
        db::TLC_630 => &[(db::TLC_630t, 1, Unknown)], // GorishiWasp
        db::JAIL_730 => &[(db::JAIL_732, 1, Unknown)], // StardustScythe
        db::JAIL_733 => &[(db::JAIL_732, 1, Unknown)], // ViciousVoidscale
        db::EDR_978 => &[(db::EDR_978, 1, Bottom)], // Meadowstrider
        db::JAIL_399 => &[(db::JAIL_399t1, 2, Bottom)], // ImpGangStooge
        db::TLC_241 => &[(db::TLC_241t, 1, Unknown)], // IdoOfTheThreshfleet
        _ => return None,
    })
}

/// `POWER` 块。
#[rustfmt::skip]
#[deny(unreachable_patterns)]
pub(crate) fn power_known(card: CardIdx) -> Option<Generated> {
    Some(match card {
        db::AT_035 => &[(db::AT_035t, 3, Unknown)], // BeneathTheGrounds
        db::GVG_056 => &[(db::GVG_056t, 1, Unknown)], // IronJuggernaut
        db::LOE_002 => &[(db::LOE_002t, 1, Unknown)], // ForgottenTorch
        db::LOE_007 => &[(db::LOE_007t, 1, Unknown)], // CurseOfRafaam
        db::LOE_110 => &[(db::LOE_110t, 1, Unknown)], // AncientShade
        db::LOE_111 => &[(db::LOE_111, 1, Unknown)], // ExcavatedEvil
        db::LOE_079 => &[(db::LOE_019t, 1, Unknown)], // EliseStarseeker
        db::CORE_LOE_079 => &[(db::LOE_019t, 1, Unknown)], // EliseStarseeker1810
        db::LOE_019t => &[(db::LOE_019t2, 1, Unknown)], // EliseStarseeker_MapToTheGoldenMonkeyToken
        db::OG_255 => &[(db::OG_279, 1, Unknown)], // Doomcaller
        db::CFM_602 => &[(db::CFM_602, 3, Unknown)], // JadeIdol
        db::CFM_602b => &[(db::CFM_602, 3, Unknown)], // JadeIdol_JadeStash
        db::UNG_920t1 => &[(db::UNG_920t2, 20, Unknown)], // TheMarshQueen_QueenCarnassaToken
        db::UNG_851 => &[(db::UNG_851t1, 1, Unknown)], // EliseTheTrailblazer
        db::ICC_069 => &[(db::CS2_027, 1, Unknown)], // GhastlyConjurer
        db::CORE_ICC_069 => &[(db::CS2_027, 1, Unknown)], // GhastlyConjurerCorePlaceholder
        db::BAR_533 => &[(db::BAR_533t, 2, Unknown)], // ThorngrowthSentries
        db::LOOT_106 => &[(db::LOOT_106t, 5, Unknown)], // DeckOfWonders
        db::LOOT_526 => &[(db::LOOT_526t, 3, Unknown)], // TheDarkness
        db::LOOT_026 => &[(db::LOOT_026e, 3, Unknown)], // FaldoreiStrider
        db::CORE_LOOT_026 => &[(db::LOOT_026e, 3, Unknown)], // FaldoreiStriderInvalid
        db::LOOT_541 => &[(db::LOOT_541t, 1, Unknown)], // KingTogwaggle
        db::LOOTA_843 => &[(db::LOOTA_843, 1, Unknown)], // TheCandle
        db::GILA_816a => &[(db::GILA_816b, 1, Unknown)], // CoinPouchGILNEAS
        db::GILA_816b => &[(db::GILA_816c, 1, Unknown)], // SackOfCoinsGILNEAS
        db::GILA_817 => &[(db::GILA_818, 1, Unknown)], // CreepyCurioGILNEAS
        db::GILA_818 => &[(db::GILA_819, 1, Unknown)], // HauntedCurioGILNEAS
        db::GILA_852a => &[(db::GILA_852b, 1, Unknown)], // OldMilitiaHornGILNEAS
        db::GILA_852b => &[(db::GILA_852c, 1, Unknown)], // MilitiaHornGILNEAS
        db::GILA_821a => &[(db::GILA_821b, 1, Unknown)], // SurlyMobGILNEAS
        db::GILA_821b => &[(db::GILA_821c, 1, Unknown)], // AngryMobGILNEAS
        db::BOT_538 => &[(db::BOT_102t, 1, Unknown)], // SparkEngine
        db::BOT_219 => &[(db::BOT_219t, 1, Unknown)], // ExtraArms
        db::BOT_511 => &[(db::BOT_511t, 1, Unknown)], // SeaforiumBomber
        db::DAL_060 => &[(db::BOT_511t, 1, Unknown)], // ClockworkGoblin
        db::GIL_687 => &[(db::GAME_005, 1, Unknown)], // Wanted
        db::TRL_900 => &[(db::TRL_348t, 10, Unknown)], // HalazziTheLynx
        db::DMF_065 => &[(db::TRL_509t, 4, Unknown)], // BananaVendor
        db::TRL_509 => &[(db::TRL_509t, 2, Unknown)], // BananaBuffoon
        db::TRL_504 => &[(db::GAME_005, 1, Unknown)], // BootyBayBookie
        db::DAL_582 => &[(db::DAL_582t, 1, Unknown)], // PortalKeeper
        db::DAL_565 => &[(db::DAL_582t, 1, Unknown)], // PortalOverfiend
        db::ULD_439 => &[(db::ULD_439t, 2, Unknown)], // SandwaspQueen
        db::ULD_286 => &[(db::ULD_286t, 3, Unknown)], // ShadowOfDeath
        db::ULD_324 => &[(db::ULD_324t, 3, Unknown)], // Impbalming
        db::DRG_320 => &[(db::DRG_320t, 7, Unknown)], // YseraUnleashed
        db::DRG_035 => &[(db::DRG_035t, 2, Unknown)], // BloodsailFlybooter
        db::DRG_027 => &[(db::GAME_005, 3, Unknown)], // UmbralSkulker
        db::SCH_307 => &[(db::SCH_307t, 2, Unknown)], // SchoolSpirits
        db::SCH_701 => &[(db::SCH_307t, 2, Unknown)], // SoulShear
        db::SCH_700 => &[(db::SCH_307t, 2, Unknown)], // SpiritJailer
        db::SCH_252 => &[(db::SCH_307t, 2, Unknown)], // Marrowslicer
        db::DMF_100 => &[(db::DMF_100t, 2, Unknown)], // ConfectionCyclone
        db::DMF_733 => &[(db::DMF_057, 1, Unknown), (db::DMF_058, 1, Unknown)], // KiriChosenOfElune
        db::CORE_DMF_733 => &[(db::CORE_DMF_057, 1, Unknown), (db::CORE_DMF_058, 1, Unknown)], // KiriChosenOfEluneCore
        db::DMF_254t3 => &[(db::DMF_254, 1, Unknown)], // CThuntheShattered_EyeOfCthunToken
        db::DMF_254t4 => &[(db::DMF_254, 1, Unknown)], // CThuntheShattered_HeartOfCthunToken
        db::DMF_254t5 => &[(db::DMF_254, 1, Unknown)], // CThuntheShattered_BodyOfCthunToken
        db::DMF_254t7 => &[(db::DMF_254, 1, Unknown)], // CThuntheShattered_MawOfCthunToken
        db::BAR_031 => &[(db::BAR_031, 1, Unknown)], // SunscaleRaptor
        db::BAR_721 => &[(db::BAR_721t, 1, Unknown)], // Mankrik
        db::SW_439 => &[(db::SW_439t, 4, Unknown)], // VibrantSquirrel
        db::SW_108 => &[(db::SW_108t, 1, Unknown)], // FirstFlame
        db::SW_311 => &[(db::SW_311t, 3, Unknown)], // Garrote
        db::SW_070 => &[(db::GAME_005, 1, Unknown)], // MailboxDancer
        db::SW_434 => &[(db::GAME_005, 1, Unknown)], // LoanShark
        db::AV_277 => &[(db::AV_316t4, 3, Unknown)], // SeedsOfDestruction
        db::AV_282 => &[(db::AV_282t2, 1, Unknown)], // BuildASnowman
        db::AV_323 => &[(db::AV_323t, 1, Unknown)], // Scrapsmith
        db::AV_219 => &[(db::AV_219t, 1, Unknown)], // RamCommander
        db::TSC_956 => &[(db::TSC_955t, 1, Unknown)], // DraggedBelow
        db::TSC_955 => &[(db::TSC_955t, 1, Unknown)], // SirakessCultist
        db::TSC_052 => &[(db::TSC_052t, 1, Unknown)], // SchoolTeacher
        db::TSC_039 => &[(db::TSC_039t, 1, Bottom)], // AzsharanScavenger
        db::TSC_775 => &[(db::TSC_775t, 1, Bottom)], // AzsharanRitual
        db::TSC_772 => &[(db::TSC_772t, 1, Bottom)], // AzsharanScroll
        db::TSC_644 => &[(db::TSC_644t, 1, Bottom)], // AzsharanMooncatcher
        db::TSC_912 => &[(db::TSC_912t, 1, Bottom)], // AzsharanVessel
        db::TSC_631 => &[(db::TSC_638, 3, Unknown)], // Schooling
        db::TSC_927 => &[(db::TSC_927t, 1, Bottom)], // AzsharanGardens
        db::TSC_776 => &[(db::TSC_776t, 1, Bottom)], // AzsharanSweeper
        db::REV_601 => &[(db::REV_601t, 1, Unknown)], // FrozenTouch
        db::RLK_548 => &[(db::RLK_843, 1, Unknown)], // ArcaneWyrm
        db::RLK_816 => &[(db::RLK_816t3, 1, Unknown)], // SisterSvalna
        db::ETC_425 => &[(db::ETC_425t, 2, Unknown)], // PozzikAudioEngineer
        db::EX1_014t => &[(db::EX1_014t, 10, Unknown)], // KingMukla_BananasToken
        db::ETC_358 => &[(db::ETC_358, 1, Unknown)], // SaxophoneSoloist
        db::REV_951 => &[(db::REV_951t, 1, Unknown)], // TheCountess
        db::YOD_030 => &[(db::GAME_005, 1, Unknown)], // LicensedAdventurer
        db::UNG_021 => &[(db::UNG_018, 1, Unknown)], // SteamSurger
        db::WW_372 => &[(db::WW_372t, 3, Unknown)], // BoombossThogrun
        db::WW_001t18 => &[(db::GAME_005, 2, Unknown)], // KoboldMiner_PouchOfCoinsToken
        db::WW_006 => &[(db::GAME_005, 1, Unknown)], // DartThrow
        db::WW_363 => &[(db::GAME_005, 1, Unknown)], // BountyWrangler
        db::WW_901 => &[(db::GAME_005, 1, Unknown)], // GreedyPartner
        db::WW_332 => &[(db::WW_331t, 2, Unknown)], // SnakeOilSeller
        db::WW_041 => &[(db::WW_044t, 1, Bottom)], // DisposalAssistant
        db::MIS_707 => &[(db::MIS_707, 2, Unknown)], // MassProduction
        db::MIS_711 => &[(db::BOT_511t, 3, Unknown)], // SafetyExpert
        db::VAC_321 => &[(db::VAC_321t, 5, Unknown)], // Incindius
        db::VAC_523 => &[(db::VAC_523t, 1, Unknown)], // Mixologist
        db::VAC_955 => &[(db::VAC_955t, 1, Unknown)], // Gorgonzormu
        db::YOG_526 => &[(db::YOG_514, 1, Unknown)], // TentacleGrip
        db::TOY_510 => &[(db::GAME_005, 1, Unknown)], // DigForTreasure
        db::VAC_460 => &[(db::GAME_005, 1, Unknown)], // OhManager
        db::VAC_935 => &[(db::VAC_935t, 1, Unknown)], // CarryOnGrub
        db::VAC_525 => &[(db::VAC_525t1, 1, Unknown)], // TheRyecleaver
        db::GDB_118 => &[(db::GDB_118t, 1, Unknown), (db::GDB_118t2, 1, Unknown)], // XortothBreakerOfStars
        db::GDB_472 => &[(db::CORE_CS2_072, 1, Unknown)], // Talgath
        db::EDR_874 => &[(db::Core_CS2_008, 1, Unknown), (db::EX1_173, 1, Unknown)], // StellarBalance
        db::EDR_871 => &[(db::EDR_851t, 1, Unknown)], // SpiritGatherer
        db::TLC_902 => &[(db::TLC_630t, 2, Unknown)], // Infestation
        db::MEND_100 => &[(db::MEND_100t, 1, Unknown)], // CultivatingSprite
        db::JAIL_447 => &[(db::JAIL_447t, 1, Unknown)], // RecklessDetective
        db::JAIL_720 => &[(db::GAME_005, 1, Unknown)], // LotusBookie
        db::JAIL_891 => &[(db::JAIL_732, 1, Unknown)], // VoidBlast
        _ => return None,
    })
}
