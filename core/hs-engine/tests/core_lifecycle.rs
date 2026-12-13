//! T2-05 引擎核心的纯单元测试（零 serde）：区块栈、创建期标签延迟队列、区域锁存、
//! `SessionState` 互斥，以及 g7 Rewind「单遍检查点回滚 == 跳过回溯区间从头干净重放」的逐字段等价。

use hs_engine::{Engine, EngineEvent, GameState, InputEvent, MatchInfo, Mode, SessionState};
use hs_log::{SessionClock, TimelineLine, lex_loading_screen, lex_power};
use hs_model::{GameTag, LogTime, Zone};

const T: &str = "D 10:00:00.0000000 ";
const PTL: &str = "PowerTaskList.DebugPrintPower() - ";

fn ptl(body: &str) -> String {
    format!("{T}{PTL}{body}\n")
}

fn lex(text: &str) -> Vec<TimelineLine<'_>> {
    let clock = SessionClock::without_start();
    lex_power(text.as_bytes(), &clock)
        .map(|r| TimelineLine::Power(r.expect("词法错误")))
        .collect()
}

fn feed(engine: &mut Engine, lines: &[TimelineLine<'_>]) {
    for l in lines {
        engine.step(InputEvent::Line(l));
    }
}

/// 开局头：GameType、GameState / PowerTaskList `CREATE_GAME`、GameEntity 与两名玩家。
fn header() -> String {
    let mut s = String::new();
    s += &format!("{T}GameState.DebugPrintPower() - CREATE_GAME\n");
    s += &format!("{T}GameState.DebugPrintGame() - GameType=GT_RANKED\n");
    s += &format!("{T}GameState.DebugPrintGame() - FormatType=FT_STANDARD\n");
    s += &ptl("    CREATE_GAME");
    s += &ptl("        GameEntity EntityID=1");
    s += &ptl("            tag=CARDTYPE value=GAME");
    s += &ptl("            tag=ZONE value=PLAY");
    s += &ptl("        Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=2]");
    s += &ptl("            tag=CONTROLLER value=1");
    s += &ptl("            tag=PLAYER_ID value=1");
    s += &ptl("        Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=3]");
    s += &ptl("            tag=CONTROLLER value=2");
    s += &ptl("            tag=PLAYER_ID value=2");
    s
}

fn full_entity(id: u32, zone: &str, card_id: &str, player: u32, tags: &[(&str, &str)]) -> String {
    let mut s = ptl(&format!(
        "    FULL_ENTITY - Updating [entityName=X id={id} zone={zone} zonePos=0 cardId={card_id} player={player}] CardID={card_id}"
    ));
    for (t, v) in tags {
        s += &ptl(&format!("        tag={t} value={v}"));
    }
    s
}

fn match_info() -> MatchInfo {
    MatchInfo {
        local_id: 1,
        local_name: "Me#1".to_owned(),
        opponent_id: 2,
        opponent_name: "Opp#2".to_owned(),
    }
}

fn started_engine(prefix: &str) -> Engine {
    let lines = lex(prefix);
    let mut engine = Engine::new();
    engine.step(InputEvent::Reset);
    feed(&mut engine, &lines);
    engine.step(InputEvent::SyntheticGameStart {
        baseline: Mode::Tournament,
        time: LogTime::default(),
    });
    engine.step(InputEvent::MatchInfo(&match_info()));
    engine
}

#[test]
fn block_stack_follows_block_start_and_end() {
    let mut engine = started_engine(&header());
    let text = [
        ptl(
            "BLOCK_START BlockType=TRIGGER Entity=GameEntity EffectCardId=System.Collections.Generic.List`1[System.String] EffectIndex=-1 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET",
        ),
        ptl(
            "    BLOCK_START BlockType=POWER Entity=[entityName=X id=2 zone=PLAY zonePos=0 cardId=CS2_231 player=1] EffectCardId=System.Collections.Generic.List`1[System.String] EffectIndex=0 Target=0 SubOption=-1 ",
        ),
        ptl("    BLOCK_END"),
        ptl("BLOCK_END"),
    ]
    .concat();
    let lines = lex(&text);

    let out = engine.step(InputEvent::Line(&lines[0]));
    assert!(!out.in_block_before && out.in_block_after);
    let st = engine.state();
    assert_eq!(st.parser.blocks.depth(), 1);
    // `Entity=GameEntity` 不是方括号实体：旧版正则不匹配，块类型为空，但计入开局触发计数。
    assert_eq!(st.parser.blocks.current().unwrap().block_type, None);
    assert_eq!(st.game_trigger_count, 1);

    let out = engine.step(InputEvent::Line(&lines[1]));
    assert!(out.in_block_before && out.in_block_after);
    let st = engine.state();
    assert_eq!(st.parser.blocks.depth(), 2);
    let cur = st.parser.blocks.current().unwrap();
    assert_eq!(cur.block_type.as_deref(), Some("POWER"));
    assert_eq!(cur.source_entity_id, 2);
    assert_eq!(cur.id, 2);
    assert_eq!(
        st.parser.blocks.parent().unwrap().id,
        1,
        "父块是外层 TRIGGER"
    );

    let out = engine.step(InputEvent::Line(&lines[2]));
    assert!(out.in_block_before && out.in_block_after);
    assert_eq!(engine.state().parser.blocks.depth(), 1);
    let out = engine.step(InputEvent::Line(&lines[3]));
    assert!(out.in_block_before && !out.in_block_after);
    assert!(engine.state().parser.blocks.is_empty());
    assert_eq!(engine.state().parser.max_block_id, 2);
}

#[test]
fn creation_tags_wait_until_players_are_determined() {
    // 开局前（菜单中、双方 id 未定）：创建期标签值立即写入，动作排队。
    // 先把 STEP 推离 INVALID，避开开局阶段「原始区域记为牌库」的分支（zoneChange 的 setup 判定）。
    let mut text = header();
    text += &ptl("    TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN ");
    text += &full_entity(
        100,
        "HAND",
        "CS2_231",
        1,
        &[("ZONE", "HAND"), ("CONTROLLER", "1")],
    );
    let lines = lex(&text);
    let mut engine = Engine::new();
    engine.step(InputEvent::Reset);
    feed(&mut engine, &lines);
    let e = engine.state().entities.get(100).unwrap();
    assert_eq!(e.tag(GameTag::Controller), 1);
    assert_eq!(e.tag(GameTag::Zone), i64::from(Zone::Hand.to_u32()));
    assert_eq!(e.info.original_controller, 0, "controllerChange 还在队列里");
    assert_eq!(e.info.original_zone, None, "zoneChange 还在队列里");
    assert!(e.info.has_outstanding_tag_changes);
    assert!(!engine.state().parser.queue.is_empty());

    // MatchInfo 只定双方 id，本身不排空队列。
    engine.step(InputEvent::SyntheticGameStart {
        baseline: Mode::Tournament,
        time: LogTime::default(),
    });
    engine.step(InputEvent::MatchInfo(&match_info()));
    assert!(!engine.state().parser.queue.is_empty());

    // 下一条 FULL_ENTITY 行在双方已定时先排空队列。
    let next = full_entity(101, "DECK", "", 1, &[("ZONE", "DECK")]);
    let next_lines = lex(&next);
    engine.step(InputEvent::Line(&next_lines[0]));
    let e = engine.state().entities.get(100).unwrap();
    assert_eq!(e.info.original_controller, 1);
    assert_eq!(e.info.original_zone, Some(Zone::Hand));
    assert!(!e.info.has_outstanding_tag_changes);
    assert!(engine.state().parser.queue.is_empty());

    // 实体 101 的标签行是创建期标签：本行不走尾部，所以又排上了。
    engine.step(InputEvent::Line(&next_lines[1]));
    assert_eq!(engine.state().parser.queue.len(), 1);
    assert!(
        engine
            .state()
            .entities
            .get(101)
            .unwrap()
            .info
            .has_outstanding_tag_changes
    );
}

#[test]
fn zone_latches_mark_shuffled_copies_and_entering_play() {
    let mut text = header();
    // 开局后的普通实体：GameEntity STEP 不是 INVALID、id 大于英雄技能上限，按 zoneChangeFromOther 处理。
    text += &ptl("    TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION ");
    text += &full_entity(
        70,
        "HAND",
        "CS2_231",
        1,
        &[("ZONE", "HAND"), ("CONTROLLER", "1")],
    );
    text += &full_entity(
        71,
        "HAND",
        "CS2_053",
        1,
        &[("ZONE", "HAND"), ("CONTROLLER", "1")],
    );
    // 70 生成的复制品进牌库：created + 牌库 + 有卡 id 的 creator → was_shuffled_into_deck。
    text += &full_entity(
        80,
        "DECK",
        "",
        1,
        &[("ZONE", "DECK"), ("CONTROLLER", "1"), ("CREATOR", "70")],
    );
    // 先知之眼（Far Sight）生成的不算洗入。
    text += &full_entity(
        81,
        "DECK",
        "",
        1,
        &[("ZONE", "DECK"), ("CONTROLLER", "1"), ("CREATOR", "71")],
    );
    text += &ptl(
        "    TAG_CHANGE Entity=[entityName=X id=70 zone=HAND zonePos=1 cardId=CS2_231 player=1] tag=ZONE value=PLAY ",
    );
    let mut engine = started_engine("");
    feed(&mut engine, &lex(&text));
    let st = engine.state();

    let copy = st.entities.get(80).unwrap();
    assert!(copy.info.created);
    assert_eq!(copy.info.original_zone, Some(Zone::Deck));
    assert!(copy.was_shuffled_into_deck);

    let far_sight = st.entities.get(81).unwrap();
    assert!(far_sight.info.created);
    assert!(
        !far_sight.was_shuffled_into_deck,
        "Far Sight 生成的牌不算洗入"
    );

    let played = st.entities.get(70).unwrap();
    let entering = played.card_on_entering_play.as_ref().unwrap();
    assert_eq!(entering.log_id(), Some("CS2_231"));
    assert_eq!(played.info.original_zone, Some(Zone::Hand));
    assert!(!played.was_shuffled_into_deck);
}

#[test]
fn set_aside_at_setup_latch_sets_then_clears_on_entering_deck() {
    // 开局阶段（STEP 仍为 INVALID）直接创建进 SETASIDE：置位。
    let mut text = header();
    text += &full_entity(
        10,
        "SETASIDE",
        "",
        1,
        &[("ZONE", "SETASIDE"), ("CONTROLLER", "1")],
    );
    // 下一条非创建行在双方已定时先排空创建期队列。
    text += &full_entity(11, "DECK", "", 1, &[]);
    let mut engine = started_engine(&header());
    let lines = lex(&text);
    feed(&mut engine, &lines[lex(&header()).len()..]);
    let e = engine.state().entities.get(10).unwrap();
    assert_eq!(e.info.original_zone, Some(Zone::Deck));
    assert!(e.was_set_aside_at_setup, "开局进 SETASIDE 应置位");

    // 之后真的进了牌库：清零。
    let to_deck = ptl(
        "    TAG_CHANGE Entity=[entityName=X id=10 zone=SETASIDE zonePos=0 cardId= player=1] tag=ZONE value=DECK ",
    );
    feed(&mut engine, &lex(&to_deck));
    let e = engine.state().entities.get(10).unwrap();
    assert_eq!(e.tag(GameTag::Zone), i64::from(Zone::Deck.to_u32()));
    assert!(!e.was_set_aside_at_setup, "进 DECK 后应清零");
}

// ---------------------------------------------------------------- Rewind 尾巴边界

const EFFECT: &str = "EffectCardId=System.Collections.Generic.List`1[System.String] EffectIndex=0 Target=0 SubOption=-1 ";

/// 开局 + 一个完整的顶层 PLAY 块（70 从手牌进场）。
fn play_block_prefix() -> String {
    let mut text = header();
    text += &ptl("    TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION ");
    text += &full_entity(
        70,
        "HAND",
        "CS2_231",
        1,
        &[("ZONE", "HAND"), ("CONTROLLER", "1")],
    );
    text += &ptl(&format!(
        "BLOCK_START BlockType=PLAY Entity=[entityName=X id=70 zone=HAND zonePos=1 cardId=CS2_231 player=1] {EFFECT}"
    ));
    text += &ptl(
        "    TAG_CHANGE Entity=[entityName=X id=70 zone=HAND zonePos=1 cardId=CS2_231 player=1] tag=ZONE value=PLAY ",
    );
    text += &ptl("BLOCK_END");
    text
}

fn rewind_power_start(indent: &str) -> String {
    ptl(&format!(
        "{indent}BLOCK_START BlockType=POWER Entity=[entityName=X id=90 zone=PLAY zonePos=0 cardId=TIME_000tb player=1] {EFFECT}"
    ))
}

fn zone_of(engine: &Engine, id: u32) -> i64 {
    engine.state().entities.get(id).unwrap().tag(GameTag::Zone)
}

#[test]
fn rewind_from_top_level_power_block_skips_only_its_own_block() {
    let prefix = play_block_prefix();
    let mut text = prefix.clone();
    // TIME_000tb 的 POWER 块在顶层（块深度 1，无父块）。
    text += &rewind_power_start("");
    text += &ptl(
        "    TAG_CHANGE Entity=[entityName=X id=70 zone=PLAY zonePos=1 cardId=CS2_231 player=1] tag=ZONE value=GRAVEYARD ",
    );
    text += &ptl("BLOCK_END");
    // 下一个顶层块：必须照常处理。
    text += &ptl(&format!(
        "BLOCK_START BlockType=TRIGGER Entity=[entityName=X id=70 zone=HAND zonePos=1 cardId=CS2_231 player=1] {EFFECT}TriggerKeyword=TAG_NOT_SET"
    ));
    text += &ptl(
        "    TAG_CHANGE Entity=[entityName=X id=70 zone=HAND zonePos=1 cardId=CS2_231 player=1] tag=COST value=7 ",
    );
    text += &ptl("BLOCK_END");
    let lines = lex(&text);
    let n = lex(&prefix).len();
    let mut engine = started_engine("");
    feed(&mut engine, &lines[..n]);
    assert_eq!(zone_of(&engine, 70), i64::from(Zone::Play.to_u32()));

    let out = engine.step(InputEvent::Line(&lines[n]));
    assert!(
        out.events
            .iter()
            .any(|e| matches!(e, EngineEvent::Rewind { .. })),
        "顶层 TIME_000tb POWER 块应触发 Rewind"
    );
    assert_eq!(
        zone_of(&engine, 70),
        i64::from(Zone::Hand.to_u32()),
        "回滚到 PLAY 之前"
    );
    assert!(engine.skipping_rewound_tail());

    // POWER 块自身的内容与 BLOCK_END 被跳过，之后尾巴结束。
    for l in &lines[n + 1..n + 3] {
        assert!(engine.skips_rewound_tail_line(l));
        assert!(engine.step(InputEvent::Line(l)).skipped);
    }
    assert!(
        !engine.skipping_rewound_tail(),
        "只跳到 POWER 块自己的 BLOCK_END"
    );
    assert_eq!(zone_of(&engine, 70), i64::from(Zone::Hand.to_u32()));

    // 下一个顶层块不被吞。
    let out = engine.step(InputEvent::Line(&lines[n + 3]));
    assert!(!out.skipped && !out.in_block_before && out.in_block_after);
    let out = engine.step(InputEvent::Line(&lines[n + 4]));
    assert!(!out.skipped);
    assert_eq!(
        engine.state().entities.get(70).unwrap().tag(GameTag::Cost),
        7
    );
    let out = engine.step(InputEvent::Line(&lines[n + 5]));
    assert!(!out.skipped && out.in_block_before && !out.in_block_after);
}

/// 开局 + PLAY 块 + 顶层 TRIGGER 里嵌套的 TIME_000tb POWER 块（回滚后尾巴深度 2），再喂一行尾巴。
/// 返回停在尾巴中间的引擎。
fn engine_in_rewind_tail() -> Engine {
    let mut text = play_block_prefix();
    text += &ptl(&format!(
        "BLOCK_START BlockType=TRIGGER Entity=[entityName=X id=70 zone=PLAY zonePos=1 cardId=CS2_231 player=1] {EFFECT}TriggerKeyword=TAG_NOT_SET"
    ));
    text += &rewind_power_start("    ");
    text += &ptl(
        "        TAG_CHANGE Entity=[entityName=X id=70 zone=PLAY zonePos=1 cardId=CS2_231 player=1] tag=COST value=9 ",
    );
    let lines = lex(&text);
    let mut engine = started_engine("");
    let mut rewinds = 0;
    let mut skipped = 0;
    for l in &lines {
        let out = engine.step(InputEvent::Line(l));
        rewinds += out
            .events
            .iter()
            .filter(|e| matches!(e, EngineEvent::Rewind { .. }))
            .count();
        skipped += usize::from(out.skipped);
    }
    assert_eq!((rewinds, skipped), (1, 1));
    assert!(engine.skipping_rewound_tail(), "POWER 与父块都还没关");
    engine
}

#[test]
fn create_game_in_rewind_tail_clears_it_and_is_processed() {
    let mut engine = engine_in_rewind_tail();
    let text = header();
    let lines = lex(&text);
    // GameState / PowerTaskList 的 CREATE_GAME 都不算尾巴：新对局 / 重连的开局行照常处理。
    for l in &lines {
        assert!(!engine.skips_rewound_tail_line(l));
        assert!(!engine.step(InputEvent::Line(l)).skipped);
    }
    assert!(!engine.skipping_rewound_tail());
    assert!(
        engine.state().parser.blocks.is_empty(),
        "PowerTaskList CREATE_GAME 走了 parser reset，清空了尾巴里的块栈"
    );
    // 之后的 BLOCK_END 不再被当尾巴吞掉。
    let end_text = ptl("BLOCK_END");
    let end = lex(&end_text).pop().unwrap();
    assert!(!engine.step(InputEvent::Line(&end)).skipped);
}

#[test]
fn reset_in_rewind_tail_clears_it() {
    let mut engine = engine_in_rewind_tail();
    engine.step(InputEvent::Reset);
    assert!(!engine.skipping_rewound_tail());
    // 重连分段首行（这里是一个块外的 BLOCK_START）照常处理。
    let text = ptl(&format!(
        "BLOCK_START BlockType=TRIGGER Entity=[entityName=X id=70 zone=PLAY zonePos=1 cardId=CS2_231 player=1] {EFFECT}TriggerKeyword=TAG_NOT_SET"
    ));
    let line = lex(&text).pop().unwrap();
    assert!(!engine.skips_rewound_tail_line(&line));
    let out = engine.step(InputEvent::Line(&line));
    assert!(!out.skipped && out.in_block_after);
}

#[test]
fn session_state_is_mutually_exclusive() {
    let mut engine = Engine::new();
    assert_eq!(engine.state().session, SessionState::Idle);

    engine.step(InputEvent::QueueState {
        find_game_state: "SERVER_GAME_CONNECTING",
        deck: None,
    });
    assert!(engine.state().session.is_in_queue());
    assert!(engine.state().session.in_game().is_none());

    engine.step(InputEvent::SyntheticGameStart {
        baseline: Mode::Tournament,
        time: LogTime::default(),
    });
    let info = engine.state().session.in_game().expect("开局后进入对局态");
    assert_eq!(info.mode, Mode::Tournament);
    assert!(!engine.state().session.is_in_queue());

    // 对局中收到排队事件：不改会话态。
    engine.step(InputEvent::QueueState {
        find_game_state: "SERVER_GAME_CONNECTING",
        deck: None,
    });
    assert!(engine.state().session.in_game().is_some());

    // 离开对局场景回到菜单：Idle。
    let text = format!("{T}LoadingScreen.OnSceneLoaded() - prevMode=GAMEPLAY currMode=HUB\n");
    let clock = SessionClock::without_start();
    let ls: Vec<TimelineLine<'_>> = lex_loading_screen(text.as_bytes(), &clock)
        .map(|r| TimelineLine::LoadingScreen(r.expect("词法错误")))
        .collect();
    feed(&mut engine, &ls);
    assert_eq!(engine.state().session, SessionState::Idle);
    assert!(engine.state().is_in_menu);
}

// ---------------------------------------------------------------- Rewind 等价

const G7: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../HSTrackerTests/Fixtures/RedDragon/2026-10-05-g7-rewind.log"
);

