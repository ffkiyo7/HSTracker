//! 用户批准的有意偏差：新版行为正确、旧版有错，只在指定对局的指定字段与行区间放行。
//!
//! 放行的采样点数固定，多一个少一个都算结构失配。新增条目必须先经用户核实（`stage2/README.md` §4.4）。

use crate::project::DiffScope;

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
    /// 放行的字段路径前缀。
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
        fields: &["player_tracker.top", "player_tracker.bottom"],
        samples: 338,
    },
];

impl ApprovedDeviation {
    /// 这局登记的偏差。
    pub fn for_game(slug: &str) -> Option<&'static Self> {
        APPROVED_DEVIATIONS.iter().find(|d| d.slug == slug)
    }

    /// 采样点在不在放行区间内。
    pub fn covers(&self, segment: u32, line_no: u32) -> bool {
        segment == self.segment && (self.lines.0..=self.lines.1).contains(&line_no)
    }

    /// 字段是否放行。
    pub fn allows(&self, field_path: &str) -> bool {
        self.fields.iter().any(|f| {
            field_path
                .strip_prefix(f)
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

    #[test]
    fn only_the_listed_fields_and_lines_are_allowed() {
        let d = ApprovedDeviation::for_game("Hearthstone_2026_12_05_14_38_36__g03").unwrap();
        assert!(d.allows("player_tracker.top.len"));
        assert!(d.allows("player_tracker.bottom[3].deck_list_index"));
        assert!(!d.allows("player_tracker.counts.deck"));
        assert!(!d.allows("player_tracker.topmost"));
        assert!(!d.allows("opponent_tracker.cards.len"));
        assert!(d.covers(0, 58990) && d.covers(0, 91792));
        assert!(!d.covers(0, 58989) && !d.covers(0, 91793) && !d.covers(1, 60000));
        assert!(ApprovedDeviation::for_game("Hearthstone_2026_12_05_14_38_36__g02").is_none());
    }
}
