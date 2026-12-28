---
id: SPEC-0006
title: DAW 監聽橋接外掛（CLAP）、PA 現場多路矩陣與雙平台正式發佈
status: done
phase: 6
created: 2026-12-28
updated: 2026-12-28
related: [ADR-0003, ADR-0004, SPEC-0005]
---

# SPEC-0006：DAW 監聽橋接外掛（CLAP）、PA 現場多路矩陣與雙平台正式發佈

## 摘要

實作純 Rust DAW 專用監聽橋接外掛（`pcdsp-monitor-plugin`，編譯為原生 `.clap`，自動同步桌面端 `active-profile.json` 並支援 DAW 離線算圖自動 Bypass），於桌面端補齊 PA 現場多路延遲與雙通道轉移函數／相干性調校介面，建立 Windows / macOS 使用指南、實測研究紀錄與雙平台 GitHub Actions 發佈流程，並建置驗證 Windows Release 執行檔與 `.clap` 外掛。

## 驗收條件

- [x] **AC-1**：`plugins/pcdsp-monitor-plugin` 編譯為原生 `.clap` 動態函式庫，正確匯出 `clap_entry`、`CLAP_EXT_AUDIO_PORTS`、`CLAP_EXT_LATENCY` 與 `CLAP_EXT_RENDER`（離線算圖自動 Bypass）。
- [x] **AC-2**：使用 Phase 5 `pcdsp-cli probe-plugin` 與 `ClapPluginInstance` 實際載入並處理編譯產出的 `PC-DSP Monitor.clap` 二進位檔，完成真實 ABI 端對端音訊驗證。
- [x] **AC-3**：桌面介面新增 **PA 現場調校** 視圖（多匯流排延遲 `ms / cm / m`、極性反轉、即時 Dual-FFT 轉移函數與相干性門檻檢視）。
- [x] **AC-4**：完成 `docs/windows-setup.md`、`docs/macos-setup.md`、`docs/research/` 實測紀錄、`.github/workflows/release.yml`，並成功建置 Windows Release `pc-dsp.exe`、`pcdsp-cli.exe` 與 `PC-DSP Monitor.clap`，全套測試與 Clippy 零警告通過。
