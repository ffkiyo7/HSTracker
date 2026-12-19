//! `Power.log` 行主分发（`LogReaderManager.processLine` + `PowerGameStateParser.handle`）。
//!
//! 分支顺序、`return` 位置与尾部（`determinePlayersFromLogIfNeeded` → `invokeQueuedActions` →
//! `resetCurrentEntity`）逐条照抄 `PowerGameStateParser.swift:96-1659`：早 `return` 的分支
//! （`GameEntity` / `Player` / `FULL_ENTITY` / `SHOW_ENTITY` / `CHANGE_ENTITY`、TRIGGER / POWER
//! 块起始卡 id 为空）不走尾部，这决定了创建期队列的排空时机。

use hs_log::power::PrintPower;
use hs_log::{BracketEntity, EntityRef, Line, PowerEvent, PowerSource, TagKey, TagValue};
use hs_model::{EntityCardRef, GameTag, LogTime, Step, Zone};

use crate::block::Block;
use crate::card_hooks::{self, Action};
use crate::state::{Entity, GameState, GuessedCardState, Side, UNKNOWN_HUMAN_PLAYER};
use crate::tag_actions::{invoke_queued_actions, tag_change, valid_card};
use crate::{cards, choices, lifecycle, player_events};

/// `LogReaderManager.processLine` 的 `.power` 分支。
pub(crate) fn handle_power_line(st: &mut GameState, line: &Line<'_, PowerEvent<'_>>) {
    let content = line.content;
    if content.starts_with("GameState.") {
        let is_choice = matches!(&line.event, PowerEvent::Choice(ev) if choices::handle(st, ev));
        if !is_choice {
            choices::flush(st);
        }
        match &line.event {
            PowerEvent::Print(PowerSource::GameState, PrintPower::CreateGame) => {
                // 上一局已结束（或引擎刚建）时这是新对局，从第 0 段数起；对局进行中再见到是重连，段号 + 1。
                // 连续喂多局时不这样清零，第二局起的 Rewind / 检查点会带着上一局累计的段号（T2-09 Q10）。
                st.create_game_count = if st.game_ended {
                    1
                } else {
                    st.create_game_count + 1
                };
                lifecycle::clear_log_game_info(st);
            }
            PowerEvent::GameInfo(info) => lifecycle::handle_game_info(st, info),
            _ => {}
        }
        return;
    }
    if content.starts_with("PowerProcessor.EndCurrentTaskList") {
        choices::flush(st);
        if let PowerEvent::EndCurrentTaskList(task_list) = line.event {
            choices::end_task_list(st, task_list);
        }
        return;
    }
    parser_handle(st, &line.event, content, line.time);
    choices::flush(st);
}

/// 旧版正则的 `value=(\w+)`：值必须以单词字符开头（负数不匹配）。
fn word_value(v: &TagValue<'_>) -> bool {
    v.raw
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// 旧版 `TagChangeHandler.parseEntity(...).id`：方括号形态取 `id=`，纯数字直接用。
pub(crate) fn ref_id(r: &EntityRef<'_>) -> Option<u32> {
    match r {
        EntityRef::Id(id) => Some(id.0),
        EntityRef::Bracket(b) => Some(b.id.0),
        EntityRef::Name(s) if s.starts_with('[') => regex_id(s),
        _ => None,
    }
}

/// `id=(\d+)` 的第一个匹配。
fn regex_id(s: &str) -> Option<u32> {
    let mut rest = s;
    while let Some(i) = rest.find("id=") {
        let tail = &rest[i + 3..];
        let digits: &str = &tail[..tail.bytes().take_while(u8::is_ascii_digit).count()];
        if !digits.is_empty() {
            return digits.parse().ok();
        }
        rest = tail;
    }
    None
}

fn bracket<'a>(r: &EntityRef<'a>) -> Option<BracketEntity<'a>> {
    match r {
        EntityRef::Bracket(b) => Some(*b),
        _ => None,
    }
}

