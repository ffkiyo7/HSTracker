//! 区块里的卡牌特例（`PowerGameStateParser.swift:237-1640`）：预测本块会生成哪些牌、猜隐藏实体是什么、
//! 记下“存着的牌”。固定产物的查表在 `card_tables.rs`，这里只有带逻辑的分支。
//!
//! 旧版 `AugmentedElekk` 分支只往 `Block.entitiesCreatedInDeck` 写标记、没有任何地方读，不移植。

use hs_carddb::{CardIdx, CardType, Race, Rarity, SpellSchool};
use hs_model::{EntityCardRef, FakeCardSpec, GameTag, Step, Zone};

use crate::card_tables::{Generated, power_known, trigger_known};
use crate::cards;
use crate::player_events::{predict_unique, remove_predictions_costing, secret_triggered};
use crate::state::{
    DeckLocation, Entity, GameState, GuessedCardState, KnownCard, Side, StoredCard,
};
use crate::{godfrey, secrets, turn_hooks};

// ---- knownCardIds ----

/// `addKnownCardId`：往当前块的预计产物队尾加 `count` 张。没有当前块时什么都不做。
fn add_known(st: &mut GameState, count: usize, known: KnownCard) {
    if let Some(block) = st.parser.blocks.current() {
        let list = st.hooks.known_cards.entry(block.id).or_default();
        list.extend(std::iter::repeat_n(known, count));
    }
}

fn add_card(st: &mut GameState, card: EntityCardRef, count: usize) {
    add_known(
        st,
        count,
        KnownCard {
            card,
            ..KnownCard::default()
        },
    );
}

/// 目标的卡；没有目标（或目标未知）时不加。
fn add_target(st: &mut GameState, target: &EntityCardRef, count: usize) {
    if !target.is_none() {
        add_card(st, target.clone(), count);
    }
}

fn add_copy_of(st: &mut GameState, entity_id: i64, count: usize) {
    add_known(
        st,
        count,
        KnownCard {
            copy_of: Some(entity_id),
            ..KnownCard::default()
        },
    );
}

fn add_generated(st: &mut GameState, generated: Generated) {
    for &(card, count, location) in generated {
        add_known(
            st,
            usize::from(count),
            KnownCard {
                card: card.into(),
                location,
                ..KnownCard::default()
            },
        );
    }
}

/// 顶 / 底位置落成新的 `deckIndex`。
fn next_deck_index(st: &mut GameState, location: DeckLocation) -> i64 {
    if location == DeckLocation::Unknown {
        return 0;
    }
    st.hooks.dredge_counter += 1;
    if location == DeckLocation::Top {
        st.hooks.dredge_counter
    } else {
        -st.hooks.dredge_counter
    }
}

/// 对手最右边那张手牌的来源（它自己是复制品就取它复制的那张）；没有手牌为 -1。
fn opponents_last_card(st: &GameState) -> i64 {
    st.side_in_zone(Side::Opponent, Zone::Hand)
        // 并列取最先遇到的（旧版稳定排序取首个）。
        .reduce(|best, e| {
            if e.zone_position() > best.zone_position() {
                e
            } else {
                best
            }
        })
        .map_or(-1, |e| e.info.copy_of.unwrap_or_else(|| i64::from(e.id)))
}

fn block_source(st: &GameState) -> Option<&Entity> {
    st.entities
        .get(st.parser.blocks.current()?.source_entity_id)
}

// ---- FULL_ENTITY ----

/// 新实体入表：日志没给卡 id 时，按当前块的预计产物猜。
pub(crate) fn create_entity(st: &mut GameState, id: u32, zone: Zone, card: EntityCardRef) {
    let mut e = Entity::new(id);
    e.card = card;
    if e.card.is_none() && zone != Zone::Setaside {
        guess_hidden_entity(st, &mut e);
    }
    e.info.shatter_combined = block_source(st).is_some_and(|s| s.has(GameTag::Shattered));
    let is_hero_packet = e
        .card
        .log_id()
        .is_some_and(|c| c.to_uppercase().contains("HERO"));
    st.entities.insert(e);

    let Some(block) = st.parser.blocks.current_mut() else {
        return;
    };
    block.has_full_entity_hero_packets |= is_hero_packet;
    if !block.is_type("TRIGGER") {
        return;
    }
    let burns = block.card_is(cards::GODFREYS_ATLAS)
        && block.trigger_keyword.as_deref() == Some("TRIGGER_VISUAL");
    let Some(side) = block_source(st).map(|s| st.side_of(s)) else {
        return;
    };
    // 指挥官碧阿崔克丝在换牌之前把牌建进牌库。
    let before_mulligan = st.game_entity().map_or(0, |g| g.tag(GameTag::Step))
        < i64::from(Step::BeginMulligan.to_u32());
    if before_mulligan {
        st.side_mut(side).beatrix_entity_ids.insert(id);
    }
    if burns {
        godfrey::add_new_entity(st, side, id);
    }
}

