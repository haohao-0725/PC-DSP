# UI 設計方向（UI Direction）

狀態：**Accepted**（已於 Phase 0 確認，包含圖形化節點路由與切換音量保護視覺規範）。

本文件融合兩套方法論，專為 **PC-DSP** 的聲學量測與常駐 DSP 控制台打造：
1. **視覺氣質與儀器美學**：承襲參考專案 `Porfessional_player` 的 [unslop](../../.agents/skills/unslop/SKILL.md) 設計方向——沉穩、精準、低反光的錄音室消光炭灰精密儀器感（Studio Instrument Grade）。
2. **資訊架構、高密度儀表板與圖表無障礙**：結合 [ui-ux-pro-max](../../.agents/skills/ui-ux-pro-max/SKILL.md)（App Shell、`Density: 8/10`、`Motion: 3/10`、`Variance: 4/10`、Canvas 串流圖表規範與 WCAG 對比度要求）。

**做任何 UI 前必做流程**：
1. 讀本檔。
2. 讀 `.agents/skills/unslop/SKILL.md`（及 `references/tokens.md`、`references/signs.md`、`references/cjk.md`）。
3. 針對特定元件或圖表互動，執行 `.agents/skills/ui-ux-pro-max/scripts/search.py` 查詢對應 `--domain` / `--stack` 指導。
4. 實作完成後同時通過兩套檢查清單。

## 1. Direction（unslop 五行定位）

| 項目 | 內容 |
| --- | --- |
| **Product** | 讓桌面 DIY 監聽喇叭玩家與音響工程師能在單一常駐軟體中完成聲學掃頻、自動化安全校正、二次驗證與模組化 DSP／NAM 掛載的跨平台系統 DSP 工具（PC-DSP） |
| **Character** | 沉穩、精密、科學儀器感（calm, exact, acoustic-instrument grade） |
| **World** | 聲學實驗室測量分析儀（Audio Precision / Smaart）結合母帶級機架處理器（FabFilter Pro-Q / 外置類比機架）：消光深炭灰機箱、1px 精細座標格線、等寬科學數值讀數、真實訊號表頭 |
| **Moments** | 1）**中央高解析聲學圖表與互動式 EQ 畫布**：在同一對數頻率座標（20 Hz – 20 kHz）清晰疊合「校正前（點線）」「目標曲線（虛線）」「校正後（實線）」「即時 RTA 底圖」與可拖曳 PEQ 控制節點，並可一鍵切換相位、群延遲、脈衝與 CSD 瀑布圖　2）**圖形化節點路由畫布（Visual Node Graph）**：以直覺的模組節點與 Bézier 訊號連線展示**串列（Serial）與並列（Parallel）**音訊流向（如乾濕分流、2.1 分頻分支、`.nam` 並列染色），每個節點即時顯示 Bypass LED、訊號電平與 GR，並可隨時切換精簡條列模式 |
| **Signature** | **頂部常駐音訊路徑條＋一鍵 Profile 切換膠囊**：一眼看清 `輸入來源 → 48 kHz / 64-bit / 延遲 ms / Xrun 0 → Audient EVO 4`，旁邊常駐 `監聽喇叭 [校正]` / `耳機` / `NAM 真空管` / `Bypass` 零爆音秒切按鈕 |

## 2. 色彩系統與語意紀律

### 基底與機箱灰階（延續 `Porfessional_player` 暗色控制台系統）

| Token | Hex | 用途 |
| --- | --- | --- |
| `--dsp-bg-deep` | `#0D0F12` | 最底層畫布與圖表座標背景（高對比、低眩光） |
| `--dsp-bg-base` | `#121418` | 主視窗基底 |
| `--dsp-bg-panel` | `#171A1F` | 側欄、機架模組卡、設定區塊 |
| `--dsp-bg-raised` | `#20242B` | 互動按鈕、懸停狀態、輸入欄位、彈窗 |
| `--dsp-border` | `rgba(236, 239, 244, 0.08)` | 1px 精密髮絲格線與面板分隔 |
| `--dsp-border-strong` | `rgba(236, 239, 244, 0.16)` | 作用中邊框、焦點框與刻度主線 |
| `--dsp-text-primary` | `#ECEFF4` | 主要標題與數值（對比度 > 13:1） |
| `--dsp-text-secondary` | `#A0A8B4` | 標籤、座標刻度、次要說明（對比度 > 6.5:1） |
| `--dsp-text-muted` | `#737C8A` | 輔助格線標記與停用狀態 |

### 科學曲線與語意色（遵守 `ui-ux-pro-max` 圖表無障礙：顏色永遠搭配不同線型！）