/// `PowerGameStateParser.handle(logLine:)`。
fn parser_handle(st: &mut GameState, ev: &PowerEvent<'_>, content: &str, time: LogTime) {
    let mut creation_tag = false;
    let mut inside_history_target = false;
    let mut inside_burned_card = false;

    if let PowerEvent::Print(_, p) = ev {
        match p {
            PrintPower::GameEntity { id } => {
                let id = id.0;
                if !st.entities.contains(id) {
                    let mut e = Entity::new(id);
                    e.name = Some(Box::from("GameEntity"));
                    st.entities.insert(e);
                }
                st.parser.current_entity_id = id;
                if st.determined_players() {
                    invoke_queued_actions(st);
                }
                return;
            }
            PrintPower::Player { id, .. } => {
                let id = id.0;
                if !st.entities.contains(id) {
                    st.entities.insert(Entity::new(id));
                }
                st.parser.current_entity_id = id;
                if st.determined_players() {
                    invoke_queued_actions(st);
                }
                return;
            }
            // 旧版 `TagChangeRegex` 要求 `value=(\w+)`：负数值整行不匹配，落到尾部当普通行。
            PrintPower::TagChange {
                entity, tag, value, ..
            } if word_value(value) => {
                handle_tag_change_line(st, entity, tag, value);
            }
            PrintPower::FullEntityUpdating { entity, card_id } => {
                if let Some(b) = bracket(entity) {
                    let Some(zone) = Zone::from_log_name(b.zone) else {
                        return;
                    };
                    full_entity(st, b.id.0, zone, card_id);
                    return;
                }
                // 切不开的方括号：旧版正则要求 `id=` / `zone=` 都在，按不匹配处理，落到尾部。
            }
            PrintPower::ShowEntity { entity, card_id } => {
                updating_entity(st, entity, card_id, true);
                return;
            }
            PrintPower::ChangeEntity { entity, card_id } => {
                updating_entity(st, entity, card_id, false);
                return;
            }
            // `CACHED_TAG_FOR_DORMANT_CHANGE Entity=… tag=… value=…` 不含 `TAG_CHANGE Entity=`，旧版落到
            // `CreationTagRegex`，按创建期标签写给 `currentEntityId`（通常是 0，会凭空建出实体 0）。
            PrintPower::CachedTagForDormantChange { tag, value, .. } if word_value(value) => {
                creation_tag_line(st, tag, value);
                creation_tag = true;
            }
            PrintPower::Tag { tag, value }
                if !content.contains("HIDE_ENTITY") && word_value(value) =>
            {
                creation_tag_line(st, tag, value);
                creation_tag = true;
            }
            // 只动隐藏标记等；区域由随后的 `TAG_CHANGE` 改。
            PrintPower::HideEntity { entity, .. } => {
                if let Some(id) = ref_id(entity) {
                    card_hooks::hide_entity(st, id);
                }
            }
            PrintPower::ShuffleDeck { player_id } => {
                if i64::from(player_id.0) == st.player.id {
                    card_hooks::forget_deck_order(st);
                }
            }
            PrintPower::MetaData { meta, .. } => {
                // 旧版用 `contains("Meta=…")`：`HISTORY_TARGET_DONT_DUPLICATE_UNTIL_END` 也算。
                if meta.starts_with("OVERRIDE_HISTORY") {
                    override_history(st);
                } else if meta.starts_with("HISTORY_TARGET") {
                    st.parser.in_meta_history_target = true;
                    inside_history_target = true;
                } else if meta.starts_with("BURNED_CARD") {
                    st.parser.in_meta_burned_card = true;
                    inside_burned_card = true;
                }
            }
            PrintPower::MetaInfo { entity, .. } => {
                // `MetaInfoRegex` 取方括号里的 `id=` 或纯数字。
                let id = ref_id(entity);
                if st.parser.in_meta_burned_card {
                    if let Some(id) = id {
                        card_hooks::burned_card(st, id);
                    }
                    inside_burned_card = true;
                }
                if st.parser.in_meta_history_target {
                    if let Some(id) = id {
                        card_hooks::history_target(st, id);
                    }
                    inside_history_target = true;
                }
            }
            PrintPower::SubSpellStart { source, .. } => card_hooks::sub_spell(st, source.0),
            _ => {}
        }
    }
    st.parser.in_meta_history_target = inside_history_target;
    st.parser.in_meta_burned_card = inside_burned_card;

    if content.contains("End Spectator") && st.is_in_menu {
        st.game_ended = true;
        lifecycle::game_end(st);
    } else if content.contains("BLOCK_START") {
        if !block_start(st, ev, content, time) {
            return;
        }
    } else if content.contains("CREATE_GAME") {
        parser_reset(st);
    } else if content.contains("BLOCK_END") {
        block_end(st);
    }

    if st.is_in_menu {
        return;
    }
    if !creation_tag && !st.determined_players() {
        lifecycle::determine_players_from_log(st);
    }
    if !creation_tag && st.determined_players() {
        invoke_queued_actions(st);
    }
    if !creation_tag {
        st.parser.current_entity_id = 0;
    }
}