fn guess_hidden_entity(st: &mut GameState, e: &mut Entity) {
    let Some(block) = st.parser.blocks.current() else {
        return;
    };
    if let Some(list) = st.hooks.known_cards.get_mut(&block.id)
        && !list.is_empty()
    {
        let known = list.remove(0);
        if let Some(source) = known.info_of.and_then(|id| st.entities.get(id)) {
            e.info.forged = source.info.forged;
            e.info.cost_reduction = source.info.cost_reduction;
            e.info.stored_extra_info = source.extra_info();
            e.info.stored_cards = source.info.stored_cards.clone();
            e.info.prepared = source.info.prepared;
        }
        e.info.copy_of = known.copy_of;
        if !known.card.is_none() {
            e.card = known.card;
            e.info.guessed_card_state = GuessedCardState::Guessed;
            e.info.deck_index = next_deck_index(st, known.location);
        }
    } else if block
        .card
        .is_any(&[cards::TOLINS_GOBLET_TOKEN, cards::TOLINS_GOBLET_HEROIC])
    {
        // 托林的酒杯：把最后抽到的那张复制满手。
        e.info.copy_of = Some(opponents_last_card(st));
    }
    // 碧阿崔克丝的 `beatrixCopiedCard` 旧版从未赋值，恒为空，不移植。
}

/// `FULL_ENTITY` 的尾部：游客附魔把游客牌建在 REMOVEDFROMGAME，说明对手牌库里有它。
pub(crate) fn tourist(st: &mut GameState, zone: Zone, card: &EntityCardRef) {
    if zone != Zone::Removedfromgame
        || !block_source(st).is_some_and(|s| {
            s.card.is(cards::TOURIST_VFX_ENCHANTMENT) && st.is_controlled_by_side(s, Side::Opponent)
        })
        || opponent_has_revealed(st, card)
    {
        return;
    }
    predict_unique(st, Side::Opponent, card.clone(), false);
    if card.is(cards::SUMMONER_DARKMARROW) {
        st.opponent.has_death_knight_tourist = true;
    }
}

/// `opponent.revealedCards` 里有没有这张牌。
fn opponent_has_revealed(st: &GameState, card: &EntityCardRef) -> bool {
    let id = st.opponent.id;
    let listable = card.card().is_some_and(|c| {
        // `Cards.by(cardId:)`：英雄技能与英雄皮肤查不到。
        c.card_type() != CardType::HeroPower
            && !(c.card_type() == CardType::Hero && c.set() == Some(hs_carddb::CardSet::HeroSkins))
    });
    listable
        && st.revealed_entities(Side::Opponent).any(|e| {
            let originally_theirs = e.info.original_controller == id;
            e.card == *card
                && (!e.info.created || e.info.original_entity_was_created == Some(false))
                && (e.is_minion() || e.is_spell() || e.is_weapon() || e.is_hero())
                && (!e.is_in_zone(Zone::Deck) && (!e.is_stolen() || originally_theirs)
                    || e.is_stolen() && originally_theirs)
        })
}

// ---- SHOW_ENTITY / CHANGE_ENTITY ----

/// `SHOW_ENTITY` 里改隐藏标记之前的特例。
pub(crate) fn before_show(st: &mut GameState, id: u32, card: &EntityCardRef) {
    // 食魂者之镰：开局效果逐个公开被吞掉的随从。
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let devoured = st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.is_type("TRIGGER"))
        && st.is_controlled_by_side(entity, Side::Player)
        && card
            .card()
            .is_some_and(|c| c.card_type() == CardType::Minion);
    let scythe = block_source(st)
        .filter(|s| {
            devoured
                && s.card.is(cards::SOULEATERS_SCYTHE)
                && st.is_controlled_by_side(s, Side::Player)
                && s.info.stored_cards.len() < 3
        })
        .map(|s| s.id);
    if let Some(s) = scythe.and_then(|s| st.entities.get_mut(s)) {
        s.info.stored_cards.push(StoredCard::Card(card.clone()));
    }
}

