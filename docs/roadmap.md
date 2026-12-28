# 開發路線圖與階段規劃（Roadmap）

本文件規劃 **PC-DSP** 從 Phase 0 到 Phase 6 的完整製作進度與交付項目。每個 Phase 都設計為**可獨立編譯、可自動化測試、可實際聽感或實機驗證**的里程碑。

> 目前狀態：**Phase 0 完成並定案** — ADR-0001 至 ADR-0004 皆已 `accepted`，準備建立 `SPEC-0001` 啟動 Phase 1 至 Phase 6 完整開發。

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

## Phase 0：專案初始化與架構規劃（目前階段）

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

## Phase 2：系統常駐音訊路由（Windows / macOS）與桌面核心控制台（`apps/desktop`）

目標：讓 **PC-DSP 立即成為可每天取代 Equalizer APO 的常駐桌面軟體**，支援快速切換喇叭／耳機校正檔與手動／匯入 REW PEQ。

- [ ] 初始化 Tauri 2 + React 19 + TypeScript + Vite + Tailwind CSS 4 桌面應用殼
- [ ] **跨裝置即時橋接與 ASRC 抗時鐘漂移引擎**：
  - 即時擷取虛擬音訊輸入裝置（Windows：VB-Cable / Virtual Audio / Loopback；macOS：BlackHole / CoreAudio 虛擬裝置）→ 經 `rubato` ASRC PI 迴路平滑同步時鐘 → 輸出至鎖定硬體（如 Audient EVO 4）
  - 實作外接硬體斷線自動靜音保護警示（絕不靜默改播筆電喇叭）
  - 支援連續 1 小時以上雙時鐘長跑穩定度驗證（0 Xrun、無飄移爆音）
- [ ] **系統匣常駐與快速 Profile 切換**：
  - 關閉視窗縮小至系統匣（Windows System Tray / macOS Menu Bar）常駐運作，支援開機自動啟動
  - 頂部常駐硬體狀態列 + 一鍵零爆音切換 Profile 膠囊（喇叭校正 / 多支耳機 / Bypass）+ **切換音量保護自動衰減與警戒橫幅** + 全域快捷鍵
- [ ] **互動式 EQ 編輯、圖形化節點路由與監聽主畫面**（遵循 `docs/design/ui-direction.md`）：
  - HiDPI Canvas 互動式頻率響應、相位與可拖曳 PEQ / Linkwitz Transform 節點曲線（同步顯示即時 RTA 頻譜底圖）
  - **圖形化節點路由畫布（Node Graph）**：視覺化展示串列／並列訊號流向、單節點電平／Bypass 與即時連線編輯
  - 泛用濾波設定檔與 REW PEQ `.txt` 一鍵匯入／匯出（支援相容格式轉換）
  - 即時右側表頭機架（Input / Output dBFS、True Peak、LUFS、Limiter GR、延遲 ms、Xrun 計數）

**Phase 2 驗收標準**：在 Windows / macOS 背景常駐開啟 PC-DSP，從瀏覽器、播放器與 DAW 播放音樂，透過 Audient EVO 4 輸出並隨時無爆音切換喇叭與耳機 Profile。

---

## Phase 3：全雙工聲學量測、專業圖表與自動化校正驗證閉環

目標：完整取代 REW → 匯出 → AI 調整 → 匯入 APO 的繁瑣流程，實現「按下開始量測 → 自動產生 EQ → 自動二次掃頻驗證」的一站式體驗。

- [ ] **全雙工同步量測管線**：
  - 支援輸出至監聽喇叭並同步由校正麥克風錄音（優先完整測試 **Dayton EMM-6** 接於 Audient EVO 4 XLR 48V 通道與硬體迴路參考，並相容 UMIK-1 等 USB 麥克風）
  - 內建聲學時間基準（Acoustic Timing Reference Chirp）與硬體迴路基準（Loopback Ref），精準量測 L/R 抵達時間差（0.05 ms 級）
  - 實作防嘯叫與安全淡入保護機制，避免誤開監聽回授損壞高音單體
- [ ] **4 步驟引導式自動校正精靈（Guided Calibration Wizard）**：
  - Step 1：硬體選取、麥克風 `.cal` 校正檔載入、單體類型與安全護欄預設（近場 DIY 密封箱 / 低音反射箱 / 2.1 系統）
  - Step 2：粉紅噪音電平校準（建議 75–80 dB SPL 舒適量測電平）→ L / R 單點或 3–5 點空間平均 ESS 掃頻
  - Step 3：選擇或微調目標曲線（Flat / Nearfield Tilt / Harman / B&K / 自訂控制點）→ 一鍵計算 AutoEQ（可選全頻段或僅低頻 < 300 Hz 模式、L/R 獨立或聯動）
  - Step 4：**自動二次掃頻驗證（Verification Re-Sweep）**，直接於主畫面對比 `校正前（虛線）` vs `校正後（實線）` vs `目標曲線` 與量化誤差評分卡
- [ ] **專業聲學分析儀表板（HiDPI Canvas）**：
  - 頻率響應（Magnitude，支援可切換平滑度）
  - 相位響應（Wrapped / Unwrapped / Minimum Phase / Excess Phase）與群延遲（Group Delay）
  - 脈衝響應（Impulse Response，支援 ms / 距離 cm 刻度與早期反射標記）
  - **CSD 瀑布圖（Waterfall）** 與 **聲譜衰減圖（Spectrogram）**
  - **諧波失真圖（THD / H2 / H3）**（檢驗 DIY 單體與箱體共振失真）
  - 獨立 **訊號產生器面板**（White / Pink / Sine / Sweep / Polarity，可手動找箱體或桌面共振頻率）

