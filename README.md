# PC-DSP

**跨平台（Windows / macOS）64-bit 聲學量測、自動音場校正與系統常駐模組化 DSP 引擎**  
*Cross-Platform (Windows / macOS) 64-bit Acoustic Measurement, Automated Room/Speaker Calibration & Resident System-Wide Modular DSP Engine built in pure Rust + Tauri 2.*

[![Release](https://img.shields.io/github/v/release/haohao-0725/PC-DSP?label=Download%20Release&color=38bdf8)](https://github.com/haohao-0725/PC-DSP/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-34c77b.svg)](LICENSE)

> **最新版本：`v1.1.2`** — 提供 **Windows 64-bit 免安裝 `.exe`** 與 **macOS Universal（Apple Silicon + Intel）`.dmg`（內附原生免核心權限虛擬驅動 `PC-DSP Audio.driver`）**，請直接前往 [Releases 頁面](https://github.com/haohao-0725/PC-DSP/releases) 下載！

---

## 為什麼做 PC-DSP？

過去調整桌面近場監聽（特別是 DIY 同軸／密封箱喇叭）往往要在 **REW 掃頻 → 匯出文字檔 → 手動轉格式 → 匯入 Equalizer APO → 另外找軟體掛載真空管／壓縮器** 之間來回切換，而且從大衰減喇叭校正檔切回耳機時稍有不慎就會爆音傷耳。

**PC-DSP** 以**純 Rust 64-bit（`f64`）內部精準度原生音訊引擎**將整個流程整合進單一背景常駐軟體：

- **一站式 ESS 聲學量測與自動校正**：內建對數正弦掃頻（ESS）、粉紅／白噪音與正弦波訊號源；支援 **Dayton EMM-6** / UMIK-1 麥克風校準檔匯入；實時檢視頻率響應、相位、群延遲、脈衝響應、2.5D CSD 瀑布圖、聲譜圖、諧波失真（THD）與雙通道相干性；一鍵計算具單體物理保護護欄（可顯式解鎖）的 **AutoEQ（PEQ + 選用 FIR）** 並自動執行**二次掃頻驗證**，還支援跨電腦 **`.pcdsp` 完整校正檔匯出／匯入**。
- **圖形化串列／並列節點 DSP 機架**：拖曳與右鍵即可自由編排串並列路由；內建 **Auto-Headroom 前級**、**Linkwitz Transform**（密封箱低頻延伸）、**RBJ / Vicanek Analog-Matched PEQ**、分區零延遲 **FIR 捲積器**、2.1 **LR4 分頻器**、視覺化 **Studio Compressor**、4x 超取樣 **True-Peak 磚牆限幅器**，以及 **CLAP / VST3** 外部效果器掛載。
- **實機採樣 `.nam` 真空管染色（Block-Planar SIMD 加速）**：內建 6 組來自開源社群之真實硬體真空管與類比前級 `.nam` 模型（EL84 清澈溫潤／飽滿渾厚、EP-3 磁性前級／低頻厚度、Fender Twin Reverb、Deluxe Tube），支援自動 RMS 響度對齊與並列一鍵開關（看影片關、聽音樂開）。
- **零爆音常駐保護機制**：
  - **切換音量保護（Switch Volume Guard）**：喇叭 ↔ 耳機切換時自動對齊中頻參考響度，防止硬體旋鈕過高傷耳。
  - **64-bit ASRC 自適應抗時鐘漂移重取樣**：跨虛擬裝置與實體 DAC 長時間常駐零爆音、零漂移。
  - **輸出裝置誠實鎖定**：外接介面（如 Audient EVO 4）斷線時立即靜音鎖定，絕不誤切筆電內建喇叭。
  - **DAW 監聽橋接外掛（`PC-DSP Monitor.clap`）**：讓 Windows ASIO / macOS CoreAudio DAW 同步同一份校正檔，並於離線算圖（Offline Render）時自動 Bypass。

---

## 快速安裝與虛擬音訊通道設定

### Windows（支援任何筆電／桌機／USB DAC／Audient EVO 4）

1. 從 [Releases](https://github.com/haohao-0725/PC-DSP/releases) 下載 **`pc-dsp.exe`**（或 `PC-DSP-windows-x64-portable.zip`）。
2. **若沒有使用 EVO 4 Loopback（或一般筆電／外接 DAC）**，請安裝下列任一套免費虛擬音訊通道，將 Windows 預設輸出設為虛擬輸入，再由 PC-DSP 接手輸出到實體喇叭／耳機：
   - **VB-Cable（⭐ 最推薦，免費具微軟數位簽章）**：[https://vb-audio.com/Cable/](https://vb-audio.com/Cable/)
   - **VoiceMeeter（免費多路虛擬混音）**：[https://vb-audio.com/Voicemeeter/](https://vb-audio.com/Voicemeeter/)
   - **Virtual Audio Cable Lite（免費極低延遲單通道）**：[https://vac.muzychenko.net/en/](https://vac.muzychenko.net/en/)
3. 完整設定教學（含 EVO 4、Dayton EMM-6 與 DAW ASIO 外掛）：請見 **[docs/windows-setup.md](docs/windows-setup.md)**。

### macOS（Apple Silicon M1–M4 & Intel Universal）

1. 從 [Releases](https://github.com/haohao-0725/PC-DSP/releases) 下載 **`PC-DSP_1.1.2_universal.dmg`**（內已同時包含 **`PC-DSP.app`** 與原生虛擬驅動 **`PC-DSP Audio.driver`**）。
2. **首次開啟解除 Gatekeeper 安全性提示**（開源軟體未經付費 Apple 公證）：
   將 `PC-DSP.app` 拖入「應用程式」後，於終端機執行：
   ```bash
   xattr -cr "/Applications/PC-DSP.app"
   ```
3. **安裝虛擬音訊通道（二選一）**：
   - **⭐ 內附 `PC-DSP Audio.driver`（免核心擴充、免重開機、支援鍵盤音量鍵）**：執行 `.dmg` 內的 `Install-PC-DSP-Audio-Driver.command`（終端機執行 `bash Install-PC-DSP-Audio-Driver.command`）。
   - **或使用開源 BlackHole 2ch**：[https://existential.audio/blackhole/](https://existential.audio/blackhole/)（`brew install blackhole-2ch`）。
4. **⚠️ macOS 權限提醒**：請務必在「**系統設定 → 隱私權與安全性 → 麥克風**」允許 **PC-DSP**，否則 macOS 會將虛擬輸入（`PC-DSP Audio` / `BlackHole 2ch`）靜音！
5. 完整安裝與排解手冊：請見 **[docs/macos-setup.md](docs/macos-setup.md)**。

---

## 開發文件與技術架構

| 文件 | 說明 |
| --- | --- |
| [README.zh-TW.md](README.zh-TW.md) | 繁體中文完整介紹 |
| [docs/windows-setup.md](docs/windows-setup.md) | Windows 虛擬通道、EVO 4、EMM-6 與 DAW 設定指南 |
| [docs/macos-setup.md](docs/macos-setup.md) | macOS Universal、原生 `PC-DSP Audio.driver` 與安全性排解指南 |
| [drivers/macos-hal-driver/README.md](drivers/macos-hal-driver/README.md) | macOS CoreAudio HAL 虛擬驅動原始碼與建置說明 |
| [docs/architecture.md](docs/architecture.md) | 64-bit DAG 音訊引擎、Auto-Headroom、ASRC 與分層架構 |
| [docs/vision.md](docs/vision.md) · [docs/roadmap.md](docs/roadmap.md) | 產品願景與 Phase 1–6 里程碑 |
| [docs/research/2026-12-28-phase1-to-phase6-benchmarks.md](docs/research/2026-12-28-phase1-to-phase6-benchmarks.md) | 聲學演算法、ASRC 漂移與 Block-Planar SIMD NAM 實測基準 |
| [CHANGELOG.md](CHANGELOG.md) | 版本變更紀錄 |

## 從原始碼建置（Developers）

```bash
# 1. 執行 Rust 工作區單元測試與 Clippy
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 2. 建置桌面應用程式（需 Rust 1.80+ 與 Node.js 22+）
cd apps/desktop
npm ci
npx tauri build
```

## 授權條款

本專案採用 **MIT License** 授權；隨附的開源社群 `.nam` 採樣與 UI 設計技能規則皆遵循其各自之開源授權（詳見 `audio/assets/nam/ATTRIBUTION.md` 與 `README.zh-TW.md`）。
