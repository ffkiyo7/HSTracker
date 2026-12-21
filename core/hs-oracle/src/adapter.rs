//! 真引擎适配层：把 `hs_engine::Engine` 接成 [`ReplayEngine`] / [`OracleView`]（T2-05）。
//!
//! 引擎只给结构信号与纯值状态；采样语义（何时采、怎么去重、Rewind 暂存）全部留在驱动与对齐器，
//! 投影（`OracleState` / `OracleHeader` / `OracleGameEndSummary`）只在这里做。
//! 覆盖 `--stage 2-full` 的全部字段。

use std::borrow::Cow;

use hs_engine::views::{counters, opponent_hand, opponent_tracker, player_tracker, related_cards};
use hs_engine::{
    DeckCard, DeckSideboard, DeckSpec, Engine, EngineEvent, GameState, InputEvent, Mode,
};
use hs_log::TimelineLine;
use hs_model::{
    CardRow, CardZoneGroups, CardZoneStatus, EntityCardRef, ExtraInfo, GameTag, LogTime,
    OpponentTrackerView, PlayerId, PlayerTrackerView, TrackerCounts, TrackerSettings,
};

use crate::project::{
    AsEngineRef, BaselineMode, DiffScope, EngineRef, OracleView, PushOutcome, ReplayEngine,
    RewindEvent, oracle_card_id,
};
use crate::record::{
    OracleCardRow, OracleCardZoneGroups, OracleDeckCard, OracleEntity, OracleExtraInfo,
    OracleGameEndSummary, OracleHeader, OracleOpponentHandCard, OracleOpponentTracker,
    OraclePlainDeck, OraclePlayerTracker, OraclePositionalCardRow, OracleSideboard, OracleState,
    OracleTrackerCounts, PanelValue,
};
use crate::related::RelatedLayer;
use crate::structure::{BoundDeck, MatchInfo};

/// `hs-engine` 的对账适配器。
#[derive(Debug)]
pub struct EngineAdapter {
    engine: Engine,
    player_deck: Option<OraclePlainDeck>,
    /// 要投影的阶段 3 投影（已摘除项；默认口径为空，一项都不算）。
    stage3: Vec<&'static str>,
    /// `--related-layer` 的按层过滤（两边同口径过滤）。
    related_layer: Option<RelatedLayer>,
}

impl Default for EngineAdapter {
    fn default() -> Self {
        let mut engine = Engine::new();
        engine.step(InputEvent::SettingsChanged(ORACLE_SETTINGS));
        Self {
            engine,
            player_deck: None,
            stage3: Vec::new(),
            related_layer: None,
        }
    }
}

impl EngineAdapter {
    /// 干净引擎，设置同 Oracle 导出时；不投影任何阶段 3 投影（默认口径用）。
    pub fn new() -> Self {
        Self::default()
    }

    /// 按对账口径建：只投影本口径摘除了的阶段 3 投影，`--related-layer` 时同口径过滤。
    pub fn for_scope(scope: &DiffScope) -> Self {
        Self {
            stage3: scope.unexcluded_panels(),
            related_layer: scope.related_layer.clone(),
            ..Self::default()
        }
    }

    /// 阶段 3 投影：只算本口径摘除了的项；还没实现的项不出现（对账时按 `null` 报「尚未实现」）。
    ///
    /// T3-02 起有 `related_cards`（L1 静态卡池）与 `opponent_tracker.related_cards`（L1 没有
    /// 「对手可能持有」的卡，恒为空数组）；T3-03 起有 `counters`，T3-04 起有 `secrets`。
    fn project_stage3(
        &self,
        st: &GameState,
        player: &PlayerTrackerView,
        opponent: &OpponentTrackerView,
    ) -> crate::record::Stage3Panels {
        let mut out = Vec::new();
        for &panel in &self.stage3 {
            let mut value = match panel {
                // 导出时没有网络，没有合法卡表
                "counters" => {
                    let projected = crate::counters::project_counters(&counters(st, None));
                    out.push((panel, PanelValue::Counters(projected)));
                    continue;
                }
                "secrets" => {
                    let projected = crate::secrets::project_secrets(st);
                    out.push((panel, PanelValue::Secrets(projected)));
                    continue;
                }
                "related_cards" => {
                    crate::related::project_related_cards(&related_cards(st, player, opponent))
                }
                "opponent_tracker.related_cards" => serde_json::Value::Array(Vec::new()),
                _ => continue,
            };
            if let Some(layer) = &self.related_layer {
                layer.filter(panel, &mut value);
            }
            out.push((panel, PanelValue::Json(value)));
        }
        crate::record::Stage3Panels(out)
    }

