//! 真引擎适配层：把 `hs_engine::Engine` 接成 [`ReplayEngine`] / [`OracleView`]（T2-05）。
//!
//! 引擎只给结构信号与纯值状态；采样语义（何时采、怎么去重、Rewind 暂存）全部留在驱动与对齐器，
//! 投影（`OracleState` / `OracleHeader` / `OracleGameEndSummary`）只在这里做。
//! T2-05 只保证 `--stage 2-core` 口径的字段；其余字段按引擎现有能力填，T2-06 / T2-07 补齐。

use std::borrow::Cow;

use hs_engine::{DeckSpec, Engine, EngineEvent, GameState, InputEvent, Mode};
use hs_log::TimelineLine;
use hs_model::{GameTag, LogTime, PlayerId};

use crate::project::{
    AsEngineRef, BaselineMode, EngineRef, OracleView, PushOutcome, ReplayEngine, RewindEvent,
};
use crate::record::{
    OracleEntity, OracleGameEndSummary, OracleHeader, OraclePlainDeck, OraclePlayerTracker,
    OracleState,
};
use crate::structure::{BoundDeck, MatchInfo};

/// `hs-engine` 的对账适配器。
#[derive(Debug, Default)]
pub struct EngineAdapter {
    engine: Engine,
    player_deck: Option<OraclePlainDeck>,
}

impl EngineAdapter {
    /// 干净引擎。
    pub fn new() -> Self {
        Self::default()
    }

    /// 内部引擎（性能摸底与测试用）。
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    fn state(&self) -> &GameState {
        self.engine.state()
    }
}

fn deck_spec(deck: &BoundDeck) -> DeckSpec {
    DeckSpec {
        player_class: Box::from(deck.player_class.as_str()),
        cards: deck
            .cards
            .iter()
            .map(|c| Box::from(c.card_id.as_str()))
            .collect(),
        sideboard_cards: deck
            .sideboards
            .iter()
            .flat_map(|s| s.cards.iter().map(|c| Box::from(c.card_id.as_str())))
            .collect(),
    }
}

fn project_entities(st: &GameState) -> Vec<OracleEntity> {
    st.entities
        .iter()
        .map(|e| OracleEntity {
            id: i64::from(e.id),
            card_id: e.card_id.to_string(),
            latest_card_id: e.latest_card_id().to_owned(),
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
            // extra_info：T2-06。
            extra_info: None,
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
        Cow::Owned(OracleState {
            segment,
            turn: st.turn_number(),
            step: hs_engine::step_name(self.engine.step_raw()),
            entities: project_entities(st),
            // opponent_hand / player_tracker / opponent_tracker：T2-06 / T2-07。
            opponent_hand: Vec::new(),
            player_tracker: OraclePlayerTracker {
                mode: "flat".to_owned(),
                ..OraclePlayerTracker::default()
            },
            opponent_tracker: Default::default(),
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
