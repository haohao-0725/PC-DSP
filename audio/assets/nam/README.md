# audio/assets/nam/ — 內建開源社群實機 `.nam` 真空管與類比前級採樣模型

本資料夾收錄來自 GitHub 公開開源 Neural Amp Modeler（NAM）社群之真實硬體採樣檔（全部單檔 `< 0.5 MiB`），內嵌於 `pcdsp-audio` 隨程式開箱即用：

| 檔案 | 音色風格與桌面喇叭適用性 | 架構 / 參數數 | 來源 |
| --- | --- | --- | --- |
| `EL84_Tube_PowerAmp_Feather.nam` | **清澈溫潤**：Friedman DSM EL84 真空管後級（MV6，無箱體全頻、極低 CPU） | WaveNet Feather · 3,026 | `pelennor2170/NAM_models` (Sascha S) |
| `EL84_Tube_PowerAmp_Rich_MV10.nam` | **飽滿渾厚**：Friedman DSM EL84 真空管後級（MV10 高推力，暖厚泛音更豐沛、極低 CPU） | WaveNet Feather · 3,026 | `pelennor2170/NAM_models` (Sascha S) |
| `EP_Preamp_Warm_Magnetic_Lite.nam` | **磁性絲滑**：Echoplex EP-3 復古磁帶前級（Vintage Warm，人聲細膩帶光澤、無箱體裁切） | WaveNet Lite · 6,554 | `pelennor2170/NAM_models` (Tudor N) |
| `EP_Preamp_Thick_Bass_Lite.nam` | **渾厚低頻**：Echoplex EP-3 復古前級（+Bass 模式，中低頻紮實飽滿、適合人聲與爵士） | WaveNet Lite · 6,554 | `pelennor2170/NAM_models` (Tudor N) |
| `Fender_TwinVerb_Clean_Tube.nam` | **經典美式清音**：Fender Twin Reverb 真空管（建議並列 15–30% 混音） | WaveNet Standard · 13,802 | `pelennor2170/NAM_models` (Tim R) |
| `Tone3000_Deluxe_Tube.nam` | **圓潤美式真空管**：Tone3000 官方開源 Deluxe 真空管（建議並列 15–30% 混音） | WaveNet Standard · 13,802 | `tone-3000/nam-wasm` |