/// 创建期标签行（`CreationTagRegex`）：写给 `currentEntityId`，动作排队。
fn creation_tag_line(st: &mut GameState, tag: &TagKey<'_>, value: &TagValue<'_>) {
    if let TagKey::Known(tag) = tag {
        let id = st.parser.current_entity_id;
        tag_change(st, *tag, id, value.value, true);
        card_hooks::triangulate_tag(st, *tag, value.value);
    }
}

/// `TAG_CHANGE Entity=… tag=… value=…`（含按名字暂存的 `tmpEntities`）。
fn handle_tag_change_line(
    st: &mut GameState,
    entity: &EntityRef<'_>,
    tag: &TagKey<'_>,
    value: &TagValue<'_>,
) {
    let known = match tag {
        TagKey::Known(t) => Some(*t),
        TagKey::Unknown(_) => None,
    };
    let raw: String = match entity {
        EntityRef::Id(id) => {
            if let Some(t) = known {
                tag_change(st, t, id.0, value.value, false);
            }
            return;
        }
        EntityRef::Bracket(b) => {
            if let Some(t) = known {
                tag_change(st, t, b.id.0, value.value, false);
            }
            return;
        }
        EntityRef::GameEntity => "GameEntity".to_owned(),
        EntityRef::Name(s) => s.replace("UNKNOWN ENTITY ", ""),
    };
    // 旧版：`[` 开头且 parseEntity 认出任一字段就按实体处理（没有 id 就什么都不做）。
    if raw.starts_with('[') && raw.contains('=') {
        if let (Some(id), Some(t)) = (regex_id(&raw), known) {
            tag_change(st, t, id, value.value, false);
        }
        return;
    }
    let named = st
        .entities
        .iter()
        .find(|e| e.name.as_deref() == Some(raw.as_str()))
        .map(|e| e.id);
    if let Some(id) = named {
        if let Some(t) = known {
            tag_change(st, t, id, value.value, false);
        }
        return;
    }

    let players: Vec<u32> = st
        .entities
        .iter()
        .filter(|e| e.has(GameTag::PlayerId))
        .take(2)
        .map(|e| e.id)
        .collect();
    let name_blank = |st: &GameState, id: u32| {
        st.entities
            .get(id)
            .is_none_or(|e| e.name.as_deref().is_none_or(|n| n.trim().is_empty()))
    };
    let unnamed: Vec<u32> = players
        .iter()
        .copied()
        .filter(|&id| name_blank(st, id))
        .collect();
    let unknown_human = players.iter().copied().find(|&id| {
        st.entities
            .get(id)
            .is_some_and(|e| e.name.as_deref() == Some(UNKNOWN_HUMAN_PLAYER))
    });
    let mut target: Option<u32> = None;
    if unnamed.is_empty() && unknown_human.is_some() {
        target = unknown_human;
    }

    // tmpEntities 里找同名的，没有就新建（不管标签认不认识，旧版都先建）。
    let tmp_idx = match st
        .parser
        .tmp_entities
        .iter()
        .position(|e| e.name.as_deref() == Some(raw.as_str()))
    {
        Some(i) => i,
        None => {
            let mut tmp = Entity::new(st.parser.tmp_entities.len() as u32 + 1);
            tmp.name = Some(Box::from(raw.as_str()));
            st.parser.tmp_entities.push(tmp);
            st.parser.tmp_entities.len() - 1
        }
    };

    let Some(t) = known else {
        return;
    };
    let tag_value = value.value;
    if unnamed.len() == 1 {
        target = Some(unnamed[0]);
    } else if unnamed.len() == 2 && t == GameTag::CurrentPlayer && tag_value == 0 {
        target = st
            .entities
            .iter()
            .find(|e| e.has(GameTag::CurrentPlayer))
            .map(|e| e.id);
    } else if t == GameTag::HeroEntity
        && let Some(bob) = players.iter().copied().find(|&id| {
            st.entities
                .get(id)
                .is_some_and(|e| e.has(GameTag::BaconDummyPlayer))
        })
    {
        target = Some(bob);
    }

    let mut tmp_removed = false;
    if let Some(id) = target {
        let tmp = st.parser.tmp_entities.remove(tmp_idx);
        tmp_removed = true;
        if let Some(e) = st.entities.get_mut(id) {
            e.name = tmp.name.clone();
        }
        for &(gt, v) in tmp.tags() {
            tag_change(st, gt, id, v, false);
        }
        tag_change(st, t, id, tag_value, false);
    }

    if !tmp_removed {
        let tmp = &mut st.parser.tmp_entities[tmp_idx];
        tmp.set_tag(t, tag_value);
        let tmp_name = tmp.name.clone().unwrap_or_default();
        // 名字对上对手，或是匿名对手（我方有名、对手无名）时归对手。
        let player_id = if *st.player.name == *tmp_name {
            Some(st.player.id)
        } else if *st.opponent.name == *tmp_name
            || (&*tmp_name == UNKNOWN_HUMAN_PLAYER
                && !st.player.name.is_empty()
                && st.opponent.name.is_empty())
        {
            Some(st.opponent.id)
        } else {
            None
        };
        let player_entity = player_id.and_then(|pid| {
            st.entities
                .iter()
                .find(|e| e.tag(GameTag::PlayerId) == pid)
                .map(|e| e.id)
        });
        if let Some(id) = player_entity {
            let tmp = st.parser.tmp_entities.remove(tmp_idx);
            if let Some(e) = st.entities.get_mut(id) {
                e.name = tmp.name.clone();
            }
            for &(gt, v) in tmp.tags() {
                tag_change(st, gt, id, v, false);
            }
        }
    }
}

