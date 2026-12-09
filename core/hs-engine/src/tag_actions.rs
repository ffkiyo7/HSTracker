//! 标签变化与创建期延迟动作队列（`TagChangeHandler.swift:23-95`、`TagChangeActions.swift`）。
//!
//! 旧版把动作做成闭包排进 `creationTagActionQueue`；这里改为纯值 [`QueuedTagAction`]，
//! 执行时按 `(entity_id, tag, value, prev_value)` 重新分发，读到的是执行那一刻的状态，与闭包一致。
//!
//! T2-05 只移植影响实体基础字段、回合 / 步骤、胜负与延迟排空的动作；`TagChangeActions` 里其余
//! 卡牌特例（dredge `deckIndex`、Whizbang 牌库、Azalina、Ectoplasm、复制 / 链接实体、法力 / 手牌上限
//! 面板等）归 T2-06 / T2-07，在各自位置注明。

use hs_model::{GameTag, PlayState, State, Step, Zone};

use crate::cards;
use crate::state::{DeferredCheck, GameState, PlayerTurn};
use crate::zone_latches::{mark_set_aside_at_setup, mark_shuffled_into_deck, update_zone_latches};

/// 排队中的创建期标签动作（替代旧版闭包，纯值，随 `GameState` 一起克隆）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueuedTagAction {
    /// 实体 id。
    pub entity_id: u32,
    /// 标签。
    pub tag: GameTag,
    /// 新值。
    pub value: i64,
    /// 旧值。
    pub prev_value: i64,
}

const fn z(zone: Zone) -> i64 {
    zone.to_u32() as i64
}

/// `TagChangeHandler.tagChange(eventHandler:tag:id:value:isCreationTag:)`。
pub(crate) fn tag_change(st: &mut GameState, tag: GameTag, id: u32, value: i64, creation: bool) {
    st.last_id = id;
    let entity = st.entities.get_or_insert(id);
    let prev = entity.tag(tag);
    if prev == value {
        return;
    }
    entity.set_tag(tag, value);
    if creation {
        entity.info.has_outstanding_tag_changes = true;
        st.parser.queue.push_back(QueuedTagAction {
            entity_id: id,
            tag,
            value,
            prev_value: prev,
        });
    } else {
        run_action(st, tag, id, value, prev);
    }
}

/// `TagChangeHandler.invokeQueuedActions`。
pub(crate) fn invoke_queued_actions(st: &mut GameState) {
    while let Some(action) = st.parser.queue.pop_front() {
        run_action(
            st,
            action.tag,
            action.entity_id,
            action.value,
            action.prev_value,
        );
        let id = action.entity_id;
        if st.parser.queue.iter().all(|a| a.entity_id != id)
            && let Some(e) = st.entities.get_mut(id)
        {
            e.info.has_outstanding_tag_changes = false;
        }
    }
}

/// `TagChangeActions.findAction` 的分发（T2-05 范围内）。
fn run_action(st: &mut GameState, tag: GameTag, id: u32, value: i64, prev: i64) {
    match tag {
        GameTag::Zone => {
            zone_change(st, id, value, prev);
            update_zone_latches(st, id, value);
        }
        GameTag::Playstate => playstate_change(st, id, value),
        // bgsConcededChange：名字带 bgs，但任何模式下 3479 = 1 都记投降。
        GameTag::Gametag3479 => {
            if value == 1 {
                st.was_conceded = true;
            }
        }
        GameTag::Cardtype => card_type_change(st, id, value),
        GameTag::NumTurnsInPlay => num_turns_in_play_change(st, id, value),
        GameTag::Controller => controller_change(st, id, prev, value),
        GameTag::Fatigue => fatigue_change(st, id, value),
        GameTag::State => state_change(st, value),
        GameTag::TransformedFromCard => transformed_from_card_change(st, id, value),
        GameTag::Creator => {
            creator_changed(st, id, value);
            mark_shuffled_into_deck(st, id);
        }
        GameTag::DisplayedCreator => {
            // azalinaCopyCreated / ectoplasmCreated：T2-06。
            creator_changed(st, id, value);
            mark_shuffled_into_deck(st, id);
        }
        // step / turn / mulligan_state / hero_entity / maxresources / maxhandsize / corpses：
        // 旧版只更新面板与计数（`handleBeginMulligan`、职业、法力 / 手牌上限、尸体），不改实体与回合，
        // 归 T2-06 / T2-07 / 阶段 3。
        _ => {}
    }
}

