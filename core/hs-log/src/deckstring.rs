//! deckstring 解码（base64 + varint，含 sideboard 段），对照 `HSTracker/Importers/DeckSerializer.swift`。
//!
//! 输出是 `DbfId` 列表，由调用方借 `hs-carddb` 换成 `card_id`。旧版对截断输入会用默认值硬读下去；
//! 这里对合法 deckstring 给出相同结果，对截断或多余字节直接报错。

use hs_model::DbfId;

/// 解码结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckList {
    /// 格式（`FormatType` rawValue：1 狂野、2 标准、3 经典、4 幻变……）。
    pub format: u32,
    /// 英雄 dbfId（通常 1 个）。
    pub heroes: Vec<DbfId>,
    /// 主卡表：`(dbfId, 张数)`，按编码顺序（单张段、双张段、n 张段）。
    pub cards: Vec<(DbfId, u32)>,
    /// sideboard：`(所属卡 dbfId, dbfId, 张数)`，按编码顺序。
    pub sideboards: Vec<SideboardCard>,
}

/// sideboard 里的一张卡。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideboardCard {
    /// 所属（拥有 sideboard 的）卡。
    pub owner: DbfId,
    /// 卡。
    pub card: DbfId,
    /// 张数。
    pub count: u32,
}

/// 解码错误。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckError {
    /// 不是合法 base64。
    Base64,
    /// 首字节不是 0 保留字节。
    Header,
    /// 版本不是 1。
    Version(u64),
    /// 数据在某段中途结束。
    Truncated,
    /// varint 超过 64 位，或数值超出 `u32`。
    Overflow,
    /// 解完全部段后还有多余字节。
    TrailingBytes,
}

impl std::fmt::Display for DeckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Base64 => f.write_str("deckstring 不是合法 base64"),
            Self::Header => f.write_str("deckstring 首字节不是 0"),
            Self::Version(v) => write!(f, "deckstring 版本 {v} 不是 1"),
            Self::Truncated => f.write_str("deckstring 数据不完整"),
            Self::Overflow => f.write_str("deckstring 数值溢出"),
            Self::TrailingBytes => f.write_str("deckstring 末尾有多余字节"),
        }
    }
}

impl std::error::Error for DeckError {}

fn b64_value(c: u8) -> Option<u32> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    } as u32)
}

/// 标准 base64（`+` `/`），末尾 `=` 补齐可有可无。
fn base64_decode(s: &str) -> Result<Vec<u8>, DeckError> {
    let s = s.trim().as_bytes();
    let body = match s.iter().position(|&c| c == b'=') {
        Some(i) => {
            let pad = &s[i..];
            if pad.len() > 2 || pad.iter().any(|&c| c != b'=') || !s.len().is_multiple_of(4) {
                return Err(DeckError::Base64);
            }
            &s[..i]
        }
        None => s,
    };
    if body.len() % 4 == 1 {
        return Err(DeckError::Base64);
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= b64_value(c).ok_or(DeckError::Base64)? << (18 - 6 * i);
        }
        let bytes = acc.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    Ok(out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn varint(&mut self) -> Result<u64, DeckError> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let &b = self.bytes.get(self.pos).ok_or(DeckError::Truncated)?;
            self.pos += 1;
            let part = u64::from(b & 0x7f);
            if shift == 63 && part > 1 {
                return Err(DeckError::Overflow);
            }
            v |= part << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(DeckError::Overflow)
    }

    fn u32(&mut self) -> Result<u32, DeckError> {
        u32::try_from(self.varint()?).map_err(|_| DeckError::Overflow)
    }

    fn dbf(&mut self) -> Result<DbfId, DeckError> {
        self.u32().map(DbfId)
    }
}

