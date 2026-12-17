//! 公共切行、过滤与时间轴（逐字照抄 `OracleTimeline.read` / `LogLine(namespace:line:baseDateUTC:)`）。

use hs_model::{LineRef, LogTime, SourceFile};
use memchr::memchr;

use crate::clock::{DayCounter, SessionClock};
use crate::num::swift_int_bytes;
use crate::{LexError, LexErrorKind, Line};

/// 一种日志的语法：来源、命名空间前缀、行过滤与事件解析。
pub trait Grammar {
    /// 词法事件。
    type Event<'a>;
    /// 来源文件。
    const SOURCE: SourceFile;
    /// 命名空间前缀（`D ` / `I `）。
    const PREFIX: &'static [u8];
    /// 行过滤（作用于内容，同旧版 `LogReaderInfo.matches(content:)`）。
    fn keep(content: &[u8]) -> bool;
    /// 内容 → 事件；不认识的产出该语法的 `Unknown`，绝不 panic。
    fn parse(content: &str) -> Self::Event<'_>;
}

/// 计数：被过滤的行不产出事件，但计入这里，供「噪音占比」统计。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LexStats {
    /// 原始行数（按 `0x0A` 切出的段数，含末尾空段）。
    pub raw_lines: u32,
    /// 通过过滤的行数（含 UTF-8 错误行）。
    pub kept: u32,
    /// 被过滤掉的行数。
    pub filtered: u32,
    /// 通过过滤但内容不是合法 UTF-8 的行数。
    pub invalid_utf8: u32,
    /// 通过过滤但时钟解析失败、按当天 0 点处理的行数（旧版回退到 base date）。
    pub bad_clock: u32,
    /// 时钟有效但小数不是恰好 7 位数字的行数（此时 `LogTime` 与旧版比较顺序可能不一致）。
    pub odd_fraction: u32,
}

/// 续读状态：输入分批到达（每批都是以 `\n` 结尾的完整行）时，批与批之间保存的行号、跨日计数与
/// 时钟缓存（T2-09 `hs-io` 的文件跟踪用）。一批接一批续读，与把这些批拼起来整块词法逐行一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexResume {
    line_no: u32,
    days: DayCounter,
    last_clock: Option<(u128, i64, i64)>,
}

impl LexResume {
    /// 文件开头的状态。
    pub fn new(clock: &SessionClock) -> Self {
        Self {
            line_no: 0,
            days: DayCounter::new(clock),
            last_clock: None,
        }
    }

    /// 只续读单独一行、它的天数偏移已知（`.hsrec` 回放）：`line_no` 是这一行之前的原始行数。
    /// 不做跨日判定，这一行的 `LogTime.day_offset` 就是 `day`。
    pub const fn pinned(line_no: u32, day: u16) -> Self {
        Self {
            line_no,
            days: DayCounter::pinned(day),
            last_clock: None,
        }
    }

    /// 已经读过的原始行数（下一行的行号减 1）。
    pub const fn line_no(&self) -> u32 {
        self.line_no
    }
}

/// 某种日志的词法器：借用整块输入，逐行产出 `Result<Line, LexError>`。
#[derive(Debug, Clone)]
pub struct Lexer<'a, G> {
    src: &'a [u8],
    /// 切行到 `pos >= limit` 为止：整块输入是 `len + 1`（末尾无 `\n` 的残段与末尾空段也算一行，
    /// 同旧版）；续读批次是 `len`（批次只含完整行，末尾 `\n` 之后不再切出空段）。
    limit: usize,
    /// 整块输入是合法 UTF-8 时的 `&str` 视图（快路径：直接切片，不再逐行校验）。
    text: Option<&'a str>,
    pos: usize,
    line_no: u32,
    days: DayCounter,
    stats: LexStats,
    /// 上一条 7 位小数时钟：16 字节文本（按 `u128`）、秒、小数。
    last_clock: Option<(u128, i64, i64)>,
    grammar: std::marker::PhantomData<G>,
}

impl<'a, G: Grammar> Lexer<'a, G> {
    pub(crate) fn new(bytes: &'a [u8], clock: &SessionClock) -> Self {
        Self {
            src: bytes,
            limit: bytes.len() + 1,
            text: std::str::from_utf8(bytes).ok(),
            pos: 0,
            line_no: 0,
            days: DayCounter::new(clock),
            stats: LexStats::default(),
            last_clock: None,
            grammar: std::marker::PhantomData,
        }
    }

