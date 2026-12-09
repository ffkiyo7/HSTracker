//! `Power.log` 行主分发（`LogReaderManager.processLine` + `PowerGameStateParser.handle`）。
//!
//! 分支顺序、`return` 位置与尾部（`determinePlayersFromLogIfNeeded` → `invokeQueuedActions` →
//! `resetCurrentEntity`）逐条照抄 `PowerGameStateParser.swift:96-1659`：早 `return` 的分支
//! （`GameEntity` / `Player` / `FULL_ENTITY` / `SHOW_ENTITY` / `CHANGE_ENTITY`、TRIGGER / POWER
//! 块起始卡 id 为空）不走尾部，这决定了创建期队列的排空时机。

use hs_log::power::PrintPower;
use hs_log::{BracketEntity, EntityRef, Line, PowerEvent, PowerSource, TagKey, TagValue};
use hs_model::{GameTag, LogTime, Step, Zone};

use crate::block::Block;
use crate::cards;
use crate::lifecycle;
use crate::state::{Entity, GameState, UNKNOWN_HUMAN_PLAYER};
use crate::tag_actions::{ensure_valid_card_id, invoke_queued_actions, tag_change};

/// `LogReaderManager.processLine` 的 `.power` 分支。
pub(crate) fn handle_power_line(st: &mut GameState, line: &Line<'_, PowerEvent<'_>>) {
    let content = line.content;
    if content.starts_with("GameState.") {
        // choicesHandler：选择 / 发现面板（T2-07 / 阶段 3）。
        match &line.event {
            PowerEvent::Print(PowerSource::GameState, PrintPower::CreateGame) => {
                st.create_game_count += 1;
                lifecycle::clear_log_game_info(st);
            }
            PowerEvent::GameInfo(info) => lifecycle::handle_game_info(st, info),
            _ => {}
        }
        return;
    }
    if content.starts_with("PowerProcessor.EndCurrentTaskList") {
        // choicesHandler only。
        return;
    }
    parser_handle(st, &line.event, content, line.time);
}

