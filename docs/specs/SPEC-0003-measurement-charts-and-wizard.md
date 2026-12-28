---
id: SPEC-0003
title: 全雙工聲學量測、專業聲學圖表與 4 步驟自動校正驗證閉環
status: done
phase: 3
created: 2026-12-28
updated: 2026-12-28
related: [ADR-0003, SPEC-0001, SPEC-0002]
---

# SPEC-0003：全雙工聲學量測、專業聲學圖表與 4 步驟自動校正驗證閉環

## 摘要

實作全雙工硬體與離線模擬聲學掃頻引擎（支援 Dayton EMM-6 校準檔、多點空間平均、聲學時間基準、Dual-FFT 相干性），並在桌面介面提供 4 步驟引導式自動校正精靈（含自動二次掃頻驗證）與完整 HiDPI Canvas 科學聲學圖表（FR、相位／群延遲、脈衝響應、CSD 瀑布圖、聲譜圖、THD 諧波失真）。

## 驗收條件

- [x] **AC-1**：`pcdsp-audio::measurement` 支援 `cpal` 全雙工同步錄放 ESS 掃頻（指定輸入通道如 EVO 4 Mic 1 與輸出聲道對），並提供確定性 DIY 密封箱模擬模式供免硬體測試與預覽。
- [x] **AC-2**：4 步驟精靈可載入 Dayton EMM-6 `.txt` 校準檔、執行掃頻、依所選目標曲線與可解鎖物理護欄計算 AutoEQ（PEQ + 選用 FIR），並一鍵套用執行自動二次掃頻驗證，清楚呈現 Before / After / Target 疊圖與量化 RMSE 改善。
- [x] **AC-3**：HiDPI `<canvas>` 完整繪製頻率響應（支援平滑度切換）、相位／群延遲、脈衝響應（ms + cm 距離刻度）、2.5D CSD 瀑布圖、聲譜衰減熱圖與 H2/H3/THD 失真圖。
- [x] **AC-4**：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 與 `npm run build` 全數通過。
