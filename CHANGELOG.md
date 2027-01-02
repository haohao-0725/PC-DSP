# Changelog

本檔案遵循 [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) 並配合 `docs/roadmap.md` 的階段版本號。

## [1.1.9] - 2027-01-02

### Added
- **互動式多點空間平均引導與桌面俯視視覺圖示**（`SpatialMicGuide`、`CalibrationWizardView`、`MeasurementChartsCanvas`、`set_calibration_baseline`）：選擇 3 點或 5 點空間平均時展開桌面近場俯視向量圖，清楚標示左右喇叭、螢幕、±12 cm 黃金甜蜜點、下一步移動方向／公分數與高度提示，並改為逐點暫停引導（即時於圖表疊出單點淡線與最新 RMS 空間平均曲線，支援單點刪除重測）。
- **即時麥克風訊號監看表與喇叭試音（1.2s）**（`LiveMicMonitor`、`play_speaker_test_burst`）：無需啟動主路由引擎即可於聲學量測頁即時檢視目前選定麥克風與通道的 dBFS 跳動（確認 48V 與通道正確），並可一鍵試播柔和粉紅噪音確認新喇叭發聲與左右聲道。
- **喇叭低頻物理滾降斷崖自動偵測**（`detect_effective_bandwidth`）：掃頻後自動辨識小型桌面喇叭的低頻自然滾降點並提供一鍵「套用建議範圍」，避免浪費 EQ 頻段硬救無效低頻死區。

### Fixed
- **修復聲學量測校正預設進入離線模擬模式、隱藏硬體選擇且喇叭無發聲問題**：預設改為實體硬體量測並永遠清楚顯示麥克風輸入、動態實體通道、測試喇叭輸出與掃頻聲道選單；補齊 EVO 4 `Loop-back` 虛擬裝置識別與跨平台（含 macOS）非虛擬裝置自動解析、`U16` 格式支援及串流異常／零樣本錄音報錯。
- **修復 AutoEQ 解鎖後無視「上限 dB」且多段重疊爆衝至 +35 dB 與 Auto-Headroom 崩塌問題**：改為嚴格遵守使用者設定上限並加上整條 EQ 總合成正增益天花板，同時將實際 FIR 響應納入預估曲線與 Auto-Headroom。
- **修復基準／驗證掃頻未隔離主控台 NAM・Preamp・Mixer、FIR 節點遺漏寫入與二次驗證音量驟降問題**：新增 `sanitize_profile_for_measurement()` 自動旁路非校正效果並保留原設定檔；勾選 FIR 時若路由圖缺少 FIR 節點自動串接「聲學校正 FIR」；二次驗證掃頻自動對 Auto-Headroom 進行安全數位電平補償（上限 `-1.5 dBFS` 零削波），確保驗證收音電平與 SNR 與基準一致。
- **修復切換主控台／校正頁進度遺失與多處介面裁切問題**：將「聲學量測校正」與「無線 IEM 比對」改為 Keep-Alive 常駐保留（切頁自動暫停麥克風監看但不清進度）；修正校正頁圖表固定高度溢位裁切診斷條、PA 頁與 Linkwitz Transform 圖表溢位，以及主控台 EQ 圖表動態擴展 Y 軸（±24 → ±48 dB）與邊界控制點防裁切。

## [1.1.8] - 2026-12-30

### Added
- **附加工具：無線 IEM / 線材電氣迴路比對校正**（`core/src/loopback.rs`、`audio/src/measurement.rs`、`LoopbackCalibrationView`、`LoopbackChartCanvas`）：
  - 透過音效卡電氣迴路（方法 A，免人工耳與麥克風，強制不套用麥克風 `.cal` 檔）比對「有線直連」與「無線 IEM 發射／接收器」的頻響差異，自動計算 64-bit 反相補償 EQ 與選用最小相位 FIR 殘差修整，並可一鍵建立含 Auto-Headroom 與切換音量保護的耳機群組 Profile。
  - **粉紅噪音 Welch 抗漂移頻譜平均模式（預設推薦無線 IEM）**：使用 8192-point 50% 重疊 Hann 窗功率譜比值（$\sqrt{P_{yy}/P_{xx}}$），完全免疫平價數位 UHF/2.4G 無線晶振時鐘飄移與中途封包滑動（Packet Slip），拉長量測秒數（4–10 秒）曲線只會更平滑精準。
  - **強化 ESS 掃頻模式**：支援 32-bit / 16-bit / 32f 輸入擷取、電氣迴路專用短視窗（濾除多餘射頻底噪）、自動偵測 UHF 高低頻滾降懸崖避免拉爆底噪，並加入無線封包滑動次峰比失鎖警告與輸入電平削波燈號。
