//! `.hsrec` 飞行记录仪（T2-09 §3.3，blueprint D-04）：一局（或任意一段）喂给引擎的输入，按喂入顺序
//! 原样记下来——4 份日志里通过过滤的原始行 + `hs-proto` 编码的非日志 [`wire::InputEvent`]。
//! 回放时逐条还原成同样的 [`SessionLine`] 与 `InputEvent`，顺序不变，所以重放结果与当时逐字节一致。
//!
//! 格式（全部小端）：
//!
//! - 文件头：`b"HSRC"`、`format_version: u16`（= 1）、`proto_schema_hash: u64`、`carddb_build: u32`、
//!   `session_dir_name`（`u32` 长度 + UTF-8）、`session_start_local_secs: i64`；
//! - 记录：`seq: u64`（从 0 连续递增）、`kind: u8`、`payload_len: u32`、载荷：
//!   - `kind = 1` 日志行：`log_kind: u8`（0 Power / 1 LoadingScreen / 2 Decks / 3 GameNetLogger）、
//!     `line_no: u32`（过滤前的原始行号）、`day: u16`（跨日天数偏移）、整行原文（以 `\n` 结尾）；
//!   - `kind = 2` 非日志输入：`wire::InputEvent` 的 `hs-proto` 编码；
//! - 尾标：`kind = 0xFF`，`seq` 等于记录总数，载荷为 `record_count: u64` + `crc32: u32`（IEEE，覆盖从
//!   文件头到尾标的 `seq` 为止的全部字节）。没有尾标、尾标后还有字节、校验和不符都算坏文件。
//!
//! 读取先整份校验（魔数、版本、schema hash、每条记录、尾标与 CRC），全部通过才交出记录：异常退出
//! 写出的半截文件不会被当成一局短对局静默读进去。日志行在校验时就重新词法一遍，过滤掉或词法出错的
//! 行同样算坏文件。

use std::fmt;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use hs_model::SourceFile;
use hs_proto::{Decode as _, Encode as _, SCHEMA_HASH, wire};

use crate::session::{LocalStamp, SessionBatch, SessionLine, lex_pinned_line};

/// 文件魔数。
pub const HSREC_MAGIC: [u8; 4] = *b"HSRC";
/// 格式版本。
pub const HSREC_FORMAT_VERSION: u16 = 1;
/// 扩展名。
pub const HSREC_EXTENSION: &str = "hsrec";

const KIND_LINE: u8 = 1;
const KIND_INPUT: u8 = 2;
const KIND_TRAILER: u8 = 0xFF;
/// `log_kind` + `line_no` + `day`
const LINE_HEAD: usize = 1 + 4 + 2;
const TRAILER_LEN: usize = 8 + 4;

/// 文件头。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsRecHeader {
    /// 格式版本。
    pub format_version: u16,
    /// 录制时的 `hs-proto` [`SCHEMA_HASH`]。
    pub proto_schema_hash: u64,
    /// 录制时卡库对应的客户端 build（`hs-io` 不依赖卡库，由调用方给）。
    pub carddb_build: u32,
    /// 会话目录名（`Hearthstone_YYYY_MM_DD_HH_MM_SS`）。
    pub session_dir_name: String,
    /// 会话目录名的本地钟面时间折成的秒数（[`LocalStamp::to_seconds`]；目录名不合法时为 0）。
    /// 目录名不带时区，所以这里不是 UTC。
    pub session_start_local_secs: i64,
}

impl HsRecHeader {
    /// 当前格式与 schema 的文件头；会话开始时刻从目录名解析。
    pub fn new(session_dir_name: &str, carddb_build: u32) -> Self {
        Self {
            format_version: HSREC_FORMAT_VERSION,
            proto_schema_hash: SCHEMA_HASH,
            carddb_build,
            session_dir_name: session_dir_name.to_owned(),
            session_start_local_secs: LocalStamp::from_session_dir_name(session_dir_name)
                .map_or(0, |s| s.to_seconds()),
        }
    }
}

