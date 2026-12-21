//! 66 种构筑计数器（旧版 `HSTracker/Hearthstone/CounterSystem/`，T3-03）。战棋的 17 种不迁。
//!
//! - [`registry`]：静态注册表——类名、图标卡、关联卡、订阅的标签；
//! - `state`：双方各 66 份的状态 [`Counters`] 与标签 / 抉择的处理，按标签订阅分发，不广播；
//! - `view`：可见性、数值、要列的卡，状态的纯函数；
//! - [`text`]：数值的中文渲染，别处不出文字。
//!
//! 引擎在标签动作跑完之后送 [`TagEvent`]（创建期标签在出队时送），抉择选定时调
//! [`Counters::on_choice`]；开局和局末换成 [`Counters::default`]。

mod ids;
mod minion_types;
pub mod registry;
mod state;
pub mod text;
mod value;
mod view;

pub use minion_types::MINION_TYPES;
pub use registry::{COUNTER_COUNT, CounterId, CounterSpec, Subscription};
pub use state::{BlockRef, Counters, TagEvent, subscribed, wants};
pub use value::CounterValue;
pub(crate) use view::group_has_class;
pub use view::{CounterView, KnownCards, ViewInput};
