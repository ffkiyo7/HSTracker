//! 高弗雷的虚空（`Player.swift:298-391`、`PowerGameStateParser.swift:319-342,697-724,766-783`）。
//!
//! 烧掉一张牌时，日志先建一个隐藏的新实体，再用 `BURNED_CARD` 说明它复制自谁，两条分开到，在这里配对。

use hs_model::Zone;

use crate::cards;
use crate::state::{GameState, GodfreyCard, GuessedCardState, Side};

/// `addGodfreyNewEntityId`。
pub(crate) fn add_new_entity(st: &mut GameState, side: Side, id: u32) {
    st.side_mut(side).godfrey_cards.push(GodfreyCard {
        new_entity_id: Some(id),
        ..GodfreyCard::default()
    });
}

/// `addGodfreyCopiedEntityId`：配给第一条还缺来源的记录，没有就单独成条。
pub(crate) fn add_copied_entity(st: &mut GameState, side: Side, id: u32) {
    let list = &mut st.side_mut(side).godfrey_cards;
    if let Some(card) = list.iter_mut().find(|c| c.copied_entity_id.is_none()) {
        card.copied_entity_id = Some(id);
    } else {
        list.push(GodfreyCard {
            copied_entity_id: Some(id),
            ..GodfreyCard::default()
        });
    }
}

/// `returnGodfreyCard`：对手回手的牌没有公开，有歧义时先全部留着。
pub(crate) fn return_card(st: &mut GameState, side: Side, new_id: u32, copied_id: i64) {
    let list = &st.side(side).godfrey_cards;
    let Some(i) = list.iter().position(|c| {
        c.new_entity_id == Some(new_id)
            || (copied_id > 0 && c.copied_entity_id.map(i64::from) == Some(copied_id))
    }) else {
        return;
    };
    if side == Side::Player || list.len() == 1 {
        let card = st.side_mut(side).godfrey_cards.remove(i);
        mark_returned(st, side, card);
    } else {
        st.side_mut(side).godfrey_cards[i].returned_to_hand = true;
    }
}

/// `markReturnedGodfreyCard`：没有歧义了，把手里那张认成被复制的牌。
fn mark_returned(st: &mut GameState, side: Side, card: GodfreyCard) {
    if side == Side::Player {
        return;
    }
    let (Some(new_id), Some(copied_id)) = (card.new_entity_id, card.copied_entity_id) else {
        return;
    };
    let Some(copied) = st.entities.get(copied_id).map(|e| e.card.clone()) else {
        return;
    };
    if let Some(e) = st.entities.get_mut(new_id) {
        e.card = copied;
        e.info.hidden = false;
        e.info.guessed_card_state = GuessedCardState::Guessed;
        e.info.cost_reduction += 1;
    }
}

/// `getGodfreyCardIdsToDisplay` 的清理部分：公开了的移除，全部回手则清空。
/// 旧版在每次刷新面板时顺手做；引擎在每个延迟排空点（采样 / 快照之前）做。
pub(crate) fn settle(st: &mut GameState) {
    for side in [Side::Player, Side::Opponent] {
        if st.side(side).godfrey_cards.is_empty() {
            continue;
        }
        let mut list = std::mem::take(&mut st.side_mut(side).godfrey_cards);
        list.retain(|c| {
            !(c.returned_to_hand
                && c.new_entity_id
                    .and_then(|id| st.entities.get(id))
                    .is_some_and(|e| e.has_card_id()))
        });
        if !list.is_empty() && list.iter().all(|c| c.returned_to_hand) {
            if let [card] = list[..] {
                mark_returned(st, side, card);
            }
            list.clear();
        }
        st.side_mut(side).godfrey_cards = list;
    }
}

/// 这一方场上有没有高弗雷的监控附魔（旧版查 `ActiveEffects`；那里只在附魔进出战场时增删，直接查场上等价）。
pub(crate) fn has_atlas(st: &GameState, side: Side) -> bool {
    let id = st.side(side).id;
    st.entities.iter().any(|e| {
        e.card.is(cards::GODFREYS_ATLAS) && e.is_in_zone(Zone::Play) && e.is_controlled_by(id)
    })
}

#[cfg(test)]
mod tests {
    //! 移植自 `HSTrackerTests/GodfreyOverdrawnTests.swift`。

    use hs_model::EntityCardRef;

    use super::*;
    use crate::state::Entity;

    struct Fixture {
        st: GameState,
        next: u32,
    }

    impl Fixture {
        fn new() -> Self {
            let mut st = GameState::default();
            st.player.id = 1;
            st.opponent.id = 2;
            Self { st, next: 10 }
        }

        fn entity(&mut self, card_id: &str) -> u32 {
            let mut e = Entity::new(self.next);
            e.card = EntityCardRef::from_log(card_id);
            self.next += 1;
            self.st.entities.insert(e);
            self.next - 1
        }

        fn burn(&mut self, side: Side, card_id: &str) -> (u32, u32) {
            let (void, copied) = (self.entity(""), self.entity(card_id));
            add_new_entity(&mut self.st, side, void);
            add_copied_entity(&mut self.st, side, copied);
            (void, copied)
        }

