//! 四职业奥秘表（旧版 `Logging/CardIds/{Hunter,Mage,Paladin,Rogue,Secrets}.swift` 的 `CardIds.Secrets`）。
//!
//! 一种奥秘 = 旧版一个 `MultiIdCard`：同名的各版本（经典 / 核心 / 原版 / 占位）算同一种。次序即
//! `CardIds.Secrets.all`（猎人、法师、圣骑士、潜行者各自的 `All` 依次相连）。
//! `tests/secrets/swift.rs` 逐项对照 Swift 源码。

use hs_carddb::{CardIdx, CardSet, cards};
use hs_model::TagClass;

/// 会当候选的奥秘种数。
pub const SECRET_COUNT: usize = 74;

/// 一种奥秘（名字同旧版）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SecretId {
    // 猎人
    /// 捕熊陷阱
    BearTrap,
    /// 毒镖陷阱
    DartTrap,
    /// 爆炸陷阱
    ExplosiveTrap,
    /// 冰冻陷阱
    FreezingTrap,
    /// 军备宝箱
    HiddenCache,
    /// 误导
    Misdirection,
    /// 捕鼠陷阱
    RatTrap,
    /// 狙击
    Snipe,
    /// 毒蛇陷阱
    SnakeTrap,
    /// 豹子戏法
    CatTrick,
    /// 眼镜蛇陷阱
    VenomstrikeTrap,
    /// 游荡怪物
    WanderingMonster,
    /// 压感陷阱
    PressurePlate,
    /// 集群战术
    PackTactics,
    /// 打开兽笼
    OpenTheCages,
    /// 冰霜陷阱
    IceTrap,
    /// 紧急机动
    EmergencyManeuvers,
    /// 否决动议
    MotionDenied,
    /// 僵尸蜂群
    Zombeeees,
    /// 暗藏深意
    HiddenMeaning,
    /// 诱骗诡计
    BaitAndSwitch,
    /// 折价篓
    BargainBin,
    // 法师
    /// 法术反制
    Counterspell,
    /// 复制
    Duplicate,
    /// 轮回
    Effigy,
    /// 爆炸符文
    ExplosiveRunes,
    /// 寒冰克隆
    FrozenClone,
    /// 寒冰护体
    IceBarrier,
    /// 寒冰屏障
    IceBlock,
    /// 法术共鸣
    ManaBind,
    /// 镜像实体
    MirrorEntity,
    /// 绿洲盟军
    OasisAlly,
    /// 变形药水
    PotionOfPolymorph,
    /// 扰咒术
    Spellbender,
    /// 裂魂残像
    SplittingImage,
    /// 蒸发
    Vaporize,
    /// 火焰结界
    FlameWard,
    /// 虚空之风传送门
    NetherwindPortal,
    /// 非公平游戏
    RiggedFaireGame,
    /// 复仇之像
    VengefulVisage,
    /// 异议
    Objection,
    /// 艾泽里特矿脉
    AzeriteVein,
    /// 召唤结界
    SummoningWard,
    /// 无穷烈焰
    FlamesOfInfinity,
    /// 秘法误导
    MysticMisdirection,
    // 圣骑士
    /// 自动防御矩阵
    AutodefenseMatrix,
    /// 复仇
    Avenge,
    /// 争强好胜
    CompetitiveSpirit,
    /// 以眼还眼
    EyeForAnEye,
    /// 战术撤离
    GetawayKodo,
    /// 迅疾救兵
    GallopingSavior,
    /// 拯救之手
    HandOfSalvation,
    /// 隐秘的智慧
    HiddenWisdom,
    /// 永不屈服
    NeverSurrender,
    /// 崇高牺牲
    NobleSacrifice,
    /// 古神在上
    OhMyYogg,
    /// 清算
    Reckoning,
    /// 救赎
    Redemption,
    /// 忏悔
    Repentance,
    /// 神圣试炼
    SacredTrial,
    /// 公正审判
    JudgementofJustice,
    // 潜行者
    /// 伏击
    Ambush,
    /// 偷天换日
    Bamboozle,
    /// 诈死
    CheatDeath,
    /// 邪恶计谋
    DirtyTricks,
    /// 闪避
    Evasion,
    /// 抄袭
    Plagiarize,
    /// 暗影克隆
    ShadowClone,
    /// 蕉猾诡计
    Shenanigans,
    /// 叛变
    SuddenBetrayal,
    /// 双面生意
    DoubleCross,
    /// 绑架
    Kidnap,
    /// 缠人处境
    StickySituation,
    /// 伪证
    Perjury,
    // 有定义、没进 `All` 的
    /// 失时往生
    UntimelyDeath,
}

