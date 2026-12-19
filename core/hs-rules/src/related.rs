//! 关联卡：旧版 `Game.getRelatedCards` 的三个调用点（`golden-oracle-exporter.md` §4.4 `related_cards`）。
//!
//! - 我方手牌实体（`Game.swift:5449`，按拼装卡的效果半张取卡）；
//! - 双方奥秘区里的任务实体（`player.objectives`，`Game.swift:5498` / `5548`）；
//! - 记牌器卡条行（`TrackerCardHoverHandler.swift:111`，同一 `(side, card, effect)` 只算一次）。
//!
//! T3-02 只接 L1 静态卡池（`CardDefs.bin` 里烘焙的 `rules/static_pools.toml`）：源卡不在 L1 表里的
//! 一律不产出条目，留给 T3-05（L2 谓词）与 T3-06（L3 Hook、实体存的卡）。
//! L1 卡的 `shouldShowForOpponent` 全部恒为 `false`（95 张逐个核过 Swift 源码），所以 L1 对
//! `opponent_tracker.related_cards`（「对手可能持有」）没有贡献，本模块也不产出那一项。

use hs_carddb::{CardIdx, CardSet, CardType, DbfId, PoolLookup};
use hs_model::{CardRow, Entity, EntityCardRef, ExtraInfo, GameTag, Side};

use crate::pool_stats::PoolStats;

/// 条目从哪个调用点来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelatedSource {
    /// 我方手牌（Oracle `source = "hand"`）。
    Hand,
    /// 奥秘区里的任务（Oracle `source = "objective"`）。
    Objective,
    /// 记牌器卡条行（Oracle `by_tracker_row`）。
    TrackerRow,
}

/// 一条关联卡结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedEntry {
    /// 哪一方。
    pub side: Side,
    /// 调用点。
    pub source: RelatedSource,
    /// 实体 id（只有手牌 / 任务有）。
    pub entity_id: Option<u32>,
    /// 实体或卡条行自己的卡。
    pub card: EntityCardRef,
    /// 查关联卡用的卡（拼装卡取效果半张，其余同 [`RelatedEntry::card`]）。
    pub effect_card: EntityCardRef,
    /// 取到的关联卡，保持旧版顺序、可重复；取不到的槽位（旧版 `nil`）不在里面。
    pub related: Vec<CardIdx>,
    /// 池统计；只有 Outfinder 统计卡才有，L1 恒为 `None`（见 [`crate::pool_stats`]）。
    pub pool_stats: Option<PoolStats>,
}

/// 三个调用点的全部结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelatedCards {
    /// 手牌与任务实体，按实体 id 升序。
    pub by_entity: Vec<RelatedEntry>,
    /// 记牌器卡条行，按传入顺序（去重后）；规范排序由投影层按 Oracle 的卡 id 写法做。
    pub by_tracker_row: Vec<RelatedEntry>,
}

/// 卡库里的规范下标（同 id 多张时取 `cardsById` 那张）：静态卡池按它存。
fn canonical(card: &EntityCardRef) -> Option<CardIdx> {
    let db = hs_carddb::db();
    match card {
        EntityCardRef::Known(idx) => db.by_card_id(db.card(*idx).card_id().as_str()),
        EntityCardRef::RawUnknown(id) => db.by_card_id(id),
        EntityCardRef::None | EntityCardRef::Fake(_) => None,
    }
}

/// 去重用的键：卡库里的牌换成规范下标（卡 id 相同即相同），其余原样。
fn id_key(card: &EntityCardRef) -> EntityCardRef {
    match card {
        EntityCardRef::Known(_) => {
            canonical(card).map_or_else(|| card.clone(), EntityCardRef::Known)
        }
        _ => card.clone(),
    }
}

/// 旧版 `Cards.by(cardId:)` 取不到的牌：英雄技能，以及英雄皮肤系列的英雄。
pub(crate) fn hidden_from_by_card_id(idx: CardIdx) -> bool {
    let c = hs_carddb::db().card(idx);
    match c.card_type() {
        CardType::HeroPower => true,
        CardType::Hero => c.set() == Some(CardSet::HeroSkins),
        _ => false,
    }
}

/// L1 静态卡池：这张卡注册了就返回取到的关联卡（可能为空：所有槽位都取不到），没注册返回 `None`。
///
/// 旧版 `getRelatedCards` 只在列表长度为 0 时才落到实体存的卡上；L1 列表烘焙时已保证非空，
/// 所以注册了的 L1 卡一定出条目，哪怕一张都取不到。
pub fn static_related(card: &EntityCardRef) -> Option<Vec<CardIdx>> {
    let pool = hs_carddb::db().static_pool(canonical(card)?)?;
    let by = pool.lookup() == PoolLookup::By;
    Some(
        pool.targets()
            .filter(|&t| !(by && hidden_from_by_card_id(t)))
            .collect(),
    )
}

