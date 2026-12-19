//! 标签变化与创建期延迟动作队列（`TagChangeHandler.swift:23-95`、`TagChangeActions.swift`）。
//!
//! 旧版把动作做成闭包排进 `creationTagActionQueue`；这里改为纯值 [`QueuedTagAction`]，
//! 执行时按 `(entity_id, tag, value, prev_value)` 重新分发，读到的是执行那一刻的状态，与闭包一致。
//!
//! 卡牌特例在 `tag_card_hooks.rs`，牌的去向事件在 `player_events.rs`；法力 / 手牌上限等面板归 T2-07。

use hs_model::{CardType, EntityCardRef, GameTag, Mulligan, PlayState, State, Step, Zone};
use hs_rules::counters::{self, BlockRef, TagEvent};

use crate::state::{DeferredCheck, Entity, GameState, PlayerTurn, Side};
use crate::zone_latches::{mark_set_aside_at_setup, mark_shuffled_into_deck, update_zone_latches};
use crate::{cards, player_events, secrets, tag_card_hooks};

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

/// `TagChangeActions.findAction` 的分发；动作跑完后把这条变化送给计数器（`TagChangeActions.swift:146-148`）。
fn run_action(st: &mut GameState, tag: GameTag, id: u32, value: i64, prev: i64) {
    run_tag_action(st, tag, id, value, prev);
    notify_counters(st, tag, id, value, prev);
}

/// `CounterManager.handleTagChange`。先问有没有计数器订阅，再凑上下文：多数标签没人要。
fn notify_counters(st: &mut GameState, tag: GameTag, id: u32, value: i64, prev: i64) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    if !counters::wants(tag, entity) || !st.is_traditional_match() {
        return;
    }
    let mulligan_done =
        matches!(tag, GameTag::Zone | GameTag::NumTurnsInPlay) && st.is_mulligan_done();
    let is_current = if matches!(
        tag,
        GameTag::CurrentPlayer | GameTag::Predamage | GameTag::Damage
    ) {
        [st.player_entity(), st.opponent_entity()]
            .map(|e| e.is_some_and(|e| e.has(GameTag::CurrentPlayer)))
    } else {
        [false; 2]
    };
    let turn = match st.game_entity() {
        Some(g) if mulligan_done => (g.tag(GameTag::Turn) + 1) / 2,
        _ => 0,
    };
    let ev = TagEvent {
        entities: &st.entities,
        player_id: st.player.id,
        opponent_id: st.opponent.id,
        entity,
        tag,
        value,
        prev,
        block: st.parser.blocks.current().map(|b| BlockRef {
            id: b.id,
            block_type: b.block_type.as_deref(),
            card: &b.card,
        }),
        mulligan_done,
        turn,
        is_current,
    };
    st.rules.counters.on_tag(&ev);
}

fn run_tag_action(st: &mut GameState, tag: GameTag, id: u32, value: i64, prev: i64) {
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
            tag_card_hooks::azalina_copy(st, id, value);
            creator_changed(st, id, value);
            tag_card_hooks::ectoplasm(st, id, value);
            mark_shuffled_into_deck(st, id);
        }
        GameTag::WhizbangDeckId => tag_card_hooks::whizbang_deck_id(st, id, value),
        GameTag::MulliganState => tag_card_hooks::mulligan_state(st, id, value),
        GameTag::CopiedFromEntityId => tag_card_hooks::card_copy(st, id, value),
        GameTag::LinkedEntity => tag_card_hooks::linked_entity(st, id, value),
        GameTag::ForgeRevealed => tag_card_hooks::forge_revealed(st, id),
        GameTag::PrepareRevealed => tag_card_hooks::prepare_revealed(st, id, value, prev),
        GameTag::Revealed => tag_card_hooks::revealed(st, id),
        GameTag::ParentCard => tag_card_hooks::parent_card(st, id, value, prev),
        GameTag::CantPlay => tag_card_hooks::cant_play(st, id),
        GameTag::Immolatestage => tag_card_hooks::immolate_stage(st, id, value),
        GameTag::Turn => tag_card_hooks::turn(st),
        GameTag::Step => {
            if value == i64::from(Step::MainCleanup.to_u32()) {
                secrets::main_cleanup(st);
            }
        }
        GameTag::ResourcesUsed => secrets::resources_used(st, id, value),
        GameTag::Attacking => secrets::combat_tag(st, id, value, true),
        GameTag::Defending => secrets::combat_tag(st, id, value, false),
        GameTag::Damage => secrets::damage_change(st, id, value, prev),
        GameTag::Armor => secrets::armor_change(st, id, value, prev),
        // hero_entity / maxresources / maxhandsize / corpses：旧版只更新面板与计数
        // （职业、法力 / 手牌上限、尸体），不改实体与回合，归 T2-07 / 阶段 3。
        _ => {}
    }
}

