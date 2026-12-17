//! 主列表的牌库 / 手牌 / 已打出分区（`HSTracker/Fork/PlayerCardZones.swift`）。
//!
//! 守恒：对每张牌，`牌库 + 手牌 + |已打出|` 等于已知存在的张数（套牌里的、洗进来的、经过手的礼物，再加上
//! 死在这一方、没有别的行算过的随从）。张数一律按实体实际所在的区域数，不看 `info.created`：游戏会在牌
//! 还在牌库里时就公开它，普通抽牌也常被标成衍生（bug T6）。

use std::collections::{BTreeMap, BTreeSet};

use hs_carddb::CardIdx;
use hs_model::{CardRow, CardZoneGroups, CardZoneStatus, ExtraInfo, Zone};

use super::rows::{RowGroupKey, group_rows, listable, predicted_rows};
use super::zilliax;
use crate::state::{DeckCard, Entity, GameState, Side};

/// 一张牌在牌库区的账。
#[derive(Debug, Default)]
struct DeckTally {
    /// 套牌里写了几张。
    listed: i32,
    /// 离开牌库的张数，不含被洗进来的：只有套牌自己的牌才从套牌里扣（bug T8）。
    own_left: i32,
    /// 牌库里看得见的、套牌自己的牌。
    own_known: BTreeMap<ExtraInfo, i32>,
    /// 牌库里的礼物：洗进来的，或回到牌库的。
    gifts: BTreeMap<ExtraInfo, i32>,
    /// 离开牌库的张数与其中被弃掉的（含洗进来的）。
    left: i32,
    left_discarded: i32,
}

impl DeckTally {
    /// 各行：（礼物, 附加信息）→ 张数。
    fn rows(self) -> BTreeMap<(bool, ExtraInfo), i32> {
        // 套牌还欠几张；看得见的张数只是下限，套牌不完整时才用得上。礼物另算，
        // 否则洗进来的那张会被套牌里还没公开的同名牌吞掉。
        let owed = (self.listed - self.own_left).max(0);
        let known: i32 = self.own_known.values().sum();
        let mut rows: BTreeMap<(bool, ExtraInfo), i32> = BTreeMap::new();
        for (extra, n) in self.own_known {
            rows.insert((false, extra), n);
        }
        if owed > known {
            *rows.entry((false, ExtraInfo::None)).or_default() += owed - known;
        }
        for (extra, n) in self.gifts {
            rows.insert((true, extra), n);
        }
        rows
    }
}

/// 一方的实体按分区规则解读时用到的信息。
struct Zones {
    side: Side,
    id: i64,
    /// 从手牌打出过的。`play` 记随从、法术、武器、地标；奥秘、任务、印记、目标只进法术那一份。
    played_from_hand: BTreeSet<u32>,
    discarded_from_hand: BTreeSet<u32>,
    /// 死在这一方的随从。只看坟场区不够：弃掉、爆掉、发现时没选的随从牌也会进坟场。
    died: BTreeSet<u32>,
}

impl Zones {
    fn new(st: &GameState, side: Side) -> Self {
        let p = st.side(side);
        let ids = |list: &[u32]| list.iter().copied().collect::<BTreeSet<u32>>();
        let mut played_from_hand = ids(&p.cards_played_this_match);
        played_from_hand.extend(&p.spells_played);
        Self {
            side,
            id: p.id,
            played_from_hand,
            discarded_from_hand: ids(&p.discarded_from_hand),
            died: ids(&p.dead_minions),
        }
    }

    /// 这个实体记在哪张牌名下（`zoneCardId`）。
    fn card(e: &Entity) -> Option<CardIdx> {
        listable(&e.card).map(zilliax::base_card)
    }

    fn is_in_hand(&self, e: &Entity) -> bool {
        e.is_in_zone(Zone::Hand) && e.is_controlled_by(self.id)
    }

    /// 在自己牌库里且我们有权知道的牌。
    fn is_known_in_deck(&self, e: &Entity) -> bool {
        e.is_in_zone(Zone::Deck)
            && e.is_controlled_by(self.id)
            && (self.side == Side::Player || !e.info.hidden)
    }