- **新增 3 組專為耳機／IEM 實測精選之全頻寬開源 `.nam` 模型（共 9 組）**：收錄並通過實機 `-1 dBFS` 高傳真防破音自動校準（THD ≤ 2.15%、零削波）的 `EP-3 純淨 A 類 FET 前級`、`EP-3 復古雙補強前級（Bright+Bass）` 與 `EL34 / 12AX7 真空管耳擴風格（Bugera 333 Clean）`。
- **NAM 面板多款硬體圖自動切換與即時訊號驅動特效**（`VisualDspInspectors`）：為 4 類硬體（EL84 後級、EP-3 盤帶／FET 前級、EL34 變壓器管耳擴、經典美式 12AX7 雙管）配置同風格消光炭灰實拍面板圖；燈絲／磁頭光暈、盤帶運轉與 12 段推動熱度表改由經過前級與 Auto-Headroom 後真正進入 NAM 節點的即時電平（`telemetry.nodePeaks`）平滑驅動，並重新校準錄音室甜蜜區（`-32 ～ -6 dBFS` 為 `SWEET`、`≥ -6 dBFS` 為 `RICH`）與鎖定單行零跳動排版（CLS = 0）。

## [1.1.7] - 2026-12-29

### Added
- **EQ 畫布編號控制點與滑鼠滾輪即時調 Q 值**（`AcousticChartCanvas`、`UnifiedStudioView`）：畫布上每個 EQ 頻段圓點直接顯示 `1, 2, 3...` 編號，並與下方頻段清單左側編號徽章一對一同步高亮；將游標停留在任一控制點上滾動滑鼠滾輪即可直接調整該點 Q 值（向上變窄、向下變寬，按住 `Shift` 精細微調，並鎖定畫布滾動避免誤捲頁面），搭配即時就地熱更新與 HUD 讀數提示。

### Changed
- **大幅提升 EQ 頻率響應與即時 RTA 波形精細度**：EQ 曲線分析點數由 `220` 點提升至 **`768` 點**（窄 Q 峰谷銳利平順無折線），背景即時 RTA 頻譜升級為 **`4096-pt FFT`＋`192` 對數頻段（20 Hz–20 kHz）**，並加入低頻子 bin 線性內插與二次貝茲平滑曲線及漸層填色。
- **智慧化 EQ 圖例顯示**：當左右聲道 EQ 完全一致（一般 Stereo 模式）時，僅顯示簡潔的 `EQ 頻率響應` 單一圖例並隱藏冗餘的 `--- R 聲道` 虛線；僅於存在獨立左／右聲道頻段時才自動切換顯示 `L 聲道` 與 `R 聲道`。

## [1.1.6] - 2026-12-29

### Added
- **即時電平表升級為專業多段漸層刻度表頭（`MeterRack`）**：於 `In L/R` 與 `Out L/R` 之間加入像素級對齊之 `0 / -6 / -12 / -18 / -24 / -36 / -48 / -60 dBFS` 中央刻度尺、1.1 秒峰值保持（Peak Hold）標線、即時輸入／輸出峰值數字讀數，以及綠→黃→橘→紅頂帽漸層顯示（不再因單一峰值整根變紅／變黃），並附帶簡明 dBFS 判讀提示。