/// 各种奥秘的全部 id，首个是代表（Oracle 的 `candidates` 写它）；次序同 [`SecretId`]。
static IDS: [&[CardIdx]; SECRET_COUNT + 1] = [
    // 猎人
    &[cards::AT_060],
    &[cards::LOE_021],
    &[cards::EX1_610, cards::CORE_EX1_610, cards::VAN_EX1_610],
    &[cards::EX1_611, cards::CORE_EX1_611, cards::VAN_EX1_611],
    &[cards::CFM_026],
    &[cards::EX1_533, cards::VAN_EX1_533],
    &[cards::GIL_577, cards::CORE_GIL_577],
    &[cards::EX1_609, cards::VAN_EX1_609, cards::WON_018],
    &[cards::EX1_554, cards::CORE_EX1_554, cards::VAN_EX1_554],
    &[cards::KAR_004, cards::CORE_KAR_004],
    &[cards::ICC_200, cards::CORE_ICC_200],
    &[cards::LOOT_079, cards::CORE_LOOT_079],
    &[cards::ULD_152, cards::CORE_ULD_152],
    &[cards::BT_203],
    &[cards::DMF_123],
    &[cards::AV_226, cards::CORE_AV_226],
    &[cards::TSC_929],
    &[cards::MAW_010],
    &[cards::NX2_013],
    &[cards::JAM_003],
    &[cards::TTN_504],
    &[cards::MIS_105],
    // 法师
    &[cards::EX1_287, cards::CORE_EX1_287, cards::VAN_EX1_287],
    &[cards::FP1_018],
    &[cards::AT_002],
    &[cards::LOOT_101, cards::CORE_LOOT_101],
    &[cards::ICC_082, cards::CORE_ICC_082],
    &[cards::EX1_289, cards::CORE_EX1_289, cards::VAN_EX1_289],
    &[cards::EX1_295, cards::VAN_EX1_295],
    &[cards::UNG_024],
    &[cards::EX1_294, cards::VAN_EX1_294],
    &[cards::BAR_812, cards::CORE_BAR_812],
    &[cards::CFM_620],
    &[cards::tt_010, cards::VAN_tt_010],
    &[cards::TRL_400],
    &[cards::EX1_594, cards::VAN_EX1_594],
    &[cards::ULD_239],
    &[cards::BT_003],
    &[cards::DMF_107],
    &[cards::REV_516],
    &[cards::MAW_006],
    &[cards::WW_422],
    &[cards::DEEP_000],
    &[cards::END_024],
    &[cards::JAIL_315],
    // 圣骑士
    &[cards::BOT_908],
    &[cards::FP1_020, cards::CORE_FP1_020],
    &[cards::AT_073],
    &[cards::EX1_132, cards::VAN_EX1_132],
    &[cards::CFM_800],
    &[cards::BAR_550],
    &[cards::BCON_012],
    &[cards::GIL_903],
    &[cards::DAL_570],
    &[cards::EX1_130, cards::CORE_EX1_130, cards::VAN_EX1_130],
    &[cards::DMF_236],
    &[cards::CS3_016],
    &[cards::EX1_136, cards::VAN_EX1_136],
    &[cards::EX1_379, cards::VAN_EX1_379],
    &[cards::LOE_027],
    &[cards::WC_033],
    // 潜行者
    &[cards::BT_707, cards::CORE_BT_707],
    &[cards::BT_042],
    &[cards::LOOT_204, cards::CORE_LOOT_204],
    &[cards::BT_709],
    &[cards::LOOT_214],
    &[cards::SCH_706, cards::CORE_SCH_706],
    &[cards::DMF_513],
    &[cards::YOP_017],
    &[cards::LOOT_210],
    &[cards::REV_825],
    &[cards::REV_828],
    &[cards::REV_827],
    &[cards::MAW_018],
    // 有定义、没进 `All` 的
    &[cards::TIME_620],
];

