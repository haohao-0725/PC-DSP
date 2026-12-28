# PC-DSP

**跨平台（Windows / macOS）桌面聲學量測、自動音場校正與系統常駐模組化 DSP 引擎**

> 目前狀態：**v1.0.0（Phase 1–6 全數完成）** — 已完成 64-bit 核心 DSP 與聲學演算法引擎、ASRC 常駐路由、全雙工量測校正精靈、圖形化串並列節點畫布、純 Rust `.nam` 推論、CLAP / VST3 外部宿主、DAW CLAP 監聽橋接外掛與 PA 現場調校。

**PC-DSP** 以 **純 Rust 64-bit 內部精準度原生音訊引擎 + Tauri 2** 打造，將過去分散在 REW、手動參數轉換、Equalizer APO 與外掛宿主之間的繁瑣流程整合成單一背景常駐軟體：

- **一站式聲學量測與自動校正**：內建 White / Pink Noise、Sine Wave 與 Exponential Sine Sweep（ESS）掃頻，即時檢視頻率響應、相位、群延遲、脈衝響應、瀑布圖（CSD）、即時 RTA 與諧波失真（THD）；支援麥克風校正檔匯入、自動產生具單體保護護欄的 AutoEQ（IIR PEQ / FIR），並自動執行二次掃頻驗證校正成效。
- **零失真、高完整性音訊管線**：內部 `f64` 雙精度濾波、自動餘量補償（Auto-Headroom）、True-Peak 磚牆安全限幅、無爆音交叉淡變 Profile 切換，以及自適應抗時鐘漂移重取樣（ASRC）。
- **模組化 DSP 機架與音色擴充**：支援 2.0 / 2.1（預留 PA 多路分頻）分頻與時間對齊、Compressor、Limiter、原生 `.nam`（Neural Amp Modeler）真空管／類比音色推理，以及外部 DAW 效果器（CLAP / VST3）掛載。
- **日常常駐、一鍵切換與 DAW 整合**：背景系統匣常駐，針對單一音訊介面（如 Audient EVO 4）快速切換「監聽喇叭校正檔」、「多組耳機檔」、「真空管欣賞模式」或「Bypass」；系統全域音訊與 DAW／播放器皆可掛載使用。

## 文件導覽

- Windows 實戰安裝與 EVO 4 / Dayton EMM-6 指南：[docs/windows-setup.md](docs/windows-setup.md)
- macOS 實戰安裝與 BlackHole / CoreAudio 指南：[docs/macos-setup.md](docs/macos-setup.md)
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
- `.agents/skills/unslop/`：[unslop](https://github.com/heydamir/unslop) by Damir Sokolovsky，採 CC BY 4.0 授權。
- `.agents/skills/ui-ux-pro-max/`：[ui-ux-pro-max-skill](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill) by Next Level Builder，採 MIT License 授權。
