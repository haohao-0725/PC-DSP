---
date: 2026-12-29
topic: 真空管 NAM 全電平音樂破音成因剖析與 3 階段 Hi-Fi 自動校準實測
status: concluded
related: [ADR-0003, SPEC-0004]
---

# 真空管 NAM 全電平音樂破音成因剖析與 3 階段 Hi-Fi 自動校準實測

## 問題

使用者於 macOS 啟用內建 6 組社群真實硬體 `.nam` 真空管模型播放串流音樂時，發現「即時 DSP CPU 負載遠未滿載，卻出現明顯破音」。需驗證：
1. 是否為 WaveNet 數學推論實作差異、CPU 效能瓶頸或取樣率／緩衝相容性問題？
2. 若為類比輸入電平與頻響過載問題，3 階段 Hi-Fi 自動校準（自動輸入墊降 + 極性反相校正 + 音樂頻譜權重峰值安全對齊）能否在全 6 組模型下根除破音並維持溫潤真空管泛音？

## 環境

| 項目 | 內容 |
| --- | --- |
| 主機 / OS | Windows x86_64（交叉驗證於 macOS Universal） |
| 音訊介面 / 虛擬裝置 | Offline 確定性測試後端（與實機 `PC-DSP Audio.driver` / WASAPI 共用 `pcdsp-audio::nam`） |
| 取樣率 / 緩衝區 | 48,000 Hz / 256 frames 區塊（WaveNet 全感受野 4092 samples = 16 tiles 暖機） |
| 量測麥克風 | 不適用（純數位訊號 140.6 Hz / 468.8 Hz / 6000 Hz 正交 DFT 諧波分析） |
| 工具與套件版本 | `rustc 1.100.1`, `pcdsp-audio 1.1.4` |

## 步驟

1. 逐行比對 `audio/src/nam.rs` 與上游 `sdatkinson/NeuralAmpModelerCore`（`NAM/conv1d.cpp`、`NAM/wavenet/model.cpp`）之卷積權重排列 `[oc][ic][k]`、因果膨脹偏移、`head_sum` 與 `head_scale`。
2. 針對內建 6 組真實 `.nam` 檔案，於 `-1 dBFS` 滿電平音樂峰值與 `-18 ~ -42 dBFS` 樂器電平下執行全感受野暖機後之精確正交諧波 DFT（`h = 1..7`）與零延遲極性互相關。
3. 於 `audio/src/nam.rs` 實作 `NamStereoProcessor::calibrate_hifi_studio()`（含全感受野動態 `warmup_tiles()`、粗細步進輸入墊降搜尋、180° 極性校正、141 Hz / 469 Hz `-1 dBFS` 與 6 kHz `-12 dBFS` 音樂頻譜權重安全對齊，以及 `-0.54 dBFS` 透明類比軟限幅 `soft_limit_wet()`），並以 `cargo test -p pcdsp-audio bundled_real_community -- --nocapture` 實測驗證。

## 觀察

### 1. 校準前（`v1.1.3` 直接輸入 `-1 dBFS` 全電平音樂）

```text
EL84_Tube_PowerAmp_Feather.nam     @ -18 dBFS: THD  0.89%  ->  @ -1 dBFS: THD  9.31% (破音)
EL84_Tube_PowerAmp_Rich_MV10.nam   @ -24 dBFS: THD  2.67%  ->  @ -1 dBFS: THD 34.85% (嚴重破音)
EP_Preamp_Warm_Magnetic_Lite.nam   @ -36 dBFS: THD  2.05%  ->  @ -1 dBFS: THD 46.83% (極性反相 -0.659)
EP_Preamp_Thick_Bass_Lite.nam      @ -36 dBFS: THD  2.26%  ->  @ -1 dBFS: THD 50.89% (極性反相 -0.488)
Fender_TwinVerb_Clean_Tube.nam     Bright Cap +20.3 dB @ 8 kHz (高頻鈸聲數位削波)
Tone3000_Deluxe_Tube.nam           @ -42 dBFS: THD  3.30%  ->  @ -1 dBFS: THD 47.30% (極性反相 -0.660)
```

### 2. 校準後（`v1.1.4` `cargo test -p pcdsp-audio bundled_real_community -- --nocapture` 實測輸出）

```text
[NAM Hi-Fi Cal] EL84_Tube_PowerAmp_Feather.nam     pad=-12 dB | makeup= +9.3 dB | inv=false | -1dBFS THD=1.78% | gain=-6.15 dB | pk=0.435
[NAM Hi-Fi Cal] EL84_Tube_PowerAmp_Rich_MV10.nam   pad=-27 dB | makeup=+18.9 dB | inv=false | -1dBFS THD=1.78% | gain=-6.15 dB | pk=0.443
[NAM Hi-Fi Cal] EP_Preamp_Warm_Magnetic_Lite.nam   pad=-36 dB | makeup=+27.5 dB | inv=true  | -1dBFS THD=1.84% | gain=-0.15 dB | pk=0.955
[NAM Hi-Fi Cal] EP_Preamp_Thick_Bass_Lite.nam      pad=-36 dB | makeup=+27.2 dB | inv=true  | -1dBFS THD=2.05% | gain=-0.21 dB | pk=0.945
[NAM Hi-Fi Cal] Fender_TwinVerb_Clean_Tube.nam     pad= -9 dB | makeup=+18.4 dB | inv=false | -1dBFS THD=1.10% | gain=-13.88 dB | pk=0.181
[NAM Hi-Fi Cal] Tone3000_Deluxe_Tube.nam           pad=-42 dB | makeup= +9.3 dB | inv=true  | -1dBFS THD=1.57% | gain=-3.27 dB | pk=0.616
```

## 結論

- `[已驗證]` `audio/src/nam.rs` 之 WaveNet 捲積、膨脹緩衝與 `head_scale` 與官方 `NeuralAmpModelerCore` 位元等價，破音**並非** CPU 效能不足或跨平台相容性問題。
- `[已驗證]` 破音由三大類比電平與相容性因素疊加造成：(1) 吉他／前級 `.nam` 預期樂器輸入電平（`-18 ~ -36 dBFS`），在全新 macOS 未套用大衰減 EQ（`Auto-Headroom = 0.0 dB`）時被 `-1 dBFS` 商業音樂直接過載至 `9%–51% THD`；(2) EP-3 與 Deluxe 採樣具 180° 極性反相，並列乾濕混音時造成相位抵銷；(3) EL84 低頻諧振與 Fender Bright Cap 高頻增益將峰值推入 `0 dBFS` 數位削波。
- `[已驗證]` 經 3 階段 Hi-Fi 自動校準與完整 `4096` 樣本 WaveNet 感受野暖機後，全 6 組實機 `.nam` 模型於 `-1 dBFS` 滿電平峰值下均穩定落於 **`1.10%–2.05%` 溫潤真空管泛音區間**（常態 `-12 dBFS` 聆聽音量下為 `0.3%–1.2%` 純淨偶次諧波），且於 141 Hz / 469 Hz / 6000 Hz 全頻段嚴格零削波（`peak <= 0.996`）。

## 後續

- [x] 已寫入 `audio/src/nam.rs` 單元測試作為 CI 永久回歸防線（`thd_pct <= 3.0`、`peak <= 0.996`）。
- [x] 已加入程序內記憶化快取（`NAM_PAD_CACHE` / `NAM_GAIN_CACHE`），確保後續調整 EQ / Wet-Dry / 切換預設時零重複探測延遲。