static BY_INDEX: [SecretId; SECRET_COUNT + 1] = {
    use SecretId::*;
    [
        BearTrap,
        DartTrap,
        ExplosiveTrap,
        FreezingTrap,
        HiddenCache,
        Misdirection,
        RatTrap,
        Snipe,
        SnakeTrap,
        CatTrick,
        VenomstrikeTrap,
        WanderingMonster,
        PressurePlate,
        PackTactics,
        OpenTheCages,
        IceTrap,
        EmergencyManeuvers,
        MotionDenied,
        Zombeeees,
        HiddenMeaning,
        BaitAndSwitch,
        BargainBin,
        Counterspell,
        Duplicate,
        Effigy,
        ExplosiveRunes,
        FrozenClone,
        IceBarrier,
        IceBlock,
        ManaBind,
        MirrorEntity,
        OasisAlly,
        PotionOfPolymorph,
        Spellbender,
        SplittingImage,
        Vaporize,
        FlameWard,
        NetherwindPortal,
        RiggedFaireGame,
        VengefulVisage,
        Objection,
        AzeriteVein,
        SummoningWard,
        FlamesOfInfinity,
        MysticMisdirection,
        AutodefenseMatrix,
        Avenge,
        CompetitiveSpirit,
        EyeForAnEye,
        GetawayKodo,
        GallopingSavior,
        HandOfSalvation,
        HiddenWisdom,
        NeverSurrender,
        NobleSacrifice,
        OhMyYogg,
        Reckoning,
        Redemption,
        Repentance,
        SacredTrial,
        JudgementofJustice,
        Ambush,
        Bamboozle,
        CheatDeath,
        DirtyTricks,
        Evasion,
        Plagiarize,
        ShadowClone,
        Shenanigans,
        SuddenBetrayal,
        DoubleCross,
        Kidnap,
        StickySituation,
        Perjury,
        UntimelyDeath,
    ]
};

/// 各职业在 [`SecretId`] 里占的下标区间。
const HUNTER: (u32, u32) = (0, 22);
const MAGE: (u32, u32) = (22, 45);
const PALADIN: (u32, u32) = (45, 61);
const ROGUE: (u32, u32) = (61, 74);

impl SecretId {
    /// 全部 74 种候选（`CardIds.Secrets.all`）；不含 [`SecretId::UntimelyDeath`]。
    pub fn all() -> &'static [SecretId] {
        &BY_INDEX[..SECRET_COUNT]
    }

    /// 全部版本的 id。
    pub fn ids(self) -> &'static [CardIdx] {
        IDS[self as usize]
    }

    /// `MultiIdCard == String`：是不是其中一个版本。
    pub fn is(self, card: CardIdx) -> bool {
        self.ids().contains(&card)
    }

    /// `getSecretMultiIdCard(_:)`。没进 `All` 的查不到。
    pub fn from_card(card: CardIdx) -> Option<Self> {
        Self::all().iter().copied().find(|s| s.is(card))
    }

    /// `getCardForFormat(format:)`：该赛制里用哪一版；都不合适时取首个。
    pub fn card_for_format(self, format: &str) -> CardIdx {
        let fits = |set: Option<CardSet>| match format {
            "FT_WILD" => !set.is_some_and(CardSet::is_classic_set),
            "FT_CLASSIC" => set.is_some_and(CardSet::is_classic_set),
            "FT_STANDARD" => is_standard_set(set),
            "FT_TWIST" => set.is_some_and(|s| TWIST_SETS.contains(&s)),
            _ => true,
        };
        let ids = self.ids();
        ids.iter()
            .copied()
            .find(|&c| fits(hs_carddb::db().card(c).set()))
            .unwrap_or(ids[0])
    }

    /// `isStandard`：有一版在标准里。
    pub(super) fn is_standard(self) -> bool {
        self.ids()
            .iter()
            .any(|&c| is_standard_set(hs_carddb::db().card(c).set()))
    }

    /// `isWild`：有一版不是原版系列。
    pub(super) fn is_wild(self) -> bool {
        self.ids().iter().any(|&c| {
            !hs_carddb::db()
                .card(c)
                .set()
                .is_some_and(CardSet::is_classic_set)
        })
    }
}

