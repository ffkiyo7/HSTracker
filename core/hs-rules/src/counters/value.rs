//! 计数器数值的结构化形式。规则层只产出这个，文字由 [`super::text`] 渲染。

use hs_carddb::Race;

/// 旧版 `valueToShow()` 的内容，不含语言。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CounterValue {
    /// 没有文字（只列卡）。
    Empty,
    /// 还没有任何一种。
    Nothing,
    /// 一个数。
    Number(i64),
    /// 身材：`攻/血`。
    Stats(i64, i64),
    /// 增益：`+攻 / +血`。
    Buff(i64, i64),
    /// 倒计时：`1 / 3`。
    Turns {
        /// 已过。
        done: i64,
        /// 一共。
        of: i64,
    },
    /// 进度：`12/30`。
    Progress {
        /// 已有。
        done: i64,
        /// 目标。
        of: i64,
    },
    /// 几费的动物伙伴。
    Cost(i64),
    /// 现在要花多少费。
    CostNow(i64),
    /// 伤害。
    Damage(i64),
    /// 打两下的伤害。
    DoubleDamage(i64),
    /// 发掘档位（0 起）。
    ExcavateTier(i64),
    /// 灌注次数，加哈缪尔离下一次的进度（满 3）。
    ImbueWithHamuul {
        /// 灌注次数。
        imbued: i64,
        /// 进度。
        toward_next: i64,
    },
    /// 打出过的法术派系，按枚举值的位图。
    SpellSchools(u16),
    /// 打出过的随从类型。
    MinionTypes {
        /// 最多能算几种。
        count: i64,
        /// 已经锁死的类型。
        definite: Vec<Race>,
        /// 还能换着算的随从，每张一组（全类型写成 `[All]`）。
        flexible: Vec<Vec<Race>>,
    },
}