    /// 内部引擎（性能摸底与测试用）。
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    fn state(&self) -> &GameState {
        self.engine.state()
    }

    /// 排队阶段变化（连续会话重放用，`hs_io::SessionFeeder` 给出）。
    pub fn queue_state(&mut self, find_game_state: &str, deck: Option<&BoundDeck>) {
        let spec = deck.map(deck_spec);
        self.engine.step(InputEvent::QueueState {
            find_game_state,
            deck: spec.as_ref(),
        });
    }
}

fn deck_spec(deck: &BoundDeck) -> DeckSpec {
    let cards = |list: &[OracleDeckCard]| -> Vec<DeckCard> {
        list.iter()
            .map(|c| DeckCard::new(&c.card_id, u32::try_from(c.count).unwrap_or(0)))
            .collect()
    };
    DeckSpec {
        player_class: Box::from(deck.player_class.as_str()),
        cards: cards(&deck.cards),
        sideboards: deck
            .sideboards
            .iter()
            .map(|s| DeckSideboard {
                owner: EntityCardRef::from_log(&s.owner_card_id),
                cards: cards(&s.cards),
            })
            .collect(),
    }
}

/// 导出 Oracle 时的设置（`GoldenOracleExportTests.swift:947-971`）。
const ORACLE_SETTINGS: TrackerSettings = TrackerSettings {
    group_cards_by_zone: true,
    show_player_get: false,
    show_opponent_created: true,
    highlight_discarded: true,
    remove_cards_from_deck: true,
    highlight_cards_in_hand: true,
    clear_trackers_end: false,
};

fn project_extra_info(info: ExtraInfo) -> Option<OracleExtraInfo> {
    match info {
        ExtraInfo::None => None,
        ExtraInfo::Incindius {
            turn_played,
            counter,
        } => Some(OracleExtraInfo::Incindius {
            turn_played: i64::from(turn_played),
            counter: i64::from(counter),
        }),
        ExtraInfo::Assembled {
            first_half_dbf_id,
            second_half_dbf_id,
        } => Some(OracleExtraInfo::Assembled {
            first_half_dbf_id: i64::from(first_half_dbf_id.0),
            second_half_dbf_id: i64::from(second_half_dbf_id.0),
        }),
    }
}

fn zone_status(status: CardZoneStatus) -> String {
    match status {
        CardZoneStatus::None => "none",
        CardZoneStatus::Graveyard => "graveyard",
        CardZoneStatus::Burned => "burned",
    }
    .to_owned()
}

fn project_row(r: &CardRow) -> OracleCardRow {
    OracleCardRow {
        card_id: oracle_card_id(&r.card),
        count: i64::from(r.count),
        cost: i64::from(r.cost),
        is_created: r.is_created,
        zone_status: zone_status(r.zone_status),
        was_discarded: r.was_discarded,
        highlight_in_hand: r.highlight_in_hand,
        jousted: r.jousted,
        extra_info: project_extra_info(r.extra_info),
        suffix: r.suffix(),
    }
}

pub(crate) fn project_rows(rows: &[CardRow]) -> Vec<OracleCardRow> {
    rows.iter().map(project_row).collect()
}

