# sample_models/ — 實機社群開源 `.nam` 真空管採樣模型

本資料夾收錄來自 GitHub 公開開源 Neural Amp Modeler（NAM）社群之真實硬體真空管採樣檔（全部單檔 `< 0.5 MiB`），並透過 `include_str!` 內嵌於 `pcdsp-audio` 以便 `pc-dsp.exe` 開箱即用：

| 檔案 | 說明 | 架構 / 參數數 | 來源 |
| --- | --- | --- | --- |
| `EL84_Tube_PowerAmp_Feather.nam` | Friedman DSM EL84 真空管後級（無吉他箱體模擬、全頻寬溫暖諧波，推薦用於監聽喇叭並列染色） | WaveNet Feather · 3,026 params | `github.com/pelennor2170/NAM_models` (Sascha S) |
| `Fender_TwinVerb_Clean_Tube.nam` | Fender Twin Reverb 經典乾淨真空管音箱（Norm Bright） | WaveNet Standard · 13,802 params | `github.com/pelennor2170/NAM_models` (Tim R) |
| `Tone3000_Deluxe_Tube.nam` | Tone3000 官方開源 Deluxe 經典真空管採樣 | WaveNet Standard · 13,802 params | `github.com/tone-3000/nam-wasm` |

使用者亦可於桌面程式的 **NAM 真空管視覺面板** 點擊「匯入其他 `.nam` 檔案…」，載入從 [TONE3000](https://www.tone3000.com) 下載的任意 WaveNet 或 LSTM `.nam` 模型。
