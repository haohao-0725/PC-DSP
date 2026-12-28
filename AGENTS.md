# AGENTS.md

> 所有 agent 在這個 repo 做任何事之前，先讀完這份檔案。
> 這裡是 repo 的入口地圖，以及不能違反的規則。細節都在連結的文件裡，需要時再讀。

## 專案一句話

**PC-DSP**：專為桌面近場監聽喇叭（含 DIY 單體／密封箱體）、耳機監聽，並可擴充至 2.1 與 PA 現場系統打造的跨平台（Windows / macOS）**聲學量測、自動音場校正與系統級常駐 DSP 引擎**。

核心目標是以**純 Rust 64-bit 內精準度原生音訊引擎**達成**零失真、零爆音、背景常駐、一站式自動化校正與多樣化效果掛載**：

1. **一站式聲學量測與自動校正**：內建 White Noise / Pink Noise / Sine / Exponential Sine Sweep（ESS）訊號源與麥克風校準檔（`.cal` / `.txt`）匯入，實時呈現頻率響應、相位、群延遲、脈衝響應、CSD 瀑布圖、即時 RTA 與諧波失真（THD）；自動計算符合單體物理極限保護的 AutoEQ（PEQ + 選用 FIR 線性相位／混合相位），並自動執行二次掃頻驗證比對前後差異。
2. **系統常駐與跨軟體掛載**：常駐背景（系統匣），即時處理來自作業系統、播放器與 DAW 的音訊並輸出至外接音訊介面（例如 Audient EVO 4）；支援一鍵無縫切換多組 Profile（校正後監聽喇叭、各款耳機、真空管 NAM 音色、Bypass），並預留 DAW 專用監聽外掛（CLAP / VST3）橋接通道。
- **核心與圖形化節點 DSP 機架**：支援有向無環圖（DAG）**串列與並列（Serial / Parallel）**音訊路由與視覺化節點編輯；內建高精準度 Preamp / Auto-Headroom、Linkwitz Transform（密封箱低頻延伸）、PEQ（標準 RBJ 與高頻無壓縮 Analog-Matched Biquad）、分區零延遲 FIR 捲積器、2.0 / 2.1 / PA 分頻與時間對齊、Compressor、True-Peak 磚牆安全限幅器、原生 `.nam` 真空管音色推理，以及外部 DAW 效果器（CLAP / VST3）掛載。

完整願景見 [docs/vision.md](docs/vision.md)。

## 目前狀態

- **階段**：**v1.0.0（Phase 1–6 全數完成）** — 全部 6 份規格書（`SPEC-0001`–`SPEC-0006`）與 ADR（`ADR-0001`–`ADR-0004`）均已完成並通過自動化單元測試、Clippy 零警告與 Windows Release 建置驗證。
- **技術棧**：**Rust Core（`pcdsp-core`）+ 64-bit 原生 Rust DSP／音訊引擎（`pcdsp-audio`）+ Tauri 2（`pcdsp-desktop`）+ Web 前端（React 19 / TypeScript / Vite / Tailwind CSS 4）+ DAW CLAP 監聽外掛（`plugins/pcdsp-monitor-plugin`）**，詳見 [ADR-0003](docs/adr/0003-tech-stack-and-dsp-engine.md) 與 [ADR-0004](docs/adr/0004-system-routing-and-daw-bridge.md)（`accepted`）。

## Repo 地圖

