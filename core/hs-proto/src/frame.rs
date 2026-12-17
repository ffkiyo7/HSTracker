//! 热快照帧：`SnapshotBuilder`（按面板 generation 递增封装）与 `FrameView`（安全解析帧头）。
//!
//! 帧布局（blueprint §3.4）：
//! `[magic u32 = "HSNP", schema_hash u64, version u64, panel_count u16,
//!   (panel_id u16, generation u64, offset u32, len u32) × N, payload_0 .. payload_{N-1}]`；
//! offset 从帧首算起。Rust 每帧都按 id 升序写出全部面板，载荷紧接目录依次排列（规范布局，
//! Swift `encodeSnapshotFrame` 逐字节复现）。

use crate::codec::{Encode, ProtoError, Reader, Writer};
use crate::generated::{PANEL_COUNT, PanelId, SCHEMA_HASH, SnapshotPanels};

/// 帧魔数（字节 `"HSNP"`）。
pub const SNAPSHOT_MAGIC: u32 = u32::from_le_bytes(*b"HSNP");
/// 帧头定长部分。
pub const HEADER_SIZE: usize = 4 + 8 + 8 + 2;
/// 目录项大小。
pub const ENTRY_SIZE: usize = 2 + 8 + 4 + 4;

/// 按面板发布快照：面板字节没变就沿用旧 `generation`（不变量 3），任一面板变了帧 `version` 才 `+1`。
#[derive(Debug, Clone, Default)]
pub struct SnapshotBuilder {
    version: u64,
    /// 每个面板（按 [`PanelId::ALL`] 下标）上一帧的 generation 与载荷字节。
    last: Vec<(u64, Vec<u8>)>,
    frame: Vec<u8>,
}

impl SnapshotBuilder {
    /// 还没发布过任何帧。
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前帧版本（没发布过为 0）。
    pub fn version(&self) -> u64 {
        self.version
    }

    /// 某面板当前 generation（没发布过为 0）。
    pub fn generation(&self, id: PanelId) -> u64 {
        self.last.get(id.index()).map_or(0, |(g, _)| *g)
    }

    /// 上一次发布的帧字节。
    pub fn frame(&self) -> &[u8] {
        &self.frame
    }

    /// 发布一帧，返回帧字节。内容全无变化时返回与上一帧完全相同的字节，`version` 不动。
    pub fn publish(&mut self, panels: &SnapshotPanels) -> &[u8] {
        let first = self.last.is_empty();
        let mut changed = first;
        let mut next = Vec::with_capacity(PANEL_COUNT);
        for id in PanelId::ALL {
            let mut w = Writer::new();
            panels.encode_panel(id, &mut w);
            let bytes = w.into_bytes();
            let generation = match self.last.get(id.index()) {
                Some((g, old)) if *old == bytes => *g,
                Some((g, _)) => {
                    changed = true;
                    g + 1
                }
                None => 1,
            };
            next.push((generation, bytes));
        }
        if !changed {
            return &self.frame;
        }
        self.version += 1;
        self.last = next;
        self.frame = encode_frame(self.version, &self.last);
        &self.frame
    }
}

fn encode_frame(version: u64, panels: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let mut w = Writer::new();
    SNAPSHOT_MAGIC.encode(&mut w);
    SCHEMA_HASH.encode(&mut w);
    version.encode(&mut w);
    u16::try_from(panels.len())
        .expect("面板数超过 u16")
        .encode(&mut w);
    let dir = w.len();
    w.put_raw(&vec![0; panels.len() * ENTRY_SIZE]);
    for (i, (id, (generation, bytes))) in PanelId::ALL.iter().zip(panels).enumerate() {
        let offset = u32::try_from(w.len()).expect("快照超过 4 GiB");
        let len = u32::try_from(bytes.len()).expect("面板超过 4 GiB");
        w.put_raw(bytes);
        let mut e = Writer::new();
        id.to_u16().encode(&mut e);
        generation.encode(&mut e);
        offset.encode(&mut e);
        len.encode(&mut e);
        w.patch(dir + i * ENTRY_SIZE, e.as_bytes());
    }
    w.into_bytes()
}