/// 按 `dbfId` 取卡（旧版 `Cards.by(dbfId:collectible: false)`：文档顺序第一张）。
fn by_dbf(dbf: i64) -> Option<EntityCardRef> {
    let dbf = u32::try_from(dbf).ok()?;
    hs_carddb::db()
        .by_dbf_id(DbfId(dbf))
        .map(EntityCardRef::Known)
}

/// 手牌实体的效果卡（旧版 `RelatedCardsManager.getEffectCardId`）：`CRAFTABLE_SECOND_HALF_DBID > 1`
/// 时取那张卡，取不到或没有就是实体自己的卡。
fn entity_effect_card(e: &Entity) -> EntityCardRef {
    let dbf = e.tag(GameTag::CraftableSecondHalfDbid);
    if dbf <= 1 {
        return e.card.clone();
    }
    by_dbf(dbf).unwrap_or_else(|| e.card.clone())
}

/// 卡条行的效果卡（旧版 `AssembledHalves.effectCardId`）：后半 `dbfId > 0` 时取那张卡。
fn row_effect_card(r: &CardRow) -> EntityCardRef {
    match r.extra_info {
        ExtraInfo::Assembled {
            second_half_dbf_id, ..
        } if second_half_dbf_id.0 > 0 => {
            by_dbf(i64::from(second_half_dbf_id.0)).unwrap_or_else(|| r.card.clone())
        }
        _ => r.card.clone(),
    }
}

