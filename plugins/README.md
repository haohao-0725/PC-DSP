# plugins/（`pcdsp-monitor-plugin`）

DAW 專用監聽橋接外掛（原生純 Rust CLAP，輸出為 `PC-DSP Monitor.clap`）。

## 設計目的

在 Windows 使用 ASIO 驅動（如 Audient EVO 4 ASIO）或 macOS CoreAudio 的 DAW 環境中，系統層虛擬音訊或 Windows APO 會被繞過。本外掛以純 Rust 原生 CLAP C-ABI（`clap-sys`）編譯為輕量 `.clap` 動態外掛，掛載於 DAW 的 Master / Control Room 監聽匯流排：

- 直接共用 `pcdsp-core` 與 `pcdsp-audio` 的 64-bit `CompiledDspGraph`（含 Linkwitz Transform、PEQ、FIR、Compressor、True-Peak Limiter 與 `.nam`）。
- 自動讀取桌面常駐程式原子鏡像之 `active-profile.json` 同步最新 Profile（例如喇叭校正檔 ↔ 耳機校正檔）。
- 完整實作 `CLAP_EXT_AUDIO_PORTS`、`CLAP_EXT_LATENCY`（自動回報 PDC 延遲）與 `CLAP_EXT_RENDER`——偵測到 DAW 進入離線算圖（`CLAP_RENDER_OFFLINE`）時自動位元精準 Bypass，避免把房間校正 EQ 誤算進成品音檔。

## 建置與安裝

```powershell
cargo build --release -p pcdsp-monitor-plugin
Copy-Item target\release\pcdsp_monitor_plugin.dll "C:\Program Files\Common Files\CLAP\PC-DSP Monitor.clap"
```
