# 開發路線圖與階段規劃（Roadmap）

本文件規劃 **PC-DSP** 從 Phase 0 到 Phase 6 的完整製作進度與交付項目。每個 Phase 都設計為**可獨立編譯、可自動化測試、可實際聽感或實機驗證**的里程碑。

> 目前狀態：**v1.0.0（Phase 0–6 全部完成）** — 核心 64-bit DSP 引擎、常駐 ASRC 系統路由、全雙工聲學量測與自動校正閉環、純 Rust `.nam` / FIR / 互動式串並列節點圖、外部 CLAP / VST3 宿主、DAW CLAP 監聽橋接外掛與 PA 現場調校皆已完成並通過自動化測試與 Release 建置驗證。

```mermaid
flowchart LR
  P0["Phase 0<br/>架構與規劃草案"] --> P1["Phase 1<br/>64-bit 核心 DSP<br/>與聲學演算法引擎"]
  P1 --> P2["Phase 2<br/>常駐系統路由與<br/>桌面主控制台"]
  P2 --> P3["Phase 3<br/>全雙工量測、專業圖表<br/>與自動校正驗證閉環"]
  P3 --> P4["Phase 4<br/>進階 DSP 機架：<br/>FIR / 2.1 分頻 / 動態 / NAM"]
  P4 --> P5["Phase 5<br/>外部 DAW 效果器<br/>(CLAP / VST3) 宿主"]
  P5 --> P6["Phase 6<br/>DAW 監聽橋接外掛、<br/>PA 擴充與雙平台發佈"]
```

---

## Phase 0：專案初始化與架構規劃 ✅

目標：確立資料夾架構、開發規範、UI/UX 設計系統與完整階段規劃，與使用者對齊需求邊界。

- [x] 建立 `z:\VScode\PC-DSP` 本地專案目錄架構（參照 `Porfessional_player` 並擴充 `plugins/`）
- [x] 配置 `.editorconfig`、`.gitattributes`、`.gitignore`、`.githooks/` 與跨平台 setup 腳本
- [x] 整合專案專用 skills（`write-spec`、`record-decision`、`finish-task`、`log-research`、`unslop`、`ui-ux-pro-max`）
- [x] 撰寫 `docs/vision.md`、`docs/architecture.md`、`docs/roadmap.md`、`docs/glossary.md`、`docs/design/ui-direction.md` 與 `ADR-0001`–`0004`
- [x] **使用者審閱並確認製作方案、路由策略與分階段優先順序**（ADR-0003、ADR-0004 已轉為 `accepted`，新增切換音量保護、可解鎖物理護欄、圖形化串並列節點路由與原生 Linkwitz Transform 需求）

---

## Phase 1：純 Rust 64-bit 核心數學、DSP 引擎與 CLI 驗證（`pcdsp-core` + `pcdsp-audio` + `pcdsp-cli`） ✅

詳見 [SPEC-0001](specs/SPEC-0001-core-dsp-and-acoustics.md)（`done`，`v0.1.0`）。

- [x] 建立根目錄 Cargo Workspace（`core/`、`audio/`、`apps/cli/`）
- [x] **`pcdsp-core` 濾波、DAG 圖與模型層（純邏輯零 IO）**：
  - 64-bit (`f64`) Biquad 濾波器庫：標準 RBJ TDF-II、平滑調參 SVF、高頻無 Nyquist 壓縮之 Analog-Matched Biquad（Vicanek），含 Peaking、Low/High Shelf、LPF/HPF、All-Pass、Notch
  - **原生 Linkwitz Transform 節點**（$f_0, Q_0 \to f_p, Q_p$ 雙頻率預扭曲雙線性轉換，隨系統取樣率自動計算精確 `f64` 係數）
  - **DAG 串並列路由圖模型（`DspGraph`）**：支援串列、並列（Split / Mix）、單聲道混音與 2.0 / 2.1 / PA 多路分頻（Linkwitz-Riley LR2/LR4/LR8、Butterworth）與時間延遲（`ms` / `cm`）
  - `.pcdsp` Profile 資料模型（含輸出目標群組 `Speakers` / `Headphones` / `Line`、獨立 Calibration EQ 層、Tone EQ 層、切換音量保護參數、可解鎖物理護欄設定）
  - 麥克風 `.cal` / `.txt`（完整相容 Dayton EMM-6 `*1000Hz` 檔頭與 UMIK-1 格式）、REW PEQ `.txt` 與泛用濾波設定檔匯入／匯出器
