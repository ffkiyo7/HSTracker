//! 单文件增量跟踪（T2-09 §3.2）：半行缓冲、截断 / 换 inode 归零。
//!
//! 只读不写：绝不修改或截断炉石的日志文件（旧版停读时截断 `LoadingScreen.log` 的毛病不再有）。

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// 一次 [`FileTailer::poll`] 读到的新内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TailRead {
    /// 本次读之前判定文件被截断或换了 inode（重建 / 原子替换），偏移、行号与半行缓冲已归零。
    pub reset: bool,
    /// 新读到的**完整行**，原样拼接（每行以 `\n` 结尾，`\r` 不动）；没有新行时为空。
    pub bytes: Vec<u8>,
    /// `bytes` 第一行的行号（过滤前、1 起）；没有新行时为下一行将要用的行号。
    pub first_line_no: u32,
}

impl TailRead {
    /// 逐行：`(行号, 去掉行尾 \n 与 \r 的内容)`。
    pub fn lines(&self) -> impl Iterator<Item = (u32, &[u8])> {
        let body = self.bytes.strip_suffix(b"\n").unwrap_or(&self.bytes);
        let mut no = self.first_line_no;
        body.split(|&b| b == b'\n')
            .filter(move |_| !self.bytes.is_empty())
            .map(move |l| {
                let l = l.strip_suffix(b"\r").unwrap_or(l);
                let out = (no, l);
                no = no.wrapping_add(1);
                out
            })
    }

    /// 新行数。
    pub fn line_count(&self) -> u32 {
        u32::try_from(memchr_count(&self.bytes)).unwrap_or(u32::MAX)
    }
}

fn memchr_count(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&b| b == b'\n').count()
}

/// 单个日志文件的增量跟踪器。
#[derive(Debug, Clone)]
pub struct FileTailer {
    path: PathBuf,
    /// 已读到的字节偏移（含半行缓冲里的字节）。
    offset: u64,
    /// 正在跟踪的文件的 inode；文件还没出现时为 `None`。
    inode: Option<u64>,
    /// 还没等到 `\n` 的尾部字节。
    partial: Vec<u8>,
    /// 已产出的完整行数（= 最后一行的行号）。
    line_no: u32,
}

impl FileTailer {
    /// 从头开始跟踪 `path`（文件可以还不存在）。
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            offset: 0,
            inode: None,
            partial: Vec::new(),
            line_no: 0,
        }
    }

    /// 跟踪的路径。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 已读到的字节偏移。
    pub const fn offset(&self) -> u64 {
        self.offset
    }

    /// 当前 inode。
    pub const fn inode(&self) -> Option<u64> {
        self.inode
    }

    /// 已产出的完整行数。
    pub const fn line_no(&self) -> u32 {
        self.line_no
    }

    /// 半行缓冲里的字节数。
    pub fn partial_len(&self) -> usize {
        self.partial.len()
    }

    fn reset(&mut self, inode: Option<u64>) {
        self.offset = 0;
        self.line_no = 0;
        self.partial.clear();
        self.inode = inode;
    }

    /// 读新增内容。文件不存在时返回空批（开局初期 `Decks.log` / `LoadingScreen.log` 可能还没建），
    /// 不报错；文件消失期间保持原状，等新文件出现时按 inode 变化归零。
    pub fn poll(&mut self) -> io::Result<TailRead> {
        let mut file = match File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(TailRead {
                    first_line_no: self.line_no + 1,
                    ..TailRead::default()
                });
            }
            Err(e) => return Err(e),
        };
        // 用打开后的句柄取元数据：路径在 stat 与 open 之间被替换时也不会读错文件。
        let meta = file.metadata()?;
        let ino = meta.ino();
        let len = meta.len();
        let mut reset = false;
        if self.inode != Some(ino) || len < self.offset {
            reset = self.inode.is_some() || self.offset > 0;
            self.reset(Some(ino));
        }
        let mut fresh = Vec::new();
        if len > self.offset {
            file.seek(SeekFrom::Start(self.offset))?;
            // 只读到 stat 时的长度：之后追加的留给下一次，避免与写入者赛跑读到一半的块。
            file.take(len - self.offset).read_to_end(&mut fresh)?;
            self.offset += fresh.len() as u64;
        }
        let first_line_no = self.line_no + 1;
        if fresh.is_empty() {
            return Ok(TailRead {
                reset,
                bytes: Vec::new(),
                first_line_no,
            });
        }
        let complete_end = match fresh.iter().rposition(|&b| b == b'\n') {
            Some(i) => i + 1,
            None => {
                self.partial.extend_from_slice(&fresh);
                return Ok(TailRead {
                    reset,
                    bytes: Vec::new(),
                    first_line_no,
                });
            }
        };
        let mut bytes = std::mem::take(&mut self.partial);
        bytes.extend_from_slice(&fresh[..complete_end]);
        self.partial.extend_from_slice(&fresh[complete_end..]);
        let n = memchr_count(&bytes);
        self.line_no = self
            .line_no
            .saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
        Ok(TailRead {
            reset,
            bytes,
            first_line_no,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_strip_cr_and_count() {
        let r = TailRead {
            reset: false,
            bytes: b"a\r\nb\n\nc\n".to_vec(),
            first_line_no: 7,
        };
        let got: Vec<_> = r.lines().collect();
        assert_eq!(
            got,
            vec![
                (7, &b"a"[..]),
                (8, &b"b"[..]),
                (9, &b""[..]),
                (10, &b"c"[..])
            ]
        );
        assert_eq!(r.line_count(), 4);
        let empty = TailRead::default();
        assert_eq!(empty.lines().count(), 0);
    }
}