### Changed
- **旋鈕與 EQ 拖曳改為零延遲就地熱更新（In-Place `LiveGraphPatch`）**：新增 `LiveGraphPatch` 與 64-bit 凸穩定二階係數 5 ms 平滑斜坡插值，拖曳 EQ 頻點／新增 EQ 頻段、調整前級、Linkwitz Transform、壓縮器、限幅器 Ceiling/Release、延遲、分頻點、混音乾濕比與 NAM 推力／修剪／乾濕比時，直接就地更新執行中的 DSP 圖（零重編譯、零重載 `.nam`、零清空限幅器緩衝、零磁碟寫入），並將前端由 70 ms 純尾端防抖升級為 16 ms 領先＋尾端節流（`update_profile_live` 非同步命令 + 350 ms 延後存檔，主音量推桿亦同），徹底消除邊聽邊調「慢半拍」的延遲感。
- **全面消除切換 NAM 模型或大動作切換時的「揪」聲（音高抖動／DC 突波／預捲對齊）**：
  - 將 64-bit ASRC 的 PI 控制頻寬收斂至 `wn = 0.35 rad/s`、相對取樣率補償限幅從 `±5,000 ppm`（8.6 音分）緊縮至人耳無感之 `±500 ppm`（`< 0.86` 音分）並加入 `500 ppm/s` 斜率限制，杜絕切換或 CPU 波動瞬間產生音高彎曲「揪」音。
  - 於非即時執行緒載入 `.nam` 時先以靜音預熱 WaveNet／LSTM 因果捲積狀態並將穩態偏壓預載至 DC Blocker，徹底消除載入瞬間直流突波；並修正 DC Blocker 靜音截斷誤清 `dc_x` 之問題。
  - `DualSlotDspEngine` 雙槽交叉淡變新增 Live Pre-Roll（預捲 96–256 samples），先以即時音樂填滿新圖的限幅器前瞻延遲線與 NAM 緩衝後再啟動 25 ms 等功率淡入淡出，確保大動作切換零凹陷、零斷續；同時將 `switch_profile`、`save_profile`、`update_profile_live` 全面非同步化（`spawn_blocking`）。

## [1.1.5] - 2026-12-29

### Fixed
- **修復 Windows 重複啟動雙實體與跨平台系統匣／Dock 喚起問題**：整合官方 `tauri-plugin-single-instance`（關閉視窗縮至系統匣後再次點擊 `pc-dsp.exe` 直接喚起既有視窗，絕不再出現兩個背景常駐實體）、補齊最小化視窗 `unminimize()` 還原、支援 macOS Dock `RunEvent::Reopen` 喚醒與 `RunEvent::Exit` 乾淨停止引擎，並透過事件即時同步系統匣 Bypass 切換與前端狀態。
- **全面強化聽力與單體安全保護（Switch Volume Guard）**：全域 Bypass 改採獨立乾／濕雙軌保護與 25 ms 等功率交叉淡變（無爆音、無切回暴降且繼承既有護耳保護）；刪除／新建／匯入預設皆正確評估並回傳音量保護橫幅；點擊「保留為此檔輸出微調」改為單一音訊區塊原子化切換，徹底消弭瞬間音量突衝。
- **全面修復即時音訊引擎與驅動潛在缺陷（第三方 QA 獨立審查驗證）**：
  - 徹底達成音訊回呼執行緒 100% 零 `malloc`、零 `Drop`、零 FFT（將 `ProfileLevelInfo` 與 Switch Guard 移至控制執行緒，並以無鎖有界 `HeapRb<Box<CompiledDspGraph>>` 回收淘汰 DSP 圖）；為外部 CLAP 宿主加入共享模組參考計數防範多實體誤觸 `deinit()`。
  - 重寫 DAW 監聽外掛（`pcdsp-monitor-plugin`）跨執行緒狀態交換為無鎖 SPSC + 滿佇列重試機制與背景檔案監聽，修復資料競爭並啟用即時熱更新與 `output_trim_db`。
  - 移除 macOS `PC-DSP Audio.driver` 中 `ReadInput` 與 `WriteMix` 併發清除環狀緩衝的 Data Race，改由單一寫入者補零間隙並將 `GetZeroTimeStamp` 改為 `O(1)` 運算避免 Mac 長時間休眠喚醒卡頓。
  - 修復關閉 ASRC 時丟棄緩衝輸入幀導致持續斷音、ASRC 欠載凍結重複樣本與異取樣率水位縮放、單／奇數聲道輸出串音、超過 4096 frames 回呼截斷、支援 `I16`/`I32`/`U16` 硬體輸出、`TruePeakLimiter` 0 ms 瞬切、96/192 kHz 遙測滯後、RTA FFT 快取與即時節點峰值串流。
  - 修復 AutoEQ 啟用 FIR 時重複雙倍校正並將 FIR 正增益納入 Auto-Headroom；補齊濾波器與 `.nam` 載入之 `NaN`/穩定性/維度防護；修正 NAM `2x` 超取樣高八度偏移；補齊濾波 `.txt` 的 `Channel: L / R` 往返解析與 `workspace.json` 無損升級及損壞自動備份；啟動時自動重載前次麥克風校準檔。
  - 修復硬體量測異取樣率自動重取樣、無鎖錄音擷取、Dual-FFT 互相關延遲對齊、量測期間自動暫停常駐引擎與動態 UTC 日期。
  - 全面升級桌面端體驗：耗時命令全面改為 `async spawn_blocking` 消除視窗凍結；序列式遙測輪詢、節點拖曳零重編譯並支援畫布外放開、`moveNodeOrder` 防環路與刪除多埠節點自動縫合；EQ 數字輸入支援自由輸入負號、全 7 座 Canvas 綁定 `ResizeObserver`、修正 React 19 非同步狀態回滾與壓縮器 Auto-Makeup 視覺公式一致化，以及 PA 矩陣頁自動同步 `delayAlign` 節點。