/// `FULL_ENTITY - Updating …`（`PowerGameStateParser.swift:237-420`）。
fn full_entity(st: &mut GameState, id: u32, zone: Zone, raw_card_id: &str) {
    let logged = valid_card(raw_card_id);
    let existed = st.entities.contains(id);
    if !existed {
        card_hooks::create_entity(st, id, zone, logged.clone());
    }
    st.parser.current_entity_id = id;
    if st.determined_players() {
        invoke_queued_actions(st);
    }
    if zone == Zone::Removedfromgame {
        // 猜出来的卡也算。
        let card = match st.entities.get(id) {
            Some(e) if !existed => e.card.clone(),
            _ => logged,
        };
        card_hooks::tourist(st, zone, &card);
    }
}

/// `SHOW_ENTITY` / `CHANGE_ENTITY - Updating Entity=… CardID=…`（`PowerGameStateParser.swift:421-596`）。
fn updating_entity(st: &mut GameState, entity: &EntityRef<'_>, raw_card_id: &str, show: bool) {
    let card = valid_card(raw_card_id);
    let Some(id) = ref_id(entity) else {
        return;
    };
    let e = st.entities.get_or_insert(id);
    if e.info.card_before_reveal.is_none() && !e.card.is_none() && e.card != card {
        e.info.card_before_reveal = e.card.clone();
    }
    if e.card.is_none()
        || e.has(GameTag::BaconIsMagicItemDiscover)
        || e.has(GameTag::BaconTrinket)
        || e.has(GameTag::BaconHeroCanBeDrafted)
        || e.has(GameTag::BaconSkin)
        || matches!(e.card, EntityCardRef::Fake(_))
    {
        e.card = card.clone();
    }
    e.set_latest_card(card.clone());
    if show {
        show_entity(st, id, &card);
    }
    card_hooks::fill_copies(st, id);
    if !show && let Some(e) = st.entities.get_mut(id) {
        if e.info.original_entity_was_created.is_none() {
            e.info.original_entity_was_created = Some(e.info.created);
        }
        if e.tag(GameTag::TransformedFromCard) == cards::CHAMELEOS_DBF_ID {
            st.hooks.chameleos_reveal = Some((id, card));
        }
    }
    st.parser.current_entity_id = id;
    if !st.determined_players() {
        lifecycle::determine_players_from_log(st);
    }
    if st.determined_players() {
        invoke_queued_actions(st);
    }
    if st.joust_reveals > 0
        && let Some(e) = st.entities.get(id)
        && let Some(side) = [Side::Opponent, Side::Player]
            .into_iter()
            .find(|&s| st.is_controlled_by_side(e, s))
    {
        player_events::joust(st, side, id);
    }
}