    /// 原本在这一方牌库里、现在不在了（`entitiesThatLeftTheDeck`）。看最初的控制者：被对方拿走的牌
    /// 一样离开了牌库，抢来的随从则从没在里面待过。开局就放在一边的备牌与奇利亚斯模块不算（bug T9）。
    fn has_left_the_deck(&self, e: &Entity) -> bool {
        let owner = e.info.original_controller;
        !e.was_set_aside_at_setup
            && e.info.original_zone == Some(Zone::Deck)
            && !e.is_in_zone(Zone::Deck)
            && (owner == self.id || (owner == 0 && e.is_controlled_by(self.id)))
    }

    /// 礼物：不是套牌里原有的牌（`isFromOutsideTheDeck`）。
    fn is_gift(&self, e: &Entity) -> bool {
        let owner = e.info.original_controller;
        e.was_shuffled_into_deck
            || e.was_set_aside_at_setup
            || e.info.original_zone != Some(Zone::Deck)
            || (owner != 0 && owner != self.id)
    }

    /// 死了，而且还在这一方的坟场里。
    fn is_in_our_graveyard(&self, e: &Entity) -> bool {
        self.died.contains(&e.id)
            && e.is_minion()
            && e.is_in_zone(Zone::Graveyard)
            && e.is_controlled_by(self.id)
    }

    /// 死的时候是哪张牌。只认在场上的变形；在手里或牌库里变过的（注能、腐蚀），打出时就已经是新的那张，
    /// 仍记在原来的行上。没记到进场时是什么（中途才启动记牌器）也一样。
    fn card_at_death(e: &Entity) -> Option<CardIdx> {
        let latest = e.latest_card();
        match &e.card_on_entering_play {
            Some(entered) if latest != entered && *latest != e.card => {
                listable(latest).map(zilliax::base_card)
            }
            _ => None,
        }
        .or_else(|| Self::card(e))
    }

    /// 已打出区里的下场（`zoneStatus(of:)`）。
    fn status(&self, e: &Entity) -> CardZoneStatus {
        if self.is_in_our_graveyard(e) {
            // 变了形才死的，骷髅记在死时那张牌的行上。
            return if Self::card_at_death(e) == Self::card(e) {
                CardZoneStatus::Graveyard
            } else {
                CardZoneStatus::None
            };
        }
        let played = self.played_from_hand.contains(&e.id);
        if !e.is_controlled_by(self.id) && !played {
            return CardZoneStatus::Burned;
        }
        // 没打出就留在 SETASIDE：在手里被变形替换掉了，不算弃牌。
        if e.is_in_zone(Zone::Setaside) && !played {
            return CardZoneStatus::None;
        }
        // 打出过的牌，只有回过手或牌库之后的弃牌标记才算数。
        if e.info.discarded && (!played || e.info.returned) {
            return CardZoneStatus::Burned;
        }
        CardZoneStatus::None
    }

    fn has_been_in_hand(&self, e: &Entity) -> bool {
        (e.info.original_zone == Some(Zone::Hand) && e.info.original_controller == self.id)
            || e.info.returned
            || self.played_from_hand.contains(&e.id)
            || self.discarded_from_hand.contains(&e.id)
    }

    /// 经过手、现在既不在手里也不在牌库里的礼物（`isGiftThatLeftTheHand`）。直接召唤到场上的衍生物不算。
    fn is_gift_that_left_the_hand(&self, e: &Entity) -> bool {
        self.is_gift(e)
            && !e.is_in_zone(Zone::Deck)
            && !self.is_in_hand(e)
            && (!e.is_in_zone(Zone::Setaside) || self.played_from_hand.contains(&e.id))
            && (!e.is_hero() || e.is_playable_hero())
            && !e.is_hero_power()
            && !e.is_enchantment()
            && !e.was_set_aside_at_setup
            && self.has_been_in_hand(e)
    }
}

/// 已打出区的一行：（卡, 礼物, 下场, 附加信息）。
type PlayedKey = (CardIdx, bool, CardZoneStatus, ExtraInfo);

