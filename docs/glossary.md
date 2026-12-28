# 聲學與 DSP 術語表（Glossary）

本文件統一 **PC-DSP** 規格、程式碼與介面中出現的聲學與數位訊號處理專有名詞。

| 術語 | 全稱 / 中文 | 說明與在本專案中的用途 |
| --- | --- | --- |
| **ASRC** | Asynchronous Sample Rate Conversion（非同步重取樣） | 當輸入（虛擬音訊裝置）與輸出（實體 DAC 如 EVO 4）屬於不同時鐘域時，透過動態微調重取樣率抵消時鐘漂移，防止長時間運作爆音或掉幀。 |
| **Auto-Headroom** | 自動前級餘量補償 | 根據目前 EQ / FIR 曲線的最大正增益，於進入濾波器前自動套用等量負增益，保證數位管線絕不發生削波失真。 |
| **Biquad (TDF-II)** | Transposed Direct Form II 二階雙線性濾波器 | 數值穩定性極高的 IIR 濾波器結構；本專案全數採用 `f64` 實作以消除低頻量化雜訊。 |
| **CLAP** | Clever Audio Plugin | 現代開放式無授權限制音訊外掛標準，具備優異的多執行緒與自動化能力。 |
| **Coherence** | 相干性（0.0 – 1.0） | 雙通道轉移函數量測中用來衡量麥克風訊號與參考訊號線性關聯程度的指標；數值越接近 1 代表該頻段量測越可靠、反射與背景噪音干擾越少。 |
| **CSD / Waterfall** | Cumulative Spectral Decay（累積頻譜衰減 / 瀑布圖） | 呈現各頻率在脈衝激勵後隨時間（ms）衰減的三維圖表，用來一眼抓出房間駐波與箱體／桌面共振拖尾。 |
| **dBFS / dBTP** | Decibels relative to Full Scale / True Peak | 數位滿刻度分貝（上限 0 dBFS）；dBTP 經 4x 超取樣偵測樣本間真實峰值，防止 DAC 類比重構削波。 |
| **ESS** | Exponential Sine Sweep（對數正弦掃頻） | 依 Angelo Farina 方法以指數速率從低頻掃至高頻；反捲積後可同時取得脈衝響應、頻響、相位、群延遲、瀑布圖，並將諧波失真（THD）與線性響應完整分離。 |
| **FDW** | Frequency-Dependent Windowing（頻率相依視窗） | 低頻保留較長時間窗以解析房間駐波，高頻縮短時間窗以濾除桌面／牆面早期反射，使校正曲線更符合人耳實際聽覺。 |
| **FIR / IIR** | Finite / Infinite Impulse Response | IIR（如 PEQ）延遲極低且為最小相位；FIR 透過捲積實現，能精準塑形頻響並支援線性相位或混合相位校正（但會引入與濾波長度相關之延遲）。 |
| **Group Delay** | 群延遲（單位：ms） | 相位對頻率的負導數，反映各頻率通過喇叭分頻器與箱體的相對時間延遲。 |
| **Linkwitz Transform (LT)** | 林克維茨變換 | 專為密封箱體設計的二階 IIR 濾波器，將箱體原始共振點 $(f_0, Q_0)$ 精確轉換為目標截止點 $(f_p, Q_p)$（例如 123 Hz 延伸至 40 Hz）；本專案提供原生 64-bit 動態計算節點。 |
| **Switch Volume Guard** | 切換音量保護 | 跨 Profile（特別是由大前級衰減喇叭檔切換至耳機檔）時自動對齊中頻參考響度並暫時衰減，防止固定硬體旋鈕下突發爆音傷耳。 |
| **Linkwitz-Riley (LR4)** | 林克維茨－萊利分頻器 | 兩個 Butterworth 串聯而成的專業分頻濾波器（如 24 dB/oct LR4），在分頻點相位完全一致且疊加響應為 0 dB 平直。 |
| **NAM** | Neural Amp Modeler | 開源神經網路類比器材建模格式（`.nam` JSON，支援 WaveNet / LSTM），本專案用來在後端掛載真空管前級／後級或類比磁帶染色。 |
| **Null（聲學凹谷）** | 聲波反相干涉抵消點 | 因房間駐波或桌面反射造成特定頻率完全反相抵消；此類深窄凹谷無法透過提高 EQ 增益填補，強拉只會造成單體過載失真。 |
| **RTA** | Real-Time Analyzer（即時頻譜分析儀） | 以高幀率即時顯示音訊或麥克風訊號之各倍頻程（如 1/6 或 1/12 oct）能量分布。 |
| **Schroeder Frequency** | 施羅德頻率 | 房間聲學從「離散駐波主導（低頻）」過渡至「擴散反射主導（中高頻）」的分界頻率（一般小空間約 200–350 Hz）。 |
| **SVF** | State Variable Filter（狀態變數濾波器） | 適合即時拖曳調參且無爆音的拓撲保持型（TPT）濾波器結構。 |
| **THD** | Total Harmonic Distortion（總諧波失真） | 單體或擴大機產生的非線性諧波（H2、H3…）能量比例，可用來檢查 DIY 喇叭與箱體是否有異音或單體過載。 |
| **Xrun** | Buffer Underrun / Overrun | 音訊緩衝區來不及供給或溢位所造成的斷音／爆音事件；正常運作應永遠為 `0`。 |
