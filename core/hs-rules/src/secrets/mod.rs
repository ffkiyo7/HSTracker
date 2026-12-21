//! 对手奥秘推导（旧版 `HSTracker/Hearthstone/Secrets/`，T3-04）。
//!
//! 对手挂上一个奥秘时，它可能是该职业的任何一种；之后每发生一件「某奥秘本该触发却没触发」的事，
//! 就把那一种排除掉。
//!
//! - [`table`]：四职业 74 种奥秘的 id 表；
//! - [`pools`]：能造出 / 抽出奥秘的牌，给候选收窄用；
//! - `state`：状态 [`Secrets`] 与各个事件的处理，引擎在旧版同一时刻调用；
//! - `list`：`getSecretList()`，候选按来源收窄、合并计数后的卡表，状态的纯函数。
//!
//! 时序按旧版离线重放：三处延迟检查（复仇、清算、变形奥秘的移除）是纯值 [`SecretCheck`]，
//! 由引擎在最外层区块结束时送回 [`Secrets::run_check`]，不起线程、不 sleep。

mod list;
pub mod pools;
mod state;
pub mod table;

pub use list::{ListInput, SecretPools, secret_list};
pub use state::{ActiveSecret, DEATHRATTLE_SUMMONS, SecretCheck, SecretCtx, Secrets};
pub use table::{SecretId, SecretSet};