/// 三个分区，未排序、奇利亚斯仍是本体。
pub(super) fn zone_groups(st: &GameState, side: Side, deck_list: &[DeckCard]) -> CardZoneGroups {
    let z = Zones::new(st, side);
    let mut deck: BTreeMap<CardIdx, DeckTally> = BTreeMap::new();
    for c in deck_list {
        if let Some(card) = listable(&c.card) {
            deck.entry(card).or_default().listed += i32::try_from(c.count).unwrap_or(i32::MAX);
        }
    }
    let mut hand: Vec<RowGroupKey> = Vec::new();
    let mut played: BTreeMap<PlayedKey, i32> = BTreeMap::new();

    for e in st.revealed_entities(side) {
        let card = Zones::card(e);
        if let Some(card) = card {
            if z.is_in_hand(e) {
                hand.push(RowGroupKey {
                    created: z.is_gift(e),
                    extra_info: e.extra_info(),
                    ..RowGroupKey::new(card)
                });
            }
            if z.is_known_in_deck(e) {
                let tally = deck.entry(card).or_default();
                let rows = if z.is_gift(e) {
                    &mut tally.gifts
                } else {
                    &mut tally.own_known
                };
                *rows.entry(e.extra_info()).or_default() += 1;
            }
        }
        let left = z.has_left_the_deck(e);
        if left && let Some(card) = card {
            let tally = deck.entry(card).or_default();
            tally.left += 1;
            tally.left_discarded += i32::from(e.info.discarded);
            tally.own_left += i32::from(!e.was_shuffled_into_deck);
        }
        let from_deck = left && !z.is_in_hand(e);
        let gift_played = !left && z.is_gift_that_left_the_hand(e);
        if (from_deck || gift_played)
            && let Some(card) = card
        {
            let key = (card, z.is_gift(e), z.status(e), e.extra_info());
            *played.entry(key).or_default() += 1;
        }
        // 坟场里还没有哪一行算过的随从：直接召唤的衍生物，或变了形才死的。
        if z.is_in_our_graveyard(e)
            && let Some(died_as) = Zones::card_at_death(e)
            && (!(left || gift_played) || Some(died_as) != card)
        {
            let extra = if Some(died_as) == card {
                e.extra_info()
            } else {
                ExtraInfo::None
            };
            let key = (died_as, true, CardZoneStatus::Graveyard, extra);
            *played.entry(key).or_default() += 1;
        }
    }

    let held: BTreeSet<CardIdx> = hand.iter().map(|k| k.card).collect();
    let mut deck_rows = Vec::new();
    for (card, tally) in deck {
        // 旧版的牌库行沿用离开牌库那几张的弃牌标记，照抄；几张里只弃了一部分时旧版取决于字典顺序，
        // 这里只在全被弃掉时才标。
        let was_discarded = st.settings.highlight_discarded
            && tally.left > 0
            && tally.left == tally.left_discarded
            && tally.own_known.is_empty()
            && tally.gifts.is_empty();
        for ((is_created, extra_info), count) in tally.rows() {
            deck_rows.push(CardRow {
                count,
                is_created,
                was_discarded,
                highlight_in_hand: held.contains(&card),
                extra_info,
                ..CardRow::new(card.into())
            });
        }
    }
    let listed: BTreeSet<CardIdx> = deck_rows.iter().filter_map(|r| r.card.known()).collect();
    deck_rows.extend(
        predicted_rows(st, side, false)
            .into_iter()
            .filter(|r| r.card.known().is_none_or(|c| !listed.contains(&c))),
    );

    CardZoneGroups {
        deck: deck_rows,
        hand: group_rows(hand.into_iter().map(|key| (key, true))),
        // 张数取负：行仍按「已打出」压暗，数字框显示绝对值。
        played: played
            .into_iter()
            .map(|((card, is_created, zone_status, extra_info), n)| CardRow {
                count: -n,
                is_created,
                zone_status,
                was_discarded: zone_status == CardZoneStatus::Burned,
                extra_info,
                ..CardRow::new(card.into())
            })
            .collect(),
    }
}
