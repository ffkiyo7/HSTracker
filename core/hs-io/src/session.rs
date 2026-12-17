//! 会话目录：`Logs/Hearthstone_YYYY_MM_DD_HH_MM_SS` 的解析与发现（对齐
//! `CoreManager.fallbackLogSessionDir`），以及一个会话目录下 4 份日志的跟踪与批内归并。

use std::io;
use std::path::{Path, PathBuf};

use hs_log::decks::DecksGrammar;
use hs_log::game_net::GameNetGrammar;
use hs_log::loading_screen::LoadingScreenGrammar;
use hs_log::power::PowerGrammar;
use hs_log::{
    DecksEvent, GameNetEvent, LexError, LexResume, Lexer, Line, LoadingScreenEvent, PowerEvent,
    SessionClock, TimelineLine,
};
use hs_model::{LineRef, LogTime, SourceFile};

use crate::tailer::{FileTailer, TailRead};

/// 会话目录名前缀。
pub const SESSION_DIR_PREFIX: &str = "Hearthstone_";

/// 跟踪的 4 份日志，按等时归并优先级排列（复刻 `LogReaderManager.readers` 的顺序）。
pub const TRACKED_FILES: [SourceFile; 4] = [
    SourceFile::Power,
    SourceFile::LoadingScreen,
    SourceFile::Decks,
    SourceFile::GameNet,
];

/// 本地时间的年月日时分秒（会话目录名与游戏启动时刻都按本机本地时间比较）。
///
/// 只做「早于 / 晚于」与秒级加减，不涉及时区：两边都是本地钟面时间。夏令时切换那一小时里可能
/// 差一小时（本机 Asia/Taipei 没有夏令时）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalStamp {
    /// 年
    pub year: i32,
    /// 月（1–12）
    pub month: u8,
    /// 日（1–31）
    pub day: u8,
    /// 时（0–23）
    pub hour: u8,
    /// 分（0–59）
    pub minute: u8,
    /// 秒（0–59）
    pub second: u8,
}

impl LocalStamp {
    /// 解析 `Hearthstone_YYYY_MM_DD_HH_MM_SS`（同 `DateFormatter` 的
    /// `'Hearthstone_'yyyy_MM_dd_HH_mm_ss`：每段定宽数字、日期合法）。
    pub fn from_session_dir_name(name: &str) -> Option<Self> {
        let rest = name.strip_prefix(SESSION_DIR_PREFIX)?;
        let b = rest.as_bytes();
        // yyyy_MM_dd_HH_mm_ss = 19 字节
        if b.len() != 19 || !b.iter().all(|&c| c.is_ascii_digit() || c == b'_') {
            return None;
        }
        for (i, &c) in b.iter().enumerate() {
            let want_sep = matches!(i, 4 | 7 | 10 | 13 | 16);
            if want_sep != (c == b'_') {
                return None;
            }
        }
        let num = |r: std::ops::Range<usize>| rest[r].parse::<u32>().ok();
        let stamp = Self {
            year: i32::try_from(num(0..4)?).ok()?,
            month: u8::try_from(num(5..7)?).ok()?,
            day: u8::try_from(num(8..10)?).ok()?,
            hour: u8::try_from(num(11..13)?).ok()?,
            minute: u8::try_from(num(14..16)?).ok()?,
            second: u8::try_from(num(17..19)?).ok()?,
        };
        stamp.is_valid().then_some(stamp)
    }

    fn is_valid(&self) -> bool {
        (1..=12).contains(&self.month)
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
    }

