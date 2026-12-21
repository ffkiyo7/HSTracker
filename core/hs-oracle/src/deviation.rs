//! 有意偏差：新版行为正确、旧版有错，只在指定对局的指定字段与行区间放行。
//!
//! 放行的采样点数固定，多一个少一个都算结构失配。新增条目先登记、标「待批」（[`ApprovedDeviation::pending`]），
//! 用户核实后改成已批准。
//!
//! 计数器的偏差（[`OldCounter`]）不按字段放行：从新版的数值复算出旧版会得到的整条，与 Oracle 一字不差才放行。

use hs_rules::counters::CounterId;

use crate::counters::{OracleCounter, OracleCounters};
use crate::diff::DiffLocation;
use crate::project::{DiffScope, normalize_array_indices};

/// 一条登记过的偏差。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovedDeviation {
    /// 名字（报告里显示）。
    pub name: &'static str,
    /// 对局。
    pub slug: &'static str,
    /// 分段。
    pub segment: u32,
    /// `Power.log` 行号区间（闭区间）。
    pub lines: (u32, u32),
    /// 区间之外另外放行的采样点（源文件、行号），比如局末落在 `LoadingScreen.log` 里的那个。
    pub extra_points: &'static [(&'static str, u32)],
    /// 放行的字段（下标写成 `[*]`；也放行它下面的子字段）。
    pub fields: &'static [&'static str],
    /// 必须正好这么多个采样点不同。
    pub samples: usize,
    /// 计数器偏差：怎么复算旧版的数。有值时 `fields` 为空。
    pub old_counter: Option<OldCounter>,
    /// 待批：已登记、用户还没核实。
    pub pending: bool,
}

