//! 事件通知 + 250 ms 兜底轮询（T2-09 §3.1 Q8 结论）与会话目录轮转。
//!
//! Q8 结论（实测见 `docs/rewrite/status.md`）：`polling` 没有 `EVFILT_VNODE`，出局；`notify` 默认的
//! FSEvents 后端对「一直开着文件追加」不发内容变更（炉石正是这样写日志），出局；`notify` 的 kqueue
//! 后端（`macos_kqueue`）**直接盯文件**时追加通知 p99 < 1 ms，采用。kqueue 只盯目录收不到追加，所以：
//! - 盯 `Logs/`（新会话目录出现）、当前会话目录（日志文件被创建 / 替换）、以及 4 份已存在的日志文件
//!   本身（追加）；
//! - 文件换了 inode（重建 / 原子替换）或新出现时重新挂监听；
//! - 不论通知是否可用，**250 ms 兜底轮询**始终开着：通知只是提早唤醒，漏了也最多晚 250 ms。
//!
//! 线程：通知回调跑在 `notify` 自己的线程，只往一个容量为 1 的通道塞唤醒信号；读文件、轮转都在调用
//! [`LogsWatcher::poll`] / [`LogsWatcher::wait_and_poll`] 的线程里做（阶段 4 由 `hs-app` 的事件循环调用）。

use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};

use crate::session::{
    LAUNCH_TOLERANCE_SECS, LocalStamp, SessionBatch, SessionTailer, TRACKED_FILES,
    find_latest_session,
};

/// 兜底轮询间隔。
pub const FALLBACK_INTERVAL: Duration = Duration::from_millis(250);

/// 通知后端。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notifications {
    /// kqueue（`notify` 的 `KqueueWatcher`）+ 兜底轮询。
    Kqueue,
    /// 只靠兜底轮询（测试「仅轮询路径」用；kqueue 初始化失败时也自动降级到这里）。
    PollingOnly,
}

/// 监听配置。
#[derive(Debug, Clone)]
pub struct WatchConfig {
    /// 炉石 `Logs/` 目录。
    pub logs_dir: PathBuf,
    /// 游戏启动时刻（本地钟面）；选会话目录时不早于它减 5 秒，防选中旧会话。`None` 不设下限。
    pub launch: Option<LocalStamp>,
    /// 通知后端。
    pub notifications: Notifications,
}

/// 一次轮询的产出。
#[derive(Debug, Clone)]
pub enum WatchEvent {
    /// 切到了新的会话目录（首次发现或炉石重启后轮转）；之后的 [`WatchEvent::Lines`] 都来自它，
    /// 4 份文件的偏移、行号与跨日基准日都已从头开始。
    SessionStarted {
        /// 会话目录
        dir: PathBuf,
        /// 目录名
        name: String,
    },
    /// 当前会话的新行（批内已可 [`SessionBatch::merged`] 归并）。
    Lines(SessionBatch),
}

/// 等待结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// 收到文件事件通知。
    Notified,
    /// 到了兜底轮询时间。
    Timeout,
}

struct Notifier {
    watcher: notify::KqueueWatcher,
    /// 已挂监听的路径与挂上时的 inode（目录为 `None`，不跟 inode）。
    watched: Vec<(PathBuf, Option<u64>)>,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notifier")
            .field("watched", &self.watched)
            .finish_non_exhaustive()
    }
}

impl Notifier {
    fn new(tx: SyncSender<()>) -> notify::Result<Self> {
        let watcher = notify::KqueueWatcher::new(
            move |_res: notify::Result<notify::Event>| {
                // 只当唤醒信号：满了说明已有一个没被取走的信号，丢掉即可。
                match tx.try_send(()) {
                    Ok(()) | Err(TrySendError::Full(())) | Err(TrySendError::Disconnected(())) => {}
                }
            },
            notify::Config::default(),
        )?;
        Ok(Self {
            watcher,
            watched: Vec::new(),
        })
    }

    /// 让监听集合等于 `want`：去掉多余的，挂上缺的，inode 变了的重挂。挂不上（文件刚被删）不算错，
    /// 下次轮询再试；兜底轮询保证不丢行。
    fn sync(&mut self, want: &[(PathBuf, Option<u64>)]) {
        let mut keep = Vec::with_capacity(want.len());
        for (path, ino) in std::mem::take(&mut self.watched) {
            if want.iter().any(|(p, i)| *p == path && *i == ino) {
                keep.push((path, ino));
            } else {
                let _ = self.watcher.unwatch(&path);
            }
        }
        for (path, ino) in want {
            if keep.iter().any(|(p, i)| p == path && i == ino) {
                continue;
            }
            if self
                .watcher
                .watch(path, RecursiveMode::NonRecursive)
                .is_ok()
            {
                keep.push((path.clone(), *ino));
            }
        }
        self.watched = keep;
    }
}

