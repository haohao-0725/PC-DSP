---
id: SPEC-0001
title: 核心 64-bit DSP 引擎、聲學量測演算法、AutoEQ 與 CLI 驗證工具
status: done
phase: 1
created: 2026-12-28
updated: 2026-12-28
related: [ADR-0002, ADR-0003, ADR-0004]
---

# SPEC-0001：核心 64-bit DSP 引擎、聲學量測演算法、AutoEQ 與 CLI 驗證工具

## 摘要

建立 **PC-DSP** 的純 Rust 核心工作區（`pcdsp-core`、`pcdsp-audio`、`pcdsp-cli`），提供嚴格零 IO 的 64-bit 濾波／DAG 路由／聲學反捲積／AutoEQ 演算法，以及無鎖零配置即時 64-bit DSP 引擎、ASRC 抗時鐘漂移重取樣、切換音量保護與確定性離線模擬驗證工具。

## 目標

- 實作 `pcdsp-core`：RBJ / Vicanek Analog-Matched / SVF 64-bit Biquad、原生 Linkwitz Transform、Linkwitz-Riley 分頻、FIR 最小／線性／混合相位設計、DAG 串並列節點圖、切換音量保護計算、Farina ESS 掃頻與反捲積、FDW／相位／群延遲／CSD 瀑布圖／THD／雙通道轉移函數與相干性、具可解鎖安全護欄的 AutoEQ 求解器，以及 Dayton EMM-6 `.cal`/`.txt` 與泛用濾波設定檔剖析器。
- 實作 `pcdsp-audio`：零配置無鎖 64-bit DAG 即時引擎、分區重疊保留 FIR 捲積器、VCA/RMS Compressor、4x 超取樣 Lookahead True-Peak 磚牆限幅器、等功率交叉淡變、切換音量保護平滑器、64-bit Windowed-Sinc ASRC、即時訊號產生器、遙測表頭與跨平台裝置列舉／離線測試後端。
- 實作 `pcdsp-cli`：裝置列舉、離線模擬 DIY 密封箱閉環校正測試、ASRC 時鐘漂移壓力測試、泛用濾波檔匯入檢查與 64-bit 離線 WAV 算圖。

## 非目標

- 本階段不含 Tauri 2 桌面介面與系統匣常駐（Phase 2）、實體麥克風全雙工精靈介面（Phase 3）、`.nam` 推理引擎（Phase 4）、外部 CLAP/VST3 宿主（Phase 5）與 DAW 監聽橋接外掛（Phase 6）。

## 需求

| ID | 需求 | 優先度 |
| --- | --- | --- |
| FR-1 | `pcdsp-core` 必須嚴格零 IO，所有濾波器內部採 `f64`，Peaking 純衰減在全頻帶不得超過 `0 dB`。 | must |
| FR-2 | 必須原生支援 Linkwitz Transform（$f_0, Q_0 \to f_p, Q_p$），對任意取樣率動態計算精確雙預扭曲係數。 | must |
| FR-3 | 必須支援 DAG 串列與並列音訊路由圖（循環偵測、拓撲排序、離線編譯為零配置即時執行計畫）。 | must |
| FR-4 | 必須實作切換音量保護（Switch Volume Guard）：從大前級衰減喇叭檔切換至耳機或 Bypass 時自動計算中頻增益差並輸出安全暫時衰減量。 | must |
| FR-5 | AutoEQ 必須提供可顯式解鎖的物理安全護欄（預設限制最大拉升並提示風險，解鎖後可突破上限），且自動計算 Auto-Headroom 前級衰減。 | must |
| FR-6 | Farina ESS 反捲積必須正確還原脈衝響應、頻率響應、相位、群延遲、CSD 瀑布圖與 H2/H3/THD 失真，並原生解析 Dayton EMM-6 `*1000Hz` 校準檔。 | must |
| FR-7 | `pcdsp-audio` 即時引擎必須提供 4x 超取樣 Lookahead True-Peak 限幅、等功率 Profile 交叉淡變與純 Rust ASRC 抗時鐘漂移重取樣。 | must |

## 驗收條件

- [x] **AC-1**：Given 任意 Q 值與大幅負增益（如 `-18 dB, Q = 0.3`）之 Peaking 濾波器，When 評估 10 Hz–22 kHz 頻響與脈衝 FFT，Then 全頻帶振幅嚴格 $\le +10^{-9}\text{ dB}$，且 Vicanek Analog-Matched 高頻誤差顯著小於傳統 RBJ。
- [x] **AC-2**：Given `f0=123.15 Hz, Q0=0.706 -> fp=40 Hz, Qp=0.707` 之 Linkwitz Transform，When 於 44.1 / 48 / 96 kHz 計算係數，Then 與參考實作偏差小於 `1e-10`。
- [x] **AC-3**：Given 含 `-22 dB` 前級的喇叭 Profile 切換至 `0 dB` 耳機 Profile，When 執行 Switch Volume Guard，Then 自動觸發暫時衰減將切換後中頻輸出鎖定於安全水位，絕不向上突衝。
- [x] **AC-4**：Given 模擬 DIY 密封箱體（123 Hz 滾降）+ 桌面反射共振（±8 dB）之離線合成系統，When 執行 ESS 掃頻 → 反捲積 → AutoEQ → 二次驗證掃頻，Then 目標頻段 RMSE 顯著收斂至 `≤ 1.5 dB` 且全程零數位削波。
- [x] **AC-5**：Given ±100 ppm 時鐘漂移的模擬雙裝置串流，When 連續運行 ASRC 壓力測試，Then 零緩衝溢位、零欠載（0 Xrun）且輸出正弦波無失真。
- [x] **AC-6**：`cargo test --workspace` 與 `cargo clippy --workspace --all-targets -- -D warnings` 全數通過。