/// 对手锻造一张牌时，会连带公开它预建的抉择选项，等于泄露手牌是什么。
pub(crate) fn revealed_by_opponent_forge(st: &GameState, id: u32) -> bool {
    let blocks = &st.parser.blocks;
    blocks.parent().is_some_and(|p| p.is_type("DECK_ACTION"))
        && blocks
            .current()
            .is_some_and(|b| b.is_type("POWER") && b.source_entity_id != id)
        && block_source(st).is_some_and(|s| {
            s.info.forged && s.is_in_zone(Zone::Hand) && st.is_controlled_by_side(s, Side::Opponent)
        })
}

/// `SHOW_ENTITY` 里改隐藏标记之后的特例。
pub(crate) fn after_show(st: &mut GameState, id: u32) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let card = entity.card.clone();
    let ours = st.is_controlled_by_side(entity, Side::Player);
    let opponents = st.is_controlled_by_side(entity, Side::Opponent);
    let created = entity.info.created;
    let block_card = st
        .parser
        .blocks
        .current()
        .map_or(EntityCardRef::None, |b| b.card.clone());

    // 探底选中的那张从牌库底翻到牌库顶。
    if entity.info.deck_index < 0
        && st
            .parser
            .blocks
            .current()
            .is_some_and(|b| b.source_entity_id != 0)
        && block_source(st).is_some_and(Entity::has_dredge)
    {
        let index = next_deck_index(st, DeckLocation::Top);
        if let Some(e) = st.entities.get_mut(id) {
            e.info.deck_index = index;
        }
    }

    let mut stored = Vec::new();
    let mut guessed = false;
    if card.is(cards::FIZZLES_SNAPSHOT) && block_card.is(cards::PHOTOGRAPHER_FIZZLE) {
        if ours {
            stored = fizzle_snapshot(st, Side::Player);
        } else if opponents {
            stored = fizzle_snapshot(st, Side::Opponent);
            guessed = true;
        }
    }
    if block_card.is(cards::REPACKAGE) && card.is(cards::REPACKAGED_BOX) {
        let minions = st.hooks.minions_in_play.iter();
        stored.extend(minions.map(|(c, _)| StoredCard::Card(c.clone())));
        guessed |= opponents;
    }
    if let Some(e) = st.entities.get_mut(id) {
        e.info.stored_cards.append(&mut stored);
        if guessed {
            e.info.guessed_card_state = GuessedCardState::Guessed;
        }
    }

    if block_card.is(cards::TRIANGULATE) && !card.is_none() {
        if ours {
            let known = KnownCard {
                card: card.clone(),
                info_of: Some(id),
                ..KnownCard::default()
            };
            add_known(st, 3, known);
        } else if opponents {
            st.hooks.triangulate_played = true;
        }
    }
    if opponents && card.is(cards::SUMMONER_DARKMARROW) && !created {
        st.opponent.has_death_knight_tourist = true;
    }
    if opponents && card.is(cards::SPLENDIFEROUS_WHIZBANG) {
        st.opponent.is_playing_whizbang = true;
        // 旧版按职业查出威兹班的固定套牌当作对手卡组，但取出来的每张牌张数都是 0，等于链接了一副空卡组。
        if st
            .opponent
            .original_class
            .as_deref()
            .is_some_and(|c| c != "neutral")
        {
            st.known_opponent_deck = Some(Vec::new());
        }
    }
}

/// 摄影师菲兹尔拍下的手牌；对手没公开的先记实体 id。
fn fizzle_snapshot(st: &GameState, side: Side) -> Vec<StoredCard> {
    let mut hand: Vec<&Entity> = st.side_in_zone(side, Zone::Hand).collect();
    hand.sort_by_key(|e| e.zone_position());
    hand.into_iter()
        .map(|e| {
            if side == Side::Player || (e.has_card_id() && !e.info.hidden) {
                StoredCard::Card(e.card.clone())
            } else {
                StoredCard::Entity(e.id)
            }
        })
        .collect()
}

