//! 由 [`crate::GameState`] 派生的只读视图（纯函数）。
//!
//! 记牌器的行模型（T2-07）：分区在 `player_zones`，不分区的列表与备牌在 `deck_list`，奇利亚斯豪华版
//! 3000 型的还原在 `zilliax`，[`player_tracker()`] / [`opponent_tracker()`] 负责组装。

mod deck_list;
mod opponent_hand;
mod opponent_tracker;
mod player_tracker;
mod player_zones;
mod rows;
mod zilliax;

pub use opponent_hand::{OpponentHandCard, opponent_hand};
pub use opponent_tracker::opponent_tracker;
pub use player_tracker::player_tracker;
