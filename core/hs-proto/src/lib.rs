//! 跨语言二进制协议（T2-08，blueprint §3.4）。
//!
//! - [`wire`]：由 `proto/schema.def` 经 `xtask gen-proto` 生成的类型与编解码（`src/generated.rs`，入库）；
//!   Swift 侧同源生成 `app/Sources/Generated/Proto.swift`，两端 [`SCHEMA_HASH`] 相同；
//! - [`codec`]：小端写入器、带边界的读取器、基础类型编解码与 [`ProtoError`]；
//! - [`frame`]：热快照帧 [`SnapshotBuilder`]（面板内容不变 generation 不涨）与 [`FrameView`]；
//! - `convert`：`hs-model` 视图 → 协议类型；[`card_info`]：冷查询 `hs_card_info` 的数据。
//!
//! 零 `serde` / JSON、`#![forbid(unsafe_code)]`；只依赖 `hs-model` + `hs-carddb`。

#![forbid(unsafe_code)]

pub mod codec;
mod convert;
pub mod frame;
#[rustfmt::skip]
#[allow(missing_docs, clippy::all)]
#[path = "generated.rs"]
mod generated;

/// 生成的协议类型。
pub mod wire {
    pub use crate::generated::*;
}

pub use codec::{Decode, Encode, ProtoError, Reader, Writer};
pub use frame::{FrameView, PanelEntry, SnapshotBuilder};
pub use generated::{PANEL_COUNT, PanelId, SCHEMA_HASH, SnapshotPanels};

use hs_carddb::CardIdx;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-proto";

/// 卡牌静态信息（冷查询 `hs_card_info(card_idx)`）；下标越界为 `None`。
pub fn card_info(idx: CardIdx) -> Option<wire::CardInfo> {
    let c = hs_carddb::db().get(idx)?;
    Some(wire::CardInfo {
        card_idx: idx.0,
        dbf_id: c.dbf_id().0,
        card_id: c.card_id().as_str().to_owned(),
        name_zh: c.name_zh().to_owned(),
        name_en: c.name_en().to_owned(),
        cost: c.cost(),
        attack: c.attack(),
        health: c.health(),
        card_class: c.class().to_u32(),
        card_type: c.card_type().to_u32(),
        rarity: c.rarity().to_u32(),
        card_set: c.set().and_then(|s| s.db_id()),
        collectible: c.collectible(),
        mechanics: c.mechanics().map(|m| m.to_u32()).collect(),
    })
}

/// 冷查询分发（阶段 2 只有卡牌查询）。
pub fn handle_cold_request(req: &wire::ColdRequest) -> wire::ColdResponse {
    let db = hs_carddb::db();
    let idx = match req {
        wire::ColdRequest::CardInfo { card_idx } => Some(CardIdx(*card_idx)),
        wire::ColdRequest::CardByCardId { card_id } => db.by_card_id(card_id),
        wire::ColdRequest::CardByDbfId { dbf_id } => db.by_dbf_id(hs_carddb::DbfId(*dbf_id)),
    };
    match idx.and_then(card_info) {
        Some(info) => wire::ColdResponse::Card { info },
        None => wire::ColdResponse::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_carddb::cards;

    #[test]
    fn smoke() {
        assert_eq!(CRATE_NAME, "hs-proto");
        assert_ne!(SCHEMA_HASH, 0);
        assert_eq!(PanelId::ALL.len(), PANEL_COUNT);
        assert!(PanelId::ALL.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn cold_card_queries() {
        let by_idx = handle_cold_request(&wire::ColdRequest::CardInfo {
            card_idx: cards::CS2_231.0,
        });
        let wire::ColdResponse::Card { info } = &by_idx else {
            panic!("{by_idx:?}")
        };
        assert_eq!(info.card_id, "CS2_231");
        assert!(!info.name_zh.is_empty());
        let by_id = handle_cold_request(&wire::ColdRequest::CardByCardId {
            card_id: "CS2_231".into(),
        });
        assert_eq!(by_id, by_idx);
        let by_dbf = handle_cold_request(&wire::ColdRequest::CardByDbfId {
            dbf_id: info.dbf_id,
        });
        assert_eq!(by_dbf, by_idx);
        assert_eq!(
            handle_cold_request(&wire::ColdRequest::CardInfo { card_idx: u32::MAX }),
            wire::ColdResponse::NotFound
        );
    }
}