/// 公开了一张牌之后，回填快照与互为复制品的手牌（`handleCopiedCard`）。
pub(crate) fn fill_copies(st: &mut GameState, id: u32) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let card = entity.card.clone();
    let copy_of = entity.info.copy_of;
    let own_id = i64::from(id);
    let opponent_id = st.opponent.id;
    // 每次公开都要扫全部实体：先看便宜的条件，归属（查标签表）放最后。
    let is_opponents =
        |e: &Entity| !e.info.has_outstanding_tag_changes && e.is_controlled_by(opponent_id);

    for e in st.entities.iter_mut() {
        if e.card.is(cards::FIZZLES_SNAPSHOT)
            && is_opponents(e)
            && let Some(slot) = e
                .info
                .stored_cards
                .iter_mut()
                .find(|c| **c == StoredCard::Entity(id))
        {
            *slot = StoredCard::Card(card.clone());
        }
    }
    for e in st.entities.iter_mut() {
        if e.info.copy_of == Some(own_id) && is_opponents(e) {
            e.card = card.clone();
            e.info.guessed_card_state = GuessedCardState::Guessed;
        }
    }
    let Some(source) = copy_of else {
        return;
    };
    for e in st.entities.iter_mut() {
        if e.id != id
            && (i64::from(e.id) == source || e.info.copy_of == Some(source))
            && is_opponents(e)
        {
            e.card = card.clone();
            e.info.hidden = false;
            e.info.copy_of = Some(own_id);
            e.info.guessed_card_state = GuessedCardState::Guessed;
        }
    }
}

/// 对手打出三角测量后，从创建期标签判断洗进牌库的是哪张。
pub(crate) fn triangulate_tag(st: &mut GameState, tag: GameTag, value: i64) {
    if !st.hooks.triangulate_played {
        return;
    }
    if tag == GameTag::LinkedEntity {
        add_copy_of(st, value, 3);
        st.hooks.triangulate_played = false;
    } else if tag == GameTag::CastsWhenDrawn && value == 1 {
        let id = st.parser.current_entity_id;
        let Some(card) = st.entities.get(id).map(|e| e.card.clone()) else {
            return;
        };
        if !card.is_none() {
            if let Some(block) = st.parser.blocks.current()
                && let Some(list) = st.hooks.known_cards.get_mut(&block.id)
            {
                list.truncate(list.len().saturating_sub(3));
            }
            let known = KnownCard {
                card,
                info_of: Some(id),
                ..KnownCard::default()
            };
            add_known(st, 3, known);
        }
        st.hooks.triangulate_played = false;
    }
}

/// `HIDE_ENTITY`。
pub(crate) fn hide_entity(st: &mut GameState, id: u32) {
    let block = st.parser.blocks.current();
    let togwaggle = block.is_some_and(|b| {
        b.card
            .is_any(&[cards::KING_TOGWAGGLE, cards::KINGS_RANSOM_TOKEN])
    });
    let known = block
        .and_then(|b| st.hooks.known_cards.get(&b.id))
        .and_then(|l| l.first())
        .cloned();
    let Some(e) = st.entities.get_mut(id) else {
        return;
    };
    if e.info.guessed_card_state == GuessedCardState::Revealed {
        e.info.guessed_card_state = GuessedCardState::Guessed;
    }
    if togwaggle {
        e.info.hidden = true;
    }
    if e.card.is_any(cards::PLAGUES) {
        // 疫病建出来时公开过一次；标成“猜的”，否则进手后牌表会少一张、泄露抽到了疫病。
        e.info.guessed_card_state = GuessedCardState::Guessed;
    }
    if let Some(known) = known
        && known.card == e.card
        && known.location != DeckLocation::Unknown
    {
        let index = next_deck_index(st, known.location);
        if let Some(e) = st.entities.get_mut(id) {
            e.info.deck_index = index;
        }
    }
}

/// `player.shuffleDeck()` / `handlePlayerUnknownCardAddedToDeck()`：我方牌库位置全部作废。
pub(crate) fn forget_deck_order(st: &mut GameState) {
    let id = st.player.id;
    for e in st.entities.iter_mut() {
        if !e.info.has_outstanding_tag_changes && e.is_controlled_by(id) && e.is_in_zone(Zone::Deck)
        {
            e.info.deck_index = 0;
        }
    }
}

// ---- META_DATA / SUB_SPELL ----

/// `BURNED_CARD` 的 `Info`：高弗雷的监控在场时进虚空。
pub(crate) fn burned_card(st: &mut GameState, id: u32) {
    let Some(side) = st.entities.get(id).map(|e| st.side_of(e)) else {
        return;
    };
    if godfrey::has_atlas(st, side) {
        godfrey::add_copied_entity(st, side, id);
        if let Some(e) = st.entities.get_mut(id) {
            e.info.hidden = false;
        }
    }
}