fn controller_change(st: &mut GameState, id: u32, prev: i64, value: i64) {
    let player_id = st.player.id;
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    if &*entity.card_id == cards::SPLENDIFEROUS_WHIZBANG && value == player_id {
        st.player.is_playing_whizbang = true;
    }
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    if prev <= 0 {
        entity.info.original_controller = value;
    }
    // 偷取（playerStolen / opponentStolen）：T2-07 行模型。
}

fn fatigue_change(st: &mut GameState, id: u32, value: i64) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let controller = entity.tag(GameTag::Controller);
    if controller == st.player.id {
        st.player.fatigue = value;
    } else if controller == st.opponent.id {
        st.opponent.fatigue = value;
    }
}

fn card_type_change(st: &mut GameState, id: u32, value: i64) {
    if value == i64::from(hs_model::CardType::Hero.to_u32()) {
        // setHeroAsync → 离线：排进延迟检查，顶层块结束排空（hero_assignment_deferred_to_top_block_end）。
        st.deferred_checks.push(DeferredCheck::SetHero(id));
    }
    // minionRevealed：战棋专用。
}

fn playstate_change(st: &mut GameState, id: u32, value: i64) {
    if value == i64::from(PlayState::Conceded.to_u32()) {
        st.was_conceded = true;
    }
    if st.game_ended {
        return;
    }
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    if !st.is_player_entity(entity) {
        return;
    }
    let Ok(v) = u32::try_from(value) else {
        return;
    };
    match PlayState::from_u32(v) {
        PlayState::Won => st.game_result = crate::state::GameResult::Win,
        PlayState::Lost => st.game_result = crate::state::GameResult::Loss,
        PlayState::Tied => st.game_result = crate::state::GameResult::Draw,
        _ => {}
    }
}

fn state_change(st: &mut GameState, value: i64) {
    if value != i64::from(State::Complete.to_u32()) {
        return;
    }
    crate::lifecycle::game_end(st);
    st.game_ended = true;
    st.game_complete_signal = true;
}

fn transformed_from_card_change(st: &mut GameState, id: u32, value: i64) {
    if value <= 0 {
        return;
    }
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    // `info.set(originalCardId:)`：按 dbfId 查卡。
    let db = hs_carddb::db();
    entity.info.original_card_id = u32::try_from(value)
        .ok()
        .and_then(|dbf| db.by_dbf_id(hs_carddb::DbfId(dbf)))
        .map(|idx| Box::from(db.card(idx).card_id().as_str()));
}

fn num_turns_in_play_change(st: &mut GameState, id: u32, value: i64) {
    if value <= 0 {
        return;
    }
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let is_hero = entity.is_hero();
    let turn = st.turn_number();
    turns_in_play_change(st, is_hero, turn);
}

/// `Game.turnsInPlayChange(entity:turn:)`。
fn turns_in_play_change(st: &mut GameState, is_hero: bool, turn: i64) {
    let Some(player_entity) = st.player_entity() else {
        return;
    };
    if is_hero {
        let is_player = player_entity.has(GameTag::CurrentPlayer);
        let slot = usize::from(!is_player);
        if st.last_turn_start[slot] >= turn {
            return;
        }
        st.last_turn_start[slot] = turn;
        turn_start(st, is_player, turn);
    }
    // secretsManager.handleTurnsInPlayChange：阶段 3。
}

/// `Game.turnStart(player:turn:)`（离线：回合队列在顶层块结束排空，turn_queue_deferred_to_top_block_end）。
fn turn_start(st: &mut GameState, is_player: bool, turn: i64) {
    let t = PlayerTurn { is_player, turn };
    if !st.turn_queue.contains(&t) {
        st.turn_queue.push(t);
    }
    st.deferred_checks.push(DeferredCheck::DrainTurnQueue);
}