fn is_standard_set(set: Option<CardSet>) -> bool {
    !set.is_some_and(|s| s.is_wild_set() || s.is_classic_set())
}

/// `CardSet.twistSets`（`CardSet.swift:106-110`）。
pub const TWIST_SETS: &[CardSet] = &[
    CardSet::BattleOfTheBands,
    CardSet::ReturnOfTheLichKing,
    CardSet::PathOfArthas,
    CardSet::Revendreth,
    CardSet::TheSunkenCity,
    CardSet::Core,
    CardSet::AlteracValley,
    CardSet::Stormwind,
    CardSet::TheBarrens,
    CardSet::DarkmoonFaire,
    CardSet::Scholomance,
    CardSet::DemonHunterInitiate,
    CardSet::BlackTemple,
];

/// 一组奥秘（每种一位）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SecretSet(u128);

impl SecretSet {
    /// 空集。
    pub const EMPTY: Self = Self(0);

    /// 由若干种组成。
    pub const fn of(ids: &[SecretId]) -> Self {
        let mut bits = 0;
        let mut i = 0;
        while i < ids.len() {
            bits |= 1 << ids[i] as u32;
            i += 1;
        }
        Self(bits)
    }

    const fn range((from, to): (u32, u32)) -> Self {
        Self((1 << to) - (1 << from))
    }

    /// `Secret.getAllSecrets(for:)`：这个职业的全部候选；四职业以外为空。
    pub const fn of_class(class: TagClass) -> Self {
        match class {
            TagClass::Hunter => Self::range(HUNTER),
            TagClass::Mage => Self::range(MAGE),
            TagClass::Paladin => Self::range(PALADIN),
            TagClass::Rogue => Self::range(ROGUE),
            _ => Self::EMPTY,
        }
    }

    /// 在不在里面。
    pub const fn contains(self, s: SecretId) -> bool {
        self.0 & (1 << s as u32) != 0
    }

    /// 加一种。
    pub const fn add(&mut self, s: SecretId) {
        self.0 |= 1 << s as u32;
    }

    /// 加几种。
    pub const fn add_all(&mut self, ids: &[SecretId]) {
        self.0 |= Self::of(ids).0;
    }

    /// 并集。
    pub const fn union(self, o: Self) -> Self {
        Self(self.0 | o.0)
    }

    /// 交集。
    pub const fn intersect(self, o: Self) -> Self {
        Self(self.0 & o.0)
    }

    /// 差集。
    pub const fn without(self, o: Self) -> Self {
        Self(self.0 & !o.0)
    }

    /// 是否为空。
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// 种数。
    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// 按 [`SecretId`] 次序遍历。
    pub fn iter(self) -> impl Iterator<Item = SecretId> {
        let mut bits = self.0;
        std::iter::from_fn(move || {
            (bits != 0).then(|| {
                let i = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                BY_INDEX[i]
            })
        })
    }
}

/// `CardIds.Secrets.fastCombat`：攻击途中触发时，要先按这次攻击补一轮排除。
pub const FAST_COMBAT: &[SecretId] = &[
    SecretId::FreezingTrap,
    SecretId::ExplosiveTrap,
    SecretId::Misdirection,
    SecretId::NobleSacrifice,
    SecretId::Vaporize,
];

/// `CardIds.Secrets.minionPlayed`：对手打出随从时触发的奥秘，一次只会触发一个。
pub const MINION_PLAYED: &[SecretId] = &[
    SecretId::BargainBin,
    SecretId::HiddenCache,
    SecretId::Snipe,
    SecretId::Zombeeees,
    SecretId::ExplosiveRunes,
    SecretId::FrozenClone,
    SecretId::MirrorEntity,
    SecretId::Objection,
    SecretId::PotionOfPolymorph,
    SecretId::Repentance,
    SecretId::Ambush,
    SecretId::Kidnap,
];
