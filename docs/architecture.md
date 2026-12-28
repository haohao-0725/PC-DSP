# 系統架構（Architecture）

狀態：**Accepted**（對應 [ADR-0002](adr/0002-repository-layout.md)、[ADR-0003](adr/0003-tech-stack-and-dsp-engine.md)、[ADR-0004](adr/0004-system-routing-and-daw-bridge.md)）。

## 1. 技術棧與分層總覽

| 層 | 技術 / Crate | 職責 |
| --- | --- | --- |
| `core/` | 純 Rust library crate（`pcdsp-core`，嚴格零 IO） | 64-bit Biquad（RBJ / Analog-Matched）/ Linkwitz Transform / Crossover / FIR 數學設計、DAG 串並列節點圖模型、Farina ESS 掃頻與反捲積、FFT 頻譜／相位／群延遲／CSD 瀑布圖／THD／Coherence 演算法、具可解鎖安全護欄之 AutoEQ 求解器、Profile 與泛用濾波設定／麥克風 `.cal`/`.txt`（含 Dayton EMM-6 `*1000Hz` 格式）解析匯出器 |
| `audio/` | 原生 Rust library crate（`pcdsp-audio`） | 64-bit 內部精準度無鎖 DAG 串並列即時 DSP 引擎、切換音量保護（Switch Volume Guard）、分區重疊保留 FIR 捲積器、ASRC 抗時鐘漂移重取樣、原生 `.nam` 真空管神經網路推理、CLAP / VST3 外部外掛宿主、全雙工量測管線、`cpal`（WASAPI / CoreAudio）路由與 Null 確定性測試後端 |
| `apps/desktop/` | Tauri 2（`pcdsp-desktop`）+ React 19 / TypeScript / Vite / Tailwind CSS 4 | 跨平台（Windows / macOS）儀器級桌面工作站、系統匣常駐服務、全域快捷鍵、HiDPI Canvas 聲學圖表（FR / Phase / IR / Waterfall / Live RTA）與模組化 DSP 機架操作介面 |
| `apps/cli/` | Rust binary crate（`pcdsp-cli`） | 裝置診斷、離線掃頻分析、AutoEQ 批次驗證、REW / APO 轉換與無失真 WAV 算圖回歸測試工具 |
| `plugins/` | Rust audio plugin crate（`pcdsp-monitor-plugin`，`nih-plug`，Phase 6） | 輕量 DAW 監聽橋接外掛（CLAP / VST3），掛載於 DAW Master / Control Room，即時同步桌面常駐 Profile（專為 Windows ASIO / 專業 DAW 設計） |

## 2. 系統分層圖

```mermaid
flowchart TD
  subgraph UI["apps/desktop（React 19 / TS / Tailwind / System Tray）"]
    TOP["頂部常駐硬體鎖定與 Profile 快切列<br/>來源 → 48kHz/64-bit/延遲/Xrun → EVO 4 | Profile 膠囊"]
    NAV["左側工作區導覽<br/>監聽機架 / 聲學量測與校正 / 訊號產生器 / 設定檔與路由"]
    CHART["中央 HiDPI Canvas 科學圖表<br/>FR / Phase / Group Delay / IR / CSD 瀑布圖 / Live RTA / THD"]
    RACK["圖形化節點路由與 DSP 機架<br/>串列 / 並列 DAG 連線、Bypass、Linkwitz Transform、NAM、外掛槽"]
    METER["右側專業遙測表頭<br/>In & Out dBFS / True Peak / LUFS / Limiter GR / 延遲"]
  end

  subgraph TAURI["apps/desktop/src-tauri（應用服務與常駐守護層）"]
    IPC["Tauri Commands & 30–60Hz 遙測推播"]
    TRAY["系統匣常駐 & 全域快速切換快捷鍵"]
    STORE[".pcdsp 設定檔 / 校正檔 / 麥克風 .cal / REW & APO 匯入匯出"]
    BG["背景計算執行緒池<br/>ESS 反捲積 / AutoEQ 最佳化 / 瀑布圖切片 / 外掛掃描子程序"]
  end

  subgraph CORE["core/（pcdsp-core，純邏輯零 IO，f64 數學）"]
    MODEL["Profile / BusTopology (2.0 / 2.1 / PA) / TargetCurve"]
    ACOUSTIC["ESS Deconv / FDW / Phase / CSD Waterfall / Transfer Function / THD"]
    AUTOEQ["安全護欄 AutoEQ Solver（PEQ + FIR + Auto-Headroom）"]
    FILTER["64-bit Biquad / Linkwitz-Riley Crossover / Min & Linear-Phase FIR"]
  end

  subgraph AUDIO["audio/（pcdsp-audio，即時無鎖音訊引擎）"]
    IN["輸入來源<br/>虛擬音訊裝置（系統 / 播放器 / DAW）或量測麥克風"]
    ASRC["ASRC 自適應重取樣（消除跨裝置時鐘漂移）"]
    DSP["64-bit 即時 DSP 機架 + 等功率交叉淡變（Profile 切換零爆音）"]
    MEAS["全雙工量測引擎<br/>White / Pink / Sine / ESS Sweep + 聲學時間基準 Chirp"]
    OUT["硬體輸出鎖定層<br/>WASAPI (Win) / CoreAudio (macOS) / Null (CI)"]
  end

  subgraph DAW["plugins/（Phase 6：DAW 監聽橋接外掛）"]
    PLUG["CLAP / VST3 Monitor Plugin<br/>透過本機 IPC 同步 Active Profile（支援 ASIO DAW）"]
  end

  UI <-->|"IPC / 遙測"| IPC
  TRAY --> IPC
  IPC --> STORE
  IPC --> BG
  BG --> CORE
  IPC -->|"無鎖參數快照 / 量測指令"| AUDIO
  IN --> ASRC --> DSP --> OUT
  MEAS <-->|"全雙工同步錄放"| OUT
  STORE -.->|"共用 Profile"| PLUG
```