/// 读写错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HsRecError {
    /// 魔数不对。
    BadMagic,
    /// 不认识的格式版本。
    UnsupportedVersion(u16),
    /// 录制时的协议 schema 与当前不同，`InputEvent` 解不了。
    SchemaMismatch {
        /// 文件里的
        file: u64,
        /// 当前的
        current: u64,
    },
    /// 文件在 `at` 字节处截断。
    Truncated {
        /// 字节偏移
        at: usize,
    },
    /// 记录序号不连续。
    BadSeq {
        /// 应为
        expected: u64,
        /// 实际
        found: u64,
    },
    /// 不认识的记录种类。
    UnknownKind {
        /// 记录序号
        seq: u64,
        /// 种类
        kind: u8,
    },
    /// 记录载荷不合法。
    BadRecord {
        /// 记录序号
        seq: u64,
        /// 原因
        reason: String,
    },
    /// 没有尾标（异常退出写出的半截文件）。
    MissingTrailer,
    /// 尾标里的记录数与实际不符。
    CountMismatch {
        /// 尾标里的
        trailer: u64,
        /// 实际
        actual: u64,
    },
    /// CRC32 不符。
    ChecksumMismatch {
        /// 尾标里的
        stored: u32,
        /// 算出来的
        computed: u32,
    },
    /// 尾标之后还有字节。
    TrailingBytes(usize),
    /// 录制时传进来的行不属于给定的批。
    LineNotInBatch,
}

impl fmt::Display for HsRecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "不是 .hsrec 文件（魔数不对）"),
            Self::UnsupportedVersion(v) => write!(f, "不认识的 .hsrec 格式版本 {v}"),
            Self::SchemaMismatch { file, current } => write!(
                f,
                "录制时的协议 schema {file:#018x} 与当前 {current:#018x} 不同"
            ),
            Self::Truncated { at } => write!(f, "文件在第 {at} 字节处截断"),
            Self::BadSeq { expected, found } => {
                write!(f, "记录序号不连续：应为 {expected}，实际 {found}")
            }
            Self::UnknownKind { seq, kind } => write!(f, "记录 {seq}：不认识的种类 {kind:#04x}"),
            Self::BadRecord { seq, reason } => write!(f, "记录 {seq}：{reason}"),
            Self::MissingTrailer => write!(f, "没有尾标（录制没有正常结束）"),
            Self::CountMismatch { trailer, actual } => {
                write!(f, "尾标记录数 {trailer} 与实际 {actual} 不符")
            }
            Self::ChecksumMismatch { stored, computed } => {
                write!(f, "CRC32 不符：尾标 {stored:#010x}，实际 {computed:#010x}")
            }
            Self::TrailingBytes(n) => write!(f, "尾标之后多出 {n} 字节"),
            Self::LineNotInBatch => write!(f, "要录的行不属于给定的批"),
        }
    }
}

impl std::error::Error for HsRecError {}

const fn log_kind(source: SourceFile) -> u8 {
    match source {
        SourceFile::Power => 0,
        SourceFile::LoadingScreen => 1,
        SourceFile::Decks => 2,
        SourceFile::GameNet => 3,
    }
}

const fn source_of(kind: u8) -> Option<SourceFile> {
    match kind {
        0 => Some(SourceFile::Power),
        1 => Some(SourceFile::LoadingScreen),
        2 => Some(SourceFile::Decks),
        3 => Some(SourceFile::GameNet),
        _ => None,
    }
}

/// 录制器：在内存里攒一局，[`finish`](Self::finish) 封尾后整份写盘。
#[derive(Debug, Clone)]
pub struct HsRecWriter {
    buf: Vec<u8>,
    seq: u64,
}

impl HsRecWriter {
    /// 写好文件头。
    pub fn new(header: &HsRecHeader) -> Self {
        let mut buf = Vec::with_capacity(1 << 20);
        buf.extend_from_slice(&HSREC_MAGIC);
        buf.extend_from_slice(&header.format_version.to_le_bytes());
        buf.extend_from_slice(&header.proto_schema_hash.to_le_bytes());
        buf.extend_from_slice(&header.carddb_build.to_le_bytes());
        put_len(&mut buf, header.session_dir_name.len());
        buf.extend_from_slice(header.session_dir_name.as_bytes());
        buf.extend_from_slice(&header.session_start_local_secs.to_le_bytes());
        Self { buf, seq: 0 }
    }