/// 炉石日志监听器：发现会话目录、跟踪 4 份日志、通知 + 兜底轮询。
#[derive(Debug)]
pub struct LogsWatcher {
    config: WatchConfig,
    session: Option<(LocalStamp, SessionTailer)>,
    notifier: Option<Notifier>,
    notify_error: Option<String>,
    wake_rx: Receiver<()>,
    /// 通知关闭时也要持有发送端：否则通道断开，`recv_timeout` 立即返回，退化成忙等。
    _wake_tx: SyncSender<()>,
}

impl LogsWatcher {
    /// 建监听器。kqueue 初始化失败时降级为只靠兜底轮询，原因见 [`Self::notify_error`]。
    pub fn new(config: WatchConfig) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let (notifier, notify_error) = match config.notifications {
            Notifications::PollingOnly => (None, None),
            Notifications::Kqueue => match Notifier::new(tx.clone()) {
                Ok(n) => (Some(n), None),
                Err(e) => (None, Some(e.to_string())),
            },
        };
        let mut w = Self {
            config,
            session: None,
            notifier,
            notify_error,
            wake_rx: rx,
            _wake_tx: tx,
        };
        w.sync_watches();
        w
    }

    /// 通知是否在工作（否则只有兜底轮询）。
    pub const fn notifications_active(&self) -> bool {
        self.notifier.is_some()
    }

    /// kqueue 初始化失败的原因。
    pub fn notify_error(&self) -> Option<&str> {
        self.notify_error.as_deref()
    }

    /// 当前会话。
    pub fn current_session(&self) -> Option<&SessionTailer> {
        self.session.as_ref().map(|(_, s)| s)
    }

    /// 等到有文件事件或到 `timeout`。
    pub fn wait(&self, timeout: Duration) -> Wake {
        let wake = match self.wake_rx.recv_timeout(timeout) {
            Ok(()) => Wake::Notified,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Wake::Timeout,
        };
        while self.wake_rx.try_recv().is_ok() {}
        wake
    }

    /// 等一次（最多 [`FALLBACK_INTERVAL`]）再 [`Self::poll`]。
    pub fn wait_and_poll(&mut self) -> io::Result<Vec<WatchEvent>> {
        self.wait(FALLBACK_INTERVAL);
        self.poll()
    }

    /// 不阻塞地查一次：先看有没有更新的会话目录（有就把旧会话剩下的行读完再切过去），再读当前会话。
    pub fn poll(&mut self) -> io::Result<Vec<WatchEvent>> {
        let mut out = Vec::new();
        let latest = find_latest_session(
            &self.config.logs_dir,
            self.config.launch,
            LAUNCH_TOLERANCE_SECS,
        )?;
        if let Some((stamp, dir)) = latest
            && self.session.as_ref().is_none_or(|(s, _)| stamp > *s)
        {
            if let Some((_, old)) = self.session.as_mut() {
                let tail = old.poll()?;
                if !tail.is_empty() {
                    out.push(WatchEvent::Lines(tail));
                }
            }
            let tailer = SessionTailer::new(&dir);
            out.push(WatchEvent::SessionStarted {
                name: tailer.dir_name().to_owned(),
                dir,
            });
            self.session = Some((stamp, tailer));
        }
        if let Some((_, s)) = self.session.as_mut() {
            let batch = s.poll()?;
            if !batch.chunks.is_empty() {
                out.push(WatchEvent::Lines(batch));
            }
        }
        self.sync_watches();
        Ok(out)
    }

    fn sync_watches(&mut self) {
        let Some(n) = self.notifier.as_mut() else {
            return;
        };
        let mut want: Vec<(PathBuf, Option<u64>)> = Vec::new();
        if self.config.logs_dir.is_dir() {
            want.push((self.config.logs_dir.clone(), None));
        }
        if let Some((_, s)) = &self.session {
            let dir = s.dir().to_path_buf();
            if dir.is_dir() {
                for source in TRACKED_FILES {
                    let p = dir.join(source.file_name());
                    if let Ok(meta) = std::fs::metadata(&p) {
                        want.push((p, Some(meta.ino())));
                    }
                }
                want.push((dir, None));
            }
        }
        n.sync(&want);
    }

    /// 监听配置。
    pub fn config(&self) -> &WatchConfig {
        &self.config
    }

    /// 当前挂了监听的路径（测试与诊断用）。
    pub fn watched_paths(&self) -> Vec<&Path> {
        self.notifier
            .as_ref()
            .map(|n| n.watched.iter().map(|(p, _)| p.as_path()).collect())
            .unwrap_or_default()
    }
}