/// 旧版某个计数器错在哪，以及怎么从新版的数复算出旧版的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldCounter {
    /// `HolySpellsPlayedCounter.swift:48` 控制者条件写反了一半：旧版我方 = 双方之和，旧版对手 = 我方的数。
    HolySpells,
    /// `TheCeaselessExpanseCounter.swift:54` 先挡掉非 ZONE 标签，撤销走不到：这几行（`CANT_PLAY`）被反制的牌
    /// 仍算打出，双方各多一次。
    CounteredPlays(&'static [u32]),
    /// `CardsPlayedFor2ManaCounter.swift:49-53` 查的是空卡，排不掉英雄技能：`[我方, 对手]` 在这几行花 2 费用了
    /// 英雄技能，各多算一次。被回溯撤掉的不列。
    HeroPowersFor2([&'static [u32]; 2]),
}

impl OldCounter {
    /// 错的是哪个计数器。
    pub const fn counter(self) -> CounterId {
        match self {
            Self::HolySpells => CounterId::HolySpellsPlayed,
            Self::CounteredPlays(_) => CounterId::TheCeaselessExpanse,
            Self::HeroPowersFor2(_) => CounterId::CardsPlayedFor2Mana,
        }
    }

    /// 到第 `line` 行为止，旧版 `[我方, 对手]` 的数。
    fn old_counts(self, [mine, theirs]: [i64; 2], line: u32) -> [i64; 2] {
        let upto = |lines: &[u32]| lines.iter().map(|&l| i64::from(l <= line)).sum::<i64>();
        match self {
            Self::HolySpells => [mine + theirs, mine],
            Self::CounteredPlays(lines) => [mine + upto(lines), theirs + upto(lines)],
            Self::HeroPowersFor2([me, opp]) => [mine + upto(me), theirs + upto(opp)],
        }
    }

    /// 旧版会导出的那一条。可见性不随数值变（我方看带没带，对手离线时恒不可见）；列的卡只在有值时导出。
    fn old_entry(self, new: &OracleCounter, count: i64) -> OracleCounter {
        let cards = match self {
            _ if count == 0 => Vec::new(),
            // 固定列全部关联卡
            Self::HeroPowersFor2(_) => related_ids(self.counter()),
            // 我方带了才可见，也才列那一张；对手离线时不列
            Self::HolySpells | Self::CounteredPlays(_) if new.visible => {
                related_ids(self.counter())
            }
            Self::HolySpells | Self::CounteredPlays(_) => Vec::new(),
        };
        OracleCounter {
            id: new.id,
            visible: new.visible,
            has_value: count > 0,
            value: (count > 0).then(|| count.to_string()),
            sort_value: count,
            cards_to_display: cards,
        }
    }
}

/// 关联卡 id，按导出口径升序。
fn related_ids(c: CounterId) -> Vec<String> {
    let mut ids: Vec<String> = c
        .spec()
        .related
        .iter()
        .map(|&i| hs_carddb::db().card(i).card_id().to_string())
        .collect();
    ids.sort_unstable();
    ids
}

/// 已批准的偏差。
pub const APPROVED_DEVIATIONS: &[ApprovedDeviation] = &[
    // 2026-12-13 用户批准：感知宝珠选「留在牌库顶」后，旧版没有记下这张牌的位置，新版记到牌库顶 / 底。
    ApprovedDeviation {
        name: "sphere_of_sapience_position",
        slug: "Hearthstone_2026_12_05_14_38_36__g03",
        segment: 0,
        lines: (58990, 91792),
        extra_points: &[],
        fields: &["player_tracker.top", "player_tracker.bottom"],
        samples: 338,
        old_counter: None,
        pending: false,
    },
    // 78 局语料。
    taken_from_etc("Hearthstone_2026_12_01_23_52_12__g01", (10581, 16141), 103),
    taken_from_etc("Hearthstone_2026_12_01_23_52_12__g02", (22135, 45048), 391),
    taken_from_etc("Hearthstone_2026_12_03_00_29_55__g03", (72901, 108434), 453),
    taken_from_etc("Hearthstone_2026_12_03_23_19_51__g01", (15524, 15579), 4),
    taken_from_etc("Hearthstone_2026_12_03_23_55_37__g01", (8306, 12141), 70),
    taken_from_etc("Hearthstone_2026_12_03_23_55_37__g03", (29925, 57804), 445),
    taken_from_etc(
        "Hearthstone_2026_12_03_23_55_37__g07",
        (131241, 138666),
        124,
    ),
    taken_from_etc(
        "Hearthstone_2026_12_03_23_55_37__g08",
        (145736, 229341),
        1122,
    ),
    taken_from_etc("Hearthstone_2026_12_05_14_38_36__g01", (34274, 36252), 40),
    taken_from_etc("Hearthstone_2026_12_05_14_38_36__g02", (45874, 52881), 162),
    ApprovedDeviation {
        extra_points: &[("LoadingScreen.log", 677)],
        ..taken_from_etc("Hearthstone_2026_12_05_14_38_36__g03", (78450, 94837), 155)
    },
    taken_from_etc("Hearthstone_2026_12_05_19_45_39__g01", (13329, 16017), 32),
    taken_from_etc("Hearthstone_2026_12_05_19_45_39__g03", (50323, 58153), 157),
    taken_from_etc("fixture__2026-10-01-g2-bounce-overflow", (13852, 18603), 40),
    taken_from_etc("fixture__2026-10-01-g3-lost", (11426, 13132), 37),
    taken_from_etc("fixture__2026-10-01-g4-second", (15139, 21709), 21),
    taken_from_etc("fixture__2026-10-01-g5-first", (11545, 21080), 32),
    taken_from_etc("fixture__2026-10-05-g1-first", (10362, 16515), 68),
    taken_from_etc("fixture__2026-10-05-g2-dance-lost", (12798, 17417), 56),
    taken_from_etc("fixture__2026-10-05-g4-dance-won", (12518, 27157), 116),
    taken_from_etc("fixture__2026-10-05-g7-rewind", (20097, 32184), 69),
    taken_from_etc("fixture__2026-10-13-g12-chain", (9956, 10732), 25),
    taken_from_etc("fixture__2026-10-14-g7-mage-won", (12320, 21740), 35),
    taken_from_etc("fixture__2026-10-15-g2-mage-lost", (15616, 29291), 120),
    // 40 局盲测。
    taken_from_etc("Hearthstone_2026_12_07_22_50_17__g06", (58968, 65020), 22),
    taken_from_etc("Hearthstone_2026_12_07_22_50_17__g07", (75084, 83608), 33),
    taken_from_etc("Hearthstone_2026_12_07_22_50_17__g09", (109372, 111380), 14),
    taken_from_etc(
        "Hearthstone_2026_12_07_22_50_17__g22",
        (288264, 301823),
        151,
    ),
    taken_from_etc("Hearthstone_2026_12_09_22_34_48__g04", (56588, 56777), 6),
    taken_from_etc("Hearthstone_2026_12_09_22_34_48__g05", (80579, 104138), 398),
    taken_from_etc(
        "Hearthstone_2026_12_09_22_34_48__g06",
        (112500, 127025),
        300,
    ),
    taken_from_etc(
        "Hearthstone_2026_12_09_22_34_48__g07",
        (154936, 160981),
        117,
    ),
    taken_from_etc(
        "Hearthstone_2026_12_09_22_34_48__g08",
        (167178, 183678),
        265,
    ),
    taken_from_etc(
        "Hearthstone_2026_12_09_22_34_48__g10",
        (201349, 211789),
        201,
    ),
    taken_from_etc("Hearthstone_2026_12_09_22_34_48__g11", (235582, 239641), 78),
    // 没有卡组的对局。
    hand_highlight(
        "Hearthstone_2026_12_05_19_45_39__g01__nodeck",
        0,
        (1671, 16017),
        284,
    ),
    hand_highlight("fixture__2026-09-20-bug-t11", 0, (1305, 16805), 351),
    hand_highlight("fixture__2026-09-20-bug-t11", 1, (21664, 42657), 329),
    hand_highlight(
        "fixture__2026-10-05-g7-rewind__nodeck",
        0,
        (1138, 32184),
        398,
    ),
    // 对手奥秘触发。
    secret_gone_on_trigger("fixture__2026-10-05-g7-rewind", 9392),
    secret_gone_on_trigger("fixture__2026-10-05-g7-rewind__nodeck", 9392),
];

/// 已批准的计数器偏差（2026-12-19 用户核实）：T3-03 复核旧版的错以后不再照抄。一行一局（重连的一段一行）。
#[rustfmt::skip]
const COUNTER_DEVIATIONS: &[ApprovedDeviation] = &[
    // 圣光法术，78 局语料。
    holy_spells("Hearthstone_2026_12_03_23_55_37__g01", (4373, 12141), 180),
    holy_spells("Hearthstone_2026_12_03_23_55_37__g08", (225436, 229341), 42),
    holy_spells("Hearthstone_2026_12_05_14_38_36__g04", (111263, 133698), 379),
    holy_spells("Hearthstone_2026_12_05_19_45_39__g02", (32343, 37024), 53),
    holy_spells("Hearthstone_2026_12_05_20_41_21__g01", (18363, 22159), 81),
    holy_spells("Hearthstone_2026_12_05_20_41_21__g04", (62916, 80372), 331),
    holy_spells("Hearthstone_2026_12_06_01_35_32__g09", (110422, 115169), 101),
    holy_spells("Hearthstone_2026_12_06_01_35_32__g10", (120065, 126611), 122),
    holy_spells("fixture__2026-10-01-g4-second", (5794, 21709), 160),
    holy_spells("fixture__2026-10-13-g12-chain", (3788, 10732), 145),
    // 圣光法术，40 局盲测。
    holy_spells("Hearthstone_2026_12_06_19_53_52__g04", (47404, 64852), 271),
    holy_spells("Hearthstone_2026_12_07_22_50_17__g05", (41677, 45719), 123),
    holy_spells("Hearthstone_2026_12_07_22_50_17__g10", (119518, 120821), 51),
    holy_spells("Hearthstone_2026_12_07_22_50_17__g21", (267159, 276070), 222),
    holy_spells("Hearthstone_2026_12_09_22_34_48__g07", (130055, 160981), 670),
    // 无界空宇，78 局语料。
    countered_play("Hearthstone_2026_12_03_22_34_54__g01", (29662, 36297), 144, &[29606]),
    countered_play("Hearthstone_2026_12_03_23_55_37__g03", (25160, 57804), 540, &[24989]),
    countered_play("Hearthstone_2026_12_05_19_45_39__g04", (71067, 74619), 81, &[71012]),
    // 无界空宇，40 局盲测。
    countered_play("Hearthstone_2026_12_06_19_53_52__g02", (19464, 31548), 232, &[19426]),
    countered_play("Hearthstone_2026_12_09_22_34_48__g11", (233701, 239641), 110, &[233617]),
    // 2 费牌，78 局语料。
    hero_power_for_2("Hearthstone_2026_12_01_23_52_12__g01", (5315, 16141), 195, &[5260, 13819], &[]),
    hero_power_for_2("Hearthstone_2026_12_01_23_52_12__g02", (19252, 45048), 478, &[19180, 31264, 40175, 42557], &[]),
    hero_power_for_2("Hearthstone_2026_12_01_23_52_12__g03", (53424, 62473), 97, &[53367, 56201], &[]),
    hero_power_for_2("Hearthstone_2026_12_01_23_52_12__g04", (74958, 85005), 228, &[74905, 78234, 80873], &[82274, 84202]),
    hero_power_for_2("Hearthstone_2026_12_03_00_29_55__g01", (6970, 29309), 476, &[9853, 12298], &[6813, 15795, 20416]),
    hero_power_for_2("Hearthstone_2026_12_03_00_29_55__g02", (33795, 42983), 233, &[34018, 41536], &[33625, 38080]),
    hero_power_for_2("Hearthstone_2026_12_03_00_29_55__g03", (46797, 108434), 956, &[50358, 52287, 53674, 69937, 74014, 82005, 88654, 91034, 98266], &[46616, 60830, 63377, 75182]),
    hero_power_for_2("Hearthstone_2026_12_03_22_34_54__g01", (7183, 36297), 537, &[31354, 34127], &[7123, 19405, 32858, 35183]),
    hero_power_for_2("Hearthstone_2026_12_03_22_34_54__g02", (39039, 49734), 274, &[38972], &[45140, 47012, 49295]),
    hero_power_for_2("Hearthstone_2026_12_03_23_19_51__g01", (8644, 15579), 132, &[8553], &[]),
    hero_power_for_2("Hearthstone_2026_12_03_23_55_37__g01", (3314, 12141), 216, &[], &[3145, 5794]),
    hero_power_for_2("Hearthstone_2026_12_03_23_55_37__g03", (16630, 57804), 789, &[17963, 20151, 22232, 29995, 32022, 33926, 44037, 47220, 50889, 53901], &[16438, 19740, 33254, 40006, 42228, 44833, 47847, 52717, 54769, 56830]),
    hero_power_for_2("Hearthstone_2026_12_03_23_55_37__g04", (60782, 61708), 29, &[60695], &[]),
    hero_power_for_2("Hearthstone_2026_12_03_23_55_37__g05", (74290, 75868), 35, &[74213], &[75778]),
    hero_power_for_2("Hearthstone_2026_12_03_23_55_37__g06", (78358, 115711), 760, &[78294, 79218, 99723, 103831, 106101, 110134, 113520], &[94566, 102931, 105126, 108999, 115346]),
    hero_power_for_2("Hearthstone_2026_12_03_23_55_37__g07", (119076, 138666), 374, &[119019, 119713, 122049], &[119329]),
    hero_power_for_2("Hearthstone_2026_12_03_23_55_37__g08", (142260, 229341), 1225, &[143986, 158411, 162945, 169484, 171635, 176831, 185616, 199133, 205244, 208615, 214406, 225810], &[142094, 166817, 170854, 174085, 182561, 222282]),
    hero_power_for_2("Hearthstone_2026_12_05_14_38_36__g01", (3551, 36252), 605, &[3477, 10339, 12462, 22708, 31404, 34938], &[11496, 13358, 16904, 27904, 32222]),
    hero_power_for_2("Hearthstone_2026_12_05_14_38_36__g02", (50538, 52881), 53, &[50446], &[]),
    ApprovedDeviation { extra_points: &[("LoadingScreen.log", 677)], ..hero_power_for_2("Hearthstone_2026_12_05_14_38_36__g03", (60575, 94837), 438, &[60529, 64604, 76533, 79470], &[70328, 82345]) },
    ApprovedDeviation { segment: 1, ..hero_power_for_2("Hearthstone_2026_12_05_14_38_36__g03", (100225, 108590), 60, &[60529, 64604, 76533, 79470, 107994], &[70328, 82345]) },
    hero_power_for_2("Hearthstone_2026_12_05_14_38_36__g04", (114831, 133698), 263, &[119093], &[114670, 119768]),
    hero_power_for_2("Hearthstone_2026_12_05_19_45_39__g01", (3542, 16017), 226, &[3940], &[3452]),
    hero_power_for_2("Hearthstone_2026_12_05_19_45_39__g01__nodeck", (3542, 16017), 226, &[3940], &[3452]),
    hero_power_for_2("Hearthstone_2026_12_05_19_45_39__g02", (30296, 37024), 97, &[], &[30246]),
    hero_power_for_2("Hearthstone_2026_12_05_19_45_39__g03", (43275, 58153), 336, &[], &[43071]),
    hero_power_for_2("Hearthstone_2026_12_05_19_45_39__g04", (65301, 74619), 187, &[], &[65245]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g01", (5590, 22159), 380, &[7822, 16151, 18894], &[5560, 9183, 12028, 14288]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g02", (25228, 49631), 530, &[25560, 33234], &[25198, 26045, 43682]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g03", (51809, 61210), 187, &[52109, 53592], &[51588, 52792]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g04", (64593, 80372), 272, &[64452], &[69697]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g05", (82977, 93646), 199, &[], &[82884]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g06", (97242, 108839), 206, &[97104, 98216], &[97613, 98562]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g11", (164076, 167218), 66, &[], &[163922]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g13", (186265, 199867), 246, &[], &[186100]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g14", (202229, 209234), 139, &[206734], &[202003, 205359]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g15", (212071, 216100), 99, &[], &[211907]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g17", (234918, 234969), 4, &[], &[234874]),
    hero_power_for_2("Hearthstone_2026_12_05_20_41_21__g18", (242096, 252271), 156, &[], &[242059, 243973]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g01", (2277, 11681), 177, &[], &[2123, 9090]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g02", (14426, 21818), 87, &[14361], &[]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g03", (23674, 39140), 291, &[24130, 27887], &[23627, 25405]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g04", (41601, 47906), 114, &[], &[41372, 46170]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g06", (58124, 69398), 186, &[57987], &[]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g07", (90099, 92916), 55, &[], &[90069]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g09", (107442, 115169), 155, &[], &[107392]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g11", (129060, 142946), 255, &[], &[128924]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g12", (145849, 174115), 483, &[145787, 158048, 168583, 173439], &[152649, 167720, 169465]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g13", (177187, 184706), 115, &[177122], &[184629]),
    hero_power_for_2("Hearthstone_2026_12_06_01_35_32__g15", (193203, 209052), 324, &[193437], &[193019]),
    hero_power_for_2("fixture__2026-09-19-bug-t10", (3666, 18243), 288, &[], &[3514]),
    hero_power_for_2("fixture__2026-09-20-bug-t11", (3036, 16805), 289, &[3284, 4406, 7856, 13320], &[2895, 5357]),
    ApprovedDeviation { segment: 1, ..hero_power_for_2("fixture__2026-09-20-bug-t11", (19049, 43589), 348, &[3284, 4406, 7856, 13320, 28462, 35786, 39359, 42259], &[2895, 5357, 27068, 30814, 34029, 34780, 36812, 40855]) },
    hero_power_for_2("fixture__2026-10-01-g3-lost", (7059, 13132), 132, &[6946], &[12612]),
    hero_power_for_2("fixture__2026-10-05-g1-first", (4395, 16515), 204, &[4342], &[]),
    hero_power_for_2("fixture__2026-10-05-g2-dance-lost", (2086, 17417), 299, &[2032, 8275], &[10444]),
    hero_power_for_2("fixture__2026-10-05-g4-dance-won", (2212, 27157), 336, &[2148], &[2463, 22895]),
    hero_power_for_2("fixture__2026-10-05-g6-first", (2928, 8437), 130, &[2873], &[]),
    hero_power_for_2("fixture__2026-10-13-g12-chain", (5360, 10732), 99, &[], &[5217]),
    hero_power_for_2("fixture__2026-10-14-g7-mage-won", (6869, 21740), 126, &[6806], &[]),
    hero_power_for_2("fixture__2026-10-15-g2-mage-lost", (2576, 29291), 403, &[2447, 5323, 6488, 12324], &[2868, 7329]),
    // 2 费牌，40 局盲测。
    hero_power_for_2("Hearthstone_2026_12_06_19_53_52__g02", (16125, 31548), 291, &[15973, 24864], &[25559]),
    hero_power_for_2("Hearthstone_2026_12_06_19_53_52__g03", (35149, 42588), 121, &[34966], &[]),
    hero_power_for_2("Hearthstone_2026_12_06_19_53_52__g06", (78250, 81477), 81, &[78187], &[]),
    hero_power_for_2("Hearthstone_2026_12_06_19_53_52__g07", (84386, 107187), 363, &[84245], &[]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g01", (3382, 12239), 158, &[3244, 11568], &[3719]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g03", (27053, 28451), 44, &[26989], &[]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g06", (48639, 65020), 220, &[53545], &[48502, 53047, 54569]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g07", (70087, 83608), 115, &[], &[69933, 72561]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g08", (89044, 97012), 162, &[88862], &[93103, 95155]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g09", (105498, 111380), 65, &[105324], &[106568]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g10", (120377, 120821), 25, &[120329], &[]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g11", (123466, 131641), 135, &[123326], &[123957]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g12", (146361, 147760), 35, &[146171], &[]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g13", (151205, 154572), 59, &[151024], &[]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g15", (161175, 180234), 304, &[161105], &[]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g17", (199617, 212884), 271, &[], &[199482]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g18", (216017, 231078), 290, &[215866], &[]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g19", (234095, 242204), 208, &[233954, 235182], &[234471, 235682, 241818]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g20", (257346, 262137), 99, &[], &[257303]),
    hero_power_for_2("Hearthstone_2026_12_07_22_50_17__g22", (301760, 301823), 4, &[], &[301715]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g02", (24784, 35334), 209, &[], &[24682, 29085, 33674]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g03", (42498, 49845), 165, &[], &[42458, 47726]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g04", (56077, 56777), 24, &[], &[55890]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g05", (62592, 104138), 695, &[91952, 99749], &[62548, 82169, 85206, 85453, 92990, 93566, 98162, 101012, 101491]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g06", (107220, 127025), 455, &[], &[107048, 107846, 121166, 123899]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g07", (130923, 160981), 633, &[], &[130756, 137046, 139886, 145438, 148459, 157518, 160260]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g08", (164382, 183678), 330, &[], &[164314, 171188, 183040]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g09", (191267, 195820), 89, &[], &[191221]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g10", (200724, 211789), 221, &[], &[200517, 202244]),
    hero_power_for_2("Hearthstone_2026_12_09_22_34_48__g11", (222498, 239641), 337, &[], &[222292, 224648, 233722, 236570]),
];

/// 计数器的偏差。
const fn counter(
    name: &'static str,
    old: OldCounter,
    slug: &'static str,
    lines: (u32, u32),
    samples: usize,
) -> ApprovedDeviation {
    ApprovedDeviation {
        name,
        slug,
        segment: 0,
        lines,
        extra_points: &[],
        fields: &[],
        samples,
        old_counter: Some(old),
        pending: false,
    }
}

/// 神圣法术各算各的；旧版把双方的加给我方、把我方的加给对手。
const fn holy_spells(slug: &'static str, lines: (u32, u32), samples: usize) -> ApprovedDeviation {
    counter(
        "holy_spells_controller",
        OldCounter::HolySpells,
        slug,
        lines,
        samples,
    )
}

/// 无界空宇不算被反制的牌；`at` 是 `CANT_PLAY` 的行号。
const fn countered_play(
    slug: &'static str,
    lines: (u32, u32),
    samples: usize,
    at: &'static [u32],
) -> ApprovedDeviation {
    counter(
        "expanse_countered_play",
        OldCounter::CounteredPlays(at),
        slug,
        lines,
        samples,
    )
}

/// 2 费的英雄技能不算「消耗 2 点法力的牌」；`mine`、`theirs` 是双方用技能花费的行号。
const fn hero_power_for_2(
    slug: &'static str,
    lines: (u32, u32),
    samples: usize,
    mine: &'static [u32],
    theirs: &'static [u32],
) -> ApprovedDeviation {
    counter(
        "two_mana_hero_power",
        OldCounter::HeroPowersFor2([mine, theirs]),
        slug,
        lines,
        samples,
    )
}

/// 2026-12-21 用户批准（T3-04）：奥秘触发的块一开始就把它移除。旧版的 `BlockStartRegex`（PowerGameStateParser.swift:20）漏了
/// `TriggerKeyword` 的捕获组，`opponentSecretTrigger`（Game.swift:4281）从不执行，要等奥秘进坟场才移除。
/// 新版读真值（constraints.md「奥秘计入已触发」），所以触发块收尾的那个采样点上已经没有它。
const fn secret_gone_on_trigger(slug: &'static str, block_end: u32) -> ApprovedDeviation {
    ApprovedDeviation {
        name: "secret_gone_on_trigger",
        slug,
        segment: 0,
        lines: (block_end, block_end),
        extra_points: &[],
        fields: &["secrets.active", "secrets.secret_list"],
        samples: 1,
        old_counter: None,
        pending: false,
    }
}

/// 2026-12-13 用户批准：没有卡组时，新版高亮列表里还在手上的牌，旧版恒不高亮。
const fn hand_highlight(
    slug: &'static str,
    segment: u32,
    lines: (u32, u32),
    samples: usize,
) -> ApprovedDeviation {
    ApprovedDeviation {
        name: "no_deck_hand_highlight",
        slug,
        segment,
        lines,
        extra_points: &[],
        fields: &["player_tracker.cards[*].highlight_in_hand"],
        samples,
        old_counter: None,
        pending: false,
    }
}

/// 2026-12-13 用户批准：从 E.T.C. 备牌里拿走的牌，新版把张数减掉，旧版一直显示 1 张。
const fn taken_from_etc(
    slug: &'static str,
    lines: (u32, u32),
    samples: usize,
) -> ApprovedDeviation {
    ApprovedDeviation {
        name: "etc_sideboard_taken",
        slug,
        segment: 0,
        lines,
        extra_points: &[],
        fields: &["player_tracker.sideboards[*].cards[*].count"],
        samples,
        old_counter: None,
        pending: false,
    }
}

impl ApprovedDeviation {
    /// 这局登记的偏差。
    pub fn for_game(slug: &str) -> Vec<&'static Self> {
        APPROVED_DEVIATIONS
            .iter()
            .chain(COUNTER_DEVIATIONS)
            .filter(|d| d.slug == slug)
            .collect()
    }

    /// 放行这个采样点上的这个字段吗。
    pub fn allows(&self, loc: DiffLocation<'_>, field_path: &str) -> bool {
        self.covers(loc) && self.covers_field(field_path)
    }

    /// 采样点在不在放行范围内。
    pub fn covers(&self, loc: DiffLocation<'_>) -> bool {
        loc.segment == self.segment
            && ((self.lines.0..=self.lines.1).contains(&loc.line_no)
                || self.extra_points.contains(&(loc.source_file, loc.line_no)))
    }

    fn covers_field(&self, field_path: &str) -> bool {
        let path = normalize_array_indices(field_path);
        self.fields.iter().any(|f| {
            path.strip_prefix(f)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
        })
    }

    /// 这个采样点上 `[我方, 对手]` 的那条计数器差异是不是正好由这条偏差造成：从新版的数复算出旧版的整条，
    /// 与 Oracle 完全相同、又与新版不同，才算。
    pub(crate) fn explains_counter(
        &self,
        loc: DiffLocation<'_>,
        oracle: &OracleCounters,
        rust: &OracleCounters,
    ) -> Option<(CounterId, [bool; 2])> {
        let old = self.old_counter.filter(|_| self.covers(loc))?;
        let id = old.counter();
        let i = id as usize;
        let new = [rust.player.get(i)?, rust.opponent.get(i)?];
        let want = [oracle.player.get(i)?, oracle.opponent.get(i)?];
        // 区间外另列的点在别的日志里，行号不可比：按区间末尾算
        let line = if (self.lines.0..=self.lines.1).contains(&loc.line_no) {
            loc.line_no
        } else {
            self.lines.1
        };
        let counts = old.old_counts(new.map(|c| c.sort_value), line);
        let explained =
            [0, 1].map(|s| new[s] != want[s] && old.old_entry(new[s], counts[s]) == *want[s]);
        Some((id, explained))
    }

    /// 本次口径是否完整比对了放行的字段；不完整时次数没有可比性，不核对。
    pub fn is_countable(&self, scope: &DiffScope) -> bool {
        scope.fields.is_none()
            && if self.old_counter.is_some() {
                scope.compares_counters()
            } else if self.fields.iter().any(|f| f.starts_with("secrets.")) {
                scope.compares_secrets()
            } else {
                scope.includes_section("player_tracker")
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(segment: u32, source_file: &str, line_no: u32) -> DiffLocation<'_> {
        DiffLocation {
            segment,
            kind: "block_end",
            source_file,
            line_no,
        }
    }

    #[test]
    fn only_the_listed_fields_and_lines_are_allowed() {
        let all = ApprovedDeviation::for_game("Hearthstone_2026_12_05_14_38_36__g03");
        let [sphere, etc, ..] = all[..] else {
            panic!("{all:?}");
        };
        let line = at(0, "Power.log", 80000);
        assert!(sphere.allows(line, "player_tracker.top.len"));
        assert!(sphere.allows(line, "player_tracker.bottom[3].deck_list_index"));
        assert!(!sphere.allows(line, "player_tracker.counts.deck"));
        assert!(!sphere.allows(line, "player_tracker.topmost"));
        assert!(!sphere.allows(line, "player_tracker.sideboards[0].cards[1].count"));
        assert!(etc.allows(line, "player_tracker.sideboards[0].cards[1].count"));
        assert!(!etc.allows(line, "player_tracker.sideboards[0].cards[1].card_id"));
        assert!(!etc.allows(line, "player_tracker.sideboards.len"));

        let covers = |s, f, l| sphere.covers(at(s, f, l));
        assert!(covers(0, "Power.log", 58990) && covers(0, "Power.log", 91792));
        assert!(!covers(0, "Power.log", 58989) && !covers(0, "Power.log", 91793));
        assert!(!covers(1, "Power.log", 60000) && !covers(0, "LoadingScreen.log", 677));
        assert!(etc.covers(at(0, "LoadingScreen.log", 677)));
        assert!(!etc.covers(at(0, "Power.log", 677)));
        assert!(
            ApprovedDeviation::for_game("Hearthstone_2026_12_05_14_38_36__g04")
                .iter()
                .all(|d| d.old_counter.is_some())
        );
    }

    /// 双方 66 条全为 0 的投影，再给某个计数器填上双方的数。
    fn counters(id: CounterId, [mine, theirs]: [i64; 2]) -> OracleCounters {
        let side = |visible: bool, n: i64| -> Vec<OracleCounter> {
            CounterId::ALL
                .into_iter()
                .map(|c| {
                    let n = if c == id { n } else { 0 };
                    let listed = n > 0 && (visible || c == CounterId::CardsPlayedFor2Mana);
                    OracleCounter {
                        id: c,
                        visible,
                        has_value: n > 0,
                        value: (n > 0).then(|| n.to_string()),
                        sort_value: n,
                        cards_to_display: if listed { related_ids(c) } else { Vec::new() },
                    }
                })
                .collect()
        };
        OracleCounters {
            player: side(true, mine),
            opponent: side(false, theirs),
        }
    }

    /// `(行号, Oracle 的数, 新版的数)` → 哪一方被放行。
    fn explained(
        d: &ApprovedDeviation,
        line: u32,
        oracle: [i64; 2],
        rust: [i64; 2],
    ) -> Option<[bool; 2]> {
        let id = d.old_counter.unwrap().counter();
        d.explains_counter(
            at(0, "Power.log", line),
            &counters(id, oracle),
            &counters(id, rust),
        )
        .map(|(_, sides)| sides)
    }

    #[test]
    fn holy_spells_are_explained_only_by_the_swapped_controller() {
        let d = holy_spells("x", (100, 200), 1);
        // 旧版：我方 = 双方之和，对手 = 我方
        assert_eq!(explained(&d, 150, [3, 1], [1, 2]), Some([true, true]));
        // 复算值对不上、或本来就相等的不放行
        assert_eq!(explained(&d, 150, [4, 1], [1, 2]), Some([false, true]));
        assert_eq!(explained(&d, 150, [1, 1], [1, 0]), Some([false, true]));
        assert_eq!(explained(&d, 150, [0, 0], [0, 0]), Some([false, false]));
        // 区间外不放行
        assert_eq!(explained(&d, 99, [3, 1], [1, 2]), None);
    }

    #[test]
    fn hero_powers_and_countered_plays_add_up_line_by_line() {
        let d = hero_power_for_2("x", (100, 200), 1, &[90, 150], &[180]);
        assert_eq!(explained(&d, 149, [3, 0], [2, 0]), Some([true, false]));
        assert_eq!(explained(&d, 150, [4, 0], [2, 0]), Some([true, false]));
        assert_eq!(explained(&d, 150, [3, 0], [2, 0]), Some([false, false]));
        assert_eq!(explained(&d, 180, [2, 1], [0, 0]), Some([true, true]));
        let d = countered_play("x", (100, 200), 1, &[99]);
        assert_eq!(explained(&d, 100, [8, 8], [7, 7]), Some([true, true]));
        assert_eq!(explained(&d, 100, [9, 8], [7, 7]), Some([false, true]));
    }

    #[test]
    fn every_other_field_of_the_entry_must_match_too() {
        let d = hero_power_for_2("x", (100, 200), 1, &[90], &[]);
        let id = CounterId::CardsPlayedFor2Mana;
        let (oracle, rust) = (counters(id, [1, 0]), counters(id, [0, 0]));
        let loc = at(0, "Power.log", 100);
        let sides = |o: &OracleCounters| d.explains_counter(loc, o, &rust).unwrap().1;
        assert_eq!(sides(&oracle), [true, false]);
        let mut hidden = oracle.clone();
        hidden.player[id as usize].visible = false;
        assert_eq!(sides(&hidden), [false, false]);
        let mut other_cards = oracle.clone();
        other_cards.player[id as usize].cards_to_display.pop();
        assert_eq!(sides(&other_cards), [false, false]);
    }

    #[test]
    fn a_triggered_secret_is_excused_only_at_the_end_of_its_block() {
        let d = secret_gone_on_trigger("x", 100);
        let line = at(0, "Power.log", 100);
        assert!(d.allows(line, "secrets.active.len"));
        assert!(d.allows(line, "secrets.secret_list.len"));
        assert!(!d.allows(line, "counters.player[0].value"));
        assert!(!d.allows(at(0, "Power.log", 99), "secrets.active.len"));
        assert!(!d.allows(at(0, "Power.log", 101), "secrets.active.len"));
        // 口径里没有奥秘时不核对次数
        assert!(d.is_countable(&DiffScope::full_phase2()));
        let core = DiffScope {
            preset: crate::project::StagePreset::Stage2Core,
            ..DiffScope::default()
        };
        assert!(!d.is_countable(&core));
    }

    #[test]
    fn counter_rows_are_approved_and_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for d in COUNTER_DEVIATIONS {
            assert!(!d.pending && d.old_counter.is_some() && d.fields.is_empty() && d.samples > 0);
            assert!(seen.insert((d.name, d.slug, d.segment)), "{d:?}");
        }
    }
}