/// `HISTORY_TARGET` 的 `Info`。
pub(crate) fn history_target(st: &mut GameState, id: u32) {
    let Some(e) = st.entities.get_mut(id) else {
        return;
    };
    e.info.hidden = e.card.is(cards::KING_LLANE_TOKEN);
    let card = e.card.clone();
    let beatrix = st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.card_is(cards::COMMANDER_BEATRIX) && b.is_type("TRIGGER"));
    if !beatrix {
        return;
    }
    let Some(side) = st.entities.get(id).map(|e| st.side_of(e)) else {
        return;
    };
    let ids: Vec<u32> = st.side(side).beatrix_entity_ids.iter().copied().collect();
    for id in ids {
        if let Some(e) = st.entities.get_mut(id) {
            e.card = card.clone();
        }
    }
}

/// `SUB_SPELL_START`。
pub(crate) fn sub_spell(st: &mut GameState, source: u32) {
    let Some(entity) = st.entities.get(source) else {
        return;
    };
    let copied_from = entity.tag(GameTag::CopiedFromEntityId);
    if entity.card.is(cards::BOTTOMLESS_TOY_CHEST) {
        let last = opponents_last_card(st);
        add_copy_of(st, last, 1);
    }
    // 高弗雷把一张牌从虚空里拉回来。
    let atlas = st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.card_is(cards::GODFREYS_ATLAS) && b.is_type("TRIGGER"));
    if atlas && let Some(side) = block_source(st).map(|s| st.side_of(s)) {
        godfrey::return_card(st, side, source, copied_from);
    }
}

// ---- BLOCK_START ----

/// 一次 TRIGGER / POWER 块开始。
pub(crate) struct Action {
    /// 施放者的卡（已按沙德沃克、暗影映像修正）。
    pub card: EntityCardRef,
    /// 施放者（日志行里带卡 id 且实体存在时才有）。
    pub source: Option<u32>,
    /// 目标的卡。
    pub target: EntityCardRef,
    /// 日志行里的 `player=`。
    pub player: i64,
}

impl Action {
    fn source<'a>(&self, st: &'a GameState) -> Option<&'a Entity> {
        self.source.and_then(|id| st.entities.get(id))
    }

    fn source_side(&self, st: &GameState) -> Option<Side> {
        self.source(st).map(|e| st.side_of(e))
    }

    fn source_is(&self, st: &GameState, side: Side) -> bool {
        self.source(st)
            .is_some_and(|e| st.is_controlled_by_side(e, side))
    }

    /// 日志行里的 `player=` 属于哪一方。
    fn player_side(&self, st: &GameState) -> Option<Side> {
        [Side::Player, Side::Opponent]
            .into_iter()
            .find(|&s| st.side(s).id == self.player)
    }

    fn store(&self, st: &mut GameState, card: EntityCardRef) {
        if let Some(e) = self.source.and_then(|id| st.entities.get_mut(id)) {
            e.info.stored_cards.push(StoredCard::Card(card));
        }
    }
}

fn card_of(st: &GameState, id: u32) -> Option<EntityCardRef> {
    st.entities.get(id).map(|e| e.card.clone())
}

fn predict_created(st: &mut GameState, side: Side, list: &[CardIdx]) {
    for &c in list {
        predict_unique(st, side, c.into(), true);
    }
}

/// 把存着的牌全部排进预计产物。
fn add_stored(st: &mut GameState, a: &Action) {
    let stored = a
        .source(st)
        .map(|e| e.info.stored_cards.clone())
        .unwrap_or_default();
    for c in stored {
        match c {
            StoredCard::Card(c) => add_card(st, c, 1),
            StoredCard::Entity(id) => add_copy_of(st, i64::from(id), 1),
        }
    }
}

/// `TRIGGER` 块。
pub(crate) fn trigger_block(st: &mut GameState, a: &Action) {
    if let Some(card) = a.card.known() {
        trigger_card(st, a, card);
    }
    let secret = st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.trigger_keyword.as_deref() == Some("SECRET"));
    if secret
        && let Some(id) = a.source
        && let Some(side) = a.source_side(st)
    {
        secret_triggered(st, side, id);
    }
}

