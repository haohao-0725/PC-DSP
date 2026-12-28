---
id: ADR-0002
title: Repo 目錄結構與模組邊界
status: accepted
date: 2026-12-28
related: [ADR-0001, ADR-0003, ADR-0004]
---

# ADR-0002：Repo 目錄結構與模組邊界

## 背景

**PC-DSP** 參照姊妹專案 `Porfessional_player` 的成熟工程組織，同時需容納更複雜的聲學演算法、64-bit 模組化即時 DSP 引擎、桌面常駐介面、命令列回歸工具與未來 DAW 監聽橋接外掛。

## 決策驅動因素

- 將「純數學與聲學演算法（零 IO）」與「即時硬體音訊管線」與「桌面 UI」徹底解耦，確保聲學與 AutoEQ 演算法可 100% 離線自動化測試
- 保留與 `Porfessional_player` 一致的開發體驗與目錄心智模型
- 預留 `plugins/` 讓未來 DAW 監聽橋接外掛可直接共用 `core/` 與 `audio/` 的 DSP 邏輯

## 選項

### 選項 A：分層 Cargo Workspace（`core/`、`audio/`、`plugins/`、`apps/desktop/`、`apps/cli/`）

- 優點：
  - `core/`（`pcdsp-core`）嚴格零 IO，可針對濾波、ESS 反捲積、AutoEQ 撰寫高速確定性單元測試
  - `audio/`（`pcdsp-audio`）集中管理 64-bit 即時 DSP、ASRC、`.nam` 推論、量測 I/O 與硬體後端
  - `plugins/`（`pcdsp-monitor-plugin`）可在 Phase 6 直接引用 `pcdsp-core`，零重複實作
  - `apps/desktop/` 與 `apps/cli/` 各自專注介面呈現與診斷工具
- 缺點：初期 crate 邊界需設計清楚

### 選項 B：全部集中於單一 Tauri crate

- 優點：檔案數最少
- 缺點：演算法、即時音訊與 UI 耦合，難以在無音效卡環境測試，也無法讓 DAW 外掛重用核心

## 決策

選擇 **選項 A**：建立分層 Cargo Workspace 結構（`core/`、`audio/`、`plugins/`、`apps/desktop/`、`apps/cli/`），輔以 `docs/`、`.agents/skills/`、`.githooks/`、`scripts/`、`tools/`、`experiments/` 與 `.local/`。

## 後果

- 正面：模組邊界清晰、編譯與測試回饋快速、與 `Porfessional_player` 風格一致。
- 負面 / 代價：日後若調整頂層資料夾須更新 `AGENTS.md` 與對應 ADR。
- 需要的後續工作：待使用者確認 Phase 0 規劃後，於 Phase 1 初始化根目錄 `Cargo.toml` 與各 crate 骨架。
