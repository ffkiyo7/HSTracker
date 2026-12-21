//! 奥秘投影（T3-04）：`st.rules.secrets` 与 `hs_engine::views::secret_list` → Oracle `secrets` 的写法
//! （`GoldenOracleExportTests.swift:763-777`）。
//!
//! 同计数器，用强类型在首遍解析里直接读出来：绝大多数采样点是空的，不值得为它把每条记录再解析一遍。

use hs_engine::GameState;
use hs_model::{GameTag, TagClass};
use serde::{Deserialize, Serialize};

use crate::adapter::project_rows;
use crate::record::{OracleCardRow, OracleGame, OracleRecord, PanelValue};

/// 投影名。
pub const SECRETS_PANEL: &str = "secrets";

/// `secrets`：对手的奥秘。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleSecrets {
    /// 活跃的奥秘，按 `entity_id` 升序。
    pub active: Vec<OracleSecret>,
    /// 奥秘面板的卡行（`getSecretList()`）。
    pub secret_list: Vec<OracleCardRow>,
}

/// 一个活跃的奥秘。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleSecret {
    /// 实体 id。
    pub entity_id: u32,
    /// 职业枚举名（大写）；值不认识时为 `null`。
    pub card_class: Option<String>,
    /// 没排除的候选，各取首个 id，升序。
    pub candidates: Vec<String>,
}

/// 引擎侧投影。导出时没有网络，没有奥秘池，也没有合法卡表。
pub fn project_secrets(st: &GameState) -> OracleSecrets {
    let mut active: Vec<OracleSecret> = st
        .rules
        .secrets
        .active()
        .iter()
        .map(|s| {
            let class = st.entities.get(s.entity).map(|e| e.tag(GameTag::Class));
            let mut candidates: Vec<String> = s
                .candidates()
                .iter()
                .map(|c| {
                    hs_carddb::db()
                        .card(c.ids()[0])
                        .card_id()
                        .as_str()
                        .to_owned()
                })
                .collect();
            candidates.sort_unstable();
            OracleSecret {
                entity_id: s.entity,
                card_class: class
                    .and_then(|c| TagClass::from_u32(u32::try_from(c).ok()?).swift_name())
                    .map(str::to_uppercase),
                candidates,
            }
        })
        .collect();
    active.sort_by_key(|s| s.entity_id);
    OracleSecrets {
        active,
        secret_list: project_rows(&hs_engine::views::secret_list(st, None, None)),
    }
}

/// 参与对账的奥秘条目数（Oracle 侧）：全量对账时都不该为 0，为 0 说明没真的在比。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SecretsCompared {
    /// 有活跃奥秘的采样点。
    pub samples: u64,
    /// 活跃奥秘条目（采样点 × 当时的奥秘数）。
    pub active: u64,
    /// `secret_list` 行数。
    pub list_rows: u64,
}

impl std::ops::AddAssign for SecretsCompared {
    fn add_assign(&mut self, o: Self) {
        self.samples += o.samples;
        self.active += o.active;
        self.list_rows += o.list_rows;
    }
}

/// 数一份 Oracle 里参与对账的奥秘条目（须已按摘除口径解析）。
pub fn count_compared(game: &OracleGame) -> SecretsCompared {
    let mut out = SecretsCompared::default();
    for rec in &game.records {
        if let OracleRecord::State { state, .. } = rec
            && let Some(PanelValue::Secrets(s)) = state.stage3.get(SECRETS_PANEL)
        {
            out += SecretsCompared {
                samples: u64::from(!s.active.is_empty()),
                active: s.active.len() as u64,
                list_rows: s.secret_list.len() as u64,
            };
        }
    }
    out
}
