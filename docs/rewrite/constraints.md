# 重写的工程约束

重写（`core/`、`proto/`、`app/`）长期有效的约束。设计本身以 [blueprint.md](blueprint.md) 和各任务书为准，本页只收跨任务、
容易被后来的任务改坏的规矩。标「门禁」的由 `scripts/agent/` 的 hook 或检查脚本机器执行，见 [../agent/README.md](../agent/README.md)。
改这里的条目要用户点头；进度和待办写 [status.md](status.md)。

## 依赖、联网与磁盘

- 只有两步联网，都只把下载落到 GM7：`xtask sync-cards --fetch`（只连 github.com，存 `/Volumes/GM7/hstracker-corpus/carddefs/<build>/`）
  和 `scripts/build-rust.sh fetch`（只连 crates.io，只在新增或升级依赖时跑）。其余 cargo 调用一律 `--offline --locked`。
  新增或升级依赖、工具链组件、新的联网步骤（如阶段 3 的 HDT 差集脚本）先问用户，下载同样只落 GM7。
- 仓库只留 `core/Cargo.lock`，第三方源码在 GM7 的 cargo 缓存里，不 `cargo vendor`。
- Rust 只经 `scripts/build-rust.sh`，工具链在 `/Volumes/GM7/rust`。裸 `cargo` / `rustup` / `rustc` 会让 rustup 按
  `rust-toolchain.toml` 往内置盘的 `~/.rustup` 自动装工具链（门禁）。
- 抽牌来源名单 `core/hs-carddb/data/draw_source_blacklist.txt` 随仓库走，手动更新、不联网；更新后重跑 `oracle-diff --stage 2-entities`。
- 自己的 crate 一律继承 `unsafe_code = "forbid"`；放开 `hs-sys` 等 `unsafe` crate 先问用户。

## crate 结构

- 依赖图照 T2-01 §3 第 8 条。`xtask` 不依赖任何 workspace crate：`CardDefs.bin` 不入库，新克隆要靠 `xtask sync-cards` 自举出来；
  所以 `oracle-diff` 是独立包，不挂在 `xtask` 下。
- `hs-model` / `hs-log` / `hs-engine` / `hs-carddb` 运行期零 serde（`build-rust.sh tree -e normal` 核对）。
- 对局数据类型放 `hs-model`，解析器机件和总装的 `GameState` 留在 `hs-engine`。阶段 3 的 `hs-rules` 读 `hs-model`，规则状态做成
  `GameState` 的字段、随 Rewind 检查点一起克隆；规则留在引擎里会和 `hs-engine` 循环依赖。
- `hs-proto` 只依赖 `hs-model` + `hs-carddb`；`GameState → SnapshotPanels` 的组装胶水阶段 4 放 `hs-app`。
- `xtask gen-proto --check` 比的是 `proto/schema.def` 原文指纹，只改注释也要重跑 `gen-proto`。
- `Proto.swift` 进新 App 时不能被默认的 `MainActor` 隔离（放独立 target，或让生成器加 `nonisolated`），否则后台线程解不了帧。

## 测试与预算

- 快档 `scripts/build-rust.sh test` ≤ 3 s（热缓存、不含编译），全量档 `oracle-diff` ≤ 15 s。重 I/O 的测试（78 局扫描、端到端
  `sync-cards`）标 `#[ignore]`，由 `scripts/test.sh` 跑 `--ignored`。
- 超预算时带分项耗时停下汇报，不自行挪档或放宽预算。
- 守护进程（红龙训练）在跑时测出来的计时只作参考，停机后复测。
- GM7 上的 target 目录各 worktree 共用。删掉 worktree 后，残留的测试程序会带着旧路径报「文件不存在」，`touch` 对应测试文件重编即可。
- 合并前的 Xcode `test`：全套只许 `OfficialBuildTests.testHostAppIsRecognizedAsOfficial` 一项失败（本机自签名），没有「偶发项单独重跑」（门禁）。

## Oracle 对账

- 基线：`/Volumes/GM7/hstracker-corpus/oracle/`（阶段 1 Swift 导出的 78 局，不改不重导）；盲测：`/Volumes/GM7/hstracker-corpus/oracle-holdout-t2-06/`（40 局）。
  `oracle-diff --stage 2-full` 78 局 0 Diff、身份 78 / 78 是每个 PR 的回归门；动了引擎的 PR 再跑一遍盲测。
- 旧版行为默认照抄。旧版的 bug 可以修：先列行号与影响面；语料比得出差异的登记进 `hs-oracle/src/deviation.rs`（限定对局、行区间、
  字段和采样点数，多一个少一个都报结构失配），新登记的标「待批」；不私加白名单。
- 语料没覆盖的规则也要移植：查表类自动对照 Swift 源码，带逻辑的写手工测试，列进「未经实战验证」清单。
- manifest `known_deviations` 的 10 项离线时序是基线的一部分，对账照单收录：复仇 / 清算 / 回合开始 / 设置英雄 / 移除被变形奥秘
  都推到最外层 `BLOCK_END`；竞技场奥秘池不读远程数据；跳过换牌指引；每局独立重放；合成重连前补 `reset()`；`MatchInfo` 由日志玩家名补。
- 已批偏差 3 条：`etc_sideboard_taken`、`no_deck_hand_highlight`、`sphere_of_sapience_position`（只放行登记的采样点）。
- 已经修掉、但语料比不出来的旧版毛病，别改回去：
  - 高空眼线的恒假条件，改为「源卡已知、目标未知」。
  - `BlockStartRegex` 把 `EffectCardId` 当 `TriggerKeyword` 读，改读真值（高弗雷虚空、奥秘计入已触发、开局效果揭示）。
  - 盲眼监视者 / 费林大使拿玩家实体 id 当控制者比，改为比控制者。
  - 奇利亚斯豪华版 3000 型换样子时整行重建，改为只换卡牌、费用、攻击、生命。
  - 不分区又链接了对手卡组时高亮查我方卡组，改查对手的。
  - 同名卡附加信息不同时，牌库 / 手牌 / 已打出各自分行。
- 有意不修：对手是华丽的威兹班时牌库区为空（要搬一张套牌表）。

## 产品

- 阶段 4 新建 `app/` 是换工程不换界面：视觉和交互照旧（blueprint D-06、硬约束 3），只甩掉 Realm、第三方包和手工维护的 `pbxproj`。
- 偏好设置要迁：旧版一次性 JSON 导出带上 `UserDefaults`，新 App 首启导入（blueprint D-10）。
- 随重写换成自己的品牌（blueprint D-13）；名字、bundle id、数据目录名只由用户定。旧 `HSTracker/` 不改名，`LICENSE` 原作者版权声明保留。