## [1.1.4] - 2026-12-29

### Fixed
- **徹底修復真空管 NAM 在全電平音樂播放時出現破音（過載失真）與反相抵銷問題**：於 [nam.rs](audio/src/nam.rs) 實作 3 階段 Hi-Fi Studio `.nam` 自動校準引擎——自動偵測模型最佳線性輸入墊降（使 `-1 dBFS` 滿電平音樂維持 `THD ≤ 2.2%` 溫潤偶次泛音，告別 10%–50% 電吉他過載破音）、自動偵測並校正 EP-3 / Deluxe 等模型之 180° 極性反相（解決並列混音乾濕相位抵銷），並結合 164 Hz / 445 Hz / 6 kHz 全頻寬峰值安全響度對齊與透明類比軟限幅保護。

## [1.1.3] - 2026-12-29

### Fixed
- **修復 macOS 系統輸出切換為 `PC-DSP Audio` 時 MacBook 內建喇叭無法顯示於輸出清單之問題**：升級 `cpal` 由 `0.15` 至 `0.16`（修正 `RustAudio/cpal#814` CoreAudio 內建喇叭非系統預設時被濾除之 Bug），並於 [devices.rs](audio/src/devices.rs) 與 [routing.rs](audio/src/routing.rs) 加入 `host.devices()` 列舉備援。
- **優化輸出選單防迴授呈現**：不再隱藏其他裝置，僅停用與目前輸入完全相同的虛擬裝置並清楚標註原因。

## [1.1.2] - 2026-12-28

### Fixed
- **macOS 麥克風／虛擬音訊輸入權限修復**：補齊 `apps/desktop/src-tauri/Info.plist`（`NSMicrophoneUsageDescription`）與 `Entitlements.plist`（`com.apple.security.device.audio-input = true`）並嵌入簽章，徹底解決先前版本在 macOS 無法跳出麥克風權限提示、「隱私權與安全性 → 麥克風」看不到 PC-DSP 以及所有輸入訊號皆被系統靜音填 0 之問題。
- **macOS 原生驅動 `PC-DSP Audio.driver` 全面強化與實測驗證**：補齊輸入／輸出雙向獨立 `Volume` / `Mute` 控制與嚴格 `ScopeInput` / `ScopeOutput` 屬性篩選、改用 `65536` 幀環狀緩衝與 `0` SafetyOffset 零延遲迴路、單調無抖動 `GetZeroTimeStamp`，並於 macOS CI 加入真實 C 二進位迴路自測（`test_driver_macos.c`）驗證 `WriteMix → ReadInput` 音訊位元精準通過與停止後自動靜音。
- **修正 macOS 安裝／移除腳本 Bash 3.2 語法錯誤**：`Install-PC-DSP-Audio-Driver.command` 與 `Uninstall-PC-DSP-Audio-Driver.command` 全數變數改採 `${VAR}` 花括號，並納入 macOS `/bin/bash -n` 檢查，修復 `line 22: DEST_DIR?: unbound variable`。
- **修正開啟 NAM 時訊號產生器切換至 ESS 瞬間爆效能與持續斷音 Bug**：將即時訊號產生器的 `LogSweep` 改為零配置、零 FFT 之 `O(1)` 逐樣本即時合成；為 ASRC 加上過載暴衝單次歸位保護；將輸入環狀緩衝升級為立體聲 `(f32, f32)` 原子對；並於音訊回呼執行緒啟用硬體 FTZ/DAZ 防 Denormal 與 NAM DC Blocker 零值截斷。