    /// 已写的记录数。
    pub const fn records(&self) -> u64 {
        self.seq
    }

    fn record(&mut self, kind: u8, payload_len: usize) {
        self.buf.extend_from_slice(&self.seq.to_le_bytes());
        self.buf.push(kind);
        put_len(&mut self.buf, payload_len);
        self.seq += 1;
    }

    /// 记一行日志：`raw` 是整行原文（不含行尾 `\n`）。
    pub fn push_line(&mut self, source: SourceFile, line_no: u32, day: u16, raw: &[u8]) {
        self.record(KIND_LINE, LINE_HEAD + raw.len() + 1);
        self.buf.push(log_kind(source));
        self.buf.extend_from_slice(&line_no.to_le_bytes());
        self.buf.extend_from_slice(&day.to_le_bytes());
        self.buf.extend_from_slice(raw);
        self.buf.push(b'\n');
    }

    /// 记一条刚从 `batch` 归并出来、即将喂给引擎的行。
    pub fn push_session_line(
        &mut self,
        batch: &SessionBatch,
        line: &SessionLine<'_>,
    ) -> Result<(), HsRecError> {
        let raw = batch.raw_line_of(line).ok_or(HsRecError::LineNotInBatch)?;
        let at = line.at();
        self.push_line(at.source, at.line_no, line.time().day_offset, raw);
        Ok(())
    }

    /// 记一条非日志输入。
    pub fn push_input(&mut self, event: &wire::InputEvent) {
        let bytes = event.to_bytes();
        self.record(KIND_INPUT, bytes.len());
        self.buf.extend_from_slice(&bytes);
    }

    /// 封尾，交出整份文件字节。
    pub fn finish(mut self) -> Vec<u8> {
        let count = self.seq;
        self.buf.extend_from_slice(&count.to_le_bytes());
        let crc = crc32(&self.buf);
        self.buf.push(KIND_TRAILER);
        put_len(&mut self.buf, TRAILER_LEN);
        self.buf.extend_from_slice(&count.to_le_bytes());
        self.buf.extend_from_slice(&crc.to_le_bytes());
        self.buf
    }
}

fn put_len(buf: &mut Vec<u8>, n: usize) {
    let n = u32::try_from(n).expect(".hsrec 单条长度超过 4 GiB");
    buf.extend_from_slice(&n.to_le_bytes());
}

/// 一局录制的落盘路径：`<corpus_root>/<YYYY-MM>/<game_id>.hsrec`，年月取会话目录名的日期。
pub fn hsrec_path(corpus_root: &Path, session: LocalStamp, game_id: &str) -> PathBuf {
    corpus_root
        .join(format!("{:04}-{:02}", session.year, session.month))
        .join(format!("{game_id}.{HSREC_EXTENSION}"))
}

/// 原子写盘：先写同目录的 `<name>.tmp` 并 `fsync`，再 `rename` 成目标文件（目录不存在时建好）。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// 一条记录。
#[derive(Debug, Clone, PartialEq)]
pub enum HsRecRecord<'a> {
    /// 日志行（已按记下的行号与天数偏移重新词法）。
    Line(SessionLine<'a>),
    /// 非日志输入。
    Input(wire::InputEvent),
}

/// 校验通过的一份 `.hsrec`。
#[derive(Debug, Clone)]
pub struct HsRec<'a> {
    /// 文件头。
    pub header: HsRecHeader,
    /// 全部记录，按 `seq` 顺序。
    pub records: Vec<HsRecRecord<'a>>,
}

