---
id: ADR-0003
title: 技術棧、64-bit DSP 引擎與聲學核心選型
status: accepted
date: 2026-12-28
related: [ADR-0002, ADR-0004]
---

# ADR-0003：技術棧、64-bit DSP 引擎與聲學核心選型

## 背景

**PC-DSP** 目標為跨平台（Windows / macOS）常駐型桌面聲學校正與模組化 DSP 工具。核心要求如下：

- 使用 **Rust** 開發核心與原生音訊引擎，並確保**聲音完整性、零失真、零爆音**
- 內建聲學掃頻量測（White / Pink / Sine / ESS）、專業圖表（FR / Phase / IR / Waterfall / Live RTA / THD）與具物理保護的 AutoEQ
- 支援高精準度 PEQ、分區 FIR、2.0/2.1 分頻、Compressor、True-Peak Limiter、原生 `.nam` 真空管模型與外部 CLAP/VST3 外掛
- UI 設計承襲 `Porfessional_player`（`unslop`）並結合 `ui-ux-pro-max-skill`

## 決策驅動因素

1. **音訊完整性與零失真**：64-bit (`f64`) 內部濾波精度、自動前級餘量、無鎖零配置即時執行緒、ASRC 抗時鐘漂移
2. **純 Rust 演算法掌控力**：ESS 反捲積、FDW、AutoEQ 最佳化與 `.nam` 推論全數可控、無外部黑盒依賴
3. **跨平台效能與輕量化**：低 CPU / RAM 佔用適合全天候背景常駐，且能同時產出 Windows 與 macOS 原生發佈檔
4. **專業圖表渲染效能**：60fps HiDPI Canvas 科學圖表不阻塞音訊執行緒

## 選項

### 選項 A（建議）：純 Rust 64-bit 原生 DSP 引擎 + Tauri 2 + React 19 / TypeScript / Tailwind CSS 4

- 核心 Rust crates 規劃：
  - FFT 與捲積：`rustfft` / `realfft`（純 Rust，SIMD 加速，用於 ESS 反捲積、RTA、CSD 瀑布圖與分區 Overlap-Save FIR 捲積）
  - 跨平台音訊裝置：`cpal`（WASAPI / CoreAudio，支援多聲道輸入輸出與全雙工）
  - 抗時鐘漂移重取樣（ASRC）：`rubato`（動態微調重取樣率消除雙裝置時鐘飄移）
  - 無鎖即時通訊：`ringbuf` + `rtrb` / `triple_buffer` + `atomic`
  - 響度與表頭：`ebur128` + 自研 4x 超取樣 True-Peak 偵測與磚牆限幅器
  - 音檔存取（量測 IR 匯入匯出 / 離線測試）：`hound`（24-bit / 32-bit float WAV）
  - 原生 `.nam` 推論：純 Rust 實作標準 WaveNet / LSTM JSON 模型載入器與零配置推論（免綁定 C++ Eigen/RTNeural 建置鏈）
  - 外部外掛宿主（Phase 5）：`clack-host`（CLAP）+ 獨立子程序掃描與 VST3 FFI 橋接
  - 桌面框架：Tauri 2（含系統匣常駐 `tray-icon`、開機自動啟動 `autostart`、全域快捷鍵 `global-shortcut`）
- 優點：
  - 與 `Porfessional_player` 技術棧 100% 一致，維護與跨平台打包流程成熟可靠
  - 全程 `f64` 濾波與零配置即時執行緒確保發燒級音訊完整性
  - Web 前端（React + HiDPI Canvas）可完整發揮 `unslop` 與 `ui-ux-pro-max` 的專業設計能力
- 缺點：
  - 需自行實作並嚴格驗證 Farina ESS 反捲積、AutoEQ 最佳化器與 `.nam` 推論（皆可於 Phase 1 / 4 以自動化數學測試驗證）

### 選項 B：純 Rust + egui / iced 原生介面

- 優點：不依賴 WebView，單一執行檔更小
- 缺點：無法運用 `ui-ux-pro-max` 與 `unslop` Web CSS/Tailwind 體系，繁體中文複雜排版與高密度儀表板調整成本高

### 選項 C：C++ / JUCE 全家桶

- 優點：VST3 宿主與音訊生態最成熟
- 缺點：不符合使用者指定使用 Rust 開發之需求，且 JUCE 授權與 UI 現代化成本較高

## 決策

選擇 **選項 A：純 Rust 64-bit 原生 DSP 引擎 + Tauri 2 + React 19 / TypeScript / Tailwind CSS 4**（已獲使用者確認定案）。

補充納入之核心演算法確認：
- 64-bit 濾波庫同時提供標準 RBJ TDF-II、平滑調參 SVF、高頻無 Nyquist 壓縮之 Analog-Matched Biquad（Vicanek），以及原生雙預扭曲 Linkwitz Transform 節點。
- DSP 機架採有向無環圖（DAG）架構，同時支援串列與並列音訊路由與視覺化節點編輯。
- 物理安全保護採「軟警告 + 可顯式解鎖」設計，並加入跨 Profile **切換音量保護（Switch Volume Guard）**。

## 後果

- 正面：兼顧 64-bit 無失真音質、常駐輕量效能、高度自訂的聲學儀器 UI 與 Windows / macOS 雙平台打包。
- 負面 / 代價：Phase 5 的外部 VST3 宿主在雙平台 ABI 測試上需較多驗證工時（因此合理排於核心校正與 `.nam` 之後）。
- 需要的後續工作：使用者確認後將本 ADR 狀態改為 `accepted`，並於 Phase 1 建立 Cargo Workspace 與 `SPEC-0001`。
