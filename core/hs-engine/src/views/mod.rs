//! 由 [`crate::GameState`] 派生的只读视图（纯函数）。
//!
//! 记牌器的行模型（T2-07）：分区在 `player_zones`，不分区的列表与备牌在 `deck_list`，奇利亚斯豪华版
//! 3000 型的还原在 `zilliax`，[`player_tracker()`] / [`opponent_tracker()`] 负责组装。
//! 对手手牌 [`opponent_hand()`] 与会话态 [`session()`] 是其余两块有数据源的快照面板（T2-08）。
//! 关联卡 [`related_cards()`] 是阶段 3 第一块（T3-02，L1 静态卡池）；
//! 计数器 [`counters()`] 是第二块（T3-03），对手奥秘 [`secret_list()`] 是第三块（T3-04）。

mod counters;
mod deck_list;
mod opponent_hand;
mod opponent_tracker;
mod player_tracker;
mod player_zones;
mod related;
mod rows;
mod secrets;
mod session;
mod zilliax;

pub use counters::{counter_input, counters};
pub use opponent_hand::{OpponentHandCard, opponent_hand};
pub use opponent_tracker::opponent_tracker;
pub use player_tracker::player_tracker;
pub use related::related_cards;
pub use secrets::secret_list;
pub use session::session;