struct Cursor<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], HsRecError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.b.len())
            .ok_or(HsRecError::Truncated { at: self.b.len() })?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], HsRecError> {
        let s = self.take(N)?;
        let mut a = [0; N];
        a.copy_from_slice(s);
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, HsRecError> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, HsRecError> {
        self.array().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, HsRecError> {
        self.array().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64, HsRecError> {
        self.array().map(u64::from_le_bytes)
    }
    fn i64(&mut self) -> Result<i64, HsRecError> {
        self.array().map(i64::from_le_bytes)
    }
}

/// 读取并整份校验一份 `.hsrec`；返回的日志行借用 `bytes`。
pub fn read_hsrec(bytes: &[u8]) -> Result<HsRec<'_>, HsRecError> {
    let mut c = Cursor { b: bytes, pos: 0 };
    if c.array::<4>()? != HSREC_MAGIC {
        return Err(HsRecError::BadMagic);
    }
    let format_version = c.u16()?;
    if format_version != HSREC_FORMAT_VERSION {
        return Err(HsRecError::UnsupportedVersion(format_version));
    }
    let proto_schema_hash = c.u64()?;
    if proto_schema_hash != SCHEMA_HASH {
        return Err(HsRecError::SchemaMismatch {
            file: proto_schema_hash,
            current: SCHEMA_HASH,
        });
    }
    let carddb_build = c.u32()?;
    let name_len = c.u32()? as usize;
    let session_dir_name = std::str::from_utf8(c.take(name_len)?)
        .map_err(|_| HsRecError::BadRecord {
            seq: 0,
            reason: "会话目录名不是 UTF-8".to_owned(),
        })?
        .to_owned();
    let session_start_local_secs = c.i64()?;
    let header = HsRecHeader {
        format_version,
        proto_schema_hash,
        carddb_build,
        session_dir_name,
        session_start_local_secs,
    };

    let mut records = Vec::new();
    let mut expected = 0u64;
    loop {
        if c.pos == bytes.len() {
            return Err(HsRecError::MissingTrailer);
        }
        let seq = c.u64()?;
        if seq != expected {
            return Err(HsRecError::BadSeq {
                expected,
                found: seq,
            });
        }
        let crc_end = c.pos;
        let kind = c.u8()?;
        let len = c.u32()? as usize;
        let payload = c.take(len)?;
        match kind {
            KIND_LINE => records.push(HsRecRecord::Line(decode_line(seq, payload)?)),
            KIND_INPUT => {
                let ev =
                    wire::InputEvent::from_bytes(payload).map_err(|e| HsRecError::BadRecord {
                        seq,
                        reason: format!("InputEvent 解码失败：{e}"),
                    })?;
                records.push(HsRecRecord::Input(ev));
            }
            KIND_TRAILER => {
                if payload.len() != TRAILER_LEN {
                    return Err(HsRecError::BadRecord {
                        seq,
                        reason: format!("尾标长度 {}", payload.len()),
                    });
                }
                let mut t = Cursor { b: payload, pos: 0 };
                let count = t.u64()?;
                let stored = t.u32()?;
                if count != seq {
                    return Err(HsRecError::CountMismatch {
                        trailer: count,
                        actual: seq,
                    });
                }
                let computed = crc32(&bytes[..crc_end]);
                if stored != computed {
                    return Err(HsRecError::ChecksumMismatch { stored, computed });
                }
                let rest = bytes.len() - c.pos;
                if rest != 0 {
                    return Err(HsRecError::TrailingBytes(rest));
                }
                return Ok(HsRec { header, records });
            }
            other => return Err(HsRecError::UnknownKind { seq, kind: other }),
        }
        expected += 1;
    }
}

fn decode_line(seq: u64, payload: &[u8]) -> Result<SessionLine<'_>, HsRecError> {
    let bad = |reason: &str| HsRecError::BadRecord {
        seq,
        reason: reason.to_owned(),
    };
    if payload.len() < LINE_HEAD + 1 {
        return Err(bad("日志行载荷过短"));
    }
    let mut c = Cursor { b: payload, pos: 0 };
    let source = source_of(c.u8()?).ok_or_else(|| bad("不认识的日志种类"))?;
    let line_no = c.u32()?;
    let day = c.u16()?;
    let raw = &payload[LINE_HEAD..];
    // 整行必须以唯一的 `\n` 结尾。
    if raw.last() != Some(&b'\n') || memchr::memchr(b'\n', raw) != Some(raw.len() - 1) {
        return Err(bad("日志行不是以 \\n 结尾的单独一行"));
    }
    if line_no == 0 {
        return Err(bad("行号为 0"));
    }
    match lex_pinned_line(source, raw, line_no, day) {
        Some(Ok(line)) => Ok(line),
        Some(Err(e)) => Err(bad(&format!("词法错误：{e:?}"))),
        None => Err(bad("这一行不会通过过滤（录制时不会记它）")),
    }
}

