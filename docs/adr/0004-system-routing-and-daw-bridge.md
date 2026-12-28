---
id: ADR-0004
title: 跨平台系統音訊路由與 DAW 掛載策略
status: accepted
date: 2026-12-28
related: [ADR-0002, ADR-0003]
---

# ADR-0004：跨平台系統音訊路由與 DAW 掛載策略

## 背景

使用者希望 **PC-DSP** 具備以下日常與專業工作流：

1. 可常駐背景自動啟用，取代 Windows 上設定繁瑣的 Equalizer APO，且同時支援 **Windows 與 macOS**。
2. 在同一台音訊介面（例如 **Audient EVO 4**）同時連接 DIY 監聽喇叭與多支耳機時，能即時快速切換校正檔與 `.nam` 真空管染色。
3. 校正完後的通道可被其他 **播放器（Spotify、Chrome、Professional Player 等）與 DAW** 掛載使用。

在實務上，作業系統音訊架構有兩個關鍵工程限制 `[已驗證]`：
- **Windows**：撰寫並散發自研核心層虛擬音訊驅動（WDM / SysVAD）或系統 APO 需昂貴的 **EV Code Signing 憑證與 Microsoft WHQL 認證**，否則無法在未開啟測試模式的 Windows 10/11 上安裝；此外，專業 DAW 若使用 **ASIO** 驅動直連 EVO 4，將完全繞過 Windows 系統混音器與 Equalizer APO。
- **macOS**：CoreAudio 提供免核心權限的使用者空間 **HAL `AudioServerPlugIn`**（例如開源 BlackHole），可穩定建立多聲道虛擬音訊裝置且完整相容 Apple Silicon。

## 決策驅動因素

1. **零驅動簽章門檻、開箱可用**：Windows / macOS 一般環境免關閉系統安全防護即可安裝啟用
2. **零失真、零爆音長時穩定度**：跨虛擬裝置與實體 DAC 時必須解決時鐘漂移（Clock Drift）問題
3. **100% 覆蓋所有情境**：系統日常影音、獨立播放器、WDM/CoreAudio DAW、以及 Windows ASIO DAW 皆能無縫使用同一份校正檔

## 選項

### 選項 A（建議）：雙軌整合架構 — 「虛擬音訊裝置常駐路由（含 ASRC）＋ DAW 監聽橋接外掛（CLAP / VST3）」

1. **軌道 1：系統常駐虛擬音訊路由（Phase 2 啟用，支援系統全域 / 播放器 / 一般 DAW）**
   - **Windows**：支援自動偵測並引導搭配標準已簽章虛擬音訊裝置（如 **VB-Cable** / **Audient EVO 4 Loopback** / 任何虛擬 WDM 裝置）做為 PC-DSP 輸入端 → 經 PC-DSP 內建 **ASRC 自適應重取樣** 消除時鐘漂移 → 64-bit DSP 引擎 → WASAPI Shared/Exclusive 輸出至 EVO 4 實體喇叭輸出。（另保留泛用濾波設定檔文字匯出功能，供多元場景相容使用）。
   - **macOS**：搭配免核心權限的 **BlackHole**（或後續專案內建 CoreAudio HAL Virtual Audio Driver `PC-DSP Audio.driver`）做為系統預設輸出 → PC-DSP 擷取 + ASRC + 64-bit DSP → CoreAudio 輸出至 EVO 4。
   - **所有播放器與 DAW** 只要將輸出指向該虛擬通道，即可自動經過 PC-DSP 校正與 NAM／效果器處理。
2. **軌道 2：DAW 專用監聽橋接外掛（Phase 6 啟用，專治 Windows ASIO DAW）**
   - 提供純 Rust（`nih-plug`）編譯的輕量 **CLAP / VST3 監聽外掛（`PC-DSP Monitor`）**，掛載於 DAW 的 Master / Control Room 匯流排，與桌面端共用同一份即時校正 Profile，並於 DAW 離線匯出（Render / Bounce）時自動提示或 Bypass。

- 優點：
  - 免除 Windows WHQL 核心驅動簽章障礙，開發第一天起即可於真實 Windows / macOS 環境穩定運行
  - 同時解決日常系統音訊、播放器、WDM/CoreAudio DAW 與 Windows ASIO DAW 四大情境
  - 支援即時 RTA、瀑布圖、NAM 真空管、外部效果器與無爆音 Profile 秒切（遠超 Equalizer APO 能力）
  - 搭配 ASRC 確保 24 小時背景常駐零時鐘漂移爆音
- 缺點：
  - 首次設定時需於系統安裝一次免費虛擬音訊驅動（Windows 裝 VB-Cable / macOS 裝 BlackHole；App 內建一鍵偵測與圖文引導）
  - 經由虛擬音訊路由會引入極低緩衝延遲（約 5–12 ms，日常聽音樂與影片完全無感；需要極致超低延遲錄音監聽時則由軌道 2 的 DAW 外掛或 EVO 4 硬體直接監聽負責）

### 選項 B：僅開發 Windows Equalizer APO 前端包裝器

- 優點：Windows 上免裝虛擬聲卡、系統層延遲最低
- 缺點：**完全無法支援 macOS**、無法即時串流 RTA / 掃頻互動整合、無法支援 `.nam` 真空管即時推論與任意 CLAP/VST3 外掛、Windows Update 常洗掉 APO 註冊表、且對 ASIO DAW 無效

### 選項 C：從零自研 Windows 核心驅動（WDM / SysVAD）+ macOS HAL 驅動

- 優點：對終端使用者最無感（安裝包內建專屬驅動名稱）
- 缺點：Windows 端需要公司行號 EV Code Signing 憑證與微軟硬體開發人員計畫 WHQL 簽章審核，無法用於個人開源開發階段；可列為未來商業／正式發行後的遠期增強項目

## 決策

選擇 **選項 A：雙軌整合架構 — 虛擬音訊常駐路由＋ASRC＋DAW 監聽橋接外掛**（已獲使用者確認定案；另保留泛用濾波參數匯出功能，不綁定特定第三方工具）。

## 後果

- 正面：兼顧 Windows / macOS 跨平台一致性、免除核心驅動簽章死胡同，並完整覆蓋日常聽音、播放器與專業 ASIO DAW。
- 負面 / 代價：`pcdsp-audio` 必須在 Phase 2 確實完成 ASRC 抗時鐘漂移控制迴路並進行長時穩定度測試。
- 需要的後續工作：使用者確認後將狀態改為 `accepted`，並於 Phase 2 建立虛擬路由與 ASRC 規格書。
