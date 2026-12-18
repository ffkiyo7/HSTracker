//! 阶段 3 规则层：关联卡 L1 / L2 / L3、计数器、奥秘、EffectSystem 的状态与推导都落在这里。
//!
//! 依赖方向（`docs/rewrite/stage3/README.md` 方案 C）：`hs-engine → hs-rules`，本 crate 只依赖
//! `hs-model` + `hs-carddb`、零 `serde`。规则状态作为 `hs_engine::GameState` 的一个字段，
//! 随 PLAY 检查点整体克隆，所以这里的类型必须是纯值（`Clone`、无 `Rc` / `RefCell` / 闭包）。
//!
//! - T3-01：盘点清单 `rules/inventory.toml`（`tests/inventory.rs` 校验）与空的 [`RulesState`]；
//! - T3-02：L1 静态卡池。`rules/static_pools.toml` 由 `xtask sync-cards` 烘焙进 `CardDefs.bin`，
//!   [`related`] 按旧版三个调用点查表产出关联卡；纯查表、不读对局历史，[`RulesState`] 仍为空。
//!   [`rules_toml`] 是规则文件的受限 TOML 解析与第一级护栏 ①②（xtask 经 `#[path]` 共用）。

#![forbid(unsafe_code)]

pub mod pool_stats;
pub mod related;
pub mod rules_toml;

/// 一局对局的规则状态（计数器、奥秘候选、生效中的效果、关联卡缓存……）。
///
/// T3-02 时仍为空（L1 静态卡池只查表）；后续各批往里加字段，每加一项都要同时在
/// `hs_engine` 的检查点内存估算里计入它的堆占用（见 [`RulesState::heap_bytes`]）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesState {}

impl RulesState {
    /// 估算堆内存（字节），供检查点环内存摸底；空状态为 0。
    pub fn heap_bytes(&self) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_state_is_clone_default_and_heapless() {
        let s = RulesState::default();
        let c = s.clone();
        assert_eq!(s, c);
        assert_eq!(c.heap_bytes(), 0);
        assert_eq!(size_of::<RulesState>(), 0);
    }
}