### Added
- **macOS 虛擬輸入自動橋接介面**：macOS 偵測到 `PC-DSP Audio`（或 `BlackHole 2ch`）時自動綁定為輸入來源並簡化「裝置與測試」顯示（保留手動改選入口），同時於實體輸出清單自動排除虛擬裝置防範誤選迴授。

## [1.1.0] - 2026-12-28

### Added
- **macOS 原生虛擬音訊驅動（`drivers/macos-hal-driver/` → `PC-DSP Audio.driver`）**：實作免核心擴充（Zero-Kext）之 CoreAudio User-Space HAL `AudioServerPlugIn`（Universal `arm64` + `x86_64`，支援 44.1 / 48 / 96 kHz Float32 雙聲道迴路與原生系統音量／靜音控制），並隨 macOS `.dmg` 與獨立壓縮包附帶一鍵安裝／移除 `.command` 腳本。
- **跨電腦 `.pcdsp` 完整預設與校正檔匯出／匯入**：於「音效預設管理」與「聲學量測校正」步驟 4 新增 `.pcdsp` 匯出／匯入，讓同一對喇叭在不同 Windows / macOS 電腦間一鍵共用完全一致的聲學校正 EQ 與路由拓撲。
- 內嵌 6 組取自 GitHub 開源社群（`pelennor2170/NAM_models`、`tone-3000/nam-wasm`）之真實硬體真空管與類比前級 `.nam` 採樣模型（EL84 清澈溫潤、EL84 飽滿渾厚 MV10、EP-3 復古磁帶磁性前級、EP-3 低頻厚度補強、Fender Twin Reverb、Tone3000 Deluxe），附自動 RMS 響度對齊（`autoLoudnessMatch`）。
- 新增專屬日常主力預設「我的桌面監聽（校正 + 可切真空管 + 低頻厚度）」，支援聲學校正後一鍵開關並列真空管與低頻厚度 EQ。
- 新增全域 `Ctrl+Z` / `Ctrl+Y` 復原與重做堆疊、介面縮放比例（`100%`–`150%`）、校正頁「目標曲線差異比較圖說（SVG）」、節點畫布專屬原生右鍵選單，以及即時 DSP CPU 負載 / Xrun 逾時欠載診斷與 Windows `THREAD_PRIORITY_TIME_CRITICAL` / macOS `QOS_CLASS_USER_INTERACTIVE` 音訊執行緒提權。
- 將 WaveNet `.nam` 推論引擎升級為 Block-Planar SIMD 捲積＋Padé [7/6] 快速雙曲正切，實測 6 組真實模型提速 **3.5x–5.2x**（EL84 降至 `10.6% RT CPU`，13,802 參數 Standard 降至 `25–29% RT CPU`）。
- 視覺化效果器 UI 全面放大比例（`68px StudioKnob` 與更寬敞的 Limiter / Compressor / Linkwitz / NAM 面板），節點路由新增不同形狀與專屬圖示（終端膠囊、分流／混音切角八邊形、EQ 左色條、動態／真空管頂色條）並修正拖曳距離誤判虛線問題；全面停用 WebView2 預設瀏覽器右鍵選單。

### Changed
- 資訊架構大幅簡化：首頁「主控台」直接整合「訊號路由機架」＋「點選節點開啟視覺化效果／EQ 畫布」；「裝置與路由」與「訊號產生器」整併為「裝置與測試」頁面；「PA 現場調校」收納至左側底部次要入口；移除左下角冗餘群組卡片、移除頂部重複靜音按鈕與重複 Bypass 預設檔。
- 節點路由互動全面升級：懸停任意連線中點可一鍵 `+ 插入節點` 或 `× 斷開連線`；節點支援一鍵 `前移 / 後移` 交換順序、`解開連線`（自動維持主通路不斷音）、`自動整理版面` 與即時跟隨游標的拉線預覽。
- 擴充 Windows 與 macOS 設定指南，新增免費虛擬通道下載連結（VB-Cable / VoiceMeeter / Virtual Audio Cable Lite / BlackHole 2ch）以及 macOS Gatekeeper 安全性解除與麥克風權限排解。

