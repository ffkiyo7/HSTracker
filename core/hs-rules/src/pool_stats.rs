//! 关联卡池的整数化统计（旧版 `RelatedCardsManager.tryGetRelatedCardsSummary` 的统计部分 +
//! `GoldenOracleSerializer.poolStatistics`）：中位数记十倍整数，柱状图只留张数，零浮点。
//!
//! 只有实现了 `ICardWithRelatedCardsSummary` / `ICardWithDynamicRelatedCardsSummary` 的卡才有统计；
//! L1 静态卡池一张都没有（盘点 `protocols` 只有 `ICardWithRelatedCards`），所以 T3-02 里
//! [`crate::related::RelatedEntry::pool_stats`] 恒为 `None`，本模块供 T3-05 的发现池接上。
//! 关键词百分比（`summary`）依赖 HSReplay 付费数据，离线恒为 `null`，这里不建模。

use hs_carddb::{CardIdx, CardType};

/// 一根柱子（旧版 `StatBar`，去掉由张数算出的浮点高度）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatBar {
    /// 标签（`"3"`、`"7+"`、`"10+"`）。
    pub label: String,
    /// 落在这一档的张数。
    pub count: u32,
    /// 最多那一档的张数。
    pub max_count: u32,
    /// 中位数所在档。
    pub is_median: bool,
}

/// 关联卡池统计（旧版 `PoolStatistics`，整数化）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolStats {
    /// 费用中位数 × 10。
    pub median_cost_x10: i64,
    /// 非法术牌攻击力中位数 × 10（池里全是法术时为 `None`）。
    pub median_attack_x10: Option<i64>,
    /// 非法术牌生命值中位数 × 10。
    pub median_health_x10: Option<i64>,
    /// 费用分布。
    pub cost_bars: Vec<StatBar>,
    /// 攻击力分布。
    pub attack_bars: Option<Vec<StatBar>>,
    /// 生命值分布。
    pub health_bars: Option<Vec<StatBar>>,
}

/// 统计一组关联卡（取不到的槽位调用方已去掉）；空池返回 `None`（旧版 `cardCount == 0`）。
pub fn pool_stats(cards: &[CardIdx]) -> Option<PoolStats> {
    let db = hs_carddb::db();
    let mut cost = Vec::with_capacity(cards.len());
    let mut attack = Vec::new();
    let mut health = Vec::new();
    for &idx in cards {
        let c = db.card(idx);
        cost.push(i64::from(c.cost()));
        if c.card_type() != CardType::Spell {
            attack.push(i64::from(c.attack()));
            health.push(i64::from(c.health()));
        }
    }
    if cost.is_empty() {
        return None;
    }
    let median_cost_x10 = median_x10(&cost);
    let minion = |v: &[i64]| (!v.is_empty()).then(|| median_x10(v));
    let median_attack_x10 = minion(&attack);
    let median_health_x10 = minion(&health);
    Some(PoolStats {
        median_cost_x10,
        median_attack_x10,
        median_health_x10,
        cost_bars: bars(&cost, median_cost_x10),
        attack_bars: median_attack_x10.map(|m| bars(&attack, m)),
        health_bars: median_health_x10.map(|m| bars(&health, m)),
    })
}

/// 中位数 × 10，按旧版的文字往返（`formatMedian` 写 `"3"` / `"3.5"`，Oracle `medianX10` 再读回）。
///
/// 偶数张取中间两张之和的一半：和为奇数时是 `x.5`。旧版读回时按整数部分的符号加减十分位，
/// `"-0.5"` 的整数部分是 0，读成 `+5`；照搬（费用 / 身材实际不会是负数）。
fn median_x10(values: &[i64]) -> i64 {
    let mut v = values.to_vec();
    v.sort_unstable();
    let n = v.len();
    let mid = n / 2;
    if n % 2 == 1 {
        return v[mid] * 10;
    }
    let sum = v[mid - 1] + v[mid];
    if sum % 2 == 0 {
        return sum / 2 * 10;
    }
    let whole = sum / 2; // 向零取整，同 "%.1f" 的整数部分
    if whole < 0 {
        whole * 10 - 5
    } else {
        whole * 10 + 5
    }
}

const STANDARD_CAP: i64 = 7;
const HIGH_COST_CAP: i64 = 10;