fn show_entity(st: &mut GameState, id: u32, card: &EntityCardRef) {
    card_hooks::before_show(st, id, card);
    let before_mulligan = st
        .game_entity()
        .map_or(i64::from(Step::MainBegin.to_u32()), |g| {
            g.tag(GameTag::Step)
        })
        < i64::from(Step::BeginMulligan.to_u32());
    let hide_for_block = st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.hide_show_entities);
    let forge = card_hooks::revealed_by_opponent_forge(st, id);
    if let Some(e) = st.entities.get_mut(id) {
        if e.info.guessed_card_state != GuessedCardState::None {
            e.info.guessed_card_state = GuessedCardState::Revealed;
        }
        let should_hide =
            hide_for_block && !e.info.revealed_on_history && !e.has(GameTag::DisplayedCreator);
        e.info.hidden = should_hide || before_mulligan || forge;
    }
    card_hooks::after_show(st, id);
}

/// `META_DATA - Meta=OVERRIDE_HISTORY`。
fn override_history(st: &mut GameState) {
    let player_id = st.player.id;
    let Some(block) = st.parser.blocks.current() else {
        return;
    };
    let source = st.entities.get(block.source_entity_id);
    let is_player_hemet = block.card_is(cards::HEMET_JUNGLE_HUNTER)
        && source.is_some_and(|e| e.is_controlled_by(player_id));
    if !is_player_hemet && let Some(b) = st.parser.blocks.current_mut() {
        b.hide_show_entities = true;
    }
}

