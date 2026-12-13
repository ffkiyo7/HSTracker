//! 状态机按名字判断的特例卡。
//!
//! 每条注释是旧版 `HSTracker/Logging/CardIds/*.swift` 里的名字；测试会解析旧版源码核对卡 id。

use hs_carddb::{CardIdx, cards as db};

/// `CardIds.Collectible.Shaman.FarSight`
pub(crate) const FAR_SIGHT: CardIdx = db::CS2_053;
/// `CardIds.Collectible.Shaman.FarSightCore`
pub(crate) const FAR_SIGHT_CORE: CardIdx = db::CORE_CS2_053;
/// `CardIds.Collectible.Shaman.FarSightVanilla`
pub(crate) const FAR_SIGHT_VANILLA: CardIdx = db::VAN_CS2_053;
/// `CardIds.Collectible.Hunter.TrackingVanilla`
pub(crate) const TRACKING_VANILLA: CardIdx = db::VAN_DS1_184;
/// `CardIds.Collectible.Neutral.WhizbangTheWonderful`
pub(crate) const WHIZBANG_THE_WONDERFUL: CardIdx = db::BOT_914;
/// `CardIds.Collectible.Neutral.SplendiferousWhizbang`
pub(crate) const SPLENDIFEROUS_WHIZBANG: CardIdx = db::TOY_700;
/// `CardIds.NonCollectible.Neutral.SemiStablePortal_RewindTimelineToken`
pub(crate) const REWIND_TIMELINE_TOKEN: CardIdx = db::TIME_000tb;
/// `CardIds.Collectible.Neutral.HemetJungleHunter`
pub(crate) const HEMET_JUNGLE_HUNTER: CardIdx = db::UNG_840;
/// `CardIds.NonCollectible.Rogue.GaronaHalforcen_KingLlaneToken`
pub(crate) const KING_LLANE_TOKEN: CardIdx = db::TIME_875t;
/// `CardIds.Collectible.Neutral.KingTogwaggle`
pub(crate) const KING_TOGWAGGLE: CardIdx = db::LOOT_541;
/// `CardIds.NonCollectible.Neutral.KingTogwaggle_KingsRansomToken`
pub(crate) const KINGS_RANSOM_TOKEN: CardIdx = db::LOOT_541t;
/// `CardIds.Collectible.Neutral.TransferStudent`
pub(crate) const TRANSFER_STUDENT: CardIdx = db::SCH_199;
/// `CardIds.NonCollectible.Neutral.TheCoinBasic`
pub(crate) const THE_COIN: CardIdx = db::GAME_005;
/// `CardIds.NonCollectible.Neutral.MarintheManager_TolinsGobletToken`
pub(crate) const TOLINS_GOBLET_TOKEN: CardIdx = db::VAC_702t2;
/// `CardIds.NonCollectible.Neutral.TolinsGobletHeroic`
pub(crate) const TOLINS_GOBLET_HEROIC: CardIdx = db::LOOT_998h;
/// `CardIds.NonCollectible.Neutral.MarintheManager_GoldenKoboldToken`
pub(crate) const GOLDEN_KOBOLD_TOKEN: CardIdx = db::VAC_702t4;
/// `CardIds.NonCollectible.Neutral.MarintheManager_WondrousWandToken`
pub(crate) const WONDROUS_WAND_TOKEN: CardIdx = db::VAC_702t3;
/// `CardIds.NonCollectible.Neutral.MarintheManager_ZarogsCrownToken`
pub(crate) const ZAROGS_CROWN_TOKEN: CardIdx = db::VAC_702t;
/// `CardIds.NonCollectible.Neutral.GodfreytheBetrayer_GodfreysAtlasEnchantment`
pub(crate) const GODFREYS_ATLAS: CardIdx = db::JAIL_509e;
/// `CardIds.NonCollectible.Neutral.TouristVfxEnchantmentEnchantment`
pub(crate) const TOURIST_VFX_ENCHANTMENT: CardIdx = db::VAC_422e;
/// `CardIds.Collectible.Warlock.SummonerDarkmarrow`
pub(crate) const SUMMONER_DARKMARROW: CardIdx = db::VAC_503;
/// `CardIds.Collectible.DemonHunter.SouleatersScythe`
pub(crate) const SOULEATERS_SCYTHE: CardIdx = db::RLK_214;
/// `CardIds.Collectible.Neutral.PhotographerFizzle`
pub(crate) const PHOTOGRAPHER_FIZZLE: CardIdx = db::ETC_113;
/// `CardIds.NonCollectible.Neutral.PhotographerFizzle_FizzlesSnapshotToken`
pub(crate) const FIZZLES_SNAPSHOT: CardIdx = db::ETC_113t;
/// `CardIds.Collectible.Shaman.Triangulate`
pub(crate) const TRIANGULATE: CardIdx = db::GDB_451;
/// `CardIds.Collectible.Priest.Repackage`
pub(crate) const REPACKAGE: CardIdx = db::TOY_879;
/// `CardIds.NonCollectible.Priest.Repackage_RepackagedBoxToken`
pub(crate) const REPACKAGED_BOX: CardIdx = db::TOY_879t;
/// `CardIds.NonCollectible.Deathknight.DistressedKvaldir_FrostPlagueToken`
pub(crate) const FROST_PLAGUE: CardIdx = db::TTN_450t3;
/// `CardIds.NonCollectible.Deathknight.DistressedKvaldir_BloodPlagueToken`
pub(crate) const BLOOD_PLAGUE: CardIdx = db::TTN_450t;
/// `CardIds.NonCollectible.Deathknight.DistressedKvaldir_UnholyPlagueToken`
pub(crate) const UNHOLY_PLAGUE: CardIdx = db::TTN_450t2;
/// `CardIds.Collectible.Paladin.CommanderBeatrix`
pub(crate) const COMMANDER_BEATRIX: CardIdx = db::JAIL_397;
/// `CardIds.Collectible.Druid.BottomlessToyChest`
pub(crate) const BOTTOMLESS_TOY_CHEST: CardIdx = db::TOY_851;
/// `CardIds.Collectible.Shaman.Shudderwock`
pub(crate) const SHUDDERWOCK: CardIdx = db::GIL_820;
/// `CardIds.NonCollectible.Rogue.ValeeratheHollow_ShadowReflectionToken`
pub(crate) const SHADOW_REFLECTION: CardIdx = db::ICC_827t;
/// `CardIds.Collectible.Rogue.TradePrinceGallywix`
pub(crate) const TRADE_PRINCE_GALLYWIX: CardIdx = db::GVG_028;
/// `CardIds.NonCollectible.Neutral.TradePrinceGallywix_GallywixsCoinToken`
pub(crate) const GALLYWIXS_COIN: CardIdx = db::GVG_028t;
/// `CardIds.Collectible.Mage.FrozenClone`
pub(crate) const FROZEN_CLONE: CardIdx = db::ICC_082;
/// `CardIds.Collectible.Mage.FrozenCloneCore`
pub(crate) const FROZEN_CLONE_CORE: CardIdx = db::CORE_ICC_082;
/// `CardIds.Collectible.Shaman.Moorabi`
pub(crate) const MOORABI: CardIdx = db::ICC_289;
/// `CardIds.Collectible.Shaman.MoorabiCorePlaceholder`
pub(crate) const MOORABI_CORE: CardIdx = db::CORE_ICC_289;
/// `CardIds.Collectible.Rogue.SonyaShadowdancer`
pub(crate) const SONYA_SHADOWDANCER: CardIdx = db::LOOT_165;
/// `CardIds.Collectible.Priest.SpiritOfTheDead`
pub(crate) const SPIRIT_OF_THE_DEAD: CardIdx = db::TRL_502;
/// `CardIds.Collectible.Rogue.Plagiarize`
pub(crate) const PLAGIARIZE: CardIdx = db::SCH_706;
/// `CardIds.Collectible.Rogue.PlagiarizeCore`
pub(crate) const PLAGIARIZE_CORE: CardIdx = db::CORE_SCH_706;
/// `CardIds.Collectible.Rogue.EfficientOctoBot`
pub(crate) const EFFICIENT_OCTO_BOT: CardIdx = db::BAR_320;
/// `CardIds.Collectible.Neutral.KeymasterAlabaster`
pub(crate) const KEYMASTER_ALABASTER: CardIdx = db::SCH_717;
/// `CardIds.Collectible.Neutral.EducatedElekk`
pub(crate) const EDUCATED_ELEKK: CardIdx = db::SCH_714;
/// `CardIds.Collectible.Shaman.DiligentNotetaker`
pub(crate) const DILIGENT_NOTETAKER: CardIdx = db::SCH_236;
/// `CardIds.Collectible.Neutral.CthunTheShattered`
pub(crate) const CTHUN_THE_SHATTERED: CardIdx = db::DMF_254;
/// `CardIds.NonCollectible.Neutral.CThuntheShattered_EyeOfCthunToken`
pub(crate) const EYE_OF_CTHUN: CardIdx = db::DMF_254t3;
/// `CardIds.NonCollectible.Neutral.CThuntheShattered_BodyOfCthunToken`
pub(crate) const BODY_OF_CTHUN: CardIdx = db::DMF_254t5;
/// `CardIds.NonCollectible.Neutral.CThuntheShattered_MawOfCthunToken`
pub(crate) const MAW_OF_CTHUN: CardIdx = db::DMF_254t7;
/// `CardIds.NonCollectible.Neutral.CThuntheShattered_HeartOfCthunToken`
pub(crate) const HEART_OF_CTHUN: CardIdx = db::DMF_254t4;
/// `CardIds.Collectible.Neutral.DragonSoulShattered`
pub(crate) const DRAGON_SOUL_SHATTERED: CardIdx = db::CATA_EVENT_110;
/// `CardIds.NonCollectible.Neutral.DragonSoulShattered_BlackAspectEssenceToken`
pub(crate) const BLACK_ASPECT_ESSENCE: CardIdx = db::CATA_EVENT_110t5;
/// `CardIds.NonCollectible.Neutral.DragonSoulShattered_BlueAspectEssenceToken`
pub(crate) const BLUE_ASPECT_ESSENCE: CardIdx = db::CATA_EVENT_110t3;
/// `CardIds.NonCollectible.Neutral.DragonSoulShattered_BronzeAspectEssenceToken`
pub(crate) const BRONZE_ASPECT_ESSENCE: CardIdx = db::CATA_EVENT_110t4;
/// `CardIds.NonCollectible.Neutral.DragonSoulShattered_GreenAspectEssenceToken`
pub(crate) const GREEN_ASPECT_ESSENCE: CardIdx = db::CATA_EVENT_110t6;
/// `CardIds.NonCollectible.Neutral.DragonSoulShattered_RedAspectEssenceToken`
pub(crate) const RED_ASPECT_ESSENCE: CardIdx = db::CATA_EVENT_110t2;
/// `CardIds.NonCollectible.Neutral.DragonSoulShattered_StormAspectEssenceToken`
pub(crate) const STORM_ASPECT_ESSENCE: CardIdx = db::CATA_EVENT_110t7;
/// `CardIds.NonCollectible.Deathknight.Helya_PlightOfTheDeadEnchantment`
pub(crate) const HELYA_ENCHANTMENT: CardIdx = db::TTN_850e1;
/// `CardIds.Collectible.Priest.PuppetTheatre`
pub(crate) const PUPPET_THEATRE: CardIdx = db::MIS_919;
/// `CardIds.Collectible.Mage.CommanderSivara`
pub(crate) const COMMANDER_SIVARA: CardIdx = db::TSC_087;
/// `CardIds.Collectible.Neutral.TidepoolPupil`
pub(crate) const TIDEPOOL_PUPIL: CardIdx = db::VAC_304;
/// `CardIds.Collectible.Hunter.RangariScout`
pub(crate) const RANGARI_SCOUT: CardIdx = db::GDB_841;
/// `CardIds.Collectible.DemonHunter.SightlessWatcherCore`
pub(crate) const SIGHTLESS_WATCHER_CORE: CardIdx = db::CORE_BT_323;
/// `CardIds.Collectible.DemonHunter.SightlessWatcherLegacy`
pub(crate) const SIGHTLESS_WATCHER_LEGACY: CardIdx = db::BT_323;
/// `CardIds.Collectible.Neutral.AmbassadorFaelin`
pub(crate) const AMBASSADOR_FAELIN: CardIdx = db::TSC_067;
/// `CardIds.Collectible.Rogue.GangUp`
pub(crate) const GANG_UP: CardIdx = db::BRM_007;
/// `CardIds.Collectible.Hunter.DireFrenzy`
pub(crate) const DIRE_FRENZY: CardIdx = db::GIL_828;
/// `CardIds.Collectible.Rogue.LabRecruiter`
pub(crate) const LAB_RECRUITER: CardIdx = db::BOT_288;
/// `CardIds.Collectible.Neutral.Sathrovarr`
pub(crate) const SATHROVARR: CardIdx = db::DRG_402;
/// `CardIds.Collectible.Neutral.NorthshireFarmer`
pub(crate) const NORTHSHIRE_FARMER: CardIdx = db::SW_064;
/// `CardIds.Collectible.Druid.Recycle`
pub(crate) const RECYCLE: CardIdx = db::GVG_031;
/// `CardIds.Collectible.Mage.ManicSoulcaster`
pub(crate) const MANIC_SOULCASTER: CardIdx = db::CFM_660;
/// `CardIds.Collectible.Neutral.ZolaTheGorgon`
pub(crate) const ZOLA_THE_GORGON: CardIdx = db::LOOT_516;
/// `CardIds.Collectible.Neutral.ZolaTheGorgon1810`
pub(crate) const ZOLA_THE_GORGON_1810: CardIdx = db::CORE_LOOT_516;
/// `CardIds.Collectible.Druid.Splintergraft`
pub(crate) const SPLINTERGRAFT: CardIdx = db::GIL_658;
/// `CardIds.Collectible.Neutral.BalefulBanker`
pub(crate) const BALEFUL_BANKER: CardIdx = db::GIL_815;
/// `CardIds.Collectible.Neutral.DollmasterDorian`
pub(crate) const DOLLMASTER_DORIAN: CardIdx = db::GIL_620;
/// `CardIds.Collectible.Priest.Seance`
pub(crate) const SEANCE: CardIdx = db::TRL_097;
/// `CardIds.Collectible.Druid.MarkOfTheSpikeshell`
pub(crate) const MARK_OF_THE_SPIKESHELL: CardIdx = db::BAR_549;
/// `CardIds.Collectible.Neutral.DragonBreeder`
pub(crate) const DRAGON_BREEDER: CardIdx = db::DRG_070;
/// `CardIds.Collectible.Shaman.ColdStorage`
pub(crate) const COLD_STORAGE: CardIdx = db::NX2_009;
/// `CardIds.Collectible.Priest.PowerChordSynchronize`
pub(crate) const POWER_CHORD_SYNCHRONIZE: CardIdx = db::ETC_338;
/// `CardIds.Collectible.Rogue.Shadowcaster`
pub(crate) const SHADOWCASTER: CardIdx = db::OG_291;
/// `CardIds.Collectible.Priest.ShatteredReflections`
pub(crate) const SHATTERED_REFLECTIONS: CardIdx = db::DEEP_025;
/// `CardIds.Collectible.Rogue.TogwagglesScheme`
pub(crate) const TOGWAGGLES_SCHEME: CardIdx = db::DAL_010;
/// `CardIds.Collectible.Neutral.ShadowHunterVoljin`
pub(crate) const SHADOW_HUNTER_VOLJIN: CardIdx = db::BAR_080;
/// `CardIds.Collectible.Neutral.CelestialProjectionist`
pub(crate) const CELESTIAL_PROJECTIONIST: CardIdx = db::TTN_742;
/// `CardIds.Collectible.Rogue.BootstrapSunkeneer`
pub(crate) const BOOTSTRAP_SUNKENEER: CardIdx = db::TSC_933;
/// `CardIds.Collectible.Paladin.AldorAttendant`
pub(crate) const ALDOR_ATTENDANT: CardIdx = db::BT_020;
/// `CardIds.Collectible.Paladin.AldorTruthseeker`
pub(crate) const ALDOR_TRUTHSEEKER: CardIdx = db::BT_026;
/// `CardIds.Collectible.Priest.SlimeEm`
pub(crate) const SLIME_EM: CardIdx = db::CAP_805;
/// `CardIds.NonCollectible.Priest.Slimeem_EctoplasmToken`
pub(crate) const ECTOPLASM: CardIdx = db::CAP_805t;
/// `CardIds.Collectible.Neutral.MarinTheManager`
pub(crate) const MARIN_THE_MANAGER: CardIdx = db::VAC_702;
/// `CardIds.Collectible.Neutral.AstralVigilant`
pub(crate) const ASTRAL_VIGILANT: CardIdx = db::GDB_461;
/// `CardIds.Collectible.Neutral.WarmasterBlackhorn`
pub(crate) const WARMASTER_BLACKHORN: CardIdx = db::CATA_720;
/// `CardIds.Collectible.Neutral.WizenedTruthseeker`
pub(crate) const WIZENED_TRUTHSEEKER: CardIdx = db::TIME_057;
/// `CardIds.NonCollectible.Warrior.EntertheLostCity_LatorviusGazeOfTheCityToken`
pub(crate) const LATORVIUS: CardIdx = db::TLC_602t;
/// `CardIds.NonCollectible.Druid.JungleGiants_BarnabusTheStomperToken`
pub(crate) const BARNABUS: CardIdx = db::UNG_116t;
/// `CardIds.NonCollectible.Hunter.TheMarshQueen_QueenCarnassaToken`
pub(crate) const QUEEN_CARNASSA: CardIdx = db::UNG_920t1;
/// `CardIds.NonCollectible.Mage.OpentheWaygate_TimeWarpToken`
pub(crate) const TIME_WARP: CardIdx = db::UNG_028t;
/// `CardIds.NonCollectible.Paladin.TheLastKaleidosaur_GalvadonToken`
pub(crate) const GALVADON: CardIdx = db::UNG_954t1;
/// `CardIds.NonCollectible.Priest.AwakentheMakers_AmaraWardenOfHopeToken`
pub(crate) const AMARA: CardIdx = db::UNG_940t8;
/// `CardIds.NonCollectible.Rogue.TheCavernsBelow_CrystalCoreToken`
pub(crate) const CRYSTAL_CORE: CardIdx = db::UNG_067t1;
/// `CardIds.NonCollectible.Shaman.UnitetheMurlocs_MegafinToken`
pub(crate) const MEGAFIN: CardIdx = db::UNG_942t;
/// `CardIds.NonCollectible.Warlock.LakkariSacrifice_NetherPortalToken1`
pub(crate) const NETHER_PORTAL: CardIdx = db::UNG_829t1;
/// `CardIds.NonCollectible.Warrior.FirePlumesHeart_SulfurasToken`
pub(crate) const SULFURAS: CardIdx = db::UNG_934t1;
/// `CardIds.Collectible.Druid.SkyMotherAviana`
pub(crate) const SKY_MOTHER_AVIANA: CardIdx = db::TOY_806;
/// `CardIds.Collectible.Mage.Blasteroid`
pub(crate) const BLASTEROID: CardIdx = db::GDB_303;
/// `CardIds.Collectible.Rogue.AcademicEspionage`
pub(crate) const ACADEMIC_ESPIONAGE: CardIdx = db::BOT_087;
/// `CardIds.Collectible.Rogue.AgencyEspionage`
pub(crate) const AGENCY_ESPIONAGE: CardIdx = db::WORK_004;
/// `CardIds.Collectible.Druid.AzsharasTriumph`
pub(crate) const AZSHARAS_TRIUMPH: CardIdx = db::CATA_136;
/// `CardIds.NonCollectible.Neutral.EnthrallToken`
pub(crate) const ENTHRALL: CardIdx = db::CATA_190t13;
/// `CardIds.Collectible.Invalid.DeathwingWorldbreakerHeroic`
pub(crate) const DEATHWING_WORLDBREAKER: CardIdx = db::CATA_190h;
/// `CardIds.Collectible.Priest.Chameleos`
pub(crate) const CHAMELEOS: CardIdx = db::GIL_142;
/// `CardIds.NonCollectible.Neutral.Chameleos_ShiftingEnchantment`
pub(crate) const CHAMELEOS_SHIFTING: CardIdx = db::GIL_142e;
/// `CardIds.Collectible.Warlock.DraggedBelow`
pub(crate) const DRAGGED_BELOW: CardIdx = db::TSC_956;
/// `CardIds.Collectible.Warlock.SirakessCultist`
pub(crate) const SIRAKESS_CULTIST: CardIdx = db::TSC_955;
/// `CardIds.Collectible.Warlock.AbyssalWave`
pub(crate) const ABYSSAL_WAVE: CardIdx = db::TSC_924;
/// `CardIds.Collectible.Warlock.Zaqul`
pub(crate) const ZAQUL: CardIdx = db::TSC_959;
/// `CardIds.Collectible.Rogue.NightmareFuel`
pub(crate) const NIGHTMARE_FUEL: CardIdx = db::EDR_528;
/// `CardIds.Collectible.Rogue.DejaVu`
pub(crate) const DEJA_VU: CardIdx = db::TIME_039;
/// `CardIds.NonCollectible.Neutral.TreacherousTormentor_DarkGiftToken`
pub(crate) const DARK_GIFT: CardIdx = db::EDR_102t;
/// `CardIds.Collectible.Rogue.EyesInTheSky`
pub(crate) const EYES_IN_THE_SKY: CardIdx = db::TLC_521;
/// `CardIds.Collectible.Neutral.NightmareLordXavius`
pub(crate) const NIGHTMARE_LORD_XAVIUS: CardIdx = db::EDR_856;
/// `CardIds.Collectible.Druid.ConvokeTheSpirits`
pub(crate) const CONVOKE_THE_SPIRITS: CardIdx = db::REV_365;
/// `CardIds.Collectible.Mage.PuzzleBoxOfYoggSaron`
pub(crate) const PUZZLE_BOX: CardIdx = db::ULD_216;
/// `CardIds.Collectible.Priest.AzalinaSoulsever`
pub(crate) const AZALINA_SOULSEVER: CardIdx = db::JAIL_430;
/// `CardIds.Collectible.Neutral.CultivatingSprite`
pub(crate) const CULTIVATING_SPRITE: CardIdx = db::MEND_100;
/// `CardIds.NonCollectible.Neutral.CultivatingSprite_BloomingBulbToken`
pub(crate) const BLOOMING_BULB: CardIdx = db::MEND_100t;
/// `CardIds.Collectible.Neutral.TheExodar`
pub(crate) const THE_EXODAR: CardIdx = db::GDB_120;
/// `CardIds.NonCollectible.Neutral.LaunchStarship`
pub(crate) const LAUNCH_STARSHIP: CardIdx = db::GDB_905;
/// `CardIds.NonCollectible.Neutral.AbortLaunch`
pub(crate) const ABORT_LAUNCH: CardIdx = db::GDB_906;
/// `CardIds.Collectible.Neutral.Overplanner`
pub(crate) const OVERPLANNER: CardIdx = db::VAC_444;
/// `CardIds.Collectible.Druid.KaldoreiCultivator`
pub(crate) const KALDOREI_CULTIVATOR: CardIdx = db::TIME_730;
/// `CardIds.Collectible.Neutral.SirFinleySeaGuide`
pub(crate) const SIR_FINLEY_SEA_GUIDE: CardIdx = db::TSC_908;
/// `CardIds.Collectible.Rogue.MaestraOfTheMasquerade`
pub(crate) const MAESTRA_OF_THE_MASQUERADE: CardIdx = db::SW_050;
/// `CardIds.NonCollectible.Neutral.MaestraoftheMasquerade_DisguiseEnchantment`
pub(crate) const MAESTRA_DISGUISE: CardIdx = db::SW_050e;
/// `CardIds.Collectible.Rogue.ValeeraSanguinar`
pub(crate) const VALEERA_SANGUINAR: CardIdx = db::HERO_03;
/// `CardIds.Collectible.Neutral.MOTHER`
pub(crate) const MOTHER: CardIdx = db::BE_036;
/// `CardIds.Collectible.Neutral.EmperorThaurissan`
pub(crate) const EMPEROR_THAURISSAN: CardIdx = db::BRM_028;
/// `CardIds.Collectible.Neutral.EmperorThaurissanWONDERS`
pub(crate) const EMPEROR_THAURISSAN_WONDERS: CardIdx = db::WON_133;
/// `CardIds.Collectible.Neutral.Incindius`
pub(crate) const INCINDIUS: CardIdx = db::VAC_321;
/// `CardIds.NonCollectible.Neutral.Incindius_EruptionToken`
pub(crate) const INCINDIUS_ERUPTION: CardIdx = db::VAC_321t;
/// `CardIds.NonCollectible.Neutral.SeaforiumBomber_BombToken`
pub(crate) const SEAFORIUM_BOMB: CardIdx = db::BOT_511t;
/// `CardIds.Collectible.Neutral.ZilliaxDeluxe3000`
pub(crate) const ZILLIAX_DELUXE_3000: CardIdx = db::TOY_330;
/// `CardIds.Collectible.Neutral.SphereOfSapience`
pub(crate) const SPHERE_OF_SAPIENCE: CardIdx = db::SCH_259;
/// `CardIds.NonCollectible.Neutral.SphereofSapience_ANewFateToken`
pub(crate) const A_NEW_FATE: CardIdx = db::SCH_259t;
/// `CardIds.NonCollectible.Druid.MistahVistah_ScenicVistaToken`
pub(crate) const SCENIC_VISTA: CardIdx = db::VAC_519t3;
/// `CardIds.Collectible.Rogue.PogoHopper`
pub(crate) const POGO_HOPPER: CardIdx = db::BOT_283;
/// `CardIds.NonCollectible.Neutral.ProGamer_Rock`
pub(crate) const PRO_GAMER_ROCK: CardIdx = db::MIS_916a;
/// `CardIds.NonCollectible.Neutral.ProGamer_Paper`
pub(crate) const PRO_GAMER_PAPER: CardIdx = db::MIS_916b;
/// `CardIds.NonCollectible.Neutral.ProGamer_Scissors`
pub(crate) const PRO_GAMER_SCISSORS: CardIdx = db::MIS_916c;

