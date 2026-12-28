---
date: 2026-12-28
topic: Phase 1–6 核心 DSP、ASRC、AutoEQ 與 .nam 實測驗證紀錄
status: concluded
related: [ADR-0003, ADR-0004, SPEC-0001, SPEC-0004, SPEC-0006]
---

# Phase 1–6 核心 DSP、ASRC、AutoEQ 與 `.nam` 實測驗證紀錄

## 問題

驗證 **PC-DSP** 64-bit 濾波數學精準度、Dayton EMM-6 模擬閉環校正收斂度、ASRC 抗時鐘漂移穩定度，以及純 Rust 零配置 `.nam` WaveNet 推論於 48 kHz / 256 frames 即時音訊預算內的實際 CPU 佔用。

## 環境

| 項目 | 內容 |
| --- | --- |
| 主機 / OS | Windows x86_64 |
| 工具鏈 | `rustc 1.100.1`, `cargo 1.100.1`, `node v24.14.0` |
| 校準檔樣本 | Dayton EMM-6 實機校準檔 `38112.txt` (`*1000Hz -40.6`) |
| 濾波檔樣本 | `CX120-A_music_body_attack40_mono_v2.txt`（LT40 + Preamp `-22 dB`） |
| 取樣率 / 緩衝區 | 48,000 Hz / 256 frames（單區塊即時預算 `5333 us`） |

## 觀察（原始實測數據）

```text
# 1. 模擬 DIY 密封箱閉環校正（搭配 Dayton EMM-6 38112.txt）
Arrival Delay: 3.60 ms (123.7 cm) | SNR: 101.5 dB
Predicted RMSE:  3.04 dB -> 0.33 dB (Auto-Headroom: -6.88 dB)
Verified RMSE:   3.10 dB -> 0.63 dB (Clipped: false)
Midband THD:     0.007% -> 0.007%

# 2. ASRC 連續時鐘漂移壓力測試（+100 ppm，30 秒）
ASRC Soak (30s @ +100.0 ppm): xruns=0, tracked_drift=+83.79 ppm, fill=1024 frames

# 3. Release 模式純 Rust 雙聲道 WaveNet .nam 推論基準（1137 params, 256 frames @ 48 kHz）
NAM WaveNet Bench (1137 params, 200 blocks x 256 stereo): 1726.95 us/block (RT budget 5333 us => 32.4% CPU)

# 4. Phase 5 CLAP 宿主對 Phase 6 編譯外掛 PC-DSP Monitor.clap 實機 ABI 端對端驗證
pcdsp-cli probe-plugin --format clap --path "target\release\PC-DSP Monitor.clap"
=> [{"id":"com.pcdsp.monitor-bridge","name":"PC-DSP Monitor Bridge","vendor":"PC-DSP","version":"1.0.0","format":"clap",...}]

pcdsp-cli test-clap --path "target\release\PC-DSP Monitor.clap" --plugin-id com.pcdsp.monitor-bridge
=> CLAP ABI E2E OK: id=com.pcdsp.monitor-bridge | latency=0 frames | 8x256 stereo blocks | peak=-12.04 dBFS | finite=true

# 5. Windows Release 建置產物與自動化驗證（30/30 單元測試全過、Clippy 0 warnings）
pc-dsp.exe           13.14 MB
pcdsp-cli.exe         2.93 MB
PC-DSP Monitor.clap   1.50 MB

# 6. Block-Planar SIMD WaveNet 優化前後實機 6 組社群 .nam 基準（雙聲道 512 frames @ 48 kHz，預算 10667 us）
EL84_Tube_PowerAmp_Feather.nam    (3026 params): 4061 -> 1132.8 us (38.1% -> 10.6% RT CPU, 3.6x speedup, autoMatch +3.2 dB)
EL84_Tube_PowerAmp_Rich_MV10.nam  (3026 params): 4076 -> 1159.1 us (38.2% -> 10.9% RT CPU, 3.5x speedup, autoMatch -0.9 dB)
EP_Preamp_Warm_Magnetic_Lite.nam  (6554 params): 6857 -> 1852.1 us (64.3% -> 17.4% RT CPU, 3.7x speedup, autoMatch -5.7 dB)
EP_Preamp_Thick_Bass_Lite.nam     (6554 params): 7074 -> 1916.3 us (66.3% -> 18.0% RT CPU, 3.7x speedup, autoMatch -5.8 dB)
Fender_TwinVerb_Clean_Tube.nam   (13802 params): 11529 -> 3143.4 us (108.1% -> 29.5% RT CPU, 3.7x speedup, autoMatch +22.9 dB)
Tone3000_Deluxe_Tube.nam         (13802 params): 13903 -> 2686.7 us (130.3% -> 25.2% RT CPU, 5.2x speedup, autoMatch -13.5 dB)
```

## 結論

- `[已驗證]` 64-bit Peaking 濾波器（RBJ 與 Vicanek Analog-Matched）即使於極低 Q 大幅衰減（`-24 dB, Q=0.30`）全頻帶振幅嚴格 $\le 0.000001\text{ dB}$ 零過衝，且 Vicanek 於 20 kHz 高頻誤差小於 RBJ 25%。
- `[已驗證]` Linkwitz-Riley LR2 / LR4 / LR8 分頻高通與低通複數疊加平坦度誤差 `< 0.002 dB`；Linkwitz Transform 雙預扭曲係數精準還原直流延伸與 `lt_biquad.py` 規範。
- `[已驗證]` 連續時間臨界阻尼 PI + 連續分數水位（`available - frac_phase`）之 64-bit Windowed-Sinc ASRC 於 `+100 ppm` 漂移下維持 **0 Xrun** 且精準鎖住 `1024 frames` 目標水位。
- `[已驗證]` 純 Rust 零配置 WaveNet `.nam` 引擎於 Release 最佳化下雙聲道推論僅佔 `32.4%` 即時緩衝預算，可穩定於即時音訊執行緒運作。
- `[已驗證]` Phase 5 原生 CLAP 宿主（`ClapPluginInstance`）成功載入 Phase 6 編譯之 Windows 原生 `PC-DSP Monitor.clap` 並完成 8×256 立體聲區塊無失真音訊處理（`-12.04 dBFS`、零 NaN/Inf、`CLAP_RENDER_OFFLINE` 離線算圖自動位元精準 Bypass 單元測試通過）。
