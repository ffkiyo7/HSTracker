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

impl ExtraInfo {
    /// 卡名后缀（`cardNameSuffix`）：只有因西迪厄斯计数大于 0 时是 `(+N)`。
    pub fn card_name_suffix(&self) -> Option<String> {
        match self {
            Self::Incindius { counter, .. } if *counter > 0 => Some(format!("(+{counter})")),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn suffix() {
        let inc = |counter| ExtraInfo::Incindius {
            turn_played: 3,
            counter,
        };
        assert_eq!(inc(0).card_name_suffix(), None);
        assert_eq!(inc(2).card_name_suffix().as_deref(), Some("(+2)"));
        assert_eq!(ExtraInfo::None.card_name_suffix(), None);
        assert_eq!(
            ExtraInfo::Assembled {
                first_half_dbf_id: DbfId(7),
                second_half_dbf_id: DbfId(0),
            }
            .card_name_suffix(),
            None
        );
    }

    /// 同名卡分行的基础：每个字段都参与 `Eq` / `Hash`。
    #[test]
    fn every_field_takes_part_in_eq_and_hash() {
        let mut all = vec![ExtraInfo::None];
        for a in 0..3 {
            for b in 0..3 {
                all.push(ExtraInfo::Incindius {
                    turn_played: a,
                    counter: b,
                });
                all.push(ExtraInfo::Assembled {
                    first_half_dbf_id: DbfId(a as u32),
                    second_half_dbf_id: DbfId(u32::from(b)),
                });
            }
        }
        let set: HashSet<_> = all.iter().copied().collect();
        assert_eq!(set.len(), all.len());
    }
}
