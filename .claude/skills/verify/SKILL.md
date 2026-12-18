---
name: verify
description: 交付前验证 HSTracker 的改动（重写主线、红龙支线、旧 App 维护、门禁）。改完代码要证明它能用、要提 PR、要汇报「做完了」之前使用。
---

# 验证

验证分三层，越往下越慢。每层的命令都是脚本，照跑，不要手抄其中几步。

| 层 | 命令 | 什么时候 | 耗时 |
|---|---|---|---|
| 快检 | `scripts/agent/check.sh` | Stop hook 每轮自动跑；手动随时跑 | 热缓存 ≤ 2 分钟 |
| 交付验证 | `scripts/agent/verify.sh` | commit 之后、提 PR / 汇报之前 | 重写约 20 分钟，后台跑 |
| 独立审查 | `scripts/agent/review.sh` | verify 全过之后 | 几分钟 |

## 做法

1. `python3 scripts/agent/lane.py which` 确认本分支属于哪条线。未归线就先 `lane.py declare`，或换到对应线的 worktree。
2. commit 后在后台跑 `scripts/agent/verify.sh`，跑完读最后的汇总和 `.git/agent/evidence/<sha>.json`（worktree 里是主仓库 `.git/agent/evidence/`）。
3. 除了脚本，亲手试一次改动的部分，再试一件**应该失败**的事，证明检查真的会拦：
   - 重写：对改动涉及的字段跑 `scripts/build-rust.sh oracle-diff --stage <口径> --all`，看差异面；临时改坏一处断言确认测试会红，再还原。
   - 红龙：同种子连跑两次输出一致；`rdsim fixtures` 12/12、0 错斩。
   - 旧 App：动了界面或 overlay，启动 Debug 版截图确认；需要炉石对局才能复现的，写明「没实测」。战棋不当验收手段。
4. 汇报里贴：verify 的汇总行、证据路径、手动试的命令和输出（或截图）、没覆盖到的地方。

## 环境缺失

GM7 没挂、缺 `CardDefs.bin`、Xcode 签名失败、缺 `downloaded-frameworks/`：`check.sh` / `verify.sh` 退出 3。先试 `scripts/agent/new-worktree.sh --prep .`；还不行就停下，说清楚缺什么。不要改检查、不要跳步、不要造假数据凑通过。

## 要用户实测时

给出启动命令，日常验 Debug：

```sh
open /Users/wadorudi/Library/Developer/Xcode/DerivedData/HSTracker-cgfkydaatbcvlygsoujdqwiezsjx/Build/Products/Debug/HSTracker.app
```

worktree 的 DerivedData 路径不同，以 `xcodebuild -showBuildSettings | grep BUILT_PRODUCTS_DIR` 为准；先确认包比最后一次改动新。