        fn shown(&mut self, side: Side) -> Vec<u32> {
            settle(&mut self.st);
            self.st
                .side(side)
                .godfrey_cards
                .iter()
                .filter_map(|c| c.copied_entity_id)
                .collect()
        }
    }

    #[test]
    fn burn_pairs_with_the_copied_entity() {
        let mut f = Fixture::new();
        let (_, copied) = f.burn(Side::Opponent, "EX1_012");
        assert_eq!(f.st.opponent.godfrey_cards.len(), 1);
        assert_eq!(f.shown(Side::Opponent), [copied]);
    }

    #[test]
    fn burn_without_a_copied_entity_shows_nothing() {
        let mut f = Fixture::new();
        let void = f.entity("");
        add_new_entity(&mut f.st, Side::Opponent, void);
        assert!(f.shown(Side::Opponent).is_empty());
        assert_eq!(f.st.opponent.godfrey_cards.len(), 1);
    }

    #[test]
    fn copies_without_a_burn_start_their_own_entries() {
        let mut f = Fixture::new();
        let (a, b) = (f.entity("EX1_012"), f.entity("CS2_234"));
        add_copied_entity(&mut f.st, Side::Opponent, a);
        add_copied_entity(&mut f.st, Side::Opponent, b);
        assert_eq!(f.shown(Side::Opponent), [a, b]);
    }

    #[test]
    fn multiple_burns_pair_in_order() {
        let mut f = Fixture::new();
        let (va, vb) = (f.entity(""), f.entity(""));
        let (a, b) = (f.entity("EX1_012"), f.entity("CS2_234"));
        add_new_entity(&mut f.st, Side::Opponent, va);
        add_new_entity(&mut f.st, Side::Opponent, vb);
        add_copied_entity(&mut f.st, Side::Opponent, a);
        add_copied_entity(&mut f.st, Side::Opponent, b);
        let pairs: Vec<_> =
            f.st.opponent
                .godfrey_cards
                .iter()
                .map(|c| (c.new_entity_id, c.copied_entity_id))
                .collect();
        assert_eq!(pairs, [(Some(va), Some(a)), (Some(vb), Some(b))]);
    }

    #[test]
    fn own_returned_card_leaves_at_once() {
        let mut f = Fixture::new();
        let (void, copied) = f.burn(Side::Player, "EX1_012");
        return_card(&mut f.st, Side::Player, void, i64::from(copied));
        assert!(f.st.player.godfrey_cards.is_empty());
        assert!(!f.st.entities.get(void).unwrap().has_card_id());
    }

    #[test]
    fn opponents_return_keeps_ambiguous_candidates_until_revealed() {
        let mut f = Fixture::new();
        let (va, a) = f.burn(Side::Opponent, "EX1_012");
        let (_, b) = f.burn(Side::Opponent, "CS2_234");
        return_card(&mut f.st, Side::Opponent, va, i64::from(a));
        assert_eq!(f.shown(Side::Opponent), [a, b]);
        assert!(f.st.opponent.godfrey_cards[0].returned_to_hand);
        // 日志公开了回手的那张。
        f.st.entities.get_mut(va).unwrap().card = EntityCardRef::from_log("EX1_012");
        assert_eq!(f.shown(Side::Opponent), [b]);
    }

    #[test]
    fn single_remaining_candidate_resolves() {
        let mut f = Fixture::new();
        let (void, copied) = f.burn(Side::Opponent, "EX1_012");
        f.st.entities.get_mut(void).unwrap().info.hidden = true;
        return_card(&mut f.st, Side::Opponent, void, i64::from(copied));
        assert!(f.st.opponent.godfrey_cards.is_empty());
        let e = f.st.entities.get(void).unwrap();
        assert_eq!(e.card.log_id(), Some("EX1_012"));
        assert!(!e.info.hidden);
        assert_eq!(e.info.guessed_card_state, GuessedCardState::Guessed);
        assert_eq!(e.info.cost_reduction, 1);
    }

    #[test]
    fn void_empties_when_every_candidate_has_returned() {
        let mut f = Fixture::new();
        let (va, a) = f.burn(Side::Opponent, "EX1_012");
        let (vb, b) = f.burn(Side::Opponent, "CS2_234");
        return_card(&mut f.st, Side::Opponent, va, i64::from(a));
        return_card(&mut f.st, Side::Opponent, vb, i64::from(b));
        assert!(f.shown(Side::Opponent).is_empty());
        assert!(f.st.opponent.godfrey_cards.is_empty());
    }

    #[test]
    fn unknown_return_is_ignored() {
        let mut f = Fixture::new();
        let (_, copied) = f.burn(Side::Opponent, "EX1_012");
        return_card(&mut f.st, Side::Opponent, 999, 998);
        assert_eq!(f.shown(Side::Opponent), [copied]);
    }

    #[test]
    fn reset_clears_the_void() {
        let mut f = Fixture::new();
        f.burn(Side::Opponent, "EX1_012");
        crate::lifecycle::reset(&mut f.st);
        assert!(f.st.opponent.godfrey_cards.is_empty());
    }
}