## 3. 64-bit 高完整性 DAG 訊號路由與安全保護管線

為確保系統在任何操作下皆**無數位削波、無低頻量化失真、無切換爆音或音量驟增傷耳**，所有樣本進入即時引擎後一律升為 `f64`，流經可自由組合**串列（Serial）與並列（Parallel）**的有向無環圖（`DspGraph`）節點引擎：

```mermaid
flowchart LR
  IN["虛擬裝置 / 系統音訊 (f32)"] --> ASRC["1. ASRC 抗時鐘漂移<br/>轉 f64"]
  ASRC --> PRE["2. Auto-Headroom 前級<br/>(自動抵消正增益)"]
  PRE --> LT["3. Linkwitz Transform<br/>(密封箱 f0,Q0 → fp,Qp)"]
  LT --> CAL["4. 聲學校正層（鎖定）<br/>AutoEQ PEQ / 分區 FIR"]
  CAL --> TONE["5. 個人調音 EQ 層"]
  TONE --> SPLIT{"6. DAG 路由分流器<br/>(串列 / 並列 / 2.1 分頻)"}
  SPLIT -->|"主幹路徑 / 乾聲"| SUM["7. 混音與時間對齊矩陣<br/>Delay(ms/cm) + 極性"]
  SPLIT -->|"並列染色 / 壓縮路徑"| FX["Compressor / .nam 真空管<br/>/ CLAP·VST3 外掛"]
  FX --> SUM
  SUM --> LIM["8. 4x 超取樣 Lookahead<br/>True-Peak 磚牆限幅"]
  LIM --> GUARD["9. 切換音量保護 &<br/>等功率交叉淡變 (15–30ms)"]
  GUARD --> OUT["10. 表頭量測 & 硬體鎖定輸出<br/>(Audient EVO 4)"]
```

### 音訊完整性與安全保護機制

1. **全路徑 `f64` 濾波與高頻無壓縮選項**：提供標準 RBJ 64-bit TDF-II Biquad、平滑調參專用 SVF、高頻無 Nyquist 壓縮之 Analog-Matched Biquad（Vicanek），以及依目前取樣率動態計算的**原生 Linkwitz Transform 節點**（免手動為 44.1 / 48 / 96 kHz 貼係數）。
2. **切換音量保護（Switch Volume Guard）**：
   - 每個 Profile 記錄其 `Preamp / Auto-Headroom` 與 `中頻參考增益（500 Hz – 2 kHz 平均增益）`，並歸屬輸出目標群組（`Speakers`、`Headphones`、`Line`）。
   - 當從重度前級衰減的喇叭 Profile（例如含 Linkwitz Transform 與低頻增強、`Preamp -22 dB`）切換至耳機或 Bypass Profile（`Preamp 0 dB`）時，若偵測到中頻響度將向上跳增超過門檻（預設 `+3 dB`）或跨入敏感耳機群組，引擎會**自動套用暫時性安全衰減以對齊切換前響度**，並於頂部顯示醒目警戒列供使用者確認硬體旋鈕後一鍵平滑釋放或保持該補償值。
