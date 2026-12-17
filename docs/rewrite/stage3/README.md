# 阶段 3 任务总览（草案）：全量规则迁入 `hs-rules`

> **草案，等你过目**（2026-12-18，Claude 按「重写的放权」第 ① 条起草）｜ 上游设计：[../blueprint.md](../blueprint.md) §5.2–5.4、§8 ｜ 阶段 2 总览：[../stage2/README.md](../stage2/README.md) ｜ 进度看板：[../status.md](../status.md)
>
> 只拆任务、定顺序和验收口径，没有写一行 `hs-rules`。你点头或改完后，每个任务再展开成像 `stage2/T2-0x.md` 那样的单独任务书。

## 1. 目标与边界

阶段 2 的 `oracle-diff --stage 2-full` 只比实体层与行模型，投影清单（`stage2/README.md` §4.2）里还排除着 6 项：`secrets`、`counters`、`active_effects`、`highlights`、`related_cards`（顶层）、`opponent_tracker.related_cards`。阶段 3 把这些逐项迁进新 crate `hs-rules`，每迁一项就从投影清单里摘掉一项，**78 局 + 盲测 40 局都 0 Diff** 才算这一项完成。最后投影清单只剩永久排除的 `queued_action_count`。

**不在阶段 3**：`app/` 前端（阶段 4）、`hs-storage` / 数据迁移（阶段 5）、按局切 `.hsrec` 与 panic 落盘（阶段 4 `hs-app`）。

## 2. 旧代码规模（12-18 粗点，T3-01 精确盘点）

| 旧目录 | `.swift` 文件 | 对应 Oracle 字段 | 备注 |
|---|---|---|---|
| `HSTracker/Hearthstone/RelatedCardsSystem/Cards/` | 1,180（按职业分目录，另有 `Pools/` 89 个、`AnimalCompanionGenerator/` 8 个） | `related_cards`、`highlights`、`opponent_tracker.related_cards` | 声明里能直接数到的：`ICardWithHighlight` 215、`ICardWithRelatedCards` 150、`ICardGenerator` 20；其余遵循别的协议或在父类里，要 T3-01 逐个归类 |
| `HSTracker/Hearthstone/CounterSystem/` | 91（构筑 `Counters/` 66 个；`BgCounters/` 17 个属战棋，不迁） | `counters`（双方各一组） | 66 种构筑计数器与 blueprint 一致 |
| `HSTracker/Hearthstone/Secrets/` | 5 | `secrets`（`active` / `secret_list`） | 竞技场远程奥秘池已按阶段 1 偏差 `remote_live_secrets_disabled` 关掉 |
| `HSTracker/Hearthstone/EffectSystem/` | 164（`Effects/` 156 个） | `active_effects`（双方各一组） | |

## 3. 任务清单与依赖（草案）

