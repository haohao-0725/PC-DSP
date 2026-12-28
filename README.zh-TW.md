# PC-DSP

**跨平台（Windows / macOS）桌面聲學量測、自動音場校正與系統常駐模組化 DSP 引擎**

> 目前狀態：**v1.1.1** — 提供 Windows 64-bit `.exe` 與 macOS Universal `.dmg`（隨附自帶免核心權限虛擬音訊驅動 `PC-DSP Audio.driver`），請至 [GitHub Releases](https://github.com/haohao-0725/PC-DSP/releases) 下載。

**PC-DSP** 以 **純 Rust 64-bit 內部精準度原生音訊引擎 + Tauri 2** 打造，將過去分散在 REW、手動參數轉換、Equalizer APO 與外掛宿主之間的繁瑣流程整合成單一背景常駐軟體：

- **一站式聲學量測與自動校正**：內建 White / Pink Noise、Sine Wave 與 Exponential Sine Sweep（ESS）掃頻，即時檢視頻率響應、相位、群延遲、脈衝響應、瀑布圖（CSD）、即時 RTA 與諧波失真（THD）；支援麥克風校正檔匯入、自動產生具單體保護護欄（可解鎖）的 AutoEQ（IIR PEQ / FIR）、自動執行二次掃頻驗證校正成效，並支援跨電腦 **`.pcdsp` 完整校正檔匯出與匯入**。
- **零失真、高完整性音訊管線**：內部 `f64` 雙精度濾波、自動餘量補償（Auto-Headroom）、True-Peak 磚牆安全限幅、無爆音交叉淡變 Profile 切換、切換音量保護（Switch Volume Guard），以及自適應抗時鐘漂移重取樣（ASRC）。
- **圖形化串並列模組化 DSP 機架**：支援 2.0 / 2.1 分頻與時間對齊、視覺化 Compressor / Limiter / Linkwitz Transform、內嵌 6 組開源實機 `.nam` 真空管／類比前級模型（Block-Planar SIMD 加速，支援並列一鍵開關），以及外部 DAW 效果器（CLAP / VST3）掛載。
- **跨平台常駐與 DAW 整合**：Windows 支援 **VB-Cable / VoiceMeeter / EVO 4 Loopback**；macOS 自帶原生免重開機 **`PC-DSP Audio.driver`**（亦相容 **BlackHole 2ch**）；DAW 可直接掛載 **`PC-DSP Monitor.clap`**（離線匯出自動 Bypass）。

## 文件導覽

- Windows 實戰安裝指南（含免費虛擬通道下載連結、EVO 4 與 Dayton EMM-6）：[docs/windows-setup.md](docs/windows-setup.md)
- macOS 實戰安裝指南（含 `PC-DSP Audio.driver` 安裝、Gatekeeper 安全性排除與麥克風權限說明）：[docs/macos-setup.md](docs/macos-setup.md)
- macOS 原生虛擬音訊驅動專案：[drivers/macos-hal-driver/README.md](drivers/macos-hal-driver/README.md)
- 產品願景：[docs/vision.md](docs/vision.md)
- 系統架構與訊號管線：[docs/architecture.md](docs/architecture.md)
- 分階段開發路線圖：[docs/roadmap.md](docs/roadmap.md)
- UI 設計方向（`unslop` + `ui-ux-pro-max`）：[docs/design/ui-direction.md](docs/design/ui-direction.md)
- 實測基準與研究紀錄：[docs/research/2026-12-28-phase1-to-phase6-benchmarks.md](docs/research/2026-12-28-phase1-to-phase6-benchmarks.md)
- 技術決策紀錄（ADR）：[docs/adr/README.md](docs/adr/README.md)
- 聲學與 DSP 術語表：[docs/glossary.md](docs/glossary.md)
- 開發與 Git 規範：[AGENTS.md](AGENTS.md) · [docs/conventions/coding.md](docs/conventions/coding.md) · [docs/conventions/git.md](docs/conventions/git.md)

## 第三方授權與致謝

- 本專案採 **MIT License** 授權。
- 內嵌 `.nam` 實機真空管／前級模型取自 GitHub 開源社群，來源與授權詳見 `audio/assets/nam/ATTRIBUTION.md`。
- `.agents/skills/unslop/`：[unslop](https://github.com/heydamir/unslop) by Damir Sokolovsky，採 CC BY 4.0 授權。
- `.agents/skills/ui-ux-pro-max/`：[ui-ux-pro-max-skill](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill) by Next Level Builder，採 MIT License 授權。