3. **可解鎖式物理安全護欄（Advisory Guardrails with Explicit Override）**：
   - AutoEQ 與 Linkwitz Transform 預設啟用物理風險提示（顯示預期低頻總增益、所需前級餘量與單體衝程提醒），但**不強制寫死**；使用者可主動勾選解鎖上限進行進階調校，再透過實測掃頻的 **THD（H2/H3）與壓縮比對**科學驗證單體是否真正觸及物理極限。
4. **ASRC 跨時鐘穩定機制**：虛擬輸入端與實體 DAC（如 EVO 4）各有獨立晶振，透過 PI 迴路監控環狀緩衝區水位並動態微調重取樣率（ppm 等級），確保長時常駐零爆音、零掉幀。
5. **兩段式 EQ 隔離**：將量測產生的校正 EQ 與個人喜好調音 EQ 拆開，隨時微調聽感不破壞原始聲學基準。

## 4. 聲學量測與自動校正閉環（Closed-Loop Calibration Pipeline）

```mermaid
flowchart LR
  S1["Step 1：硬體與麥克風設定<br/>選定 EVO 4 輸出 + 校正麥克風 + 載入 .cal 檔"] --> S2["Step 2：電平確認與 ESS 掃頻<br/>安全粉紅噪音對電平 → L/R 掃頻（單點或多點平均）"]
  S2 --> S3["Step 3：頻譜與相位分析<br/>反捲積 IR → FDW 視窗 → 心理聲學平滑 / 相位 / 瀑布圖 / THD"]
  S3 --> S4["Step 4：目標曲線與 AutoEQ 求解<br/>Flat / Tilt / Harman / 自訂 → 產生 PEQ (+ 選用 FIR) + Auto-Headroom"]
  S4 --> S5["Step 5：自動二次掃頻驗證<br/>套用新校正檔重掃 → 疊圖對比 Before / After / Target 誤差報告"]
```

## 5. 跨平台系統音訊與 DAW 掛載策略（Windows + macOS）

詳見 [ADR-0004](adr/0004-system-routing-and-daw-bridge.md)（`proposed`），規劃採**雙軌並行**確保全情境覆蓋：

1. **系統全域與一般播放器／WDM·CoreAudio DAW（Phase 2 起）**：
   - **Windows**：透過標準虛擬音訊輸入（如自動偵測並引導設定 VB-Cable / Virtual Audio Device，或使用者指定 Loopback 裝置）承接 Windows 系統與播放器音訊 → PC-DSP 常駐引擎 64-bit 處理 → WASAPI Shared / Exclusive 輸出至 Audient EVO 4。（另保留泛用濾波參數文字檔匯出能力，以利跨工具相容）。
   - **macOS**：透過免核心權限的 CoreAudio HAL 虛擬裝置（支援 BlackHole 2ch/16ch，後續可封裝專案專屬簽章之 `PC-DSP Audio.driver`）承接系統與 DAW 音訊 → PC-DSP 引擎處理 → CoreAudio 輸出至 Audient EVO 4。
2. **專業 ASIO / 低延遲 DAW 監聽整合（Phase 6）**：
   - 提供原生 Rust 編譯的輕量 **CLAP / VST3 監聽橋接外掛（`PC-DSP Monitor`）**，直接掛載於 DAW 的 Master / Control Room 匯流排，與桌面端共用同一份 Profile，徹底解決 Windows ASIO 繞過系統音訊路由的問題，且不會將監聽校正誤算入成品匯出檔。

## 6. 跨平台打包與發佈

延續 `Porfessional_player` 的 GitHub Actions 發佈架構：
- **Windows（64-bit）**：Tauri 2（WebView2），產出免安裝單檔 `.exe` 與選用安裝程式 `.msi`（支援開機自動啟動與系統匣常駐）。
- **macOS（Universal：Apple Silicon + Intel）**：Tauri 2（WKWebView），產出 `.dmg`（支援 Menu Bar 常駐與登入啟動）。
