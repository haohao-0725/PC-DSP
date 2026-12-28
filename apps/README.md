# apps/

包含 PC-DSP 的所有使用者端入口：

- `apps/desktop/`（`pcdsp-desktop`）：Tauri 2 + React 19 / TypeScript / Vite / Tailwind CSS 4 跨平台桌面控制介面與背景常駐系統匣程式。
- `apps/cli/`（`pcdsp-cli`）：命令列診斷與離線自動化工具（裝置列舉、離線 ESS 掃頻分析、AutoEQ 計算、REW/APO 匯入匯出、離線 WAV 套用 DSP 驗證）。

開發前請先閱讀 [apps/AGENTS.md](AGENTS.md)。