/// CRC-32（IEEE 802.3，反射多项式 `0xEDB88320`）。
pub fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    let mut crc = !0u32;
    for &b in bytes {
        crc = TABLE[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    fn sample() -> Vec<u8> {
        let mut w = HsRecWriter::new(&HsRecHeader::new(
            "Hearthstone_2026_12_05_19_45_39",
            258_741,
        ));
        w.push_line(
            SourceFile::Power,
            7,
            1,
            b"D 00:00:01.0000000 GameState.DebugPrintPower() - CREATE_GAME",
        );
        w.push_input(&wire::InputEvent::Hover {
            target: wire::HoverTarget::Card { card_idx: 3 },
        });
        w.push_line(
            SourceFile::LoadingScreen,
            2,
            0,
            b"D 23:59:59.1234567 LoadingScreen.OnSceneLoaded() - prevMode=HUB currMode=GAMEPLAY\r",
        );
        w.finish()
    }

    #[test]
    fn header_and_records_round_trip() {
        let bytes = sample();
        let rec = read_hsrec(&bytes).expect("合法");
        assert_eq!(
            rec.header.session_dir_name,
            "Hearthstone_2026_12_05_19_45_39"
        );
        assert_eq!(rec.header.carddb_build, 258_741);
        assert_eq!(rec.header.proto_schema_hash, SCHEMA_HASH);
        assert_eq!(
            rec.header.session_start_local_secs,
            LocalStamp::from_session_dir_name("Hearthstone_2026_12_05_19_45_39")
                .unwrap()
                .to_seconds()
        );
        assert_eq!(rec.records.len(), 3);
        let HsRecRecord::Line(SessionLine::Power(p)) = &rec.records[0] else {
            panic!("第 0 条应是 Power 行")
        };
        assert_eq!(p.at.line_no, 7);
        assert_eq!(p.time.day_offset, 1);
        assert!(matches!(rec.records[1], HsRecRecord::Input(_)));
        let HsRecRecord::Line(SessionLine::LoadingScreen(l)) = &rec.records[2] else {
            panic!("第 2 条应是 LoadingScreen 行")
        };
        assert_eq!((l.at.line_no, l.time.day_offset), (2, 0));
    }

    #[test]
    fn every_truncation_and_single_byte_flip_is_an_error() {
        let bytes = sample();
        for n in 0..bytes.len() {
            assert!(read_hsrec(&bytes[..n]).is_err(), "截到 {n} 字节应报错");
        }
        for i in 0..bytes.len() {
            for flip in [0x01u8, 0x80, 0xFF] {
                let mut b = bytes.clone();
                b[i] ^= flip;
                assert!(read_hsrec(&b).is_err(), "第 {i} 字节异或 {flip:#x} 应报错");
            }
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert_eq!(
            read_hsrec(&extra).unwrap_err(),
            HsRecError::TrailingBytes(1)
        );
    }

    #[test]
    fn filtered_line_is_rejected() {
        let mut w = HsRecWriter::new(&HsRecHeader::new("x", 0));
        // GameState 以外的 Power 行会被过滤，录制时不会出现。
        w.push_line(
            SourceFile::Power,
            1,
            0,
            b"D 00:00:01.0000000 PowerTaskList.DebugDump() - x",
        );
        let bytes = w.finish();
        assert!(matches!(
            read_hsrec(&bytes),
            Err(HsRecError::BadRecord { .. })
        ));
    }

    #[test]
    fn path_layout() {
        let s = LocalStamp::from_session_dir_name("Hearthstone_2026_12_05_19_45_39").unwrap();
        assert_eq!(
            hsrec_path(Path::new("/c"), s, "Hearthstone_2026_12_05_19_45_39__g01"),
            Path::new("/c/2026-12/Hearthstone_2026_12_05_19_45_39__g01.hsrec")
        );
    }
}