fn trigger_card(st: &mut GameState, a: &Action, card: CardIdx) {
    if let Some(generated) = trigger_known(card) {
        add_generated(st, generated);
        return;
    }
    let last_played = card_of(st, st.hooks.last_card_played);
    match card {
        cards::TRADE_PRINCE_GALLYWIX => {
            if let Some(c) = last_played {
                add_card(st, c, 1);
            }
            add_card(st, cards::GALLYWIXS_COIN.into(), 1);
        }
        cards::DILIGENT_NOTETAKER => {
            if let Some(c) = last_played {
                add_card(st, c, 1);
            }
        }
        cards::FROZEN_CLONE | cards::FROZEN_CLONE_CORE => add_target(st, &a.target, 2),
        cards::MOORABI
        | cards::MOORABI_CORE
        | cards::SONYA_SHADOWDANCER
        | cards::PUPPET_THEATRE => add_target(st, &a.target, 1),
        cards::SPIRIT_OF_THE_DEAD => {
            let last_dead = a
                .player_side(st)
                .and_then(|s| st.side(s).dead_minions.last())
                .and_then(|&id| card_of(st, id));
            if let Some(c) = last_dead {
                add_card(st, c, 1);
            }
        }
        cards::PLAGIARIZE | cards::PLAGIARIZE_CORE => {
            let Some(victim) = a.source_side(st).map(Side::other) else {
                return;
            };
            for id in st.side(victim).cards_played_this_turn.clone() {
                if let Some(c) = card_of(st, id) {
                    add_card(st, c, 1);
                }
            }
        }
        cards::EFFICIENT_OCTO_BOT => {
            if a.source_is(st, Side::Opponent) {
                turn_hooks::reduce_opponent_hand_cost(st, 1);
            }
        }
        cards::KEYMASTER_ALABASTER => {
            // 我方的这张由 `COPIED_FROM_ENTITY_ID` 处理。
            if a.source_is(st, Side::Opponent)
                && let Some(c) = st.player.last_drawn_card.clone()
            {
                add_card(st, c, 1);
            }
        }
        cards::EDUCATED_ELEKK => {
            if a.source(st).is_some_and(|e| e.is_in_zone(Zone::Graveyard)) {
                add_stored(st, a);
            } else if let Some(c) = last_played {
                a.store(st, c);
            }
        }
        cards::CTHUN_THE_SHATTERED => {
            // 四块碎片顺序随机，没法对到具体实体上。
            if let Some(side) = a.source_side(st) {
                predict_created(
                    st,
                    side,
                    &[
                        cards::EYE_OF_CTHUN,
                        cards::BODY_OF_CTHUN,
                        cards::MAW_OF_CTHUN,
                        cards::HEART_OF_CTHUN,
                    ],
                );
            }
        }
        cards::DRAGON_SOUL_SHATTERED => {
            if let Some(side) = a.source_side(st) {
                predict_created(
                    st,
                    side,
                    &[
                        cards::BLACK_ASPECT_ESSENCE,
                        cards::BLUE_ASPECT_ESSENCE,
                        cards::BRONZE_ASPECT_ESSENCE,
                        cards::GREEN_ASPECT_ESSENCE,
                        cards::RED_ASPECT_ESSENCE,
                        cards::STORM_ASPECT_ESSENCE,
                    ],
                );
            }
        }
        cards::HELYA_ENCHANTMENT => {
            if let Some(plague) = st.hooks.last_plague_drawn.pop() {
                add_card(st, plague, 1);
            }
        }
        cards::COMMANDER_SIVARA | cards::TIDEPOOL_PUPIL => {
            let spell = st
                .parser
                .blocks
                .parent()
                .map(|b| b.card.clone())
                .filter(|c| c.card().is_some_and(|c| c.card_type() == CardType::Spell));
            if let Some(c) = spell
                && a.source(st).is_some_and(|e| e.info.stored_cards.len() < 3)
            {
                a.store(st, c);
            }
        }
        cards::RANGARI_SCOUT => {
            // 发现的选项往往本身就是复制品，追到原件。
            let chosen = st.hooks.last_discover_choice;
            let original = st
                .entities
                .get_i64(chosen)
                .map(|e| e.tag(GameTag::CopiedFromEntityId))
                .filter(|&id| id > 0)
                .unwrap_or(chosen);
            st.hooks.last_discover_choice = original;
            add_copy_of(st, original, 1);
        }
        _ => {}
    }
}

