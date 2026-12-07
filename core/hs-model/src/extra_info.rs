//! 同名卡分行用的附加信息，以 Oracle 序列化结构为准（`GoldenOracleSerializer.swift:197-204`）。

use crate::DbfId;

/// 卡牌附加信息：决定同名卡是否分成不同的行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ExtraInfo {
    /// 无附加信息（Oracle `null`）。
    #[default]
    None,
    /// 因西迪厄斯计数（Oracle `kind = "incindius"`）。
    Incindius {
        /// 打出时的回合。
        turn_played: i32,
        /// 计数。
        counter: u16,
    },
    /// 拼装卡两半（Oracle `kind = "assembled"`），0 表示自身那一半。
    Assembled {
        /// 前半的 dbfId。
        first_half_dbf_id: DbfId,
        /// 后半的 dbfId。
        second_half_dbf_id: DbfId,
    },
}
