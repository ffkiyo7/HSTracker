//! `BLOCK_START BlockType=PLAY` 内存检查点环与单遍 Rewind 回滚（T2-05 §3.4）。
//!
//! 旧版命中 `TIME_000tb` 后整局按时间闭区间 `[play_time, rewind_time]` 跳行重放
//! （`LogReaderManager.isRewound`）；这里在每个 PLAY 块开始行**之前**把 `GameState` 压环，
//! 命中时弹回最近一次，等价于按行号跳过 `[play_line_no, rewind_line_no]`。
//! 不实现 `RewoundEntityCreationFilter`（只服务 HSReplay 上传日志，`LogReaderManager.swift:235-242`）。

use std::collections::VecDeque;

use hs_model::LogTime;

use crate::state::GameState;

/// 环上限（保留最近 16 次 PLAY）。
pub const CHECKPOINT_CAPACITY: usize = 16;

/// 一个 PLAY 检查点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayCheckpoint {
    /// 分段号。
    pub segment: u32,
    /// PLAY 块开始行号。
    pub play_line_no: u32,
    /// PLAY 块开始时间。
    pub play_time: LogTime,
    /// 进入该行之前的完整状态。
    pub state: GameState,
}

/// 检查点环。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckpointRing {
    ring: VecDeque<PlayCheckpoint>,
}

impl CheckpointRing {
    /// 压入；满了丢最旧的。
    pub fn push(&mut self, cp: PlayCheckpoint) {
        if self.ring.len() == CHECKPOINT_CAPACITY {
            self.ring.pop_front();
        }
        self.ring.push_back(cp);
    }

    /// 弹出最近一次（同时丢掉比它晚的——它就是最晚的）。
    pub fn pop_latest(&mut self) -> Option<PlayCheckpoint> {
        self.ring.pop_back()
    }

    /// 当前个数。
    pub fn len(&self) -> usize {
        self.ring.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.ring.is_empty()
    }

    /// 清空。
    pub fn clear(&mut self) {
        self.ring.clear();
    }

    /// 估算堆内存（字节）：环本身 + 每个检查点里 `GameState` 的堆。
    pub fn heap_bytes(&self) -> usize {
        self.ring.capacity() * size_of::<PlayCheckpoint>()
            + self
                .ring
                .iter()
                .map(|c| c.state.heap_bytes())
                .sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 方案 C：规则状态是 `GameState` 的字段，压环 / 弹回时随整份状态一起克隆。
    #[test]
    fn checkpoint_carries_rules_state() {
        let mut state = GameState::default();
        // 随便改一处计数器：抉择计数加一
        let mut source = hs_model::Entity::new(9);
        source.set_tag(hs_model::GameTag::Controller, 1);
        source.set_tag(hs_model::GameTag::Discover, 1);
        state.rules.counters.on_choice(1, 2, &source);
        assert_ne!(state.rules, GameState::default().rules);
        let mut ring = CheckpointRing::default();
        ring.push(PlayCheckpoint {
            segment: 0,
            play_line_no: 1,
            play_time: LogTime::default(),
            state: state.clone(),
        });
        let cp = ring.pop_latest().expect("刚压入的检查点");
        assert_eq!(cp.state.rules, state.rules);
        assert_eq!(cp.state.rules.heap_bytes(), 0);
    }
}
