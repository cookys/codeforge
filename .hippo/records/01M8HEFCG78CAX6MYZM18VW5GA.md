---
id: 01M8HEFCG78CAX6MYZM18VW5GA
kind: issue
created: 2026-11-28T16:05:39.463Z
---
**問題**：quota.rs:391-397（P1 修法）规定「没有 `org_id` 的读取（pin 或 unknown 写入者）不得并入 org 已知的帐」——直接拒绝、保留旧档。但被拒绝时没有任何讯号：pin 主机的用量数字被静默丢弃，操作员只看到「这台机器的配额不显示／偏低」，查不到原因。

**影响**：P1 修的是「读偏高」（数字灌进别的 org），副作用是「读偏低／不见」且无声。hangar 归属比对（B94 的 org_id 短键）上线后，若某 pin 没解析出自己的 org_id，它的配额会在已知 org 的帐里整个消失，现场没有任何线索指向「合并被拒」。

**触发条件**：ready。可直接开工。

**做法**：
1. `merge_snapshot` 拒绝合并（snap.org_id.is_none() && old.org_id.is_some()）那条 return 前，在非 `--quiet` 路径发一行 stderr 提示：别名、目标档案的 org 已知、本读取无 org_id 故略过（不含 token／email／uuid 值，比照 statusline 账号列的脱敏规则）。
2. `usage collect` 的 `--quiet`（SessionEnd hook）保持完全静默，不发这行。
3. 加一个测试：构造 org_id=None 的读取写进 org_id=Some 的档案，断言返回 (old, false) 且非静默模式下发出含别名与「略过／跳过」字样的一行（用可注入的 writer 或直接测 merge_snapshot 的回传 + 一个显式 warn 回调，避免 set_var）。

**验收**：`cargo test` 新测试绿；`./scripts/check-all.sh` EXIT=0；手动 `codeforge usage collect`（沙箱 `AUTOPILOT_LIVE_DIR`/`CODEFORGE_DATA_DIR`）对一个已知 org 档案喂无 org_id 读取时，stderr 看得到那行、`--quiet` 时看不到。

**指针**：src/usage/quota.rs:391-397；src/cli/usage.rs（collect 的 quiet 分支）；fleet 01M8H0K7F（P1 根因单）。