/// 解码 deckstring。
pub fn decode(deck_string: &str) -> Result<DeckList, DeckError> {
    let bytes = base64_decode(deck_string)?;
    let mut r = Reader {
        bytes: &bytes,
        pos: 0,
    };
    if r.bytes.first() != Some(&0) {
        return Err(DeckError::Header);
    }
    r.pos = 1;
    let version = r.varint()?;
    if version != 1 {
        return Err(DeckError::Version(version));
    }
    let format = r.u32()?;
    let hero_count = r.u32()?;
    let mut heroes = Vec::new();
    for _ in 0..hero_count {
        heroes.push(r.dbf()?);
    }
    let mut cards = Vec::new();
    for count in [1, 2] {
        let n = r.u32()?;
        for _ in 0..n {
            cards.push((r.dbf()?, count));
        }
    }
    let n = r.u32()?;
    for _ in 0..n {
        let card = r.dbf()?;
        cards.push((card, r.u32()?));
    }
    let mut sideboards = Vec::new();
    // 旧格式没有 sideboard 标志字节；有则 >0 表示带 sideboard。
    if r.pos < r.bytes.len() && r.varint()? > 0 {
        for count in [1, 2] {
            let n = r.u32()?;
            for _ in 0..n {
                let card = r.dbf()?;
                let owner = r.dbf()?;
                sideboards.push(SideboardCard { owner, card, count });
            }
        }
        let n = r.u32()?;
        for _ in 0..n {
            let card = r.dbf()?;
            let count = r.u32()?;
            let owner = r.dbf()?;
            sideboards.push(SideboardCard { owner, card, count });
        }
    }
    if r.pos != r.bytes.len() {
        return Err(DeckError::TrailingBytes);
    }
    Ok(DeckList {
        format,
        heroes,
        cards,
        sideboards,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 手工编码：用于构造测试输入（含 sideboard）。
    fn encode(list: &DeckList) -> String {
        fn var(out: &mut Vec<u8>, mut v: u64) {
            loop {
                let b = (v & 0x7f) as u8;
                v >>= 7;
                if v == 0 {
                    out.push(b);
                    break;
                }
                out.push(b | 0x80);
            }
        }
        let mut out = vec![0u8];
        var(&mut out, 1);
        var(&mut out, u64::from(list.format));
        var(&mut out, list.heroes.len() as u64);
        for h in &list.heroes {
            var(&mut out, u64::from(h.0));
        }
        for c in [1, 2] {
            let part: Vec<_> = list.cards.iter().filter(|x| x.1 == c).collect();
            var(&mut out, part.len() as u64);
            for (d, _) in part {
                var(&mut out, u64::from(d.0));
            }
        }
        let multi: Vec<_> = list.cards.iter().filter(|x| x.1 > 2).collect();
        var(&mut out, multi.len() as u64);
        for (d, n) in multi {
            var(&mut out, u64::from(d.0));
            var(&mut out, u64::from(*n));
        }
        var(&mut out, u64::from(!list.sideboards.is_empty()));
        if !list.sideboards.is_empty() {
            for c in [1, 2] {
                let part: Vec<_> = list.sideboards.iter().filter(|x| x.count == c).collect();
                var(&mut out, part.len() as u64);
                for s in part {
                    var(&mut out, u64::from(s.card.0));
                    var(&mut out, u64::from(s.owner.0));
                }
            }
            let multi: Vec<_> = list.sideboards.iter().filter(|x| x.count > 2).collect();
            var(&mut out, multi.len() as u64);
            for s in multi {
                var(&mut out, u64::from(s.card.0));
                var(&mut out, u64::from(s.count));
                var(&mut out, u64::from(s.owner.0));
            }
        }
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for chunk in out.chunks(3) {
            let mut b = [0u8; 3];
            b[..chunk.len()].copy_from_slice(chunk);
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    s.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    #[test]
    fn round_trip_with_sideboards() {
        let list = DeckList {
            format: 2,
            heroes: vec![DbfId(274)],
            cards: vec![
                (DbfId(1), 1),
                (DbfId(300), 1),
                (DbfId(70_000), 2),
                (DbfId(5), 3),
            ],
            sideboards: vec![
                SideboardCard {
                    owner: DbfId(90_749),
                    card: DbfId(100),
                    count: 1,
                },
                SideboardCard {
                    owner: DbfId(90_749),
                    card: DbfId(101),
                    count: 2,
                },
            ],
        };
        let s = encode(&list);
        assert_eq!(decode(&s).unwrap(), list);
        // 去掉补齐也认
        assert_eq!(decode(s.trim_end_matches('=')).unwrap(), list);
    }

    #[test]
    fn real_deckstring_without_sideboard_flag() {
        // HearthSim 文档示例（旧格式，无 sideboard 标志字节）。
        let d = decode("AAECAR8GxwPJBLsFmQfZB/gIDI0B2AGoArUDhwSSBe0G6wfbCe0JgQr+DAA=").unwrap();
        assert_eq!(d.format, 2);
        assert_eq!(d.heroes, vec![DbfId(31)]);
        assert_eq!(d.cards.iter().map(|c| c.1).sum::<u32>(), 30);
        assert!(d.sideboards.is_empty());
    }

    #[test]
    fn errors() {
        assert_eq!(decode("!!!!"), Err(DeckError::Base64));
        assert_eq!(decode("AQ=="), Err(DeckError::Header));
        assert_eq!(decode("AAI="), Err(DeckError::Version(2)));
        assert_eq!(decode("AAE="), Err(DeckError::Truncated));
        assert_eq!(decode("A"), Err(DeckError::Base64));
    }
}