    /// 目录名。
    pub fn session_dir_name(&self) -> String {
        format!(
            "{SESSION_DIR_PREFIX}{:04}_{:02}_{:02}_{:02}_{:02}_{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// 自 1970-01-01 00:00:00（同为本地钟面）起的秒数。
    pub fn to_seconds(&self) -> i64 {
        let days = days_from_civil(self.year, self.month, self.day);
        days * 86_400
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
    }

    /// [`Self::to_seconds`] 的逆。
    pub fn from_seconds(secs: i64) -> Self {
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        // rem ∈ [0, 86400)
        Self {
            year,
            month,
            day,
            hour: (rem / 3600) as u8,
            minute: (rem / 60 % 60) as u8,
            second: (rem % 60) as u8,
        }
    }
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Howard Hinnant 的 `days_from_civil`。
fn days_from_civil(y: i32, m: u8, d: u8) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u8, u8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y as i32, m, d)
}

/// 游戏启动时刻前允许的容差（秒），同旧版 `tolerance: 5`。
pub const LAUNCH_TOLERANCE_SECS: i64 = 5;

/// 选会话目录：`logs_dir` 下名字合法、是目录、且不早于 `launch - tolerance` 的最新一个。
///
/// `launch` 为 `None` 时不设下限（离线重放、测试用；在线时应总是给启动时刻，防选中旧会话）。
/// `logs_dir` 不存在时返回 `Ok(None)`。
pub fn find_latest_session(
    logs_dir: &Path,
    launch: Option<LocalStamp>,
    tolerance_secs: i64,
) -> io::Result<Option<(LocalStamp, PathBuf)>> {
    let entries = match std::fs::read_dir(logs_dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let floor = launch.map(|l| l.to_seconds() - tolerance_secs);
    let mut newest: Option<(LocalStamp, PathBuf)> = None;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stamp) = name.to_str().and_then(LocalStamp::from_session_dir_name) else {
            continue;
        };
        if floor.is_some_and(|f| stamp.to_seconds() < f) {
            continue;
        }
        if !entry.path().is_dir() {
            continue;
        }
        if newest.as_ref().is_none_or(|(s, _)| stamp > *s) {
            newest = Some((stamp, entry.path()));
        }
    }
    Ok(newest)
}

/// 一份日志在一批里读到的新完整行。
#[derive(Debug, Clone)]
pub struct FileChunk {
    /// 哪个文件。
    pub source: SourceFile,
    /// 本批读之前文件被截断或替换，行号与跨日计数已从头开始。
    pub reset: bool,
    /// 新读到的完整行（原样，每行以 `\n` 结尾）。
    pub bytes: Vec<u8>,
    /// `bytes` 第一行的行号。
    pub first_line_no: u32,
    /// 词法续读起点。
    start: LexResume,
}

impl FileChunk {
    /// 逐行原文 `(行号, 去掉 \n / \r 的内容)`（`.hsrec` 存的就是这个）。
    pub fn raw_lines(&self) -> impl Iterator<Item = (u32, &[u8])> {
        let body = self.bytes.strip_suffix(b"\n").unwrap_or(&self.bytes);
        let mut no = self.first_line_no;
        let empty = self.bytes.is_empty();
        body.split(|&b| b == b'\n')
            .filter(move |_| !empty)
            .map(move |l| {
                let l = l.strip_suffix(b"\r").unwrap_or(l);
                let out = (no, l);
                no = no.wrapping_add(1);
                out
            })
    }
}

/// 归并后的一行（4 份日志之一）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionLine<'a> {
    /// `Power.log`
    Power(Line<'a, PowerEvent<'a>>),
    /// `LoadingScreen.log`
    LoadingScreen(Line<'a, LoadingScreenEvent<'a>>),
    /// `Decks.log`
    Decks(Line<'a, DecksEvent<'a>>),
    /// `GameNetLogger.log`
    GameNet(Line<'a, GameNetEvent<'a>>),
}

impl<'a> SessionLine<'a> {
    /// 时间。
    pub const fn time(&self) -> LogTime {
        match self {
            Self::Power(l) => l.time,
            Self::LoadingScreen(l) => l.time,
            Self::Decks(l) => l.time,
            Self::GameNet(l) => l.time,
        }
    }

    /// 位置。
    pub const fn at(&self) -> LineRef {
        match self {
            Self::Power(l) => l.at,
            Self::LoadingScreen(l) => l.at,
            Self::Decks(l) => l.at,
            Self::GameNet(l) => l.at,
        }
    }