#[derive(Debug)]
struct Run {
    /// 顶层块边界的采样（行号，排空后的完整状态）。
    samples: Vec<(u32, GameState)>,
    rewinds: Vec<(u32, u32, u32)>,
    /// 每次 Rewind 后被跳过的尾巴行号。
    tails: Vec<Vec<u32>>,
    last: GameState,
}

/// 迷你驱动：块外 `BLOCK_START` 前与回到块外后各排空一次并采样；`skip` 内的行整行不喂（干净重放用）。
fn replay(timeline: &[TimelineLine<'_>], skip: &[(u32, u32)]) -> Run {
    let mut engine = Engine::new();
    engine.step(InputEvent::Reset);
    let mut run = Run {
        samples: Vec::new(),
        rewinds: Vec::new(),
        tails: Vec::new(),
        last: GameState::default(),
    };
    let mut started = false;
    for l in timeline {
        let n = l.at().line_no;
        if skip.iter().any(|&(a, b)| (a..=b).contains(&n)) {
            continue;
        }
        let TimelineLine::Power(p) = l else {
            engine.step(InputEvent::Line(l));
            continue;
        };
        if engine.skips_rewound_tail_line(l) {
            let out = engine.step(InputEvent::Line(l));
            assert!(out.skipped);
            run.tails.last_mut().unwrap().push(n);
            continue;
        }
        let is_ptl = p.content.starts_with("PowerTaskList.");
        let is_bs = is_ptl && p.content.contains("BLOCK_START");
        if is_bs && !engine.in_block() {
            if !started {
                engine.step(InputEvent::SyntheticGameStart {
                    baseline: Mode::Tournament,
                    time: p.time,
                });
                started = true;
            }
            engine.step(InputEvent::DrainDeferred);
            run.samples.push((n, engine.state().clone()));
        }
        let out = engine.step(InputEvent::Line(l));
        assert!(!out.skipped);
        let mut rewound = false;
        for ev in &out.events {
            if let EngineEvent::Rewind {
                segment,
                play_line_no,
                rewind_line_no,
            } = *ev
            {
                rewound = true;
                run.rewinds.push((segment, play_line_no, rewind_line_no));
                run.tails.push(Vec::new());
                // 回溯区间内的暂存采样作废（与对账器 Rewind 暂存语义一致）。
                run.samples.retain(|&(line, _)| line < play_line_no);
            }
        }
        // 触发 Rewind 的行不采样（旧版重跑时这一行本身就被跳过）。
        if is_ptl && !rewound && out.in_block_before && !out.in_block_after {
            engine.step(InputEvent::DrainDeferred);
            run.samples.push((n, engine.state().clone()));
        }
    }
    run.last = engine.state().clone();
    run
}

fn first_difference(a: &GameState, b: &GameState) -> String {
    let (da, db) = (format!("{a:#?}"), format!("{b:#?}"));
    for (i, (x, y)) in da.lines().zip(db.lines()).enumerate() {
        if x != y {
            return format!("第 {i} 行：单遍 `{x}` vs 干净重放 `{y}`");
        }
    }
    "长度不同".to_owned()
}

#[test]
fn g7_single_pass_rewind_equals_clean_replay_skipping_rewound_ranges() {
    let bytes = std::fs::read(G7).expect("读 g7 fixture");
    let clock = SessionClock::without_start();
    let timeline: Vec<TimelineLine<'_>> = lex_power(&bytes, &clock)
        .map(|r| TimelineLine::Power(r.expect("词法错误")))
        .collect();

    let single = replay(&timeline, &[]);
    assert_eq!(single.rewinds, vec![(0, 4954, 5959), (0, 11990, 13551)]);
    // 尾巴：TIME_000tb 的 POWER 块与其直接父块各自的 BLOCK_END 为止（12-09 拍板 A）。
    assert_eq!(single.tails.len(), 2);
    assert_eq!(
        (
            single.tails[0].first().copied(),
            single.tails[0].last().copied()
        ),
        (Some(5960), Some(5992))
    );
    assert_eq!(
        (
            single.tails[1].first().copied(),
            single.tails[1].last().copied()
        ),
        (Some(13552), Some(13584))
    );

    let ranges: Vec<(u32, u32)> = single
        .rewinds
        .iter()
        .zip(&single.tails)
        .map(|(&(_, play, _), tail)| (play, *tail.last().unwrap()))
        .collect();
    let clean = replay(&timeline, &ranges);
    assert!(clean.rewinds.is_empty());

    assert_eq!(
        single.samples.len(),
        clean.samples.len(),
        "采样点数不同（单遍 {} / 干净重放 {}）",
        single.samples.len(),
        clean.samples.len()
    );
    for ((la, sa), (lb, sb)) in single.samples.iter().zip(&clean.samples) {
        assert_eq!(la, lb, "采样行号不同");
        assert!(
            sa == sb,
            "第 {la} 行采样状态不同：{}",
            first_difference(sa, sb)
        );
    }
    assert!(
        single.last == clean.last,
        "终态不同：{}",
        first_difference(&single.last, &clean.last)
    );
    assert!(single.last.entities.len() > 100);
}