| 路徑 | 用途 | 先讀 |
| --- | --- | --- |
| `AGENTS.md` | 本檔，agent 入口 | — |
| `.agents/skills/` | 本專案 skills（`write-spec`、`record-decision`、`finish-task`、`log-research`、`unslop`、`ui-ux-pro-max`） | 各 `SKILL.md` |
| `.githooks/` | 版本控管中的 git hooks（Conventional Commits、禁止直接 commit 到 `main`、擋大檔與密鑰） | [docs/conventions/git.md](docs/conventions/git.md) |
| `docs/` | 所有文件：願景、路線圖、架構、規範、spec、ADR、設計方向、研究紀錄 | [docs/README.md](docs/README.md) |
| `core/` | 純邏輯與聲學演算法引擎（`pcdsp-core`）：ESS 反捲積、FFT／相位／瀑布圖／THD、AutoEQ 最佳化、IIR/FIR 係數設計、2.0/2.1/PA 分頻模型、Profile 與 REW/APO/CAL 解析。**嚴格零 IO** | [core/README.md](core/README.md) |
| `audio/` | 原生 64-bit 即時 DSP 與音訊引擎（`pcdsp-audio`）：無鎖模組化 DSP 機架、分區 FIR 捲積、ASRC 抗時鐘漂移重取樣、原生 `.nam` 推理、全雙工量測引擎、虛擬音訊橋接與 WASAPI / CoreAudio / Null 後端 | [audio/README.md](audio/README.md) |
| `plugins/` | 跨 DAW 監聽橋接外掛（`pcdsp-monitor-plugin`，純 Rust 原生 CLAP，共用 `pcdsp-core` + `pcdsp-audio` 64-bit 引擎） | [plugins/README.md](plugins/README.md) |
| `apps/` | 使用者介面：`desktop`（Tauri 2 + React/TS/Tailwind + 系統匣常駐，`pcdsp-desktop`）、`cli`（離線量測與診斷工具，`pcdsp-cli`） | [apps/AGENTS.md](apps/AGENTS.md) |
| `tools/` | 開發與聲學診斷腳本（裝置列舉、迴路延遲驗證、掃頻與 ASRC 穩定度測試） | [tools/README.md](tools/README.md) |
| `experiments/` | 可丟棄的技術驗證 spike，不得被正式程式碼引用 | [experiments/AGENTS.md](experiments/AGENTS.md) |
| `scripts/` | repo 維護腳本（Windows / macOS 安裝 git hooks） | [scripts/README.md](scripts/README.md) |
| `.local/` | 個人暫存區，已被 gitignore（測試掃頻 WAV、脈衝響應、`.nam` 模型檔放此處） | — |

**進入任何子資料夾工作前，先讀該資料夾的 `AGENTS.md`（若有）與 `README.md`。**

## 去哪裡找什麼

| 我想知道… | 讀這裡 |
| --- | --- |
| 現在該做什麼與分階段規劃 | [docs/roadmap.md](docs/roadmap.md) |
| 某功能的需求與驗收條件 | [docs/specs/](docs/specs/README.md) |
| 為什麼做了某個技術決定 | [docs/adr/](docs/adr/README.md) |
| 系統分層、64-bit 增益鏈與跨平台音訊路由 | [docs/architecture.md](docs/architecture.md) |
| 聲學與 DSP 術語（ESS、FDW、CSD、TDF-II、ASRC、NAM…） | [docs/glossary.md](docs/glossary.md) |
| UI 視覺風格與設計系統（`unslop` + `ui-ux-pro-max`） | [docs/design/ui-direction.md](docs/design/ui-direction.md) |
| 實測紀錄（WASAPI / CoreAudio / ASRC / NAM 效能） | [docs/research/](docs/research/README.md) |
| git / 程式碼 / 文件規範 | [docs/conventions/](docs/conventions/) |

## 硬規則

### 語言

- 與使用者溝通、撰寫文件：**繁體中文**；專有名詞（DSP、EQ、IIR、FIR、ESS、RTA、CSD、THD、ASRC、WASAPI、CoreAudio、ASIO、VST3、CLAP、NAM、Tauri、Rust…）保留英文。
- 程式碼、識別字、程式註解、commit 訊息：**英文**。

### Git

- Commit 遵守 Conventional Commits，hook 會檢查。詳見 [docs/conventions/git.md](docs/conventions/git.md)。
- 不准 `--no-verify`、不准 `push --force`、不准改寫 `main` 的歷史。
- 單檔超過 5 MiB 不進 git；大型掃頻音檔、IR WAV、`.nam` 模型檔請放 `.local/` 或 `sample_audio/` / `sample_models/`。

### 音訊完整性與喇叭硬體安全（Audio Integrity & Speaker Safety）