    /// 行内容（第二个空格之后）。
    pub const fn content(&self) -> &'a str {
        match self {
            Self::Power(l) => l.content,
            Self::LoadingScreen(l) => l.content,
            Self::Decks(l) => l.content,
            Self::GameNet(l) => l.content,
        }
    }

    /// `Power.log` / `LoadingScreen.log` 的行转成引擎时间轴行；另两份返回 `None`。
    pub const fn as_timeline(&self) -> Option<TimelineLine<'a>> {
        match *self {
            Self::Power(l) => Some(TimelineLine::Power(l)),
            Self::LoadingScreen(l) => Some(TimelineLine::LoadingScreen(l)),
            Self::Decks(_) | Self::GameNet(_) => None,
        }
    }
}

/// 一次轮询读到的 4 份日志新内容。
#[derive(Debug, Clone, Default)]
pub struct SessionBatch {
    /// 按 [`TRACKED_FILES`] 顺序，只含有新行或发生了重置的文件。
    pub chunks: Vec<FileChunk>,
}

impl SessionBatch {
    /// 没有任何新行。
    pub fn is_empty(&self) -> bool {
        self.chunks.iter().all(|c| c.bytes.is_empty())
    }

    /// 词法并按时间归并：各文件保持原序，每次取队首时间最早的；时间相等时按 [`TRACKED_FILES`]
    /// 顺序（`Power` → `LoadingScreen` → `Decks` → `GameNetLogger`）。两路时与
    /// [`hs_log::merge_timeline`] 完全一致。词法错误行（非法 UTF-8）不进时间轴，另行返回。
    pub fn merged(&self) -> (Vec<SessionLine<'_>>, Vec<LexError>) {
        let mut errors = Vec::new();
        let mut streams: Vec<std::vec::IntoIter<SessionLine<'_>>> = Vec::new();
        for chunk in &self.chunks {
            let lines = lex_chunk(chunk, &mut errors);
            streams.push(lines.into_iter());
        }
        (merge_streams(streams), errors)
    }

    /// `line`（必须是本批 [`merged`](Self::merged) 产出的行）的整行原文，不含行尾 `\n`、保留 `\r`。
    /// `.hsrec` 录制用。行不属于本批时返回 `None`。
    pub fn raw_line_of(&self, line: &SessionLine<'_>) -> Option<&[u8]> {
        let at = line.at();
        let chunk = self.chunks.iter().find(|c| c.source == at.source)?;
        let base = chunk.bytes.as_ptr() as usize;
        let pos = (line.content().as_ptr() as usize).checked_sub(base)?;
        if pos > chunk.bytes.len() {
            return None;
        }
        let start = memchr::memrchr(b'\n', &chunk.bytes[..pos]).map_or(0, |i| i + 1);
        let end = memchr::memchr(b'\n', &chunk.bytes[pos..]).map_or(chunk.bytes.len(), |i| pos + i);
        Some(&chunk.bytes[start..end])
    }
}

/// 单独一行（以 `\n` 结尾）重新词法：行号与天数偏移由调用方给（`.hsrec` 回放）。
/// 这一行被过滤掉时返回 `None`。
pub(crate) fn lex_pinned_line(
    source: SourceFile,
    bytes: &[u8],
    line_no: u32,
    day: u16,
) -> Option<Result<SessionLine<'_>, LexError>> {
    let start = LexResume::pinned(line_no.wrapping_sub(1), day);
    fn first<'a, G: GrammarAlias>(
        bytes: &'a [u8],
        start: &LexResume,
        wrap: impl Fn(Line<'a, G::Ev<'a>>) -> SessionLine<'a>,
    ) -> Option<Result<SessionLine<'a>, LexError>> {
        G::lex(bytes, start).next().map(|r| r.map(wrap))
    }
    match source {
        SourceFile::Power => first::<hs_log_grammar::P>(bytes, &start, SessionLine::Power),
        SourceFile::LoadingScreen => {
            first::<hs_log_grammar::Ls>(bytes, &start, SessionLine::LoadingScreen)
        }
        SourceFile::Decks => first::<hs_log_grammar::D>(bytes, &start, SessionLine::Decks),
        SourceFile::GameNet => first::<hs_log_grammar::Gn>(bytes, &start, SessionLine::GameNet),
    }
}