/// `CardIds.upgradeOverrides`：升级档的衍生牌折回第一档。
#[rustfmt::skip]
pub(crate) fn upgrade_override(card: CardIdx) -> Option<CardIdx> {
    Some(match card {
        db::BAR_891t => db::BAR_891, // FuryRank1_FuryRank2Token
        db::BAR_891t2 => db::BAR_891, // FuryRank1_FuryRank3Token
        db::BAR_536t => db::BAR_536, // LivingSeedRank1_LivingSeedRank2Token
        db::BAR_536t2 => db::BAR_536, // LivingSeedRank1_LivingSeedRank3Token
        db::BAR_034t => db::BAR_034, // TameBeastRank1_TameBeastRank2Token
        db::BAR_034t2 => db::BAR_034, // TameBeastRank1_TameBeastRank3Token
        db::BAR_305t => db::BAR_305, // FlurryRank1_FlurryRank2Token
        db::BAR_305t2 => db::BAR_305, // FlurryRank1_FlurryRank3Token
        db::BAR_880t => db::BAR_880, // ConvictionRank1_ConvictionRank2Token
        db::BAR_880t2 => db::BAR_880, // ConvictionRank1_ConvictionRank3Token
        db::BAR_314t => db::BAR_314, // CondemnRank1_CondemnRank2Token
        db::BAR_314t2 => db::BAR_314, // CondemnRank1_CondemnRank3Token
        db::BAR_319t => db::BAR_319, // WickedStabRank1_WickedStabRank2Token
        db::BAR_319t2 => db::BAR_319, // WickedStabRank1_WickedStabRank3Token
        db::BAR_044t => db::BAR_044, // ChainLightningRank1_ChainLightningRank2Token
        db::BAR_044t2 => db::BAR_044, // ChainLightningRank1_ChainLightningRank3Token
        db::BAR_914t => db::BAR_914, // ImpSwarmRank1_ImpSwarmRank2Token
        db::BAR_914t2 => db::BAR_914, // ImpSwarmRank1_ImpSwarmRank3Token
        db::BAR_842t => db::BAR_842, // ConditioningRank1_ConditioningRank2Token
        db::BAR_842t2 => db::BAR_842, // ConditioningRank1_ConditioningRank3Token
        db::TIME_211t1t => db::TIME_211t1, // LadyAzshara_TheWellOfEternityToken2
        db::TIME_211t2t => db::TIME_211t2, // LadyAzshara_ZinAzshariToken2
        _ => return None,
    })
}