/// `POWER` 块。
pub(crate) fn power_block(st: &mut GameState, a: &Action) {
    let Some(card) = a.card.known() else {
        return;
    };
    if let Some(generated) = power_known(card) {
        add_generated(st, generated);
        return;
    }
    match card {
        cards::SIGHTLESS_WATCHER_CORE
        | cards::SIGHTLESS_WATCHER_LEGACY
        | cards::AMBASSADOR_FAELIN => {
            // 旧版拿玩家**实体** id 当控制者比较，几乎从不成立，12-12 拍板修正。
            if a.source_side(st) == Some(Side::Player) {
                forget_deck_order(st);
            }
        }
        cards::GANG_UP
        | cards::DIRE_FRENZY
        | cards::LAB_RECRUITER
        | cards::SATHROVARR
        | cards::NORTHSHIRE_FARMER => add_target(st, &a.target, 3),
        cards::RECYCLE
        | cards::MANIC_SOULCASTER
        | cards::ZOLA_THE_GORGON
        | cards::ZOLA_THE_GORGON_1810
        | cards::SPLINTERGRAFT
        | cards::BALEFUL_BANKER
        | cards::DOLLMASTER_DORIAN
        | cards::SEANCE
        | cards::MARK_OF_THE_SPIKESHELL
        | cards::DRAGON_BREEDER
        | cards::COLD_STORAGE
        | cards::POWER_CHORD_SYNCHRONIZE
        | cards::SHADOWCASTER
        | cards::SHATTERED_REFLECTIONS
        | cards::TOGWAGGLES_SCHEME
        | cards::SHADOW_HUNTER_VOLJIN
        | cards::CELESTIAL_PROJECTIONIST => add_target(st, &a.target, 1),
        cards::BOOTSTRAP_SUNKENEER => {
            if !a.target.is_none() {
                let known = KnownCard {
                    card: a.target.clone(),
                    location: DeckLocation::Bottom,
                    ..KnownCard::default()
                };
                add_known(st, 1, known);
            }
        }
        cards::ALDOR_ATTENDANT | cards::ALDOR_TRUTHSEEKER => {
            if let Some(side) = a.source_side(st) {
                let change = if card == cards::ALDOR_ATTENDANT { 1 } else { 2 };
                st.side_mut(side).libram_reduction += change;
            }
        }
        cards::FIZZLES_SNAPSHOT | cards::REPACKAGED_BOX => add_stored(st, a),
        cards::SLIME_EM => snapshot_slimed_minions(st),
        cards::MARIN_THE_MANAGER => {
            if a.source_is(st, Side::Opponent) {
                predict_created(
                    st,
                    Side::Opponent,
                    &[
                        cards::TOLINS_GOBLET_TOKEN,
                        cards::GOLDEN_KOBOLD_TOKEN,
                        cards::WONDROUS_WAND_TOKEN,
                        cards::ZAROGS_CROWN_TOKEN,
                    ],
                );
            }
        }
        cards::ASTRAL_VIGILANT => {
            if let Some(c) = opponents_last_draenei(st) {
                add_card(st, c, 1);
            }
        }
        cards::WARMASTER_BLACKHORN => {
            if let Some(b) = st.parser.blocks.current_mut() {
                b.hide_show_entities = true;
            }
        }
        cards::WIZENED_TRUTHSEEKER => {
            if a.source_is(st, Side::Player) {
                turn_hooks::reset_opponent_hand_cost(st);
            }
        }
        cards::HEMET_JUNGLE_HUNTER => {
            if let Some(side) = a.player_side(st) {
                remove_predictions_costing(st, side, 3);
            }
        }
        cards::LATORVIUS => {
            if a.source_is(st, Side::Opponent) {
                predict_created(
                    st,
                    Side::Opponent,
                    &[
                        cards::BARNABUS,
                        cards::QUEEN_CARNASSA,
                        cards::TIME_WARP,
                        cards::GALVADON,
                        cards::AMARA,
                        cards::CRYSTAL_CORE,
                        cards::MEGAFIN,
                        cards::NETHER_PORTAL,
                        cards::SULFURAS,
                    ],
                );
            }
        }
        cards::REWIND_TIMELINE_TOKEN => {
            st.rewind_requested |= st.last_play_block_time.is_some();
        }
        _ => {
            if let Some((spec, count)) = created_by(card) {
                add_card(st, spec.into(), count);
            } else {
                hero_power(st, card);
            }
        }
    }
}

/// 产物随机、只知道共同特征的牌（旧版 `FakeCard`）。
fn created_by(card: CardIdx) -> Option<(FakeCardSpec, usize)> {
    let mut f = FakeCardSpec::new(card);
    let count = match card {
        cards::SKY_MOTHER_AVIANA => {
            f.cost = Some(1);
            f.card_type = Some(CardType::Minion);
            f.rarity = Some(Rarity::Legendary);
            f.set_tag(GameTag::Elite, 1);
            10
        }
        cards::BLASTEROID => {
            f.card_type = Some(CardType::Spell);
            f.set_tag(GameTag::SpellSchool, i64::from(SpellSchool::Fire.to_u32()));
            5
        }
        cards::ACADEMIC_ESPIONAGE | cards::AGENCY_ESPIONAGE => {
            f.cost = Some(1);
            10
        }
        cards::AZSHARAS_TRIUMPH => {
            f.card_type = Some(CardType::Minion);
            5
        }
        cards::ENTHRALL => {
            f = FakeCardSpec::new(cards::DEATHWING_WORLDBREAKER);
            f.cost = Some(1);
            f.card_type = Some(CardType::Minion);
            f.rarity = Some(Rarity::Legendary);
            f.set_tag(GameTag::Elite, 1);
            f.set_tag(GameTag::Cardrace, i64::from(Race::Dragon.to_u32()));
            5
        }
        _ => return None,
    };
    Some((f, count))
}