fn controller_change(st: &mut GameState, id: u32, prev: i64, value: i64) {
    let (player_id, opponent_id) = (st.player.id, st.opponent.id);
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    if entity.card.is(cards::SPLENDIFEROUS_WHIZBANG) && value == player_id {
        st.player.is_playing_whizbang = true;
    }
    if prev <= 0 {
        entity.info.original_controller = value;
        return;
    }
    let stolen = !entity.has(GameTag::PlayerId)
        && (value == player_id || value == opponent_id)
        && (entity.is_in_zone(Zone::Secret) || entity.is_in_zone(Zone::Play));
    if stolen {
        let turn = st.turn_number();
        player_events::moved(st, id, turn);
        let by = if value == player_id {
            Side::Player
        } else {
            Side::Opponent
        };
        secrets::stolen(st, id, by);
    }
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
    } else if value == i64::from(hs_model::CardType::Minion.to_u32()) {
        secrets::revealed_as_minion(st, id);
    }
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
    // `info.set(originalCardId:)`：`Cards.by(dbfId:)` 只查可收集的牌。
    let db = hs_carddb::db();
    let found = u32::try_from(value)
        .ok()
        .and_then(|dbf| db.by_dbf_id_collectible(hs_carddb::DbfId(dbf)))
        .filter(|&idx| is_listed_collectible(&db.card(idx)));
    entity.info.original_card = found.map_or(EntityCardRef::None, EntityCardRef::Known);
}

/// `Cards.collectible()` 的过滤口径。
fn is_listed_collectible(card: &hs_carddb::Card) -> bool {
    use hs_carddb::CardSet;
    match card.card_type() {
        CardType::HeroPower => false,
        CardType::Hero => !matches!(card.set(), Some(CardSet::Expert1 | CardSet::HeroSkins)),
        _ => true,
    }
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
    turns_in_play_change(st, id, is_hero, turn);
}

/// `Game.turnsInPlayChange(entity:turn:)`。
fn turns_in_play_change(st: &mut GameState, id: u32, is_hero: bool, turn: i64) {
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
        return;
    }
    secrets::turns_in_play_change(st, id);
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
    if st
        .entities
        .get_i64(displayed_creator_id)
        .is_some_and(|dc| dc.card.is_any(cards::FAR_SIGHTS))
    {
        return;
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
        if creator.card.is(cards::WHIZBANG_THE_WONDERFUL) {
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
    let controller = entity.tag(GameTag::Controller);
    if value == z(Zone::Play) && prev != z(Zone::Play) {
        // `updateBoardOrder`
        st.hooks.board_order_counter += 1;
        entity.info.board_order = Some(st.hooks.board_order_counter);
    }
    let Some(prev_zone) = zone_from_raw(prev) else {
        return;
    };
    let mv = Move {
        id,
        from: prev_zone,
        to: zone_from_raw(value),
        side: side_of_controller(st, controller),
    };
    match prev_zone {
        Zone::Deck => zone_change_from_deck(st, mv),
        Zone::Hand => zone_change_from_hand(st, mv),
        Zone::Play => zone_change_from_play(st, mv),
        Zone::Secret => {
            if mv.side == Some(Side::Opponent) {
                match mv.to {
                    Some(Zone::Setaside) => {
                        let turn = st.turn_number();
                        player_events::opponent_secret_removed(st, id, turn);
                    }
                    Some(Zone::Secret | Zone::Graveyard) => secrets::remove(st, id),
                    _ => {}
                }
            }
        }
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
                simulate_zone_changes_from_deck(st, mv);
            } else {
                zone_change_from_other(st, mv);
            }
        }
        Zone::Setaside | Zone::Graveyard | Zone::Removedfromgame => {
            zone_change_from_other(st, mv);
        }
        _ => {}
    }
    if value == z(Zone::Play)
        && let Some(e) = st.entities.get(id)
        && e.is_minion()
    {
        let entry = (e.card.clone(), e.tag(GameTag::Controller));
        st.hooks.minions_in_play.push(entry);
    }
}

/// 一次换区。
#[derive(Clone, Copy)]
struct Move {
    id: u32,
    /// 从哪来（旧版 `prevValue`；经 `zoneChangeFromOther` 转过来的可能不是牌库）。
    from: Zone,
    /// 到哪去；不认识的区域为 `None`，各分支都不处理。
    to: Option<Zone>,
    /// `CONTROLLER` 标签对应的一方（双方 id 没定时为 `None`）。
    side: Option<Side>,
}

fn side_of_controller(st: &GameState, controller: i64) -> Option<Side> {
    [Side::Player, Side::Opponent]
        .into_iter()
        .find(|&s| st.side(s).id == controller)
}

