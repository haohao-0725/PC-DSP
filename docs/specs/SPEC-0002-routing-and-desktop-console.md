---
id: SPEC-0002
title: 跨平台常駐音訊路由（ASRC）、系統匣與桌面主控制台
status: done
phase: 2
created: 2026-12-28
updated: 2026-12-28
related: [ADR-0003, ADR-0004, SPEC-0001]
---

# SPEC-0002：跨平台常駐音訊路由（ASRC）、系統匣與桌面主控制台

## 摘要

建置 **PC-DSP** 跨平台（Windows / macOS）即時系統音訊路由引擎（虛擬輸入 → ASRC → 64-bit DAG 引擎 → 硬體鎖定輸出）與 Tauri 2 + React 19 桌面常駐應用程式，提供系統匣常駐、一鍵無爆音切換 Profile、切換音量保護警戒列、互動式頻率響應與 PEQ / Linkwitz Transform 編輯，以及即時表頭與 RTA 顯示。

## 目標

- 於 `pcdsp-audio` 實作無鎖即時路由橋接（`LiveRoutingEngine`）：`cpal` 虛擬輸入 → `ringbuf` SPSC → `AdaptiveAsrcStereo` → `DualSlotDspEngine` + `SignalGenerator` → `cpal` 鎖定實體輸出（斷線即靜音鎖定警示），獨立遙測執行緒 30 Hz 推播表頭與 RTA（絕不阻塞 audio callback）。
- 於 `apps/desktop/` 建立 Tauri 2 + React 19 / TypeScript / Vite / Tailwind CSS 4 應用，支援關閉縮至系統匣常駐、系統匣右鍵快切 Profile / Bypass、本機持久化設定檔並同步輸出 `active-profile.json`（供後續 DAW 監聽外掛即時同步）。
- 嚴格遵循 `docs/design/ui-direction.md`（`unslop` + `ui-ux-pro-max`）：消光深炭灰儀器介面、頂部常駐硬體鎖定與 Profile 快切列、切換音量保護琥珀警示條、HiDPI Canvas 頻響／相位／RTA／互動 PEQ 畫布、右側專業表頭機架與對數主音量推桿。

## 驗收條件

- [x] **AC-1**：Given 任一虛擬音訊輸入與實體輸出裝置，When 啟動即時路由引擎，Then 音訊經 ASRC 與 64-bit DAG 引擎無鎖流暢輸出，外接裝置斷線時立即鎖定靜音並回報錯誤。
- [x] **AC-2**：Given 從高前級衰減喇叭 Profile（LT40）切換至耳機 Profile，When 點擊頂部切換膠囊或系統匣選單，Then 引擎無爆音交叉淡變並觸發 Switch Volume Guard，畫面立即顯示保護衰減橫幅並提供「平滑解除」與「維持並存為微調」。
- [x] **AC-3**：Given 使用者匯入既有的濾波文字檔（如 `CX120-A` 或 REW PEQ `.txt`），Then 正確解析並更新曲線、Auto-Headroom 與可解鎖物理警告，且支援匯出泛用濾波文字檔。
- [x] **AC-4**：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 與前端 `npm run build` 全數通過。
