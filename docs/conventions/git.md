# Git 規範

本規範沿用 `Porfessional_player` 的高紀律 Git 流程，確保跨多回合開發歷史乾淨、可回溯，並避免大型掃頻 WAV 或 `.nam` 模型誤進版控。

## 一次性設定

### Windows（PowerShell）

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup-hooks.ps1
```

### macOS / Linux（Bash）

```bash
bash scripts/setup-hooks.sh
```

這會設定 `core.hooksPath = .githooks`、`merge.ff = false` 與 `pull.rebase = false`。

## 分支策略

| 分支 | 用途 |
| --- | --- |
| `main` | 永遠保持可編譯、測試通過的穩定狀態。只接受分支合併，禁止直接 commit |
| `<type>/<topic>` | 工作分支，例如 `feat/ess-deconvolution`、`feat/autoeq-solver`、`feat/asrc-routing`、`fix/wasapi-reconnect` |

- 僅限初始建置或極瑣碎文件修正，才可使用 `ALLOW_MAIN=1` 直接提交到 `main`。

## Commit 訊息（Conventional Commits）

由 `.githooks/commit-msg` 自動驗證：

```text
<type>(<scope>): <summary>

<body：說明為什麼這樣改、做了哪些取捨，可使用繁體中文>

Refs: SPEC-0001, ADR-0003
```

- **summary**：英文、祈使句、小寫開頭、結尾不加句號、總長 ≤ 72 字元。
- **type**：`feat`、`fix`、`docs`、`refactor`、`perf`、`test`、`build`、`chore`、`style`、`revert`、`exp`。
- **scope（建議值）**：`core`、`dsp`、`acoustic`、`autoeq`、`audio`、`routing`、`nam`、`plugins`、`desktop`、`ui`、`cli`、`docs`、`design`、`agents`、`repo`、`release`。

## 禁止事項

- 禁止 `git commit --no-verify`
- 禁止改寫 `main` 歷史（`rebase`、`reset --hard`、`commit --amend` 已合併提交）
- 禁止 `git push --force`
- 禁止將超過 5 MiB 的檔案（大型掃頻 WAV、脈衝響應、大型 `.nam` 模型、二進位執行檔）或密鑰送入 git

## 版本與 Tag

- 每完成一個 roadmap Phase：整理 `CHANGELOG.md` 並打 annotated tag：`git tag -a v0.<phase>.0 -m "..."`；Phase 6 跨平台發佈為 `v1.0.0`。