| 编号 | 内容 | 依赖 | 主要验收 |
|---|---|---|---|
| T3-01 | **盘点与骨架**：逐文件把 1,180 条关联卡规则归到 L1 / L2 / L3，产出 `rules/inventory.toml`（每条：卡 id、旧文件、归层、理由）；建 `core/hs-rules`（只依赖 `hs-model` + `hs-carddb`）；规则状态作为 `GameState` 字段随检查点一起克隆（方案 C）；`oracle-diff` 增加阶段 3 的 `--stage` 口径与「按字段摘除投影」开关；`proto/schema.def` 阶段 3 的 6 个占位面板留到各批再定字段 | 阶段 2 ✅ | 盘点覆盖 1,180 个文件、零遗漏（脚本对目录逐个核对）；`2-full` 仍 78 局 0 Diff；快档 ≤ 3 s |
| T3-02 | **L1 静态卡池**：固定卡表进 `rules/static_pools.toml`，`xtask sync-cards` 烘焙进 `CardDefs.bin`；`related_cards` 里只靠 L1 的卡先对上 | T3-01 | 属于 L1 的卡在 78 + 40 局里 `related_cards` 0 Diff；规则引用不存在的卡 / 重复注册 → 编译或测试失败（第一级护栏 ①②） |
| T3-03 | **66 种构筑计数器** → 摘除 `counters` | T3-01 | `counters` 78 + 40 局 0 Diff；语料没触发过的计数器照 T2-06 做法：全部移植，源码对照测试 + 看板列「未经实战验证」 |
| T3-04 | **奥秘推导** → 摘除 `secrets` | T3-01 | `secrets` 78 + 40 局 0 Diff |
| T3-05 | **L2 `CardFilterExpr`**：`rules/predicates.toml` + 求值器（构建期算池与运行期算高亮同一套）；可引用 T3-03 的计数器 → 摘除 `highlights` | T3-02、T3-03 | `highlights` 0 Diff；L2 卡的 `related_cards` 0 Diff |
| T3-06 | **L3 特例 Hook**（`core/hs-rules/src/hooks/`，单一 `match card_id` 分派，`#![deny(unreachable_patterns)]`）→ 摘除 `related_cards` 与 `opponent_tracker.related_cards` | T3-05 | 两个 `related_cards` 字段 0 Diff；重复注册编译报错 |
| T3-07 | **EffectSystem** → 摘除 `active_effects` | T3-01（可与 T3-02～T3-06 并行，但按 blueprint 放最后） | `active_effects` 0 Diff；投影清单只剩 `queued_action_count` |
| T3-08 | **新卡台账与审计门**：`rules/ledger.toml`、`xtask audit --strict`（卡库落后 / 新卡待处置 / 与 HDT 规则覆盖差集）、第一级护栏 ⑥⑦ | T3-06、T3-07 | `audit --strict` 全绿；补丁日模拟（换一份新 `CardDefs.xml`）日常编译不阻断、审计报出新卡 |
| T3-09 | **阶段 3 收口**：逐条核对退出标准；新品牌名、bundle id、数据目录名由你定（阶段 4 开工前提） | 全部 | 见第 4 节 |

顺序照 blueprint §8：L1 → 计数器 → 奥秘 → L2 → L3 → EffectSystem，再加台账与收口。T3-03、T3-04 互不依赖，可以并行。

## 4. 阶段 3 退出标准（草案）

1. `oracle-diff --stage 3-full`（投影清单只剩 `queued_action_count`）78 局 **0 Diff**，≤ 15 s；盲测 40 局 0 Diff。
2. 快档 `scripts/build-rust.sh test` ≤ 3 s（现在已经 2.75 s，阶段 3 很可能要先把一部分测试挪到全量档，见第 5 节第 3 条）。
3. 第一级硬护栏 ①～⑦ 全部有测试；`xtask audit --strict` 全绿。
4. `hs-rules` `#![forbid(unsafe_code)]`、零 `serde`；`hs-engine` 依赖 `hs-rules`，反向不依赖。
5. 整局重放耗时、单批最坏耗时、检查点环内存重新记录（规则状态进了检查点，环会变大）。
6. 新增偏差全部经你批准；看板列出「未经实战验证」的规则清单。

## 5. 需要你拍板或过目的点

1. **拆分方式**：上面按「Oracle 字段」切任务，每个任务能单独摘一项投影。另一种切法是按职业切 1,180 条规则。按职业切，每个任务都要碰全部 6 个字段，0 Diff 口径不好单独验，所以没选。
2. **`related_cards` 跨 3 个任务**：T3-02 / T3-05 先只比「归到本层的卡」，要给对账器加一个按卡过滤的临时口径，T3-06 做完就删掉。不加这个口径的话，只能等 T3-06 才一次性比整个字段，中间两个任务没有机器验收。
3. **快档预算**：阶段 2 结束时快档已经 2.75 s（预算 3 s）。阶段 3 每批都要加 fixture 对账，大概率超。建议在 T3-01 先把 16 份 fixture 的 `2-full` 对账挪进全量档、快档只留 4 份代表 fixture。这是改已拍板的预算口径，所以先列在这里，没有动。
4. **HDT 差集脚本**（T3-08）要拉开源 HDT 的规则目录，属于新的联网步骤（现在只有 `sync-cards --fetch` 和 `build-rust.sh fetch` 两个）。到时会先问你。
5. **品牌名**是阶段 4 开工前提，blueprint 写的是「阶段 3 结束前定」，放在 T3-09。
