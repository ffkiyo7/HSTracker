//! 阶段 3 规则层骨架（T3-01）：关联卡 L1 / L2 / L3、计数器、奥秘、EffectSystem 的状态与推导都落在这里。
//!
//! 依赖方向（`docs/rewrite/stage3/README.md` 方案 C）：`hs-engine → hs-rules`，本 crate 只依赖
//! `hs-model` + `hs-carddb`、零 `serde`。规则状态作为 `hs_engine::GameState` 的一个字段，
//! 随 PLAY 检查点整体克隆，所以这里的类型必须是纯值（`Clone`、无 `Rc` / `RefCell` / 闭包）。
//!
//! T3-01 只立骨架：[`RulesState`] 为空，不迁任何规则逻辑；引擎输出因此逐字节不变。
//! 盘点清单在仓库根 `rules/inventory.toml`，由 `tests/inventory.rs` 校验。

#![forbid(unsafe_code)]

// 骨架先占住依赖边界：T3-02 起规则要读 `hs_model` 的实体 / 区域类型与 `hs_carddb` 的卡牌属性。
use hs_carddb as _;
use hs_model as _;

/// 一局对局的规则状态（计数器、奥秘候选、生效中的效果、关联卡缓存……）。
///
/// T3-01 时为空；T3-02 起各批往里加字段，每加一项都要同时在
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