fn collect<'a, G, F>(
    chunk: &'a FileChunk,
    errors: &mut Vec<LexError>,
    wrap: F,
) -> Vec<SessionLine<'a>>
where
    G: hs_log_grammar::GrammarAlias,
    F: Fn(Line<'a, G::Ev<'a>>) -> SessionLine<'a>,
{
    G::lex(&chunk.bytes, &chunk.start)
        .filter_map(|r| match r {
            Ok(l) => Some(wrap(l)),
            Err(e) => {
                errors.push(e);
                None
            }
        })
        .collect()
}

/// 把 4 种词法器收拢成同一形状（`Lexer<G>` 的事件类型各不相同）。
mod hs_log_grammar {
    use super::*;

    pub(super) trait GrammarAlias {
        type Ev<'a>;
        fn lex<'a>(
            bytes: &'a [u8],
            start: &LexResume,
        ) -> impl Iterator<Item = Result<Line<'a, Self::Ev<'a>>, LexError>> + 'a;
        fn end_state(bytes: &[u8], start: &LexResume) -> LexResume;
    }

    macro_rules! alias {
        ($name:ident, $grammar:ty, $ev:ident) => {
            pub(super) struct $name;
            impl GrammarAlias for $name {
                type Ev<'a> = $ev<'a>;
                fn lex<'a>(
                    bytes: &'a [u8],
                    start: &LexResume,
                ) -> impl Iterator<Item = Result<Line<'a, $ev<'a>>, LexError>> + 'a {
                    Lexer::<'a, $grammar>::resume(bytes, start)
                }
                fn end_state(bytes: &[u8], start: &LexResume) -> LexResume {
                    let mut lx = Lexer::<'_, $grammar>::resume(bytes, start);
                    for _ in lx.by_ref() {}
                    lx.resume_state()
                }
            }
        };
    }

    alias!(P, PowerGrammar, PowerEvent);
    alias!(Ls, LoadingScreenGrammar, LoadingScreenEvent);
    alias!(D, DecksGrammar, DecksEvent);
    alias!(Gn, GameNetGrammar, GameNetEvent);
}

use hs_log_grammar::GrammarAlias;

fn lex_chunk<'a>(chunk: &'a FileChunk, errors: &mut Vec<LexError>) -> Vec<SessionLine<'a>> {
    match chunk.source {
        SourceFile::Power => collect::<hs_log_grammar::P, _>(chunk, errors, SessionLine::Power),
        SourceFile::LoadingScreen => {
            collect::<hs_log_grammar::Ls, _>(chunk, errors, SessionLine::LoadingScreen)
        }
        SourceFile::Decks => collect::<hs_log_grammar::D, _>(chunk, errors, SessionLine::Decks),
        SourceFile::GameNet => {
            collect::<hs_log_grammar::Gn, _>(chunk, errors, SessionLine::GameNet)
        }
    }
}

fn end_state(source: SourceFile, bytes: &[u8], start: &LexResume) -> LexResume {
    match source {
        SourceFile::Power => hs_log_grammar::P::end_state(bytes, start),
        SourceFile::LoadingScreen => hs_log_grammar::Ls::end_state(bytes, start),
        SourceFile::Decks => hs_log_grammar::D::end_state(bytes, start),
        SourceFile::GameNet => hs_log_grammar::Gn::end_state(bytes, start),
    }
}

/// k 路归并：队首时间最早者先出，等时取下标小的（流按 [`TRACKED_FILES`] 顺序给）。
fn merge_streams<'a>(streams: Vec<std::vec::IntoIter<SessionLine<'a>>>) -> Vec<SessionLine<'a>> {
    let mut heads: Vec<std::iter::Peekable<std::vec::IntoIter<SessionLine<'a>>>> =
        streams.into_iter().map(Iterator::peekable).collect();
    let total: usize = heads.iter().map(|h| h.len()).sum();
    let mut out = Vec::with_capacity(total);
    loop {
        let mut best: Option<(usize, LogTime)> = None;
        for (i, h) in heads.iter_mut().enumerate() {
            if let Some(l) = h.peek() {
                let t = l.time();
                // 严格小于才换：等时保留下标小的（优先级高的）。
                if best.is_none_or(|(_, bt)| t < bt) {
                    best = Some((i, t));
                }
            }
        }
        let Some((i, _)) = best else { break };
        if let Some(l) = heads[i].next() {
            out.push(l);
        }
    }
    out
}