### Fixed
- 修正 `並列分流`（`Splitter`）節點右側輸出埠口重疊問題：改為獨立雙埠口設計（上方青色埠 0 主通路 Dry、下方琥珀色埠 1 並列分支 Parallel），並自動遷移既有 `workspace.json` 連線不遺失任何使用者設定。
- 修正左下角「介面縮放」選單在螢幕底部被裁切無法選取的問題，改為向上展開之深色彈出選單。
- 修正停止音訊引擎後，右側與診斷卡片之即時 DSP 負載、True Peak、電平表頭與 NAM 狀態未歸零的問題。
- 修正 `core/src/model.rs` 與 `core/src/filter.rs` 中 struct-variant enum 漏設 `rename_all_fields = "camelCase"` 導致新增／儲存外部外掛、壓縮器等節點出現 `missing field plugin_id` 錯誤之問題。
- 修正路由節點 SVG 連線箭頭未對準埠口圓心的偏移問題（改用共用 `getPortY()` 座標與水平對齊箭頭多邊形）。
- 修正右側「主輸出微調」滑桿刻度與 0 dB 位置不對齊的問題（改採精準分段曲線滑桿與像素級對應刻度標記）。

## [1.0.0] - 2026-12-28

### Added
- Phase 6（`plugins/pcdsp-monitor-plugin`）：實作純 Rust DAW 專用 CLAP 監聽橋接外掛（`PC-DSP Monitor.clap`，ID `com.pcdsp.monitor-bridge`），完整匯出 `clap_entry`、`CLAP_EXT_AUDIO_PORTS`、`CLAP_EXT_LATENCY` 與 `CLAP_EXT_RENDER`（DAW 離線算圖 `CLAP_RENDER_OFFLINE` 自動位元精準 Bypass），自動同步桌面端 `active-profile.json` 並以相同 64-bit `CompiledDspGraph` 處理（支援 Windows ASIO / macOS CoreAudio DAW）。
- Phase 6（`pcdsp-desktop::PaMatrixView`）：新增「PA 現場調校」視圖，整合即時雙通道轉移函數（Dual-FFT）＋互動式相干性門檻遮罩（Smaart Coherence Blanking）與多匯流排（Main L/R / Sub / Front Fill / Delay Tower）時間對齊（`ms` / `cm` / `m`）與極性矩陣。
- Phase 6（`pcdsp-cli test-clap`）：新增真實二進位 CLAP ABI 端對端音訊驗證指令，以 `ClapPluginInstance` 直接載入並實測 `PC-DSP Monitor.clap`。
- Phase 6（發佈與指南）：新增 Windows（`docs/windows-setup.md`，Audient EVO 4 / Dayton EMM-6 / Virtual Cable）與 macOS（`docs/macos-setup.md`，BlackHole / CoreAudio）完整設定手冊、Phase 1–6 實測研究紀錄（`docs/research/2026-12-28-phase1-to-phase6-benchmarks.md`），以及雙平台 GitHub Actions 發佈工作流（`.github/workflows/release.yml`）。

## [0.5.0] - 2026-12-28

### Added
- Phase 5（`pcdsp-audio::plugin_host`）：實作原生 CLAP C-ABI 宿主（`ClapPluginInstance`，含零配置即時立體聲處理與 `CLAP_EXT_LATENCY` PDC）、VST3 套件靜態 `moduleinfo.json` 與符號探測，以及獨立防崩潰外掛掃描子程序（`pcdsp-cli probe-plugin` / `scan-plugins`）。
- Phase 5（`pcdsp-desktop`）：於 `NodeGraphView` 內建系統 CLAP / VST3 外掛瀏覽器，支援一鍵掃描並綁定至 `ExternalPlugin` 節點。

## [0.4.0] - 2026-12-28