/// `CardIds.fabledGroups`：神话牌与随它进牌组的两张（或更多）牌。
#[rustfmt::skip]
pub(crate) const FABLED_GROUPS: &[&[CardIdx]] = &[
    &[db::TIME_619, db::TIME_619t, db::TIME_619t2], // deathknight
    &[db::TIME_020, db::TIME_020t1, db::TIME_020t2], // demonhunter
    &[db::TIME_211, db::TIME_211b, db::TIME_211a], // druid
    &[db::TIME_609, db::TIME_609t1, db::TIME_609t2], // hunter
    &[db::TIME_852, db::TIME_852t1, db::TIME_852t3], // mage
    &[db::TIME_009, db::TIME_009t1, db::TIME_009t2], // paladin
    &[db::TIME_890, db::TIME_890t, db::TIME_890t2], // priest
    &[db::TIME_875, db::TIME_875t, db::TIME_875t1], // rogue
    &[db::TIME_209, db::TIME_209t, db::TIME_209t2], // shaman
    &[db::TIME_005, db::TIME_005t1, db::TIME_005t2, db::TIME_005t8, db::TIME_005t3, db::TIME_005t4, db::TIME_005t6, db::TIME_005t5, db::TIME_005t7, db::TIME_005t9], // warlock
    &[db::TIME_850, db::TIME_850t, db::TIME_850t1], // warrior
];

