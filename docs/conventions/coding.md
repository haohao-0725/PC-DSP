# 程式碼規範（Coding Conventions）

本文件定義 **PC-DSP** 跨模組的架構邊界、物理單位命名、即時音訊安全規則與工具指令。

## 模組邊界

```text
apps/*  ──►  core (pcdsp-core)  ◄──  audio (pcdsp-audio)
  │                                        ▲
  └────────────────────────────────────────┘
plugins/* ──► core (pcdsp-core) & audio/dsp primitives
```

- `core/`（`pcdsp-core`）：純邏輯與聲學演算法。**嚴禁**存取音訊硬體、檔案系統、系統時鐘、網路、執行緒或 UI 框架。所有訊號緩衝區、參數與字串內容皆從外部注入。
- `audio/`（`pcdsp-audio`）：負責 64-bit 即時 DSP、分區 FIR、ASRC、`.nam` 推理、外掛宿主、全雙工量測與作業系統音訊 I/O（WASAPI / CoreAudio）；必須提供不依賴實體音效卡的 `Null` / `Offline` 確定性測試後端。
- `plugins/`（`pcdsp-monitor-plugin`）：DAW 監聽橋接外掛，共用 `pcdsp-core` 與無狀態 DSP 模組。
- `apps/`（`apps/desktop`、`apps/cli`）：組裝 `pcdsp-core` 與 `pcdsp-audio`，負責本機 `.pcdsp` 持久化、系統匣常駐、Tauri IPC 與 HiDPI Canvas 介面。
- `experiments/`：任何正式模組皆禁止 import。
- `tools/`：可依賴 `pcdsp-core` 與 `pcdsp-audio`，反之不行。

## 物理單位與命名（嚴禁混用）

| 概念 | 規則 |
| --- | --- |
| 時間（毫秒） | 明確後綴 `_ms`，如 `delay_ms: f64`、`crossfade_ms: f64`、`window_ms: f64` |
| 取樣幀數 | 明確後綴 `_frames` 或 `_samples`，如 `latency_frames: usize`、`fft_size: usize` |
| 頻率（赫茲） | 明確後綴 `_hz`，如 `sample_rate_hz: u32`、`freq_hz: f64`、`cutoff_hz: f64` |
| 增益 / 響度（分貝） | 明確後綴 `_db` / `_dbtp` / `_dbspl` / `_lufs`，如 `gain_db: f64`、`headroom_db: f64`、`ceiling_dbtp: f64` |
| 線性增益倍率 | 明確後綴 `_linear`，禁止將 dB 與線性倍率混用 |
| 距離 / 聲程差 | 明確後綴 `_cm` 或 `_m`，並透過單一常數 `SPEED_OF_SOUND_M_PER_S`（預設 `343.2`）換算 |
| 濾波器內部型別 | IIR Biquad 狀態、分頻器係數、累加器與 AutoEQ 求解器內部**強制使用 `f64`** |
| 聲道索引 | 程式內部 0 起算（`channel_index`），UI 呈現給使用者一律 1 起算（`Out 1–2`、`In 1`） |

## 即時音訊與喇叭安全規範

- **Audio Callback 零阻塞原則**：在即時音訊 callback 執行緒中：
  - 嚴禁任何 heap allocation（`Vec::push`、`String`、`Box::new` 等）
  - 嚴禁 `Mutex::lock` / `RwLock`（改用無鎖 ring buffer、atomic 與 triple-buffer 快照）
  - 嚴禁檔案 IO、系統呼叫、console print、panic 與 `unwrap()`
- **零爆音交叉淡變**：Profile 切換、模組 Bypass 與大幅 EQ 更新必須套用等功率交叉淡變或參數平滑器（預設 `15–30 ms`）。
- **自動餘量與防削波**：任何正增益濾波配置預設自動計算對應 Auto-Headroom 前級衰減，輸出端常備可觀測的 Lookahead True-Peak Limiter。
- **掃頻保護**：量測引擎產生掃頻或測試噪音前必須淡入，且不可超過設定之最高安全電平。
- **硬體斷線防呆**：鎖定的實體輸出裝置（如 Audient EVO 4）斷線時立即靜音並鎖定警示，嚴禁自動改由筆電內建喇叭發聲。

## 測試要求

- `pcdsp-core`：100% 自動化單元測試（Biquad 頻響精度、Linkwitz-Riley 疊加平坦度、Farina ESS 閉環反捲積精度、AutoEQ 收斂與 Max Boost / Null 保護護欄、REW / APO / `.cal` 剖析往返）。
- `pcdsp-audio`：以 `Null` / `Offline` 後端驗證 64-bit 無失真（THD+N 測試）、Auto-Headroom 零削波、Profile 切換零階躍爆音、ASRC 模擬 ±50 ppm 時鐘漂移長跑無 Xrun、`.nam` 零配置推論。
- 需實體音效卡或虛擬驅動的實機測試一律標記 `#[ignore]`，不阻塞 CI。

## 各語言工具指令

| 語言 | Formatter | Linter | 測試 / 建置指令 |
| --- | --- | --- | --- |
| Rust | `cargo fmt` | `cargo clippy --workspace --all-targets -- -D warnings` | `cargo test --workspace` |
| TypeScript / Web | — | `npm run lint` / `tsc --noEmit` | `npm run build` |
| Tauri 2 Desktop | — | — | `npm run tauri build`（於 `apps/desktop/`） |