/// `BLOCK_START`。返回 `false` 表示旧版在此 `return`，跳过尾部。
fn block_start(st: &mut GameState, ev: &PowerEvent<'_>, content: &str, time: LogTime) -> bool {
    // BlockStartRegex 只在 `Entity=` 是方括号实体时匹配。
    let matched = match ev {
        PowerEvent::Print(
            _,
            PrintPower::BlockStart {
                block_type,
                entity: EntityRef::Bracket(b),
                effect_card_id,
                target,
                trigger_keyword,
                ..
            },
        ) => Some((*block_type, *b, *effect_card_id, *target, *trigger_keyword)),
        _ => None,
    };
    st.parser.max_block_id += 1;
    let mut block = Block {
        id: st.parser.max_block_id,
        ..Block::default()
    };
    if let Some((block_type, b, _, target, keyword)) = matched {
        block.block_type = Some(Box::from(block_type));
        block.card = EntityCardRef::from_log(b.card_id);
        block.trigger_keyword = keyword.map(Box::from);
        block.target =
            bracket(&target).map_or(EntityCardRef::None, |t| EntityCardRef::from_log(t.card_id));
    }
    // secretsManager.onNewBlock：阶段 3。
    st.parser.blocks.push(block);

    if let Some((block_type, b, effect, ..)) = matched {
        if block_type == "PLAY" {
            st.last_play_block_time = Some(time);
            return true;
        }
        if block_type == "TRIGGER" || block_type == "POWER" {
            let source_id = b.id.0;
            if let Some(cur) = st.parser.blocks.current_mut() {
                cur.source_entity_id = source_id;
            }
            let logged = EntityCardRef::from_log(b.card_id);
            if logged.is_none() {
                return false;
            }
            let source = st.entities.get(source_id);
            let mut action = Action {
                card: source.map_or_else(|| logged.clone(), |e| e.card.clone()),
                source: source.map(|e| e.id),
                target: st
                    .parser
                    .blocks
                    .current()
                    .map_or(EntityCardRef::None, |b| b.target.clone()),
                player: i64::from(b.player),
            };
            if action.card.is_none() {
                return false;
            }
            if action.card.is(cards::SHUDDERWOCK) {
                // 沙德沃克重放战吼：按被重放的那张算。
                action.card = EntityCardRef::from_log(effect);
            }
            if action.card.is(cards::SHADOW_REFLECTION) {
                action.card = logged;
            }
            if block_type == "TRIGGER" {
                card_hooks::trigger_block(st, &action);
            } else {
                card_hooks::power_block(st, &action);
            }
            return true;
        }
    }
    if content.contains("BlockType=JOUST") {
        st.joust_reveals = 2;
    } else if content.contains("BlockType=REVEAL_CARD") {
        st.joust_reveals = 1;
    } else if st.game_trigger_count == 0
        && content.contains("BLOCK_START BlockType=TRIGGER Entity=GameEntity")
    {
        st.game_trigger_count += 1;
    }
    true
}

/// `BLOCK_END`。
fn block_end(st: &mut GameState) {
    if st.game_trigger_count < 10 && st.game_entity().is_some_and(|g| g.has(GameTag::Turn)) {
        st.game_trigger_count += 10;
        invoke_queued_actions(st);
        st.setup_done = true;
    }
    if st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.is_type("JOUST") || b.is_type("REVEAL_CARD"))
    {
        invoke_queued_actions(st);
        st.joust_reveals = 0;
    }
    card_hooks::block_end(st);
    st.parser.blocks.pop();
    let id = st.parser.current_entity_id;
    if let Some(e) = st.entities.get_mut(id) {
        e.info.has_outstanding_tag_changes = false;
    }
}

/// PowerTaskList `CREATE_GAME`：`PowerGameStateParser.reset()`。
fn parser_reset(st: &mut GameState) {
    st.parser.tmp_entities.clear();
    st.parser.queue.clear();
    st.parser.max_block_id = 0;
    st.parser.blocks.clear();
    st.parser.current_entity_id = 0;
}

/// 供外部判断：本行是不是 PowerTaskList 的 `BLOCK_START BlockType=PLAY`（正则能匹配的那种）。
pub(crate) fn is_matched_play_block_start(line: &Line<'_, PowerEvent<'_>>) -> bool {
    !line.content.starts_with("GameState.")
        && !line
            .content
            .starts_with("PowerProcessor.EndCurrentTaskList")
        && matches!(
            line.event,
            PowerEvent::Print(
                _,
                PrintPower::BlockStart {
                    block_type: "PLAY",
                    entity: EntityRef::Bracket(_),
                    ..
                }
            )
        )
}