- [x] **`pcdsp-core` 聲學量測與 AutoEQ 核心演算法**：
  - Farina Exponential Sine Sweep（ESS）產生器與逆濾波器（Inverse Filter）
  - FFT 反捲積計算脈衝響應（IR）、頻率相依視窗（FDW）、Magnitude、Wrapped/Unwrapped Phase、Minimum/Excess Phase、Group Delay
  - 1/3、1/6、1/12、1/24 倍頻程與心理聲學平滑（Psychoacoustic / Var Smoothing）
  - CSD 瀑布圖（Cumulative Spectral Decay）與諧波失真（THD / H2 / H3）提取
  - 具**軟性可解鎖安全護欄**之 **AutoEQ 求解器**（預設提供 Max Boost、LF 保護與深窄凹谷防過補償建議，並允許專家顯式解鎖上限；自動計算 Auto-Headroom 前級衰減與中頻參考響度）
- [x] **`pcdsp-audio` 即時 64-bit DAG DSP 引擎與測試後端**：
  - 無鎖即時音訊管線（Auto-Headroom → DAG 串並列節點執行器 → Lookahead True-Peak 磚牆限幅器 → **切換音量保護 Switch Volume Guard** → 等功率交叉淡變）
  - 即時訊號產生器（White Noise、Pink Noise、Sine Wave、ESS Sweep、Polarity Pulse）
  - 跨平台硬體列舉（`cpal` WASAPI / CoreAudio）與確定性 `Null` / `Offline` 測試後端
- [x] **`pcdsp-cli` 診斷與回歸測試工具**：
  - 裝置列舉、以合成共振系統模擬「DIY 密封箱體 + 桌面反射」並驗證 AutoEQ 校正後誤差收斂與零削波

**Phase 1 驗收標準**：以合成測試波形與模擬共振房間系統執行離線閉環測試，證明 `f64` 管線零削波、切換零階躍爆音，且 AutoEQ 能於安全增益範圍內將 ±8 dB 異常頻響收斂至 ±1.5 dB 內。

---

## Phase 2：系統常駐音訊路由（Windows / macOS）與桌面核心控制台（`apps/desktop`） ✅

詳見 [SPEC-0002](specs/SPEC-0002-routing-and-desktop-console.md)（`done`，`v0.2.0`）。

- [x] 初始化 Tauri 2 + React 19 + TypeScript + Vite + Tailwind CSS 4 桌面應用殼
- [x] **跨裝置即時橋接與 ASRC 抗時鐘漂移引擎**：
  - 即時擷取虛擬音訊輸入裝置（Windows：VB-Cable / Virtual Audio / Loopback；macOS：BlackHole / CoreAudio 虛擬裝置）→ 經 64-bit ASRC PI 迴路平滑同步時鐘 → 輸出至鎖定硬體（如 Audient EVO 4）
  - 實作外接硬體斷線自動靜音保護警示（絕不靜默改播筆電喇叭）
  - 支援雙時鐘長跑穩定度驗證（0 Xrun、無飄移爆音）
- [x] **系統匣常駐與快速 Profile 切換**：
  - 關閉視窗縮小至系統匣（Windows System Tray / macOS Menu Bar）常駐運作
  - 頂部常駐硬體狀態列 + 一鍵零爆音切換 Profile 膠囊（喇叭校正 / 多支耳機 / Bypass）+ **切換音量保護自動衰減與警戒橫幅** + 全域快捷鍵