fn project_positional_rows(rows: &[CardRow]) -> Vec<OraclePositionalCardRow> {
    rows.iter()
        .map(|r| {
            let row = project_row(r);
            OraclePositionalCardRow {
                card_id: row.card_id,
                count: row.count,
                cost: row.cost,
                is_created: row.is_created,
                zone_status: row.zone_status,
                was_discarded: row.was_discarded,
                highlight_in_hand: row.highlight_in_hand,
                jousted: row.jousted,
                extra_info: row.extra_info,
                suffix: row.suffix,
                deck_list_index: r.deck_list_index.unwrap_or(0),
            }
        })
        .collect()
}

fn project_groups(groups: &CardZoneGroups) -> OracleCardZoneGroups {
    OracleCardZoneGroups {
        deck: project_rows(&groups.deck),
        hand: project_rows(&groups.hand),
        played: project_rows(&groups.played),
    }
}

fn project_counts(c: TrackerCounts) -> OracleTrackerCounts {
    OracleTrackerCounts {
        deck: c.deck,
        hand: c.hand,
        has_coin: c.has_coin,
        game_started: c.game_started,
    }
}

fn project_player_tracker(v: &PlayerTrackerView) -> OraclePlayerTracker {
    OraclePlayerTracker {
        mode: if v.groups.is_some() {
            "zone_groups"
        } else {
            "flat"
        }
        .to_owned(),
        groups: v.groups.as_ref().map(project_groups),
        cards: project_rows(&v.cards),
        top: project_positional_rows(&v.top),
        bottom: project_positional_rows(&v.bottom),
        sideboards: v
            .sideboards
            .iter()
            .map(|s| OracleSideboard {
                owner_card_id: oracle_card_id(&s.owner),
                cards: project_rows(&s.cards),
            })
            .collect(),
        godfrey_cards: project_rows(&v.godfrey_cards),
        counts: project_counts(v.counts),
    }
}

/// `package_cards` / `package_label` 构筑下恒空，`related_cards` 归阶段 3，都留默认值。
fn project_opponent_tracker(v: &OpponentTrackerView) -> OracleOpponentTracker {
    let mut t = OracleOpponentTracker::default();
    t.cards = project_rows(&v.cards);
    t.groups = v.groups.as_ref().map(project_groups);
    t.godfrey_cards = project_rows(&v.godfrey_cards);
    t.counts = project_counts(v.counts);
    t
}

fn project_entities(st: &GameState) -> Vec<OracleEntity> {
    st.entities
        .iter()
        .map(|e| OracleEntity {
            id: i64::from(e.id),
            card_id: oracle_card_id(&e.card),
            latest_card_id: oracle_card_id(e.latest_card()),
            zone: hs_engine::zone_name(e.tag(GameTag::Zone)),
            zone_pos: e.tag(GameTag::ZonePosition),
            controller: e.tag(GameTag::Controller),
            original_zone: e.info.original_zone.map(hs_engine::zone_enum_name),
            original_controller: e.info.original_controller,
            created: e.info.created,
            was_shuffled_into_deck: e.was_shuffled_into_deck,
            was_set_aside_at_setup: e.was_set_aside_at_setup,
            hidden: e.info.hidden,
            discarded: e.info.discarded,
            extra_info: project_extra_info(e.extra_info()),
        })
        .collect()
}

fn project_opponent_hand(st: &GameState) -> Vec<OracleOpponentHandCard> {
    opponent_hand(st)
        .into_iter()
        .map(|c| OracleOpponentHandCard {
            id: i64::from(c.id),
            zone_pos: c.zone_pos,
            card_id: oracle_card_id(&c.card),
            card_mark: c.mark.as_str().to_owned(),
            turn: c.turn,
            created: c.created,
            creator_card_id: c.creator_card.as_ref().map(oracle_card_id),
            cost_reduction: c.cost_reduction,
        })
        .collect()
}

