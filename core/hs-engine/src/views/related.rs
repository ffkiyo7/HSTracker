//! 关联卡视图（T3-02）：把 [`crate::GameState`] 与两张记牌器视图喂给 `hs_rules::related`。
//!
//! 三个调用点的取数同旧版 Oracle 导出（`GoldenOracleExportTests.swift` `relatedCards`）：
//! - 我方 `player.hand`；
//! - 我方再对手的 `player.objectives`（奥秘区里带 `OBJECTIVE` 的实体）；
//! - 记牌器行：我方 `cards` + 分区 `deck` / `hand` / `played`，对手同样一份。旧版对手那份还拼了
//!   「对手可能持有」（`opponentModel.relatedCards`），它只含 L2 / L3 卡，T3-02 没有这一项。

use hs_model::{GameTag, OpponentTrackerView, PlayerTrackerView, Side, Zone};
use hs_rules::related::RelatedCards;

use crate::GameState;

/// 三个调用点的关联卡。`player` / `opponent` 是同一状态下的 [`super::player_tracker`] /
/// [`super::opponent_tracker`]（调用方多半已经算过，免得重算）。
pub fn related_cards(
    st: &GameState,
    player: &PlayerTrackerView,
    opponent: &OpponentTrackerView,
) -> RelatedCards {
    let objectives = [Side::Player, Side::Opponent].into_iter().flat_map(|side| {
        st.side_in_zone(side, Zone::Secret)
            .filter(|e| e.has(GameTag::Objective))
            .map(move |e| (side, e))
    });
    let player_rows = player
        .cards
        .iter()
        .chain(
            player
                .groups
                .iter()
                .flat_map(|g| g.deck.iter().chain(&g.hand).chain(&g.played)),
        )
        .map(|r| (Side::Player, r));
    let opponent_rows = opponent
        .cards
        .iter()
        .chain(
            opponent
                .groups
                .iter()
                .flat_map(|g| g.deck.iter().chain(&g.hand).chain(&g.played)),
        )
        .map(|r| (Side::Opponent, r));
    hs_rules::related::related_cards(
        st.side_in_zone(Side::Player, Zone::Hand),
        objectives,
        player_rows.chain(opponent_rows),
    )
}