/// 帧头目录的一项（已校验切片在缓冲区内）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelEntry {
    /// 面板。
    pub id: PanelId,
    /// generation。
    pub generation: u64,
    /// 载荷起点（从帧首算）。
    pub offset: usize,
    /// 载荷长度。
    pub len: usize,
}

/// 已校验帧头的只读视图：magic、`schema_hash`、每个面板切片都在缓冲区内、面板 id 已知且不重复。
#[derive(Debug, Clone)]
pub struct FrameView<'a> {
    bytes: &'a [u8],
    /// 帧版本。
    pub version: u64,
    /// 目录。
    pub entries: Vec<PanelEntry>,
}

impl<'a> FrameView<'a> {
    /// 解析并校验帧头（不解码载荷）。
    pub fn parse(bytes: &'a [u8]) -> Result<Self, ProtoError> {
        let mut r = Reader::new(bytes);
        let magic = r.u32()?;
        if magic != SNAPSHOT_MAGIC {
            return Err(ProtoError::BadMagic(magic));
        }
        let hash = r.u64()?;
        if hash != SCHEMA_HASH {
            return Err(ProtoError::SchemaMismatch {
                expected: SCHEMA_HASH,
                found: hash,
            });
        }
        let version = r.u64()?;
        let count = usize::from(r.u16()?);
        if count > r.remaining() / ENTRY_SIZE {
            return Err(ProtoError::Truncated {
                need: count * ENTRY_SIZE,
                have: r.remaining(),
            });
        }
        let payload_start = HEADER_SIZE + count * ENTRY_SIZE;
        let mut seen = [false; PANEL_COUNT];
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let raw = r.u16()?;
            let generation = r.u64()?;
            let offset = r.u32()? as usize;
            let len = r.u32()? as usize;
            let id = PanelId::from_u16(raw).ok_or(ProtoError::UnknownPanel(raw))?;
            if std::mem::replace(&mut seen[id.index()], true) {
                return Err(ProtoError::DuplicatePanel(raw));
            }
            if offset < payload_start || offset.checked_add(len).is_none_or(|e| e > bytes.len()) {
                return Err(ProtoError::PanelOutOfBounds { panel_id: raw });
            }
            entries.push(PanelEntry {
                id,
                generation,
                offset,
                len,
            });
        }
        Ok(Self {
            bytes,
            version,
            entries,
        })
    }

    /// 面板载荷切片。
    pub fn payload(&self, e: &PanelEntry) -> &'a [u8] {
        &self.bytes[e.offset..e.offset + e.len]
    }

    /// 把 generation 与 `seen` 不同的面板解码进 `panels`，并更新 `seen`（按 [`PanelId::index`]）。
    /// 返回本次解码的面板。任一面板失败时 `panels` / `seen` 都不改。
    pub fn apply_changed(
        &self,
        panels: &mut SnapshotPanels,
        seen: &mut [u64; PANEL_COUNT],
    ) -> Result<Vec<PanelId>, ProtoError> {
        let mut next = panels.clone();
        let mut next_seen = *seen;
        let mut changed = Vec::new();
        for e in &self.entries {
            if seen[e.id.index()] == e.generation {
                continue;
            }
            let mut r = Reader::new(self.payload(e));
            next.decode_panel(e.id, &mut r)?;
            r.finish()?;
            next_seen[e.id.index()] = e.generation;
            changed.push(e.id);
        }
        *panels = next;
        *seen = next_seen;
        Ok(changed)
    }

    /// 解码全部面板。
    pub fn decode_all(&self) -> Result<SnapshotPanels, ProtoError> {
        let mut panels = SnapshotPanels::default();
        self.apply_changed(&mut panels, &mut [0; PANEL_COUNT])?;
        Ok(panels)
    }
}