/// 旧版 `buildBars`：0 起的标准窗（末档 `7+`），或最小值起的高费窗（末档 `10+`）。
fn bars(values: &[i64], median_x10: i64) -> Vec<StatBar> {
    let clamped: Vec<i64> = values.iter().map(|&v| v.max(0)).collect();
    let (Some(&min), Some(&max)) = (clamped.iter().min(), clamped.iter().max()) else {
        return Vec::new();
    };
    let start = if min == max || min < 1 {
        0
    } else {
        min.min(HIGH_COST_CAP)
    };
    let cap = if start == 0 {
        STANDARD_CAP
    } else {
        HIGH_COST_CAP
    };
    let bucket_count = (cap - start + 1) as usize;
    let mut freq = vec![0u32; bucket_count];
    for &v in &clamped {
        let off = v - start;
        let i = if off < 0 {
            0
        } else {
            (off as usize).min(bucket_count - 1)
        };
        freq[i] += 1;
    }
    let max_count = freq.iter().copied().max().unwrap_or(0);
    if max_count == 0 {
        return Vec::new();
    }
    // 旧版：adjusted = median - start；>= 末档下标取末档，否则 max(0, adjusted) 四舍五入（.5 远离零）。
    let adjusted_x10 = median_x10 - start * 10;
    let last = bucket_count - 1;
    let median_bucket = if adjusted_x10 >= last as i64 * 10 {
        last
    } else {
        ((adjusted_x10.max(0) + 5) / 10) as usize
    };
    freq.iter()
        .enumerate()
        .map(|(i, &count)| StatBar {
            label: if i < last {
                (start + i as i64).to_string()
            } else {
                format!("{cap}+")
            },
            count,
            max_count,
            is_median: i == median_bucket,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medians_follow_the_text_round_trip() {
        assert_eq!(median_x10(&[3]), 30);
        assert_eq!(median_x10(&[1, 2, 9]), 20);
        assert_eq!(median_x10(&[2, 3]), 25);
        assert_eq!(median_x10(&[4, 2]), 30);
        assert_eq!(median_x10(&[-3, 0]), -15);
        assert_eq!(median_x10(&[-1, 0]), 5, "旧版 \"-0.5\" 读回成 +5");
    }

    fn summary(bars: &[StatBar]) -> Vec<(String, u32, bool)> {
        bars.iter()
            .map(|b| (b.label.clone(), b.count, b.is_median))
            .collect()
    }

    #[test]
    fn standard_window() {
        // 0 起：8 档，末档 7+；中位数 2.5 → 四舍五入（远离零）落在 3。
        let b = bars(&[0, 2, 3, 9], 25);
        assert_eq!(b.len(), 8);
        assert_eq!(b[7].label, "7+");
        assert_eq!(b[7].count, 1);
        assert!(b.iter().all(|x| x.max_count == 1));
        assert_eq!(b.iter().position(|x| x.is_median), Some(3));
        // 单一费用也走标准窗
        let one = bars(&[5, 5], 50);
        assert_eq!(one.len(), 8);
        assert_eq!(summary(&one)[5], ("5".to_owned(), 2, true));
    }

    #[test]
    fn shifted_window() {
        // 最小 5、多种费用：从 5 起到 10+，6 档。
        let b = bars(&[5, 6, 12], 60);
        assert_eq!(
            summary(&b),
            vec![
                ("5".to_owned(), 1, false),
                ("6".to_owned(), 1, true),
                ("7".to_owned(), 0, false),
                ("8".to_owned(), 0, false),
                ("9".to_owned(), 0, false),
                ("10+".to_owned(), 1, false),
            ]
        );
        // 最小值已超过 10：只剩一档 10+。
        let b = bars(&[12, 20], 160);
        assert_eq!(summary(&b), vec![("10+".to_owned(), 2, true)]);
    }

    #[test]
    fn spells_have_no_body_stats() {
        let db = hs_carddb::db();
        let coin = db.by_card_id("GAME_005").expect("幸运币");
        let wisp = hs_carddb::cards::CS2_231;
        let s = pool_stats(&[coin]).expect("非空池");
        assert_eq!(s.median_cost_x10, 0);
        assert_eq!(s.median_attack_x10, None);
        assert!(s.attack_bars.is_none() && s.health_bars.is_none());
        let s = pool_stats(&[coin, wisp]).expect("非空池");
        assert_eq!(s.median_attack_x10, Some(10));
        assert_eq!(s.health_bars.as_ref().map(Vec::len), Some(8));
        assert!(pool_stats(&[]).is_none());
    }
}