### Added
- Phase 4（`pcdsp-audio::nam`）：純 Rust 零配置即時 `.nam`（Neural Amp Modeler）推論引擎（完整支援 WaveNet 與 LSTM JSON 模型、Drive / Trim / Wet-Dry / 2x 抗混疊超取樣 / DC Blocker）與外部 `.wav` IR 載入器；`pcdsp-cli nam-bench` 實測雙聲道 WaveNet 推論僅需 `1.73 ms / 5.33 ms` 預算。
- Phase 4（`pcdsp-desktop::NodeGraphView`）：互動式圖形化節點路由畫布（DAG 串列／並列 Bézier 連線、節點拖曳、一鍵插入並列 NAM 分支、單節點 Bypass、A/B 盲測槽、精簡機架條列切換）與全 DSP 模組參數檢視器。

## [0.3.0] - 2026-12-28

### Added
- Phase 3（`pcdsp-audio::measurement`）：實作 `cpal` 全雙工同步 ESS 掃頻量測引擎（支援 Dayton EMM-6 XLR 通道、多點空間平均、自動套用並二次驗證掃頻、雙通道轉移函數與相干性擷取，以及離線 DIY 密封箱模擬房間模式）。
- Phase 3（`pcdsp-desktop`）：完整 4 步驟引導式自動校正精靈與 7 模式 HiDPI Canvas 聲學分析儀（頻率響應＋即時平滑度切換、相位／最小相位／群延遲、脈衝響應 ms/cm 尺標、2.5D CSD 瀑布圖、聲譜衰減圖、H2/H3/THD 失真圖與雙通道相干性圖）。

## [0.2.0] - 2026-12-28

### Added
- Phase 2（`pcdsp-audio::routing`）：無鎖跨裝置即時音訊橋接（`LiveRoutingEngine`），支援虛擬音訊輸入 → 64-bit ASRC → 64-bit DAG DSP 引擎 → 鎖定實體輸出（含斷線靜音鎖定保護）與獨立 30 Hz 遙測執行緒。
- Phase 2（`pcdsp-desktop`）：建立 Tauri 2 + React 19 / TypeScript / Vite / Tailwind CSS 4 跨平台桌面工作站與系統匣背景常駐（關閉縮至系統匣、右鍵快切 Bypass / 開啟 / 離開、同步輸出 `active-profile.json`）。
- Phase 2（UI）：實作頂部常駐硬體狀態與 Profile 快切列、切換音量保護（Switch Volume Guard）動態警戒橫幅、HiDPI Canvas 頻率響應／相位／群延遲／RTA／拖曳式 PEQ 編輯器、原生 Linkwitz Transform 面板、可解鎖物理警告列、泛用濾波檔匯入匯出、訊號產生器與右側專業表頭機架。

## [0.1.0] - 2026-12-28

### Added
- Phase 0：建立 `PC-DSP` 本地專案目錄架構、Git hooks（`.githooks/`）、跨平台設定腳本（`scripts/`）與專案 skills（含 `unslop` 與 `ui-ux-pro-max`）。
- Phase 0：完成產品願景、系統架構（64-bit DAG 串並列節點引擎、切換音量保護、可解鎖式物理護欄、原生 Linkwitz Transform）、UI 設計方向、術語表、開發規範、定案 ADR（ADR-0001 至 ADR-0004）與 Phase 1–6 分階段路線圖。
- Phase 1（`pcdsp-core`）：純 Rust 零 IO 64-bit 濾波庫（RBJ TDF-II、SVF、Vicanek Analog-Matched、原生 Linkwitz Transform、Linkwitz-Riley 分頻、FIR 最小／線性／混合相位設計）、DAG 串並列路由驗證、Switch Volume Guard、Farina ESS 反捲積（IR / FR / Phase / MinPhase / Group Delay / CSD / THD / Dual-FFT Coherence）、可解鎖護欄 AutoEQ 求解器，以及 Dayton EMM-6 `.txt` 與泛用濾波設定檔剖析器。
- Phase 1（`pcdsp-audio` + `pcdsp-cli`）：無鎖零配置 64-bit DAG 執行引擎、分區重疊保留 FIR 捲積器、Studio Compressor、4x 超取樣 Lookahead True-Peak 限幅器、等功率交叉淡變、連續時間臨界阻尼 PI 64-bit ASRC、即時訊號產生器、遙測分析器、裝置列舉與離線模擬閉環校正 CLI（23 項自動化單元測試全過）。