| 角色 | 顏色 | 線型 / 視覺區分 | 用途 |
| --- | --- | --- | --- |
| **主強調 / 左聲道 L** | `#38BDF8`（Broadcast Cyan） | 實線（2px） | 作用中控制項、左聲道頻響、選中 EQ 節點 |
| **右聲道 R / 真空管 NAM** | `#F59E0B`（Warm Amber） | 實線（2px，標註 `R`） | 右聲道頻響曲線、`.nam` 類比染色模組點綴 |
| **校正後 / 安全綠** | `#34C77B`（Studio Emerald） | 實線（2.5px） | 二次掃頻驗證後曲線、安全電平區、引擎正常運行 |
| **目標曲線（Target）** | `#94A3B8`（Neutral Silver） | 長虛線（`6 4`） | 校正目標參考線（Flat / Tilt / Harman / 自訂） |
| **校正前原始（Before）** | `rgba(236, 239, 244, 0.42)` | 點線（`2 3`） | 原始量測殘影，用於前後對比 |
| **警戒 / 限幅 GR** | `#EAB308`（Signal Yellow） | 實心條 / 警示標記 | 接近 0 dBFS、限幅器作動 GR、AutoEQ 增益接近上限 |
| **削波 / 硬體斷線** | `#E5484D`（Signal Red） | 實心警示 + 明確文字 | Clipping、硬體斷線鎖定、掃頻高電平安全鎖 |

## 3. 版面架構（App Shell，Density 8/10）

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ [Top Hardware Bar] 輸入: Virtual In  →  48kHz·64-bit·6.2ms·Xrun 0  → EVO 4  │
│                    Profile: [● 監聽喇叭] [耳機] [NAM 真空管] [Bypass]  [M]  │
├──────┬─────────────────────────────────────────────────────────┬─────────────┤
│ 導覽 │ [中央主工作區]                                          │ [右側表頭]  │
│      │                                                         │             │
│ 監聽 │  HiDPI Canvas 聲學圖表與互動 EQ 區                      │  In   Out   │
│ 機架 │  [FR] [Phase/GD] [IR] [Waterfall] [THD] [Live RTA]      │  dBFS dBFS  │
│      │  20Hz ─────────── 1kHz ─────────── 20kHz                │  TP   TP    │
│ 聲學 │  (十字游標即時讀取 Hz / dB / deg / ms，支援滾輪縮放)    │  LUFS GR    │
│ 校正 │                                                         │             │
│       ├─────────────────────────────────────────────────────────┤  Auto-Head  │
│ 訊號  │  [下方：圖形化節點路由畫布 (Node Graph) / 精簡機架切換] │  -22.0 dB   │
│ 產生  │    [In]─►[Pre]─►[LT]─►[AutoEQ]─┬─►[Tone]───────►[Sum]   │  Guard: ON  │
│       │                                └─►[NAM 並列]───►  │     │  Master dB  │
│ 設定  │                                                [Lim]─►Out│ [對數推桿] │
└───────┴─────────────────────────────────────────────────────────┴─────────────┘
```

### 3.1 切換音量保護與軟性安全警告介面規範
- **切換音量保護橫幅（Top Bar 下方動態安全條）**：當從大前級衰減 Profile（如喇叭 `-22 dB`）切換到耳機或 Bypass（`0 dB`）觸發保護時，立即以克制琥珀警戒條提示：`切換音量保護作用中（暫時衰減 -19.0 dB，對齊前組響度）` 並提供 `[平滑解除保護]` 與 `[維持此衰減]` 按鈕，嚴禁無預警突發大音量。
- **物理保護可解鎖提示**：當 AutoEQ / Linkwitz Transform 增益超過建議安全門檻時，於參數面板顯示清晰風險說明與預期低頻增益，並提供明確的 `[進階解鎖物理上限]` 開關，解鎖後以低調琥珀徽章標示 `上限已解鎖（建議搭配掃頻 THD 檢驗）`。

## 4. 關鍵互動與效能規範

1. **HiDPI Canvas 60fps 渲染與解耦**：所有頻響曲線、即時 RTA、相位、脈衝響應與 3D/2D CSD 瀑布圖一律以 `<canvas>` 繪製，並透過 `requestAnimationFrame` 讀取 Rust 推播的節流快照；高頻率重繪絕不觸發 React 整樹 re-render。
2. **繁體中文排版與數值紀律**：設定 `lang="zh-Hant"`，字體優先 `"Noto Sans TC", "PingFang TC", "Microsoft JhengHei UI"`；所有數值（`Hz`、`dB`、`ms`、`Q`、`deg`、`SPL`）強制使用等寬字體（`JetBrains Mono`）與 `tabular-nums`，杜絕數字跳動造成版面抖動（CLS = 0）。
3. **單體與聽力安全防呆 UX**：
   - 開始任何測試音或掃頻前，按鈕附近明確顯示目前輸出電平（如 `-18 dBFS`），並保留顯眼的即時 **靜音／緊急中止（`Esc` / `Space`）** 控制。
   - 關閉主視窗時清楚提示「PC-DSP 已縮小至系統匣持續運作」，避免使用者誤以為音效消失。
4. **反套版禁止事項**：
   - 禁止紫藍漸層、發光霓虹邊框、毛玻璃模糊疊層拖慢效能、用 Emoji 取代圖示（統一使用 `lucide-react` 固定線寬線性圖示）。
   - 禁止假裝飾性頻譜動畫——畫面上每一條曲線與指針都必須來自原生 Rust 引擎的真實訊號。
   - 嚴格遵守 `prefers-reduced-motion`，動畫僅用於克制且具意義的微互動（150–200 ms `cubic-bezier(0.22, 1, 0.36, 1)`）。
