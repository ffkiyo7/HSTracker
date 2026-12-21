//! 阶段 3 规则层：关联卡 L1 / L2 / L3、计数器、奥秘、EffectSystem 的状态与推导都落在这里。
//!
//! 依赖方向（`docs/rewrite/stage3/README.md` 方案 C）：`hs-engine → hs-rules`，本 crate 只依赖
//! `hs-model` + `hs-carddb`、零 `serde`。规则状态作为 `hs_engine::GameState` 的一个字段，
//! 随 PLAY 检查点整体克隆，所以这里的类型必须是纯值（`Clone`、无 `Rc` / `RefCell` / 闭包）。
//!
//! - T3-01：盘点清单 `rules/inventory.toml`（`tests/inventory.rs` 校验）与 [`RulesState`]；
//! - T3-03：66 种构筑计数器 [`counters`]，双方各一份状态放在 [`RulesState::counters`]；
//! - T3-04：对手奥秘推导 [`secrets`]，状态放在 [`RulesState::secrets`]；
//! - T3-02：L1 静态卡池。`rules/static_pools.toml` 由 `xtask sync-cards` 烘焙进 `CardDefs.bin`，
//!   [`related`] 按旧版三个调用点查表产出关联卡；纯查表、不读对局历史，不占 [`RulesState`]。
//!   [`rules_toml`] 是规则文件的受限 TOML 解析与第一级护栏 ①②（xtask 经 `#[path]` 共用）。

#![forbid(unsafe_code)]

pub mod counters;
pub mod pool_stats;
pub mod related;
pub mod rules_toml;
pub mod secrets;

/// 一局对局的规则状态（计数器、奥秘候选、生效中的效果、关联卡缓存……）。
///
/// 各批往里加字段，每加一项都要在 [`RulesState::heap_bytes`] 里计入它的堆占用（检查点内存估算用）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesState {
    /// 计数器。清零时机同旧版 `CounterManager.reset()`：开局与局末，`Game.reset()` 不清。
    pub counters: counters::Counters,
    /// 对手奥秘。清零时机同旧版 `SecretsManager.reset()`：`Game.reset()` 与局末，开局不清。
    pub secrets: secrets::Secrets,
}

impl RulesState {
    /// 估算堆内存（字节），供检查点环内存摸底（结构体自身的大小算在 `GameState` 里）。
    pub fn heap_bytes(&self) -> usize {
        self.counters.heap_bytes() + self.secrets.heap_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_state_is_clone_default_and_heapless() {
        let s = RulesState::default();
        let c = s.clone();
        assert_eq!(s, c);
        assert_eq!(c.heap_bytes(), 0, "开局的规则状态不占堆");
        // 每个 PLAY 检查点都要整份克隆，超过 4 KiB 说明放了不该放的东西
        assert!(
            size_of::<RulesState>() <= 4096,
            "{}",
            size_of::<RulesState>()
        );
    }
}