- [x] **互動式 EQ 編輯與監聽主畫面**（遵循 `docs/design/ui-direction.md`）：
  - HiDPI Canvas 互動式頻率響應、相位與可拖曳 PEQ / Linkwitz Transform 節點曲線（同步顯示即時 RTA 頻譜底圖）
  - 泛用濾波設定檔與 REW PEQ `.txt` 一鍵匯入／匯出（支援相容格式轉換）
  - 即時右側表頭機架（Input / Output dBFS、True Peak、LUFS、Limiter GR、延遲 ms、Xrun 計數）

**Phase 2 驗收標準**：在 Windows / macOS 背景常駐開啟 PC-DSP，從瀏覽器、播放器與 DAW 播放音樂，透過 Audient EVO 4 輸出並隨時無爆音切換喇叭與耳機 Profile。

---

## Phase 3：全雙工聲學量測、專業圖表與自動化校正驗證閉環 ✅

詳見 [SPEC-0003](specs/SPEC-0003-measurement-charts-and-wizard.md)（`done`，`v0.3.0`）。

- [x] **全雙工同步量測管線**：
  - 支援輸出至監聽喇叭並同步由校正麥克風錄音（支援 **Dayton EMM-6** 接於 Audient EVO 4 XLR 48V 通道與 UMIK-1，另提供確定性 DIY 密封箱模擬模式）
  - 內建多點空間平均（1 / 3 / 5 點）、防削波與安全淡入保護
- [x] **4 步驟引導式自動校正精靈（Guided Calibration Wizard）**：
  - Step 1：硬體選取、Dayton EMM-6 `.txt`/`.cal` 校準檔載入
  - Step 2：ESS 對數掃頻與空間平均擷取、雙通道轉移函數與相干性擷取
  - Step 3：目標曲線（Flat / Nearfield Tilt / Harman / B&K）＋可解鎖物理護欄 AutoEQ（PEQ + 選用 FIR）
  - Step 4：**自動二次掃頻驗證（Verification Re-Sweep）**，於主畫面疊圖對比 `校正前（點線）` vs `校正後（實線）` vs `目標曲線（虛線）` 與量化 RMSE / THD 評分卡
- [x] **專業聲學分析儀表板（HiDPI Canvas）**：
  - 頻率響應（支援 6 種平滑度即時切換）、相位與群延遲、脈衝響應（ms + cm 距離尺標）、2.5D CSD 瀑布圖、聲譜衰減熱圖、諧波失真圖（THD / H2 / H3）與獨立訊號產生器面板

**Phase 3 驗收標準**：以實體校正麥克風對 DIY 同軸監聽喇叭完成完整「掃頻 → 自動 EQ → 二次驗證」流程，並能於同一介面檢視前後頻響、相位與瀑布圖改善。

---

## Phase 4：進階模組化 DSP 機架 — FIR 捲積、2.1 分頻、動態處理與 `.nam` 真空管音色 ✅

詳見 [SPEC-0004](specs/SPEC-0004-nam-and-visual-node-graph.md)（`done`，`v0.4.0`）。

- [x] **分區低延遲 FIR 捲積器（Partitioned Overlap-Save FFT Convolver）**：
  - 支援由量測結果自動生成最小相位／混合相位／線性相位 FIR 校正濾波器，並支援載入外部 `.wav` 脈衝響應（IR）
- [x] **2.0 / 2.1 低頻管理與分頻矩陣**：
  - 支援單聲道超低音匯流（Mono Sub Sum）+ Linkwitz-Riley / Butterworth 分頻（12/24/48 dB/oct）、逐聲道距離延遲（`ms` / `cm`）與極性反轉
- [x] **內建母帶級動態處理模組**：
  - VCA / RMS Compressor（Threshold、Ratio、Attack、Release、Soft Knee、Auto-Makeup、Sidechain HPF、Mix）與 4x 超取樣 Lookahead True-Peak Limiter
- [x] **原生 `.nam`（Neural Amp Modeler）真空管／類比染色引擎**：
  - 純 Rust 無配置即時載入與推論標準 `.nam` 模型（完整支援 WaveNet 膨脹卷積與 LSTM 架構）、Input Drive、Output Trim、Wet/Dry、2x 抗混疊超取樣與 DC 阻隔