/// `CardIds.fabledDict[card]`：它所在的一整组（含它自己）。
pub(crate) fn fabled_group(card: CardIdx) -> Option<&'static [CardIdx]> {
    FABLED_GROUPS.iter().copied().find(|g| g.contains(&card))
}

/// `CardUtils._starshipIds`。
#[rustfmt::skip]
pub(crate) const STARSHIPS: &[CardIdx] = &[
    db::GDB_100t2, // ArkoniteDefenseCrystal_TheExilesHopeToken
    db::GDB_100t4, // ArkoniteDefenseCrystal_TheSpiritsPassageToken
    db::GDB_100t5, // ArkoniteDefenseCrystal_TheLegionsBaneToken
    db::GDB_100t6, // ArkoniteDefenseCrystal_TheCelestialArchiveToken
    db::GDB_100t7, // ArkoniteDefenseCrystal_TheAstralCompassToken
    db::GDB_100t8, // ArkoniteDefenseCrystal_TheScavengersWillToken
    db::GDB_100t9, // ArkoniteDefenseCrystal_TheNethersEyeToken
    db::SC_999t, // BattlecruiserToken
];

/// `CardUtils.isStarship`。
pub(crate) fn is_starship(card: CardIdx) -> bool {
    STARSHIPS.contains(&card)
}