/// 三个调用点一起算。
///
/// - `player_hand`：我方手牌实体（旧版 `player.hand`）；
/// - `objectives`：双方奥秘区里带 `OBJECTIVE` 的实体（旧版 `player.objectives`）；
/// - `tracker_rows`：我方再对手，各自 `cards` + 分区 `deck` / `hand` / `played` 的卡条行，按旧版拼接顺序。
pub fn related_cards<'a>(
    player_hand: impl IntoIterator<Item = &'a Entity>,
    objectives: impl IntoIterator<Item = (Side, &'a Entity)>,
    tracker_rows: impl IntoIterator<Item = (Side, &'a CardRow)>,
) -> RelatedCards {
    let mut out = RelatedCards::default();
    let entity_entry = |side, source, e: &Entity, effect: EntityCardRef| {
        static_related(&effect).map(|related| RelatedEntry {
            side,
            source,
            entity_id: Some(e.id),
            card: e.card.clone(),
            effect_card: effect,
            related,
            pool_stats: None,
        })
    };
    for e in player_hand {
        out.by_entity.extend(entity_entry(
            Side::Player,
            RelatedSource::Hand,
            e,
            entity_effect_card(e),
        ));
    }
    for (side, e) in objectives {
        out.by_entity.extend(entity_entry(
            side,
            RelatedSource::Objective,
            e,
            e.card.clone(),
        ));
    }
    out.by_entity.sort_by_key(|e| e.entity_id);

    // 旧版按 `(side, 卡 id 字符串, 效果卡 id 字符串)` 去重：同 id 的多张卡库条目算同一张
    let mut seen: Vec<(Side, EntityCardRef, EntityCardRef)> = Vec::new();
    for (side, row) in tracker_rows {
        let effect = row_effect_card(row);
        let key = (side, id_key(&row.card), id_key(&effect));
        if seen.contains(&key) {
            continue;
        }
        let related = static_related(&effect);
        seen.push(key);
        if let Some(related) = related {
            out.by_tracker_row.push(RelatedEntry {
                side,
                source: RelatedSource::TrackerRow,
                entity_id: None,
                card: row.card.clone(),
                effect_card: effect,
                related,
                pool_stats: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_carddb::cards;
    use hs_model::Zone;

    fn card(id: &str) -> EntityCardRef {
        EntityCardRef::from_log(id)
    }

    fn ids(v: &[CardIdx]) -> Vec<&'static str> {
        let db = hs_carddb::db();
        v.iter().map(|&i| db.card(i).card_id().as_str()).collect()
    }

    fn entity(id: u32, card_id: &str) -> Entity {
        let mut e = Entity::new(id);
        e.card = card(card_id);
        e.set_tag(GameTag::Zone, i64::from(Zone::Hand.to_u32()));
        e
    }

    #[test]
    fn static_lookup_keeps_order_and_duplicates() {
        // 灵质泥浆 1 张、恐魂 3 张（顺序照旧版）、加兹鲁维的 9 张审判。
        assert_eq!(
            ids(&static_related(&card("CAP_805")).unwrap()),
            ["CAP_805t"]
        );
        assert_eq!(
            ids(&static_related(&card("EDR_840")).unwrap()),
            ["EDR_840t1", "EDR_840t", "EDR_840t2"]
        );
        assert_eq!(
            ids(&static_related(&card("TLC_237")).unwrap()),
            ["TLC_237t"; 4]
        );
        assert_eq!(static_related(&card("CAP_405")).unwrap().len(), 9);
        // 不是 L1 卡 / 未知 / 占位牌：不出条目
        assert_eq!(static_related(&EntityCardRef::from(cards::CS2_231)), None);
        assert_eq!(static_related(&EntityCardRef::None), None);
        assert_eq!(static_related(&card("NO_SUCH_CARD_X")), None);
    }

    #[test]
    fn by_lookup_hides_hero_powers() {
        assert!(!hidden_from_by_card_id(cards::CS2_231));
        let hp = hs_carddb::db()
            .iter()
            .find(|c| c.card_type() == CardType::HeroPower)
            .expect("卡库里有英雄技能");
        assert!(hidden_from_by_card_id(hp.idx()));
    }

    #[test]
    fn three_call_sites() {
        let hand = [
            entity(30, "CAP_805"),
            entity(12, "CS2_231"),
            entity(20, "EDR_840"),
        ];
        let mut objective = entity(5, "BE_726");
        objective.set_tag(GameTag::Zone, i64::from(Zone::Secret.to_u32()));
        let rows = [
            CardRow::new(card("CAP_107")),
            CardRow::new(card("CAP_107")),
            CardRow::new(card("CS2_231")),
        ];
        let out = related_cards(
            hand.iter(),
            [(Side::Opponent, &objective)],
            [
                (Side::Player, &rows[0]),
                (Side::Player, &rows[1]),
                (Side::Opponent, &rows[0]),
                (Side::Player, &rows[2]),
            ],
        );
        let by_entity: Vec<_> = out
            .by_entity
            .iter()
            .map(|e| (e.entity_id, e.side, e.source))
            .collect();
        assert_eq!(
            by_entity,
            [
                (Some(5), Side::Opponent, RelatedSource::Objective),
                (Some(20), Side::Player, RelatedSource::Hand),
                (Some(30), Side::Player, RelatedSource::Hand),
            ]
        );
        assert_eq!(ids(&out.by_entity[0].related).len(), 4);
        // 同一 (side, card, effect) 只算一次；不同方各算一次；非 L1 不出条目
        let rows: Vec<_> = out
            .by_tracker_row
            .iter()
            .map(|e| (e.side, ids(&e.related)))
            .collect();
        assert_eq!(
            rows,
            [
                (Side::Player, vec!["CAP_107t"]),
                (Side::Opponent, vec!["CAP_107t"])
            ]
        );
        assert!(out.by_entity.iter().all(|e| e.pool_stats.is_none()));
    }

    #[test]
    fn assembled_effect_half_decides() {
        let db = hs_carddb::db();
        let effect = db.card(db.by_card_id("CAP_805").unwrap()).dbf_id();
        // 手牌：CRAFTABLE_SECOND_HALF_DBID > 1 取效果半张
        let mut e = entity(7, "CS2_231");
        e.set_tag(GameTag::CraftableSecondHalfDbid, i64::from(effect.0));
        let out = related_cards([&e], [], []);
        assert_eq!(out.by_entity.len(), 1);
        assert_eq!(out.by_entity[0].card, EntityCardRef::from(cards::CS2_231));
        assert_eq!(ids(&out.by_entity[0].related), ["CAP_805t"]);
        // 值 1 是「还在挑」，不是卡
        e.set_tag(GameTag::CraftableSecondHalfDbid, 1);
        assert!(related_cards([&e], [], []).by_entity.is_empty());
        // 卡条行：后半 dbfId > 0 取那张
        let mut row = CardRow::new(EntityCardRef::from(cards::CS2_231));
        row.extra_info = ExtraInfo::Assembled {
            first_half_dbf_id: DbfId(0),
            second_half_dbf_id: effect,
        };
        let out = related_cards([], [], [(Side::Player, &row)]);
        assert_eq!(ids(&out.by_tracker_row[0].related), ["CAP_805t"]);
    }
}