impl Move {
    /// 我方的事件大多要求卡已知，对手的不要求。
    fn side_if_known(self, st: &GameState) -> Option<Side> {
        let known = st
            .entities
            .get(self.id)
            .is_some_and(|e| !e.latest_card().is_none());
        self.side.filter(|&s| s == Side::Opponent || known)
    }
}

fn zone_from_raw(v: i64) -> Option<Zone> {
    // 旧版 `Zone(rawValue:)`：不认识的值为 nil。
    let v = u32::try_from(v).ok()?;
    match Zone::from_u32(v) {
        Zone::Other(_) => None,
        z => Some(z),
    }
}

/// 开局就在别处的牌：依次模拟 DECK → HAND → PLAY → 目标区。
fn simulate_zone_changes_from_deck(st: &mut GameState, mv: Move) {
    if mv.to == Some(Zone::Deck) {
        return;
    }
    let Some(entity) = st.entities.get_mut(mv.id) else {
        return;
    };
    if mv.to == Some(Zone::Setaside) {
        entity.info.created = true;
        return;
    }
    if entity.is_hero() && !entity.is_playable_hero()
        || entity.is_hero_power()
        || entity.has(GameTag::PlayerId)
        || entity.tag(GameTag::Cardtype) == i64::from(CardType::Game.to_u32())
        || entity.has(GameTag::Creator)
    {
        return;
    }
    let stops = [Zone::Deck, Zone::Hand, Zone::Play];
    for (from, to) in stops.iter().copied().zip([Zone::Hand, Zone::Play]) {
        let step = Move {
            from,
            to: Some(to),
            ..mv
        };
        if from == Zone::Deck {
            zone_change_from_deck(st, step);
        } else {
            zone_change_from_hand(st, step);
        }
        if mv.to == Some(to) {
            return;
        }
    }
    let from = Zone::Play;
    zone_change_from_play(st, Move { from, ..mv });
}

/// `zoneChangeFromOther`。
fn zone_change_from_other(st: &mut GameState, mv: Move) {
    let Some(to) = mv.to else {
        return;
    };
    let id = mv.id;
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    if entity.info.original_zone == Some(Zone::Deck) && to != Zone::Deck {
        // DECK → SETASIDE → HAND（如 Tracking）。
        entity.info.discarded = false;
        zone_change_from_deck(st, mv);
        return;
    }
    entity.info.created = true;
    let turn = st.turn_number();
    match to {
        Zone::Play => {
            if let Some(side) = mv.side_if_known(st) {
                player_events::create_in_play(st, side, id, turn);
            }
        }
        Zone::Deck => {
            let Some(side) = mv.side_if_known(st) else {
                return;
            };
            if side == Side::Player {
                let block = st.parser.blocks.current();
                let sign = match block {
                    Some(b) if b.card_is(cards::OVERPLANNER) => 1,
                    Some(b) if b.card_is(cards::KALDOREI_CULTIVATOR) => -1,
                    _ => 0,
                };
                if sign != 0 {
                    st.hooks.dredge_counter += 1;
                    let index = sign * st.hooks.dredge_counter;
                    if let Some(e) = st.entities.get_mut(id) {
                        e.info.deck_index = index;
                    }
                }
            }
            if st.joust_reveals <= 0 {
                player_events::get_to_deck(st, side, id, turn);
            }
        }
        Zone::Hand => {
            if let Some(side) = mv.side {
                player_events::get(st, side, id, turn);
            }
        }
        Zone::Secret => {
            if let Some(side) = mv.side_if_known(st) {
                player_events::secret_played(st, side, id, mv.from, turn);
            }
        }
        Zone::Setaside if mv.side.is_some() => {
            player_events::moved(st, id, turn);
        }
        _ => {}
    }
}

/// `zoneChangeFromPlay`。
fn zone_change_from_play(st: &mut GameState, mv: Move) {
    let turn = st.turn_number();
    match mv.to {
        Some(Zone::Hand | Zone::Deck) => {
            if mv.side_if_known(st).is_some() {
                player_events::returned(st, mv.id, turn);
            }
        }
        Some(Zone::Graveyard) => {
            if let Some(side) = mv.side_if_known(st) {
                player_events::play_to_graveyard(st, side, mv.id, turn);
            }
        }
        Some(Zone::Removedfromgame | Zone::Setaside) if mv.side.is_some() => {
            player_events::moved(st, mv.id, turn);
        }
        _ => {}
    }
}