    /// 从 `state` 接着词法一批**完整行**（`bytes` 为空或以 `\n` 结尾）：行号、跨日与时钟缓存
    /// 接着上一批。末尾 `\n` 之后不再切出空段。
    pub fn resume(bytes: &'a [u8], state: &LexResume) -> Self {
        Self {
            src: bytes,
            limit: bytes.len(),
            text: std::str::from_utf8(bytes).ok(),
            pos: 0,
            line_no: state.line_no,
            days: state.days,
            stats: LexStats::default(),
            last_clock: state.last_clock,
            grammar: std::marker::PhantomData,
        }
    }

    /// 当前续读状态（迭代完毕后即下一批的起点）。
    pub const fn resume_state(&self) -> LexResume {
        LexResume {
            line_no: self.line_no,
            days: self.days,
            last_clock: self.last_clock,
        }
    }

    /// 到目前为止的计数（迭代完毕后即全文件计数）。
    pub const fn stats(&self) -> LexStats {
        self.stats
    }

    /// 下一段原始行：`(start, end)`，`end` 已去掉尾部 `\r`。
    fn next_raw(&mut self) -> Option<(usize, usize)> {
        if self.pos >= self.limit {
            return None;
        }
        let start = self.pos;
        let mut end = match memchr(b'\n', &self.src[start..]) {
            Some(i) => {
                self.pos = start + i + 1;
                start + i
            }
            None => {
                self.pos = self.src.len() + 1;
                self.src.len()
            }
        };
        if end > start && self.src[end - 1] == b'\r' {
            end -= 1;
        }
        self.line_no = self.line_no.wrapping_add(1);
        self.stats.raw_lines += 1;
        Some((start, end))
    }
}

/// 长度 > 20 个字符（旧版 `String.count`；这里按 Unicode 标量计，非法字节按有损解码每段 1 个）。
fn longer_than_20(raw: &[u8]) -> bool {
    if raw.len() <= 20 {
        return false;
    }
    if raw[..21].is_ascii() {
        return true;
    }
    let mut n = 0usize;
    for chunk in raw.utf8_chunks() {
        n += chunk.valid().chars().count();
        if !chunk.invalid().is_empty() {
            n += 1;
        }
        if n > 20 {
            return true;
        }
    }
    false
}

/// 时钟解析结果：当天秒数、小数（100 ns）、小数是否恰为 7 位数字。
struct Clock {
    secs: i64,
    frac: i64,
    frac_is_7_digits: bool,
}

/// 照抄 `LogLine.offlineTime`：`HH:mm:ss`（各恰 2 字符、`Int` 可解析且在范围内）加可选的
/// `.小数`（第一个与第二个 `.` 之间的段按 `Int` 解析，失败为 0）。不合法返回 `None`（旧版回退到
/// base date）。
fn parse_clock(tt: &[u8]) -> Option<Clock> {
    // 快路径：`HH:MM:SS.fffffff`
    if tt.len() == 16
        && tt[2] == b':'
        && tt[5] == b':'
        && tt[8] == b'.'
        && tt[..2].iter().all(u8::is_ascii_digit)
        && tt[3..5].iter().all(u8::is_ascii_digit)
        && tt[6..8].iter().all(u8::is_ascii_digit)
        && tt[9..].iter().all(u8::is_ascii_digit)
    {
        let d = |i: usize| i64::from(tt[i] - b'0');
        let (h, m, s) = (d(0) * 10 + d(1), d(3) * 10 + d(4), d(6) * 10 + d(7));
        if h < 24 && m < 60 && s < 60 {
            let mut frac = 0;
            for &c in &tt[9..] {
                frac = frac * 10 + i64::from(c - b'0');
            }
            return Some(Clock {
                secs: h * 3600 + m * 60 + s,
                frac,
                frac_is_7_digits: true,
            });
        }
        return None;
    }
    // 慢路径：逐段照抄
    let mut dot_parts = tt.split(|&b| b == b'.');
    let clock = dot_parts.next()?;
    let frac_text = dot_parts.next();
    let mut fields = clock.split(|&b| b == b':');
    let (Some(h), Some(m), Some(s), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return None;
    };
    // `count == 2` 是字符数；非 ASCII 的 2 字符字段字节数 ≠ 2，但 `Int` 本就解析不了，结果相同。
    if h.len() != 2 || m.len() != 2 || s.len() != 2 {
        return None;
    }
    let (h, m, s) = (
        swift_int_bytes(h)?,
        swift_int_bytes(m)?,
        swift_int_bytes(s)?,
    );
    if !((0..24).contains(&h) && (0..60).contains(&m) && (0..60).contains(&s)) {
        return None;
    }
    let frac = frac_text.and_then(swift_int_bytes).unwrap_or(0);
    let frac_is_7_digits =
        frac_text.is_some_and(|f| f.len() == 7 && f.iter().all(u8::is_ascii_digit));
    Some(Clock {
        secs: h * 3600 + m * 60 + s,
        frac,
        frac_is_7_digits,
    })
}