- **64-bit 內部運算精準度**：所有 IIR Biquad、分頻濾波器、增益疊加與動態處理內部一律採用 `f64`（64-bit IEEE 754）計算，杜絕低頻量化雜訊與濾波器不穩定失真；僅在硬體驅動 I/O 邊界轉換為 `f32`。
- **自動餘量補償（Auto-Headroom）**：只要 EQ / FIR 曲線出現正增益，系統預設必須自動計算等量前級衰減（Preamp Attenuation），保證任何頻段都不會產生數位削波（Digital Clipping）。
- **軟性物理安全護欄（可顯式解鎖）**：AutoEQ 與 Linkwitz Transform 預設啟用物理風險警示與建議上限（保護 DIY 單體低頻衝程 Xmax 與避開無法補救的深窄干涉凹谷），但**不強制寫死**——使用者於閱讀風險提示後可顯式解鎖上限，搭配實測 THD / 壓縮驗證確認單體是否真正觸及物理極限。掃頻量測維持軟淡入與輸出上限保護。
- **切換音量保護（Switch Volume Guard）**：當從高前級衰減 Profile（例如含 Linkwitz Transform 與低頻補償、Preamp `-22 dB` 的喇叭設定檔）切換至前級接近 `0 dB` 的耳機或 Bypass 檔時，引擎自動計算中頻參考響度差（$\Delta G$）與輸出群組變化（喇叭 → 耳機），自動套用暫時性安全衰減對齊音量並顯示明確提示，防止固定硬體旋鈕位置下切換造成爆音傷耳或傷單體。
- **零爆音切換（Click-free Crossfade）**：Profile 切換（喇叭 ↔ 耳機 ↔ NAM ↔ Bypass）、Bypass 開關與 EQ 參數載入必須採平滑斜坡或等功率交叉淡變（15–30 ms），禁止硬切造成直流爆音（DC Pop）。
- **即時音訊執行緒零阻塞**：audio callback thread 內**嚴禁** heap allocation、互斥鎖阻塞（`Mutex::lock`）、檔案 IO、IPC 或 panic。
- **跨時鐘零飄移（ASRC）**：當虛擬輸入裝置與實體輸出介面屬於不同硬體時鐘域時，必須透過自適應非同步重取樣（ASRC）維持環狀緩衝區水位，確保長時間常駐運作零爆音、零丟樣本。
- **輸出裝置誠實鎖定**：外接介面（如 EVO 4）斷線時立即靜音鎖定並警示，絕不無聲無息切到筆電內建喇叭。

### 程式邊界

- `core/` 不得依賴任何 IO（音訊裝置、檔案系統、系統時鐘、UI 框架）。
- `audio/` 透過明確介面與 `core/` 協作，必須提供可在無音效卡 CI 環境執行的 Null / Offline 確定性測試後端。
- 正式程式碼不得 import `experiments/` 的任何檔案。
- 單位不可混用：時間帶 `_ms` / `_frames`、頻率帶 `_hz`、分貝帶 `_db` / `_dbtp` / `_dbspl`、線性倍率帶 `_linear`、延遲距離帶 `_cm`。

### UI

- 任何 UI 設計或實作前，必讀 [docs/design/ui-direction.md](docs/design/ui-direction.md)，結合 `.agents/skills/unslop/SKILL.md` 與 `.agents/skills/ui-ux-pro-max/SKILL.md` 執行設計審查。
- 所有頻率響應、相位、瀑布圖與即時 RTA 必須使用 HiDPI `<canvas>` 繪製並與音訊執行緒完全解耦，不得拖慢 DSP 輸出。

## 本專案的 skills

| Skill | 什麼時候用 |
| --- | --- |
| `write-spec` | 開始一個新功能或模組前，撰寫規格與驗收條件 |
| `record-decision` | 重大技術選擇（語言、函式庫、音訊路由、外掛標準、檔案格式） |
| `log-research` | 記錄聲學量測驗證、WASAPI / CoreAudio 延遲、ASRC 漂移與 NAM 效能實測 |
| `finish-task` | 任務完成後驗證測試、更新文件並準備 commit / 合併 |
| `unslop` | 儀器級 UI 品質規範與反套版審查（CC BY 4.0，Damir Sokolovsky） |
| `ui-ux-pro-max` | 系統化 UI/UX 設計系統、圖表無障礙與互動規範查詢（MIT，Next Level Builder） |
