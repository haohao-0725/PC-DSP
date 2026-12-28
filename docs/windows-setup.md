# Windows 使用與設定指南（支援一般電腦／筆電、外接 DAC、Audient EVO 4 與 DAW）

本指南涵蓋 **沒有外接錄音介面（一般筆電／桌機＋虛擬通道）** 與 **使用 Audient EVO 4 + Dayton EMM-6 量測麥克風** 兩種完整情境。

---

## 1. 推薦下載的免費 Windows 虛擬音訊通道（無 EVO 4 也能順暢使用！）

若您的電腦沒有內建硬體 Loopback（或沒有使用 Audient EVO 4），只需安裝下列任一款**已簽章免費虛擬音訊線材**，即可將 YouTube、Spotify、遊戲與所有 Windows 系統聲音無縫送進 PC-DSP：

| 虛擬音訊工具 | 特色與適用情境 | 官方下載連結 |
| --- | --- | --- |
| **VB-Cable**（⭐ 最推薦） | 完全免費、具微軟 WHQL 數位簽章、安裝即用、零設定負擔，最適合一般使用者 | [https://vb-audio.com/Cable/](https://vb-audio.com/Cable/) |
| **VoiceMeeter** | 免費（Donateware），提供多組虛擬輸入與簡易混音介面，適合需要同時分流多個軟體的玩家 | [https://vb-audio.com/Voicemeeter/](https://vb-audio.com/Voicemeeter/) |
| **Virtual Audio Cable Lite** | Muzychenko 出品之極輕量免費版（1 組線材），延遲極低、適合長期背景常駐 | [https://vac.muzychenko.net/en/](https://vac.muzychenko.net/en/) |

> **安裝小提醒（VB-Cable）**：下載 ZIP 並解壓縮後，對 **`VBCABLE_Setup_x64.exe`** 按右鍵選擇「**以系統管理員身分執行**」，點擊 `Install Driver`，完成後**重新開機一次**即可在 Windows 音效清單中看到 `CABLE Input` 與 `CABLE Output`。

---

## 2. 系統常駐與全域音訊路由設定

### 情境 A：一般 Windows 電腦（筆電喇叭、3.5 mm 耳機孔、任何 USB DAC／藍牙耳機）

1. 完成上述 **VB-Cable** 安裝後，在 Windows 右下角喇叭圖示（或「系統 → 音效」）將**預設輸出裝置**設為 **`CABLE Input (VB-Audio Virtual Cable)`**。
2. 執行 **`pc-dsp.exe`**（建議將 `pc-dsp.exe` 與 `pcdsp-cli.exe` 放於同一資料夾）。
   - 若首次執行出現 Windows SmartScreen 藍色提示視窗，點擊「**更多資訊 → 仍要執行**」（因本開源軟體尚未購買付費 EV 程式碼簽章憑證）。
3. 切換至左側「**裝置與測試**」：
   - **輸入來源**：選擇 **`[虛擬] CABLE Output (VB-Audio Virtual Cable)`**。
   - **實體硬體輸出**：鎖定選擇您實際發聲的**喇叭、耳機或 USB DAC**。
   - 勾選 **啟用 64-bit ASRC 自適應抗時鐘漂移重取樣**、**啟用 Profile 切換音量保護** 與 **關閉視窗時縮至系統匣背景常駐**。
4. 點擊「**套用並啟動 64-bit 路由**」即可開始常駐！若電腦同時跑重負載轉檔／遊戲導致音訊吃緊，可將緩衝區調整為 `1024` 或 `2048 frames`。

### 情境 B：使用 Audient EVO 4

- 您既可以照情境 A 使用 **VB-Cable**（推薦，完全獨立不占用 EVO 4 Loopback），也可以直接在 EVO 4 控制台啟用 Loopback，並於 PC-DSP 輸入選擇 **`Loop-back 1/2 (Audient EVO4)`**、實體輸出鎖定 **`Main Output 1/2 (Audient EVO4)`**。
- 當 EVO 4 USB 被拔除時，PC-DSP 會立即靜音鎖定輸出並顯示紅色警示，絕不會無聲無息切到筆電內建喇叭。

---

## 3. DIY 同軸喇叭量測、自動校正與跨電腦轉移（Dayton EMM-6）

1. 將 **Dayton EMM-6** 接上 **Audient EVO 4 Mic In 1** 並開啟 **48V 幻象電源**。
2. 切換至「**聲學量測校正**」→ 步驟 1 取消勾選「模擬房間」，選擇 `EVO 4` / `In 1 (EMM-6)` 並載入您的校準檔（例如 `38112.txt`）。
3. 步驟 2 執行 **3 點近場空間平均 ESS 對數掃頻** → 步驟 3 選擇目標曲線（可點擊「目標曲線差異圖說」查看 Flat / Tilt / Harman / B&K 視覺比較）→ 步驟 4 按下「**套用並自動二次驗證掃頻**」。
   - 此動作會直接把最佳化後的濾波段寫入主控台的「**喇叭聲學校正 EQ**」並自動重掃驗證 RMSE 與 THD 失真。
4. **把同一對喇叭的校正結果帶到另一台電腦（Windows / macOS 通用）**：
   - 在步驟 4 直接點擊「**匯出校正預設 (.pcdsp) 供其他電腦套用**」（或在右上角預設選單 →「新增 / 管理自訂預設」匯出）。
   - 於另一台電腦的「新增 / 管理自訂預設」按下「**匯入預設 (.pcdsp)**」即可 100% 還原所有校正 EQ、NAM 真空管與節點路由！

---

## 4. 喇叭 ↔ 耳機切換防爆音保護（Switch Volume Guard）

當您從含大前級衰減（例如 Linkwitz Transform `-18 dB`）的喇叭預設切換至前級接近 `0 dB` 的耳機預設時，頂部會自動跳出琥珀色 **切換音量保護橫幅**，立即對齊中頻響度避免固定硬體旋鈕位置下造成爆音傷耳；請先調低旋鈕，再點擊「**平滑解除**」或將衰減寫入耳機專屬輸出微調。

---

## 5. Windows ASIO DAW 監聽掛載（`PC-DSP Monitor.clap`）

Windows ASIO 驅動會繞過系統音訊路由；若要在 Reaper / Bitwig / Studio One / FL Studio 等 DAW 走 ASIO 並同步享用同一份房間／耳機校正：

1. 將 Release 附帶的 `PC-DSP-Monitor-windows-x64.clap` 改名為 `PC-DSP Monitor.clap` 並複製至：
   ```text
   C:\Program Files\Common Files\CLAP\
   ```
2. 於 DAW 的 Master / Control Room 監聽匯流排掛載 **PC-DSP Monitor Bridge**。
3. 外掛會即時同步 `%APPDATA%\PC-DSP\active-profile.json`，並於 DAW 離線算圖（Offline Render / Bounce）時**自動位元精準 Bypass**，絕不把監聽 EQ 誤算進輸出成品檔。