fn creator_changed(st: &mut GameState, id: u32, value: i64) {
    if value == 0 {
        return;
    }
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let displayed_creator_id = entity.tag(GameTag::DisplayedCreator);
    if displayed_creator_id == i64::from(id) {
        return;
    }
    if let Some(dc) = st.entities.get_i64(displayed_creator_id) {
        let c = &*dc.card_id;
        if c == cards::FAR_SIGHT || c == cards::FAR_SIGHT_CORE || c == cards::FAR_SIGHT_VANILLA {
            return;
        }
    }
    let creator_id = entity.tag(GameTag::Creator);
    if creator_id == i64::from(id) {
        return;
    }
    if st
        .game_entity()
        .is_some_and(|g| i64::from(g.id) == creator_id)
    {
        return;
    }
    if let Some(creator) = st.entities.get_i64(creator_id) {
        if &*creator.card_id == cards::WHIZBANG_THE_WONDERFUL {
            return;
        }
        let controller = creator.tag(GameTag::Controller);
        let using_whizbang = (controller == st.player.id && st.player.is_playing_whizbang)
            || (controller == st.opponent.id && st.opponent.is_playing_whizbang);
        if using_whizbang && creator.is_in_zone(Zone::Setaside) {
            return;
        }
    }
    if let Some(e) = st.entities.get_mut(id) {
        e.info.created = true;
    }
}

/// `getMaxHeroPowerId`：最后一个英雄技能在最后一个英雄之后创建。
fn max_hero_power_id(st: &GameState) -> i64 {
    let p = st
        .player_entity()
        .map_or(66, |e| e.tag(GameTag::HeroEntity));
    let o = st
        .opponent_entity()
        .map_or(66, |e| e.tag(GameTag::HeroEntity));
    p.max(o) + 1
}

/// `zoneChange`（`TagChangeActions.swift:1019-1108`）。
fn zone_change(st: &mut GameState, id: u32, value: i64, prev: i64) {
    if id <= 3 {
        return;
    }
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    if entity.info.original_zone.is_none() {
        if prev != z(Zone::Invalid) && prev != z(Zone::Setaside) {
            entity.info.original_zone = zone_from_raw(prev);
        } else if value != z(Zone::Invalid) && value != z(Zone::Setaside) {
            entity.info.original_zone = zone_from_raw(value);
        }
    }
    // updateBoardOrder：T2-07。
    let Some(prev_zone) = zone_from_raw(prev) else {
        return;
    };
    match prev_zone {
        Zone::Deck => zone_change_from_deck(st, id, value),
        Zone::Hand => zone_change_from_hand(st, id),
        // zoneChangeFromPlay / zoneChangeFromSecret：只调面板事件（T2-07 / 阶段 3）。
        Zone::Play | Zone::Secret => {}
        Zone::Invalid => {
            let setup_done = st.setup_done;
            if !setup_done
                && value == z(Zone::Graveyard)
                && let Some(e) = st.entities.get_mut(id)
            {
                e.info.in_graveyard_at_start_of_game = true;
            }
            let max_id = max_hero_power_id(st);
            let step_invalid = st
                .game_entity()
                .is_some_and(|g| g.tag(GameTag::Step) == i64::from(Step::Invalid.to_u32()));
            let zone_pos = st
                .entities
                .get(id)
                .map_or(0, |e| e.tag(GameTag::ZonePosition));
            if !setup_done && (i64::from(id) <= max_id || step_invalid && zone_pos < 5) {
                if let Some(e) = st.entities.get_mut(id) {
                    e.info.original_zone = Some(Zone::Deck);
                    mark_set_aside_at_setup(e, value);
                }
                simulate_zone_changes_from_deck(st, id, value);
            } else {
                zone_change_from_other(st, id, value);
            }
        }
        Zone::Setaside | Zone::Graveyard | Zone::Removedfromgame => {
            zone_change_from_other(st, id, value);
        }
        _ => {}
    }
    // minionsInPlay：阶段 3。
}

fn zone_from_raw(v: i64) -> Option<Zone> {
    // 旧版 `Zone(rawValue:)`：不认识的值为 nil。
    let v = u32::try_from(v).ok()?;
    match Zone::from_u32(v) {
        Zone::Other(_) => None,
        z => Some(z),
    }
}

fn simulate_zone_changes_from_deck(st: &mut GameState, id: u32, value: i64) {
    if value == z(Zone::Deck) {
        return;
    }
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    if value == z(Zone::Setaside) {
        entity.info.created = true;
        return;
    }
    // 其余：依次模拟 DECK → HAND → PLAY → value 的面板事件（`zoneChangeFromDeck` 置 `deckIndex = 0`）。
    if entity.is_hero() && !is_playable_hero(&entity.card_id)
        || entity.is_hero_power()
        || entity.has(GameTag::PlayerId)
        || entity.tag(GameTag::Cardtype) == i64::from(hs_model::CardType::Game.to_u32())
        || entity.has(GameTag::Creator)
    {
        return;
    }
    zone_change_from_deck(st, id, z(Zone::Hand));
    if value == z(Zone::Hand) {
        return;
    }
    zone_change_from_hand(st, id);
}

