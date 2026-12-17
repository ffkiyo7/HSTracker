//! 会话态面板（T2-08）：把解析器内部的 [`SessionState`] 投成 `hs-model` 的纯数据视图。

use hs_model::SessionView;

use crate::state::{GameState, SessionState};

/// 当前会话态。
pub fn session(st: &GameState) -> SessionView {
    match &st.session {
        SessionState::Idle => SessionView::Idle,
        SessionState::InQueue {
            find_game_state,
            deck,
        } => SessionView::InQueue {
            find_game_state: find_game_state.0.to_string(),
            deck_bound: deck.is_some(),
        },
        SessionState::InGame(info) => SessionView::InGame {
            mode: info.mode.clone(),
            game_type: info.game_type.to_string(),
            format_type: info.format_type.to_string(),
        },
    }
}