/// 旧版正则的 `value=(\w+)`：值必须以单词字符开头（负数不匹配）。
fn word_value(v: &TagValue<'_>) -> bool {
    v.raw
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// 旧版 `TagChangeHandler.parseEntity(...).id`：方括号形态取 `id=`，纯数字直接用。
fn ref_id(r: &EntityRef<'_>) -> Option<u32> {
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
                if let TagKey::Known(tag) = tag {
                    let id = st.parser.current_entity_id;
                    tag_change(st, *tag, id, value.value, true);
                }
                creation_tag = true;
            }
            PrintPower::Tag { tag, value }
                if !content.contains("HIDE_ENTITY") && word_value(value) =>
            {
                if let TagKey::Known(tag) = tag {
                    let id = st.parser.current_entity_id;
                    tag_change(st, *tag, id, value.value, true);
                }
                creation_tag = true;
            }
            PrintPower::HideEntity { entity, .. } => hide_entity(st, entity),
            PrintPower::ShuffleDeck { .. } => {
                // player.shuffleDeck / handlePlayerDredge：T2-06 / T2-07。
            }
            PrintPower::MetaData { meta, .. } => {
                if *meta == "OVERRIDE_HISTORY" {
                    override_history(st);
                } else if *meta == "HISTORY_TARGET" {
                    st.parser.in_meta_history_target = true;
                    inside_history_target = true;
                } else if *meta == "BURNED_CARD" {
                    st.parser.in_meta_burned_card = true;
                    inside_burned_card = true;
                }
            }
            PrintPower::MetaInfo { entity, .. } => {
                if st.parser.in_meta_burned_card {
                    // Godfrey 的虚空：T2-06。
                    inside_burned_card = true;
                }
                if st.parser.in_meta_history_target {
                    if let Some(id) = meta_info_id(entity)
                        && let Some(e) = st.entities.get_mut(id)
                    {
                        e.info.hidden = &*e.card_id == cards::KING_LLANE_TOKEN;
                        // Commander Beatrix：T2-06。
                    }
                    inside_history_target = true;
                }
            }
            // SUB_SPELL_START：战棋 / Godfrey / Bottomless Toy Chest，T2-06。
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

/// `Info[n] = …`：`MetaInfoRegex` 取方括号里的 `id=` 或纯数字。
fn meta_info_id(r: &EntityRef<'_>) -> Option<u32> {
    ref_id(r)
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
/// `_zone` 留给 T2-06（`entitiesCreatedInDeck`）。
fn full_entity(st: &mut GameState, id: u32, _zone: Zone, raw_card_id: &str) {
    if !st.entities.contains(id) {
        // 卡 id 为空时按 knownCardIds / Tolin's Goblet / Beatrix 猜卡：T2-06。
        let card_id = ensure_valid_card_id(raw_card_id);
        let mut e = Entity::new(id);
        e.card_id = Box::from(card_id);
        st.entities.insert(e);
        // entitiesCreatedInDeck / Beatrix / Godfrey / 战棋：T2-06。
        if card_id.to_uppercase().contains("HERO")
            && let Some(b) = st.parser.blocks.current_mut()
        {
            b.has_full_entity_hero_packets = true;
        }
    }
    st.parser.current_entity_id = id;
    if st.determined_players() {
        invoke_queued_actions(st);
    }
    // Tourist 预测：T2-06。
}

/// `SHOW_ENTITY` / `CHANGE_ENTITY - Updating Entity=… CardID=…`（`PowerGameStateParser.swift:421-596`）。
fn updating_entity(st: &mut GameState, entity: &EntityRef<'_>, raw_card_id: &str, show: bool) {
    let card_id = ensure_valid_card_id(raw_card_id);
    let Some(id) = ref_id(entity) else {
        return;
    };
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
    let e = st.entities.get_or_insert(id);
    let old: Box<str> = e.card_id.clone();
    if e.info
        .card_id_before_reveal
        .as_deref()
        .is_none_or(str::is_empty)
        && !old.is_empty()
        && &*old != card_id
    {
        e.info.card_id_before_reveal = Some(old.clone());
    }
    if old.trim().is_empty()
        || e.has(GameTag::BaconIsMagicItemDiscover)
        || e.has(GameTag::BaconTrinket)
        || e.has(GameTag::BaconHeroCanBeDrafted)
        || e.has(GameTag::BaconSkin)
        || old.starts_with("CREATED_BY_")
    {
        e.card_id = Box::from(card_id);
    }
    e.set_latest_card_id(card_id);
    if show {
        // revealedOnHistory 与 Forge 揭示：T2-06。
        let should_hide =
            hide_for_block && !e.info.revealed_on_history && !e.has(GameTag::DisplayedCreator);
        e.info.hidden = should_hide || before_mulligan;
        // 各卡牌特例（dredge / Fizzle / Triangulate / Repackage / Whizbang …）：T2-06。
    } else if e.info.original_entity_was_created.is_none() {
        e.info.original_entity_was_created = Some(e.info.created);
    }
    // handleCopiedCard：T2-06。
    st.parser.current_entity_id = id;
    if !st.determined_players() {
        lifecycle::determine_players_from_log(st);
    }
    if st.determined_players() {
        invoke_queued_actions(st);
    }
    // joustReveals → playerJoust / opponentJoust：面板事件（T2-07）。
}

/// `HIDE_ENTITY`（只动隐藏标记；区域由随后的 `TAG_CHANGE` 改）。
fn hide_entity(st: &mut GameState, entity: &EntityRef<'_>) {
    let Some(id) = ref_id(entity) else {
        return;
    };
    let togwaggle = st.parser.blocks.current().is_some_and(|b| {
        b.card_id_is(cards::KING_TOGWAGGLE) || b.card_id_is(cards::KINGS_RANSOM_TOKEN)
    });
    if let Some(e) = st.entities.get_mut(id)
        && togwaggle
    {
        e.info.hidden = true;
    }
    // guessedCardState / Plague / knownCardIds：T2-06。
}

/// `META_DATA - Meta=OVERRIDE_HISTORY`。
fn override_history(st: &mut GameState) {
    let player_id = st.player.id;
    let Some(block) = st.parser.blocks.current() else {
        return;
    };
    let source = st.entities.get(block.source_entity_id);
    let is_player_hemet = block.card_id_is(cards::HEMET_JUNGLE_HUNTER)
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
                ..
            },
        ) => Some((*block_type, *b, *effect_card_id, *target)),
        _ => None,
    };
    st.parser.max_block_id += 1;
    let mut block = Block {
        id: st.parser.max_block_id,
        ..Block::default()
    };
    if let Some((block_type, b, effect, target)) = matched {
        block.block_type = Some(Box::from(block_type));
        block.card_id = Some(Box::from(b.card_id));
        block.trigger_keyword = Some(Box::from(effect));
        block.target = bracket(&target)
            .filter(|t| !t.card_id.is_empty())
            .map(|t| Box::from(t.card_id));
    }
    // secretsManager.onNewBlock：阶段 3。
    st.parser.blocks.push(block);

    if let Some((block_type, b, _, _)) = matched {
        if block_type == "PLAY" {
            st.last_play_block_time = Some(time);
            return true;
        }
        if block_type == "TRIGGER" || block_type == "POWER" {
            let source_id = b.id.0;
            if let Some(cur) = st.parser.blocks.current_mut() {
                cur.source_entity_id = source_id;
            }
            let mut action_card_id: Box<str> = Box::from(b.card_id);
            if !action_card_id.trim().is_empty()
                && let Some(e) = st.entities.get(source_id)
            {
                action_card_id = e.card_id.clone();
            }
            if action_card_id.trim().is_empty() {
                return false;
            }
            // TRIGGER / POWER 的逐卡分支（knownCardIds、英雄技能、奥秘触发…）：T2-06 / 阶段 3。
            if block_type == "POWER"
                && &*action_card_id == cards::REWIND_TIMELINE_TOKEN
                && st.last_play_block_time.is_some()
            {
                st.rewind_requested = true;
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
    // Chameleos / Abyssal Curse / 战棋块末：T2-06 / 阶段 3。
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