impl OracleView for EngineAdapter {
    fn project_header(&self, slug: &str, variant: Option<&str>) -> Cow<'_, OracleHeader> {
        let st = self.state();
        Cow::Owned(OracleHeader {
            schema_version: "1.0".to_owned(),
            slug: slug.to_owned(),
            build_number: st.build_number,
            game_type: st.current_game_type().to_owned(),
            format_type: st.current_format_type().to_owned(),
            player_id: st.player.id,
            opponent_id: st.opponent.id,
            deck_bound: self.player_deck.is_some(),
            variant: variant.map(str::to_owned),
            player_deck: self.player_deck.clone(),
        })
    }

    fn project_state(&self, segment: u32) -> Cow<'_, OracleState> {
        let st = self.state();
        let player = player_tracker(st);
        let opponent = opponent_tracker(st);
        Cow::Owned(OracleState {
            segment,
            turn: st.turn_number(),
            step: hs_engine::step_name(self.engine.step_raw()),
            entities: project_entities(st),
            opponent_hand: project_opponent_hand(st),
            player_tracker: project_player_tracker(&player),
            opponent_tracker: project_opponent_tracker(&opponent),
            stage3: self.project_stage3(st, &player, &opponent),
        })
    }

    fn project_game_end_summary(
        &self,
        segment: u32,
        line_no: u32,
    ) -> Cow<'_, OracleGameEndSummary> {
        let st = self.state();
        Cow::Owned(OracleGameEndSummary {
            line_no,
            segment,
            result: st.game_result.as_str().to_owned(),
            was_conceded: st.was_conceded,
            turns: st.turn_number(),
        })
    }

    fn hand_inferred_player_id(&self) -> Option<PlayerId> {
        self.engine.hand_inferred_player_id().map(PlayerId)
    }

    fn deck_mismatch(&self) -> Option<String> {
        self.engine.deck_mismatch()
    }
}

impl ReplayEngine for EngineAdapter {
    fn reset(&mut self) {
        self.engine.step(InputEvent::Reset);
    }

    fn bind_deck(&mut self, deck: Option<&BoundDeck>) {
        let spec = deck.map(deck_spec);
        self.player_deck = deck.map(BoundDeck::to_plain_deck);
        self.engine.step(InputEvent::BindDeck(spec.as_ref()));
    }

    fn on_synthetic_game_start(&mut self, baseline: BaselineMode, time: LogTime) {
        let baseline = match baseline {
            BaselineMode::Adventure => Mode::Adventure,
            BaselineMode::Tournament => Mode::Tournament,
        };
        self.engine
            .step(InputEvent::SyntheticGameStart { baseline, time });
    }

    fn on_synthetic_reconnect(&mut self, time: LogTime) {
        self.engine.step(InputEvent::SyntheticReconnect { time });
    }

    fn apply_match_info(&mut self, info: &MatchInfo) {
        let info = hs_engine::MatchInfo {
            local_id: i64::from(info.local_id.0),
            local_name: info.local_name.clone(),
            opponent_id: i64::from(info.opponent_id.0),
            opponent_name: info.opponent_name.clone(),
        };
        self.engine.step(InputEvent::MatchInfo(&info));
    }

    fn in_block(&self) -> bool {
        self.engine.in_block()
    }

    fn push(&mut self, line: &TimelineLine<'_>) -> PushOutcome {
        let out = self.engine.step(InputEvent::Line(line));
        let mut outcome = PushOutcome {
            in_block_before: out.in_block_before,
            in_block_after: out.in_block_after,
            rewind: None,
            game_complete: false,
        };
        for ev in out.events {
            match ev {
                EngineEvent::Rewind {
                    segment,
                    play_line_no,
                    rewind_line_no,
                } => {
                    outcome.rewind = Some(RewindEvent {
                        segment,
                        play_line_no,
                        rewind_line_no,
                    });
                }
                EngineEvent::GameComplete => outcome.game_complete = true,
                EngineEvent::GameEndSummary { .. } => {}
            }
        }
        outcome
    }

    fn drain_deferred(&mut self) {
        self.engine.step(InputEvent::DrainDeferred);
    }

    fn view(&self) -> &dyn OracleView {
        self
    }

    fn skips_rewound_tail_line(&self, line: &TimelineLine<'_>) -> bool {
        self.engine.skips_rewound_tail_line(line)
    }
}

impl AsEngineRef for EngineAdapter {
    fn engine_ref(&mut self) -> EngineRef<'_> {
        EngineRef::Real(self)
    }
}