**Phase 3 驗收標準**：以實體校正麥克風對 DIY 同軸監聽喇叭完成完整「掃頻 → 自動 EQ → 二次驗證」流程，並能於同一介面檢視前後頻響、相位與瀑布圖改善。

---

## Phase 4：進階模組化 DSP 機架 — FIR 捲積、2.1 分頻、動態處理與 `.nam` 真空管音色

目標：補齊所有進階發燒與混音 DSP 能力，讓 PC-DSP 成為完整的系統級母帶與音色處理機架。

- [ ] **分區低延遲 FIR 捲積器（Partitioned Overlap-Save FFT Convolver）**：
  - 支援由量測結果自動生成最小相位／混合相位／線性相位 FIR 校正濾波器（4,096–16,384 taps）
  - 支援載入外部 `.wav` 脈衝響應（IR），並清楚顯示總延遲（提供「零延遲 IIR 模式」與「高精度 FIR 模式」一鍵切換）
- [ ] **2.0 / 2.1 低頻管理與分頻矩陣**：
  - 支援單聲道超低音匯流（Mono Sub Sum）+ Linkwitz-Riley HPF/LPF 分頻（12/24/48 dB/oct）
  - 逐聲道距離延遲（`ms` / `cm`）與極性反轉，搭配掃頻相位對齊輔助檢視主喇叭與超低音交越點疊加狀態
- [ ] **內建母帶級動態處理模組**：
  - VCA / RMS Compressor（Threshold、Ratio、Attack、Release、Soft Knee、Auto-Makeup、Sidechain HPF、GR 表頭）
  - 強化版 4x 超取樣 Lookahead True-Peak Limiter
- [ ] **原生 `.nam`（Neural Amp Modeler）真空管／類比染色引擎**：
  - 純 Rust 無配置即時載入與推論標準 `.nam` 模型（支援 WaveNet 與 LSTM 架構）
  - 提供 Input Drive、Output Trim（自動響度匹配選項）、Wet/Dry 混合比例、選用 2x/4x 超取樣抗混疊，以及 `.nam` 常用清單管理
- [ ] **可拖曳重排之模組化 DSP 機架介面**：
  - 自由拖曳模組順序、單模組 Bypass、A/B 雙暫存槽即時盲測比較

**Phase 4 驗收標準**：在 48 kHz / 256 samples 下同時掛載 AutoEQ + FIR（或 PEQ）+ Compressor + `.nam` 真空管模型 + Limiter，音訊執行緒零 Xrun 且 CPU 使用率維持於低負載區間。

---

## Phase 5：外部 DAW 效果器宿主（CLAP & VST3 Plugin Hosting）

目標：允許使用者直接在 PC-DSP 機架中掛載既有的第三方 DAW 效果器（如 FabFilter、TDR Nova/Kotelnikov、磁帶機、母帶壓縮器等）。

- [ ] 實作獨立 **外掛掃描探測子程序（Out-of-Process Plugin Scanner）**，防止異常第三方外掛導致常駐 DSP 主程式崩潰
- [ ] **CLAP 宿主整合**（優先支援現代開源標準，透過 `clack-host`）
- [ ] **VST3 宿主整合**（跨 Windows / macOS 掃描標準系統外掛目錄）
- [ ] 支援外掛參數保存於 `.pcdsp` Profile（含二進位 State Snapshot）、自動延遲補償（PDC）、單槽 Bypass 與原生外掛 GUI 彈出視窗

**Phase 5 驗收標準**：於 Windows 與 macOS 成功掃描並掛載常見 CLAP / VST3 EQ 或 Compressor 外掛，正常開啟其原生視窗調參、儲存於 Profile 並於重啟後完整還原。

---

## Phase 6：DAW 監聽橋接外掛（ASIO 支援）、PA 現場量測擴充與雙平台發佈

目標：解決專業 ASIO DAW 無縫掛載問題，並將聲學量測能力延伸至現場 PA 系統調校，完成正式雙平台打包發佈。

- [ ] **DAW 監聽橋接外掛（`plugins/pcdsp-monitor-plugin`）**：
  - 以純 Rust（`nih-plug`）編譯為 CLAP / VST3 外掛，掛載於 DAW Master / Control Room 匯流排
  - 透過本機 IPC 自動與桌面端同步目前 Profile，並於偵測到 DAW 離線算圖（Offline Render）時自動 Bypass 或發出警示
- [ ] **PA 現場系統擴充模式**：
  - 雙通道即時轉移函數量測（Real-Time Dual-FFT Transfer Function：Magnitude + Phase + Coherence 相干性遮罩，類似 Smaart 工作流）
  - 支援多輸出聲道群組（Main L/R + Sub + Delay Fill）之多通道延遲與分頻矩陣
- [ ] **跨平台正式發佈與打磨**：
  - 完善 GitHub Actions 自動建置（Windows 64-bit `.exe` / `.msi`、macOS Universal `.dmg`）
  - 撰寫 Windows（EVO 4 / Virtual Cable 設定指南）與 macOS（BlackHole / CoreAudio 設定指南）完整使用文件
  - 執行完整 `unslop` + `ui-ux-pro-max` 無障礙與 CJK 排版審查，發佈 `v1.0.0`
