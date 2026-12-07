//! 实体引用的几种形态：`[entityName=… id=… zone=… zonePos=… cardId=… player=…]`、纯数字、
//! `GameEntity`、玩家名。按名字解析实体是 T2-05 的事，这里只切字段。

use hs_model::EntityId;

use crate::num::uint;
use crate::text::FastSplit;

/// 日志里的实体引用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityRef<'a> {
    /// 纯数字 id。
    Id(EntityId),
    /// 字面量 `GameEntity`。
    GameEntity,
    /// 方括号形态。
    Bracket(BracketEntity<'a>),
    /// 其余原文（玩家名等；也包括切不开的方括号原文，同旧版 `isEntity` 失败时按名字处理）。
    Name(&'a str),
}

/// `[entityName=<name> id=<id> zone=<zone> zonePos=<pos> cardId=<cardId> player=<player>]`。
///
/// 名字里可能含空格与方括号（如 `UNKNOWN ENTITY [cardType=INVALID]`），所以各字段从右往左切。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BracketEntity<'a> {
    /// `entityName=`（本地化卡名，可能为空或含空格）。
    pub name: &'a str,
    /// `id=`
    pub id: EntityId,
    /// `zone=` 原文（`PLAY` / `HAND` …）。
    pub zone: &'a str,
    /// `zonePos=`
    pub zone_pos: u32,
    /// `cardId=`（可能为空）。
    pub card_id: &'a str,
    /// `player=`
    pub player: u32,
}

const BRACKET_HEAD: &str = "[entityName=";

/// 恰好一个方括号实体（整串）。
fn parse_bracket(s: &str) -> Option<BracketEntity<'_>> {
    let inner = s.strip_prefix(BRACKET_HEAD)?.strip_suffix(']')?;
    let (rest, player) = inner.frsplit(" player=")?;
    let (rest, card_id) = rest.frsplit(" cardId=")?;
    let (rest, zone_pos) = rest.frsplit(" zonePos=")?;
    let (rest, zone) = rest.frsplit(" zone=")?;
    let (name, id) = rest.frsplit(" id=")?;
    Some(BracketEntity {
        name,
        id: EntityId(uint(id)?),
        zone,
        zone_pos: uint(zone_pos)?,
        card_id,
        player: uint(player)?,
    })
}

/// 解析一个实体引用（整串）。
pub(crate) fn parse_entity_ref(s: &str) -> EntityRef<'_> {
    if s.starts_with('[') {
        return match parse_bracket(s) {
            Some(b) => EntityRef::Bracket(b),
            None => EntityRef::Name(s),
        };
    }
    if let Some(id) = uint(s) {
        return EntityRef::Id(EntityId(id));
    }
    if s == "GameEntity" {
        return EntityRef::GameEntity;
    }
    EntityRef::Name(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms() {
        assert_eq!(parse_entity_ref("35"), EntityRef::Id(EntityId(35)));
        assert_eq!(parse_entity_ref("GameEntity"), EntityRef::GameEntity);
        assert_eq!(
            parse_entity_ref("UNKNOWN HUMAN PLAYER"),
            EntityRef::Name("UNKNOWN HUMAN PLAYER")
        );
        let EntityRef::Bracket(b) = parse_entity_ref(
            "[entityName=UNKNOWN ENTITY [cardType=INVALID] id=35 zone=DECK zonePos=0 cardId= player=1]",
        ) else {
            panic!("应为方括号实体");
        };
        assert_eq!(b.name, "UNKNOWN ENTITY [cardType=INVALID]");
        assert_eq!(
            (b.id, b.zone, b.zone_pos, b.card_id, b.player),
            (EntityId(35), "DECK", 0, "", 1)
        );
        let EntityRef::Bracket(b) = parse_entity_ref(
            "[entityName=雷诺的手枪 id=169 zone=PLAY zonePos=0 cardId=WW_0700p player=2]",
        ) else {
            panic!("应为方括号实体");
        };
        assert_eq!((b.name, b.card_id, b.player), ("雷诺的手枪", "WW_0700p", 2));
        // 切不开的方括号按名字处理
        assert_eq!(
            parse_entity_ref("[entityName=x id=y]"),
            EntityRef::Name("[entityName=x id=y]")
        );
    }
}
