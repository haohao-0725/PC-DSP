---
id: SPEC-0004
title: 原生 .nam 神經網路推論、FIR / 2.1 / 動態與互動式節點路由畫布
status: done
phase: 4
created: 2026-12-28
updated: 2026-12-28
related: [ADR-0003, SPEC-0001, SPEC-0002]
---

# SPEC-0004：原生 `.nam` 神經網路推論、FIR / 2.1 / 動態與互動式節點路由畫布

## 摘要

實作純 Rust 零配置即時 `.nam`（Neural Amp Modeler）神經網路推理引擎（支援標準 WaveNet 與 LSTM JSON 模型與 2x 超取樣抗混疊）、`.wav` 外部脈衝響應（IR）載入器，以及支援**串列與並列（Serial / Parallel）DAG 連線編輯**的視覺化節點路由畫布與完整 DSP 模組檢視器。

## 驗收條件

- [x] **AC-1**：`pcdsp-audio::nam` 可解析標準 `.nam` JSON（WaveNet 含膨脹卷積與門控激活、LSTM 多層循環結構），推論過程零 heap allocation，支援 Drive、Trim、Wet/Dry 與 2x 超取樣，並通過合成 `.nam` 模型自動化單元測試。
- [x] **AC-2**：`FirConvolver` 支援由本機載入 `.wav` 脈衝響應檔案並於 64-bit 分區捲積器無鎖執行。
- [x] **AC-3**：桌面端提供互動式 **圖形化節點路由畫布（Node Graph View）** 與 **精簡機架檢視切換**，支援拖曳擺位、新增／刪除節點、建立／斷開串列與並列連線（自動防循環驗證）、單節點 Bypass、A/B 雙槽比較與全模組參數檢視器。
- [x] **AC-4**：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 與 `npm run build` 全數通過。
