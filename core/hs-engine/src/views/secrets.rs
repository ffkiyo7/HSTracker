//! 奥秘视图（T3-04）：从 [`crate::GameState`] 凑出 `hs_rules::secrets` 要的上下文。
//! 活跃奥秘本身直接读 `st.rules.secrets.active()`。

use std::collections::BTreeSet;

use hs_model::{CardIdx, CardRow, Side};
use hs_rules::secrets::{ListInput, SecretPools};

use super::rows::sort_rows;
use crate::GameState;

/// 奥秘面板要列的行（旧版 `getSecretList()`），排序同记牌器；没有活跃奥秘时为空。
/// 两张都见过的奥秘仍占一行，张数为 0。
///
/// `pools` 是联网取的当期奥秘池，`legal` 是当前赛制的合法卡；都为 `None` 时同旧版离线的结果。
pub fn secret_list(
    st: &GameState,
    pools: Option<&SecretPools>,
    legal: Option<&BTreeSet<CardIdx>>,
) -> Vec<CardRow> {
    let secrets = &st.rules.secrets;
    if secrets.active().is_empty() {
        return Vec::new();
    }
    let input = ListInput {
        entities: &st.entities,
        player_id: st.player.id,
        game_type: st.current_game_type(),
        format: st.current_format_type(),
        player_revealed: st.revealed_entities(Side::Player).collect(),
        opponent_revealed: st.revealed_entities(Side::Opponent).collect(),
        pools,
        legal,
    };
    let mut rows: Vec<CardRow> = hs_rules::secrets::secret_list(secrets, &input)
        .into_iter()
        .map(|(card, count)| CardRow {
            count: i32::try_from(count).unwrap_or(i32::MAX),
            ..CardRow::new(card.into())
        })
        .collect();
    sort_rows(&mut rows);
    rows
}