/// `zoneChangeFromHand`。
fn zone_change_from_hand(st: &mut GameState, mv: Move) {
    let Some(to) = mv.to else {
        return;
    };
    let id = mv.id;
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    // 离开手牌后换牌标记就没意义了，不清的话回手时会再显示。
    entity.info.mulliganed = false;
    let turn = st.turn_number();
    match to {
        Zone::Play => {
            let played = st
                .parser
                .blocks
                .current()
                .is_some_and(|b| b.is_type("PLAY"));
            if played {
                st.hooks.last_card_played = id;
                if let Some(side) = mv.side_if_known(st) {
                    player_events::play(st, side, id, turn);
                    if side == Side::Player {
                        secrets::card_played(st, id);
                    }
                }
                if mv.side == Some(Side::Player) {
                    secrets::minion_played(st, id);
                }
            } else if let Some(side) = mv.side {
                player_events::put_into_play(st, side, id, turn);
            }
        }
        Zone::Removedfromgame | Zone::Setaside | Zone::Graveyard => {
            if let Some(side) = mv.side_if_known(st) {
                player_events::hand_discard(st, side, id, turn);
            }
        }
        Zone::Secret => {
            if let Some(side) = mv.side_if_known(st) {
                player_events::secret_played(st, side, id, mv.from, turn);
            }
        }
        Zone::Deck => hand_to_deck(st, mv, turn),
        _ => {}
    }
}

fn hand_to_deck(st: &mut GameState, mv: Move, turn: i64) {
    let mulligan_is = |e: Option<&Entity>, s: Mulligan| {
        e.map_or(0, |e| e.tag(GameTag::MulliganState)) == i64::from(s.to_u32())
    };
    let known = mv.side_if_known(st).is_some()
        && st
            .entities
            .get(mv.id)
            .is_some_and(|e| !e.latest_card().is_none());
    match mv.side {
        Some(Side::Player) if known => {
            if mulligan_is(st.player_entity(), Mulligan::Done) {
                player_events::player_hand_to_deck(st, mv.id);
            } else {
                player_events::mulligan(st, Side::Player, mv.id);
            }
        }
        Some(Side::Opponent) => {
            if known {
                player_events::opponent_hand_to_deck(st, mv.id, turn);
            }
            if mulligan_is(st.opponent_entity(), Mulligan::Dealing) {
                player_events::mulligan(st, Side::Opponent, mv.id);
            }
        }
        _ => {}
    }
}

/// `zoneChangeFromDeck`。
fn zone_change_from_deck(st: &mut GameState, mv: Move) {
    let Some(to) = mv.to else {
        return;
    };
    let id = mv.id;
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    entity.info.deck_index = 0;
    let latest = entity.latest_card().clone();
    let turn = st.turn_number();
    match to {
        Zone::Hand => {
            if latest.is_any(cards::PLAGUES) {
                st.hooks.last_plague_drawn.push(latest);
            }
            if let Some(side) = mv.side_if_known(st) {
                let drawer = (side == Side::Opponent).then(|| drawer(st)).flatten();
                player_events::draw(st, side, id, turn, drawer);
            }
        }
        Zone::Setaside | Zone::Removedfromgame => {
            if !st.setup_done {
                if let Some(e) = st.entities.get_mut(id) {
                    e.info.created = true;
                }
                return;
            }
            let Some(side) = mv.side else {
                return;
            };
            if st.joust_reveals > 0 {
                st.joust_reveals -= 1;
            } else {
                player_events::remove_from_deck(st, side, id, turn);
            }
        }
        Zone::Graveyard => {
            let tracking = st
                .parser
                .blocks
                .current()
                .is_some_and(|b| b.card_is(cards::TRACKING_VANILLA));
            if tracking && let Some(e) = st.entities.get_mut(id) {
                e.info.hidden = true;
                e.set_tag(GameTag::Zone, z(Zone::Deck));
            }
            if let Some(side) = mv.side_if_known(st) {
                player_events::deck_discard(st, side, id, turn);
            }
        }
        Zone::Play => {
            if let Some(side) = mv.side {
                player_events::put_into_play(st, side, id, turn);
            }
        }
        Zone::Secret => {
            if let Some(side) = mv.side_if_known(st) {
                player_events::secret_played(st, side, id, mv.from, turn);
            }
        }
        _ => {}
    }
}

/// 对手这张牌是被哪张牌抽上来的：当前块的卡对应的实体；交易换来的不算。
fn drawer(st: &GameState) -> Option<u32> {
    let card = &st.parser.blocks.current()?.card;
    if card.is_none()
        || st
            .parser
            .blocks
            .parent()
            .is_some_and(|p| p.is_tradeable_action)
    {
        return None;
    }
    st.entities.iter().find(|e| e.card == *card).map(|e| e.id)
}

/// `PowerGameStateParser.ensureValidCardID`：转校生的各种形态、升级过的法术都折回本体。
pub(crate) fn valid_card(card_id: &str) -> EntityCardRef {
    if card_id.starts_with("SCH_199t") && !card_id.ends_with('e') {
        return cards::TRANSFER_STUDENT.into();
    }
    let card = EntityCardRef::from_log(card_id);
    match card.known().and_then(cards::upgrade_override) {
        Some(base) => base.into(),
        None => card,
    }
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