/// 一个会话目录下 4 份日志的跟踪器。
#[derive(Debug, Clone)]
pub struct SessionTailer {
    dir: PathBuf,
    dir_name: String,
    clock: SessionClock,
    files: Vec<TrackedFile>,
}

#[derive(Debug, Clone)]
struct TrackedFile {
    source: SourceFile,
    tailer: FileTailer,
    lex: LexResume,
}

impl SessionTailer {
    /// 从头跟踪会话目录 `dir`（4 份文件的偏移、行号与跨日基准日都从头开始）。目录名不合法时
    /// 没有会话开始时刻，跨日只按相邻行判断（同 fixture）。
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let dir_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let clock = SessionClock::from_session_dir(&dir_name)
            .map_or_else(SessionClock::without_start, |(_, c)| c);
        let files = TRACKED_FILES
            .iter()
            .map(|&source| TrackedFile {
                source,
                tailer: FileTailer::new(dir.join(source.file_name())),
                lex: LexResume::new(&clock),
            })
            .collect();
        Self {
            dir,
            dir_name,
            clock,
            files,
        }
    }

    /// 会话目录。
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 会话目录名。
    pub fn dir_name(&self) -> &str {
        &self.dir_name
    }

    /// 会话时钟（跨日基准）。
    pub const fn clock(&self) -> SessionClock {
        self.clock
    }

    /// 4 份文件的跟踪器（按 [`TRACKED_FILES`] 顺序）。
    pub fn tailers(&self) -> impl Iterator<Item = &FileTailer> {
        self.files.iter().map(|f| &f.tailer)
    }

    /// 读一批。某个文件读失败（权限等，不含「不存在」）时整批返回错误，已读到的偏移照常前进，
    /// 下次从断点接着读。
    pub fn poll(&mut self) -> io::Result<SessionBatch> {
        let mut chunks = Vec::new();
        for f in &mut self.files {
            let TailRead {
                reset,
                bytes,
                first_line_no,
            } = f.tailer.poll()?;
            if reset {
                f.lex = LexResume::new(&self.clock);
            }
            if bytes.is_empty() && !reset {
                continue;
            }
            let start = f.lex;
            f.lex = end_state(f.source, &bytes, &start);
            chunks.push(FileChunk {
                source: f.source,
                reset,
                bytes,
                first_line_no,
                start,
            });
        }
        Ok(SessionBatch { chunks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_parse_and_round_trip() {
        let s = LocalStamp::from_session_dir_name("Hearthstone_2026_12_05_19_45_39").unwrap();
        assert_eq!(
            (s.year, s.month, s.day, s.hour, s.minute, s.second),
            (2026, 12, 5, 19, 45, 39)
        );
        assert_eq!(s.session_dir_name(), "Hearthstone_2026_12_05_19_45_39");
        assert_eq!(LocalStamp::from_seconds(s.to_seconds()), s);
        for bad in [
            "Hearthstone_2026_12_05_19_45",
            "Hearthstone_2026_13_05_19_45_39",
            "Hearthstone_2026_02_30_19_45_39",
            "Hearthstone_2026_12_05_24_00_00",
            "Hearthstone_2026-12-05_19_45_39",
            "hearthstone_2026_12_05_19_45_39",
            "Hearthstone_2026_12_05_19_45_39x",
        ] {
            assert!(LocalStamp::from_session_dir_name(bad).is_none(), "{bad}");
        }
        assert!(LocalStamp::from_session_dir_name("Hearthstone_2024_02_29_00_00_00").is_some());
        // 跨年减 5 秒
        let ny = LocalStamp::from_session_dir_name("Hearthstone_2027_01_01_00_00_02").unwrap();
        assert_eq!(
            LocalStamp::from_seconds(ny.to_seconds() - 5).session_dir_name(),
            "Hearthstone_2026_12_31_23_59_57"
        );
        assert_eq!(
            LocalStamp::from_seconds(0).session_dir_name(),
            "Hearthstone_1970_01_01_00_00_00"
        );
    }
}