/// `isPlayableHero` 的卡库部分：`card.set != .hero_skins && card.collectible`。
fn is_playable_hero(card_id: &str) -> bool {
    let db = hs_carddb::db();
    db.by_card_id(card_id).is_some_and(|idx| {
        let card = db.card(idx);
        card.collectible() && card.set() != Some(hs_carddb::CardSet::HeroSkins)
    })
}

/// `zoneChangeFromOther`。
fn zone_change_from_other(st: &mut GameState, id: u32, value: i64) {
    if zone_from_raw(value).is_none() {
        return;
    }
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    if entity.info.original_zone == Some(Zone::Deck) && value != z(Zone::Deck) {
        // DECK → SETASIDE → HAND（如 Tracking）。
        entity.info.discarded = false;
        zone_change_from_deck(st, id, value);
        return;
    }
    entity.info.created = true;
    // 其余分区事件（Overplanner / Kaldorei Cultivator 的 deckIndex 等）：T2-06 / T2-07。
}

/// `zoneChangeFromHand`：离开手牌时清掉换牌标记；其余是面板事件（T2-07）。
fn zone_change_from_hand(st: &mut GameState, id: u32) {
    if let Some(e) = st.entities.get_mut(id) {
        e.info.mulliganed = false;
    }
}

/// `zoneChangeFromDeck`（实体字段部分）。
fn zone_change_from_deck(st: &mut GameState, id: u32, value: i64) {
    let Some(zone) = zone_from_raw(value) else {
        return;
    };
    let setup_done = st.setup_done;
    let block_card_tracking = st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.card_id_is(cards::TRACKING_VANILLA));
    let (player_id, opponent_id) = (st.player.id, st.opponent.id);
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    entity.info.deck_index = 0;
    match zone {
        Zone::Setaside | Zone::Removedfromgame => {
            if !setup_done {
                entity.info.created = true;
                return;
            }
            // 开局后：joustReveals 计数，其余是面板事件（T2-07）。
            let controller = entity.tag(GameTag::Controller);
            if (controller == player_id || controller == opponent_id) && st.joust_reveals > 0 {
                st.joust_reveals -= 1;
            }
        }
        Zone::Graveyard if block_card_tracking => {
            entity.info.hidden = true;
            entity.set_tag(GameTag::Zone, z(Zone::Deck));
        }
        _ => {}
    }
}

/// 照抄 `PowerGameStateParser.ensureValidCardID`（`upgradeOverrides` 表归 T2-06）。
pub(crate) fn ensure_valid_card_id(card_id: &str) -> &str {
    if card_id.starts_with("SCH_199t") && !card_id.ends_with('e') {
        return cards::TRANSFER_STUDENT;
    }
    card_id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creation_tags_wait_in_queue_until_invoked() {
        // id 超过开局英雄技能上限（默认 67），开局前也按普通实体处理。
        let mut st = GameState::default();
        st.entities.get_or_insert(100);
        tag_change(&mut st, GameTag::Controller, 100, 1, true);
        tag_change(&mut st, GameTag::Zone, 100, z(Zone::Hand), true);
        // 标签值立即生效，动作排队。
        let e = st.entities.get(100).unwrap();
        assert_eq!(e.tag(GameTag::Controller), 1);
        assert_eq!(e.info.original_controller, 0);
        assert_eq!(e.info.original_zone, None);
        assert!(e.info.has_outstanding_tag_changes);
        assert_eq!(st.parser.queue.len(), 2);
        invoke_queued_actions(&mut st);
        let e = st.entities.get(100).unwrap();
        assert_eq!(e.info.original_controller, 1);
        assert_eq!(e.info.original_zone, Some(Zone::Hand));
        assert!(!e.info.has_outstanding_tag_changes);
        assert!(st.parser.queue.is_empty());
    }

    #[test]
    fn same_value_is_ignored() {
        let mut st = GameState::default();
        tag_change(&mut st, GameTag::Controller, 10, 0, true);
        assert!(st.parser.queue.is_empty());
    }
}
