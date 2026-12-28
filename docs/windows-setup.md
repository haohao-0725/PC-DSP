# Windows 使用與設定指南（Audient EVO 4 + Dayton EMM-6 + DAW）

## 1. 系統常駐與全域音訊路由（取代 Equalizer APO）

1. 安裝一套已簽章的免費虛擬音訊裝置（例如 **VB-Cable**），將 Windows 預設播放裝置設為 `CABLE Input`。
2. 執行 **`pc-dsp.exe`**（與 `pcdsp-cli.exe` 放於同一資料夾以啟用獨立防崩潰外掛掃描）。
3. 切換至左側「**裝置與路由**」：
   - **輸入來源**：選擇 `CABLE Output (VB-Audio Virtual Cable)`（或 `EVO 4 Loopback`）。
   - **實體硬體輸出**：鎖定選擇 **`Main Output 1/2 (Audient EVO 4)`**。
   - 勾選 **64-bit ASRC 自適應抗時鐘漂移重取樣**、**切換音量保護** 與 **關閉視窗縮至系統匣背景常駐**。
4. 按下「**套用並啟動 64-bit 音訊路由**」即可開始常駐運作；系統所有播放器、瀏覽器與一般軟體皆會自動經過 64-bit DSP 引擎。

## 2. DIY 同軸喇叭量測與自動校正（Dayton EMM-6）

1. 將 **Dayton EMM-6** 接上 **Audient EVO 4 Mic In 1** 並開啟 **48V 幻象電源**。
2. 切換至「**聲學量測校正**」→ 步驟 1 取消勾選「模擬房間」，選擇 `EVO 4` / `In 1 (EMM-6)` 並載入您的 `38112.txt` 校準檔。
3. 步驟 2 執行 3 點近場空間平均 ESS 掃頻 → 步驟 3 選擇目標曲線（可依需求點選「解鎖上限」測試單體物理極限並搭配 THD 頁籤驗證）→ 步驟 4 按下「**套用並自動二次驗證掃頻**」。

## 3. 喇叭 ↔ 耳機切換防爆音保護

當從含 Linkwitz Transform（大前級衰減如 `-22 dB`）的喇叭設定檔切換至耳機設定檔時，頂部會自動彈出琥珀色 **切換音量保護橫幅**，暫時對齊中頻響度避免傷耳；請先調低 EVO 4 硬體音量旋鈕，再點擊「**平滑解除**」或將安全衰減存入耳機專屬輸出微調。

## 4. Windows ASIO DAW 監聽掛載（`PC-DSP Monitor.clap`）

Windows ASIO 驅動會繞過系統音訊路由；若要在 Reaper / Bitwig / Studio One / FL Studio 等 DAW 走 EVO 4 ASIO 同時享受同一份房間／耳機校正：
1. 將 `PC-DSP Monitor.clap` 複製到 `C:\Program Files\Common Files\CLAP\`。
2. 於 DAW 的 Master / Control Room 監聽匯流排掛載 **PC-DSP Monitor Bridge**。
3. 外掛會即時同步 `%APPDATA%\PC-DSP\active-profile.json`，並於 DAW 離線算圖（Offline Render / Bounce）時**自動 Bypass**，絕不把監聽 EQ 誤算入成品檔。
