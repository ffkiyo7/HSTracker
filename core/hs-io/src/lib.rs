//! 纯日志输入层（T2-09）：`log.config` 校验、`Logs/Hearthstone_*` 会话目录发现与轮转、4 份日志的
//! 增量跟踪（kqueue 通知 + 250 ms 兜底轮询、半行缓冲、截断 / 换 inode 归零）、批内按时间归并、
//! 从归并行实时推出排队态 / 卡组 / MatchInfo 的会话层喂法（[`SessionFeeder`]），以及 `.hsrec` 飞行记录仪
//! （[`HsRecWriter`] / [`read_hsrec`]）。
//!
//! 只读：绝不修改或截断炉石的日志文件，也不写用户的 `log.config`。`core/` 不感知 HearthMirror（D-07）。

#![forbid(unsafe_code)]

pub mod feed;
pub mod hsrec;
pub mod log_config;
pub mod session;
pub mod tailer;
pub mod watcher;

pub use feed::{FeedAction, FeedConfig, FoundDeckOwned, MatchPlayers, SessionFeeder};
pub use hsrec::{
    HSREC_EXTENSION, HSREC_FORMAT_VERSION, HSREC_MAGIC, HsRec, HsRecError, HsRecHeader,
    HsRecRecord, HsRecWriter, hsrec_path, read_hsrec, write_atomic,
};
pub use log_config::{
    LogConfigStatus, SectionIssue, SectionStatus, check_log_config, default_log_config_path,
    game_net_log_present, suggested_log_config,
};
pub use session::{
    FileChunk, LocalStamp, SessionBatch, SessionLine, SessionTailer, TRACKED_FILES,
    find_latest_session,
};
pub use tailer::{FileTailer, TailRead};
pub use watcher::{FALLBACK_INTERVAL, LogsWatcher, Notifications, Wake, WatchConfig, WatchEvent};

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-io";

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-io");
        assert_eq!(hs_proto::CRATE_NAME, "hs-proto");
    }
}
