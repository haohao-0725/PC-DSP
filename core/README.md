# core/（`pcdsp-core`）

純 Rust 領域邏輯與聲學數學演算法 library crate。

## 嚴格約束

- **零 IO**：不得存取檔案系統、音訊硬體、系統時鐘、網路、執行緒或 UI 框架。
- **64-bit 內部數學**：濾波器係數設計、FFT 聲學分析與 AutoEQ 最佳化皆以 `f64` 實作。
- **100% 可單元測試**：所有核心演算法皆以合成訊號（脈衝、弦波、已知傳輸函數系統）自動化驗證。

## 規劃模組（Phase 1 起實作）

- `model/`：Profile（含輸出目標群組、切換音量保護與可解鎖安全護欄）、DAG 串並列路由圖（`DspGraph`）、SpeakerTopology（`Stereo20` / `Sub21` / `MultiWayPA`）、麥克風校正檔模型（完整相容 Dayton EMM-6 `*1000Hz` 格式）、TargetCurve。
- `filter/`：64-bit TDF-II / SVF / Analog-Matched（Vicanek）Biquad 係數計算、原生 Linkwitz Transform 雙預扭曲轉換、Linkwitz-Riley / Butterworth 分頻設計、FIR 最小相位與線性相位反濾波設計。
- `acoustic/`：Farina ESS 掃頻產生與反捲積、脈衝響應（IR）、頻率相依視窗（FDW）、Magnitude / Phase / Minimum-Phase / Group Delay、1/N 倍頻程與心理聲學平滑、CSD 瀑布圖、聲譜圖、雙通道轉移函數與相干性（Coherence）、THD 諧波失真分離。
- `autoeq/`：具可解鎖軟性安全護欄（Max Boost、LF 保護、深窄凹谷防過補償）之自動化 PEQ 擬合與混合 FIR 校正求解器，含自動前級餘量與中頻參考響度計算。
- `codec/`：純字串序列化／解析（`.pcdsp` JSON、REW PEQ `.txt`、泛用濾波設定檔匯出、麥克風 `.cal` / `.txt`）。
