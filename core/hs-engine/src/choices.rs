//! 选择行（`ChoicesHandler.swift`；`Game.swift:4950-4956,4988,5024-5048`）。
//!
//! 只取影响实体的两处：我方感知宝珠的去留、对手发现选中的实体。换牌与面板不看。

use hs_log::EntityRef;
use hs_log::power::ChoiceEvent;
use hs_model::GameTag;

use crate::cards;
use crate::power::ref_id;
use crate::state::{GameState, OfferedChoice, PendingChoice};

/// `GameState.DebugPrintEntityChoices` / `DebugPrintEntitiesChosen`。
/// 返回 `false` 表示这一行不属于这两段，调用方要 [`flush`]。
pub(crate) fn handle(st: &mut GameState, ev: &ChoiceEvent<'_>) -> bool {
    let id_of = |r: &EntityRef<'_>| ref_id(r);
    match ev {
        ChoiceEvent::EntityChoices {
            id,
            player,
            choice_type,
            ..
        } => {
            flush(st);
            if let Some(player_id) = player_id(st, player) {
                st.hooks.pending_choice = Some(PendingChoice::Offering(OfferedChoice {
                    id: *id,
                    player_id,
                    is_general: choice_type.eq_ignore_ascii_case("general"),
                    source_entity_id: 1,
                    ..OfferedChoice::default()
                }));
            }
        }
        ChoiceEvent::EntityChoicesSource(r) => {
            if let (Some(PendingChoice::Offering(c)), Some(id)) =
                (&mut st.hooks.pending_choice, id_of(r))
            {
                c.source_entity_id = id;
            }
        }
        ChoiceEvent::EntitiesChosen { id, player, .. } => {
            flush(st);
            if let Some(c) = st.hooks.choices.get(id)
                && Some(c.player_id) == player_id(st, player)
            {
                let mut c = c.clone();
                c.chosen.clear();
                st.hooks.pending_choice = Some(PendingChoice::Choosing(c));
            }
        }
        ChoiceEvent::EntityChoicesEntity { entity, .. }
        | ChoiceEvent::EntitiesChosenEntity { entity, .. } => {
            let id = id_of(entity);
            match (&mut st.hooks.pending_choice, id) {
                (Some(PendingChoice::Offering(c)), Some(id)) => c.offered.push(id),
                (Some(PendingChoice::Choosing(c)), Some(id)) => c.chosen.push(id),
                _ => {}
            }
        }
        _ => return false,
    }
    true
}

fn player_id(st: &GameState, name: &str) -> Option<i64> {
    st.hooks
        .player_ids_by_name
        .iter()
        .find(|(n, _)| &**n == name)
        .map(|(_, id)| *id)
}

/// `ChoicesHandler.flush()`：一段读完了。
pub(crate) fn flush(st: &mut GameState) {
    match st.hooks.pending_choice.take() {
        None => {}
        Some(PendingChoice::Offering(c)) => {
            st.hooks.choices.insert(c.id, c);
        }
        Some(PendingChoice::Choosing(c)) => {
            if c.is_general {
                if c.player_id == st.player.id {
                    sphere_of_sapience(st, &c);
                }
                if c.player_id == st.opponent.id {
                    st.hooks.last_discover_choice = c.chosen.first().map_or(0, |&id| id.into());
                }
            }
            st.hooks.choices.insert(c.id, c);
        }
    }
}

/// 感知宝珠：看牌库顶一张，留在顶部或放到底部。
fn sphere_of_sapience(st: &mut GameState, choice: &OfferedChoice) {
    let card_is = |id: u32, card| st.entities.get(id).is_some_and(|e| e.card.is(card));
    if !card_is(choice.source_entity_id, cards::SPHERE_OF_SAPIENCE) {
        return;
    }
    let Some(copy) = choice
        .offered
        .iter()
        .filter_map(|&id| st.entities.get(id))
        .find(|e| !e.card.is(cards::A_NEW_FATE))
    else {
        return;
    };
    let mut linked = copy.tag(GameTag::LinkedEntity);
    if linked == 0 {
        linked = copy.tag(GameTag::CopiedFromEntityId);
    }
    let to_bottom = choice
        .chosen
        .iter()
        .any(|&id| card_is(id, cards::A_NEW_FATE));
    // 旧版这里写成了“不在牌库才处理”，恒不生效，12-12 拍板修正。
    let Some(top) = st
        .entities
        .get_i64_mut(linked)
        .filter(|e| e.is_in_zone(hs_model::Zone::Deck))
    else {
        return;
    };
    st.hooks.dredge_counter += 1;
    let index = st.hooks.dredge_counter;
    top.info.deck_index = if to_bottom { -index } else { index };
}
