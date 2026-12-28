# audio/（`pcdsp-audio`）

原生 Rust 64-bit 即時 DSP、聲學全雙工量測、跨時鐘路由與音色／外掛處理引擎。

## 嚴格約束

- **即時執行緒零阻塞**：Audio callback thread 禁止 heap allocation、`Mutex::lock`、檔案 IO、IPC 與 panic。
- **零爆音、零削波與切換音量保護**：內建 Auto-Headroom、True-Peak Lookahead Brickwall Limiter、跨 Profile **切換音量保護（Switch Volume Guard）**，以及等功率交叉淡變（15–30 ms）。
- **確定性離線測試後端**：必須提供 `Null` / `Offline` 後端，讓所有測試能在無實體音效卡的 CI 環境執行。

## 規劃模組（Phase 1–5 漸進實作）

- `engine/`：無鎖控制命令佇列、Triple-Buffer / 原子參數快照、64-bit 處理主迴圈、平滑交叉淡變器。
- `rack/`：有向無環圖（DAG）串並列 `DspGraph` 執行器與模組化 `DspNode`（Preamp、Linkwitz Transform、PEQ Bank、Partitioned Overlap-Save FIR Convolver、2.0/2.1/PA Crossover & Delay Matrix、Compressor、True-Peak Limiter）。
- `nam/`：純 Rust 即時 `.nam`（Neural Amp Modeler）載入與零配置推理引擎（WaveNet / LSTM）及選用超取樣抗混疊。
- `plugin_host/`：外部 DAW 效果器宿主（CLAP / VST3，獨立探測子程序掃描防崩潰、延遲補償、GUI 視窗託管）。
- `measure/`：即時訊號產生器（White / Pink Noise、Sine、ESS Sweep、Polarity Pulse）與全雙工同步錄放擷取管線（含聲學時間基準 Chirp 與迴路對齊）。
- `routing/`：跨平台硬體與虛擬音訊裝置存取（Windows WASAPI Shared/Exclusive + Virtual Cable/Loopback；macOS CoreAudio + BlackHole / HAL Virtual Driver）與 **ASRC 自適應抗時鐘漂移重取樣**。
- `meter/`：無鎖遙測快照（Peak、RMS、True Peak、LUFS、GR、即時 RTA FFT、Xrun 計數、端對端延遲 ms）。