impl<'a, G: Grammar> Iterator for Lexer<'a, G> {
    type Item = Result<Line<'a, G::Event<'a>>, LexError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (start, end) = self.next_raw()?;
            let raw = &self.src[start..end];
            if !raw.starts_with(G::PREFIX) || !longer_than_20(raw) {
                self.stats.filtered += 1;
                continue;
            }
            // `line.components(separatedBy: " ")`：第 2 段是时钟，第 3 段起是内容。前缀以空格结尾，
            // 第一个空格就在前缀末尾。
            let after_first = G::PREFIX.len();
            let second = memchr(b' ', &raw[after_first..]).map(|i| after_first + i);
            let (content_start, clock) = match second {
                Some(sp) => (start + sp + 1, Some(&raw[after_first..sp])),
                // 不足 3 段：内容为空，时间取 base date。
                None => (end, None),
            };
            if !G::keep(&self.src[content_start..end]) {
                self.stats.filtered += 1;
                continue;
            }
            self.stats.kept += 1;
            let at = LineRef {
                source: G::SOURCE,
                line_no: self.line_no,
            };
            // 同一批日志的时钟文本常常逐字相同：标准 16 字节时钟命中上一行缓存就不再解析。
            let key = clock
                .and_then(|tt| <[u8; 16]>::try_from(tt).ok())
                .map(u128::from_ne_bytes);
            let cached = match (key, self.last_clock) {
                (Some(k), Some((last, secs, frac))) if k == last => Some((secs, frac)),
                _ => None,
            };
            let (secs, frac) = match cached {
                Some(hit) => hit,
                None => match clock.and_then(parse_clock) {
                    Some(c) => {
                        if !c.frac_is_7_digits {
                            self.stats.odd_fraction += 1;
                        }
                        let v = (c.secs, c.frac.clamp(0, 9_999_999));
                        if let (Some(k), true) = (key, c.frac_is_7_digits) {
                            self.last_clock = Some((k, v.0, v.1));
                        }
                        v
                    }
                    None => {
                        self.stats.bad_clock += 1;
                        (0, 0)
                    }
                },
            };
            let day = self.days.advance(secs);
            // secs ∈ [0, 86400)、frac ∈ [0, 10⁷)，转换不会失败。
            let time = LogTime::new(day, secs as u32, frac as u32);
            let content = match self.text {
                Some(text) => &text[content_start..end],
                None => match std::str::from_utf8(&self.src[content_start..end]) {
                    Ok(s) => s,
                    Err(_) => {
                        self.stats.invalid_utf8 += 1;
                        return Some(Err(LexError {
                            at,
                            kind: LexErrorKind::InvalidUtf8,
                        }));
                    }
                },
            };
            return Some(Ok(Line {
                at,
                time,
                content,
                event: G::parse(content),
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_semantics() {
        let c = parse_clock(b"23:56:11.0572520").unwrap();
        assert_eq!(
            (c.secs, c.frac, c.frac_is_7_digits),
            (86_171, 572_520, true)
        );
        let c = parse_clock(b"23:56:11").unwrap();
        assert_eq!((c.secs, c.frac, c.frac_is_7_digits), (86_171, 0, false));
        let c = parse_clock(b"+1:00:00.5").unwrap();
        assert_eq!((c.secs, c.frac, c.frac_is_7_digits), (3600, 5, false));
        let c = parse_clock(b"01:00:00.x.9").unwrap();
        assert_eq!(c.frac, 0);
        assert!(parse_clock(b"24:00:00.0000000").is_none());
        assert!(parse_clock(b"1:00:00.0000000").is_none());
        assert!(parse_clock(b"01:00").is_none());
        assert!(parse_clock(b"01:00:00:00").is_none());
        assert!(parse_clock(b"").is_none());
    }

    #[test]
    fn length_counts_characters() {
        assert!(!longer_than_20(b"D 00:00:00.0000000 x"));
        assert!(longer_than_20(b"D 00:00:00.0000000 xy"));
        // 19 个 ASCII + 2 个汉字 = 21 字符
        assert!(longer_than_20("D 00:00:00.0000000 暗暗".as_bytes()));
        // 19 个 ASCII + 1 个汉字 = 20 字符（字节数 22）
        assert!(!longer_than_20("D 00:00:00.0000000 暗".as_bytes()));
        // 非法字节按 1 个字符
        assert!(!longer_than_20(b"D 00:00:00.0000000 \xff"));
    }
}