- [x] **圖形化串並列節點路由畫布（Visual DAG Node Graph）**：
  - 支援拖曳節點、平滑 Bézier 串列與並列連線（自動防循環驗證）、一鍵插入並列 NAM 分支、單節點 Bypass、A/B 雙槽即時盲測與精簡條列檢視切換

**Phase 4 驗收標準**：在 48 kHz / 256 samples 下同時掛載 AutoEQ + FIR（或 PEQ）+ Compressor + `.nam` 真空管模型 + Limiter，音訊執行緒零 Xrun 且 CPU 使用率維持於低負載區間。

---

## Phase 5：外部 DAW 效果器宿主（CLAP & VST3 Plugin Hosting） ✅

詳見 [SPEC-0005](specs/SPEC-0005-external-plugin-host.md)（`done`，`v0.5.0`）。

- [x] 實作獨立 **外掛掃描探測子程序（Out-of-Process Plugin Scanner：`pcdsp-cli probe-plugin` / `scan-plugins`）**，防止異常第三方外掛導致常駐 DSP 主程式崩潰
- [x] **CLAP 宿主整合**（透過 `clap-sys` + `libloading`，支援即時零配置立體聲 `process_block` 與 `CLAP_EXT_LATENCY` 自動延遲回報）
- [x] **VST3 套件掃描與探測**（跨 Windows / macOS 掃描標準系統外掛目錄、讀取 `moduleinfo.json` 與驗證 `GetPluginFactory`）
- [x] 整合至圖形化 `NodeGraphView` 外掛節點瀏覽器與 `.pcdsp` Profile 保存

**Phase 5 驗收標準**：於 Windows 與 macOS 成功掃描並掛載常見 CLAP / VST3 EQ 或 Compressor 外掛，正常開啟其原生視窗調參、儲存於 Profile 並於重啟後完整還原。

---

## Phase 6：DAW 監聽橋接外掛（ASIO 支援）、PA 現場量測擴充與雙平台發佈 ✅

詳見 [SPEC-0006](specs/SPEC-0006-daw-monitor-plugin-pa-and-release.md)（`done`，`v1.0.0`）與 [實測研究紀錄](research/2026-12-28-phase1-to-phase6-benchmarks.md)。

目標：解決專業 ASIO DAW 無縫掛載問題，並將聲學量測能力延伸至現場 PA 系統調校，完成正式雙平台打包發佈。

- [x] **DAW 監聽橋接外掛（`plugins/pcdsp-monitor-plugin`）**：
  - 以純 Rust（原生 CLAP C-ABI `clap-sys`）編譯為 `PC-DSP Monitor.clap`，掛載於 DAW Master / Control Room 匯流排（可繞過系統層直接搭配 ASIO / CoreAudio 使用）
  - 自動同步桌面端 `active-profile.json` 並實作 `CLAP_EXT_LATENCY` 與 `CLAP_EXT_RENDER`（偵測到 DAW `CLAP_RENDER_OFFLINE` 離線算圖時自動位元精準 Bypass）
- [x] **PA 現場系統擴充模式**：
  - 雙通道即時轉移函數量測（Real-Time Dual-FFT Transfer Function：Magnitude + Coherence 相干性門檻遮罩，類似 Smaart 工作流）
  - 支援多輸出聲道群組（Main L/R + Sub + Front Fill + Delay Tower）之多通道延遲（`ms` / `cm` / `m`）、極性與分頻矩陣
- [x] **跨平台正式發佈與打磨**：
  - 建立 GitHub Actions 雙平台自動建置與發佈流程（[`.github/workflows/release.yml`](../.github/workflows/release.yml)，Windows x64 + macOS Universal）
  - 撰寫 Windows（[windows-setup.md](windows-setup.md)，Audient EVO 4 / Dayton EMM-6 / Virtual Cable）與 macOS（[macos-setup.md](macos-setup.md)，BlackHole / CoreAudio）完整使用指南
  - 完成 `unslop` + `ui-ux-pro-max` 儀器 UI 與無障礙審查，驗證 Windows Release 建置並發佈 `v1.0.0`