/// 疫病牌。
pub(crate) const PLAGUES: &[CardIdx] = &[FROST_PLAGUE, BLOOD_PLAGUE, UNHOLY_PLAGUE];

/// 抽到就移进 SETASIDE 的牌：只该在还在牌库里时列出来。
pub(crate) const CAST_WHEN_DRAWN: &[CardIdx] = &[
    FROST_PLAGUE,
    BLOOD_PLAGUE,
    UNHOLY_PLAGUE,
    INCINDIUS_ERUPTION,
    SEAFORIUM_BOMB,
];

/// 视界术（会把 `DISPLAYED_CREATOR` 写到抽到的牌上）。
pub(crate) const FAR_SIGHTS: &[CardIdx] = &[FAR_SIGHT, FAR_SIGHT_CORE, FAR_SIGHT_VANILLA];

/// `CardIds.keyMasterAlabasterDbfId`
pub(crate) const KEYMASTER_ALABASTER_DBF_ID: i64 = 61174;
/// `CardIds.suspiciousMysteryDbfId`
pub(crate) const SUSPICIOUS_MYSTERY_DBF_ID: i64 = 75867;

/// `TRANSFORMED_FROM_CARD` 指向变色龙卡米洛斯时的值（`PowerGameStateParser.swift:573` 写死的 dbfId）。
pub(crate) const CHAMELEOS_DBF_ID: i64 = 46706;
