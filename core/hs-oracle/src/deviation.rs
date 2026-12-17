//! 用户批准的有意偏差：新版行为正确、旧版有错，只在指定对局的指定字段与行区间放行。
//!
//! 放行的采样点数固定，多一个少一个都算结构失配。新增条目必须先经用户核实（`stage2/README.md` §4.4）。

use crate::diff::DiffLocation;
use crate::project::{DiffScope, normalize_array_indices};

/// 一条已批准的偏差。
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
}

/// 全部已批准的偏差。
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
];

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
    }
}

impl ApprovedDeviation {
    /// 这局登记的偏差。
    pub fn for_game(slug: &str) -> Vec<&'static Self> {
        APPROVED_DEVIATIONS
            .iter()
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

    /// 本次口径是否完整比对了放行的字段；不完整时次数没有可比性，不核对。
    pub fn is_countable(&self, scope: &DiffScope) -> bool {
        scope.fields.is_none() && scope.includes_section("player_tracker")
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
        let [sphere, etc] = all[..] else {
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
        assert!(ApprovedDeviation::for_game("Hearthstone_2026_12_05_14_38_36__g04").is_empty());
    }
}