/// 没有特例的 `POWER` 块：是英雄技能就计一次。
fn hero_power(st: &mut GameState, card: CardIdx) {
    if hs_carddb::db().card(card).card_type() != CardType::HeroPower {
        return;
    }
    let current = |e: Option<&Entity>| e.is_some_and(|e| e.tag(GameTag::CurrentPlayer) == 1);
    let ours = current(st.player_entity());
    let opponents = current(st.opponent_entity());
    if !(ours && !st.hooks.player_used_hero_power
        || opponents && !st.hooks.opponent_used_hero_power)
    {
        return;
    }
    if ours {
        st.player.hero_power_count += 1;
        secrets::hero_power(st);
        st.hooks.player_used_hero_power = true;
    } else {
        st.opponent.hero_power_count += 1;
        st.hooks.opponent_used_hero_power = true;
    }
}

/// 灵质处决：法术消灭随从之前记下双方场面（贵的在前）。
fn snapshot_slimed_minions(st: &mut GameState) {
    st.hooks.slimed_minions.clear();
    for side in [Side::Player, Side::Opponent] {
        let id = st.side(side).id;
        if id <= 0 {
            continue;
        }
        let mut minions: Vec<EntityCardRef> = st
            .side_in_zone(side, Zone::Play)
            .filter(|e| e.is_minion() && !e.latest_card().is_none())
            .map(|e| e.latest_card().clone())
            .collect();
        minions.sort_by_key(|c| std::cmp::Reverse(c.card().map_or(0, |c| c.cost())));
        st.hooks.slimed_minions.insert(id, minions);
    }
}

/// 星域戒卫：对手最后打出的、带关键词的德莱尼（星舰按部件合起来的关键词算）。
fn opponents_last_draenei(st: &GameState) -> Option<EntityCardRef> {
    st.opponent
        .cards_played_this_match
        .iter()
        .rev()
        .filter_map(|&id| st.entities.get(id))
        .find_map(|e| {
            let latest = e.latest_card();
            let card = latest.card()?;
            let has_mechanics = if latest.known().is_some_and(cards::is_starship) {
                e.info.stored_cards.iter().any(|c| match c {
                    StoredCard::Card(c) => c.card().is_some_and(|c| c.mechanics().next().is_some()),
                    StoredCard::Entity(_) => false,
                })
            } else {
                card.mechanics().next().is_some()
            };
            (has_mechanics && card.races().any(|r| r == Race::Draenei)).then(|| {
                // 星舰给的是它自己的卡，其余给变形后的卡。
                if latest.known().is_some_and(cards::is_starship) {
                    e.card.clone()
                } else {
                    latest.clone()
                }
            })
        })
}

// ---- BLOCK_END ----

/// 块结束时的特例（弹栈之前调用）。
pub(crate) fn block_end(st: &mut GameState) {
    let reveal = st.hooks.chameleos_reveal.take();
    let Some(block) = st.parser.blocks.current() else {
        return;
    };
    // 变色龙卡米洛斯变成了对手手里的一张牌。
    if let Some((id, card)) = reveal
        && block.is_type("TRIGGER")
        && block
            .card
            .is_any(&[cards::CHAMELEOS_SHIFTING, cards::CHAMELEOS])
        && st
            .entities
            .get(id)
            .is_some_and(|e| e.has(GameTag::Shifting))
    {
        predict_unique(st, Side::Opponent, card, false);
        return;
    }
    let curses = block.is_type("POWER")
        && block.card.is_any(&[
            cards::DRAGGED_BELOW,
            cards::SIRAKESS_CULTIST,
            cards::ABYSSAL_WAVE,
            cards::ZAQUL,
        ]);
    if curses && let Some(source) = block_source(st) {
        let next = st
            .entities
            .iter()
            .filter(|e| e.tag(GameTag::Creator) == i64::from(source.id))
            .last()
            .map_or(0, |e| e.tag(GameTag::TagScriptDataNum1));
        let side = st.side_of(source).other();
        let p = st.side_mut(side);
        p.abyssal_curse = if next > 0 { next } else { p.abyssal_curse + 1 };
    }
}
