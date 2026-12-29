# macOS 使用與設定指南（Apple Silicon / Intel + 內建 `PC-DSP Audio.driver` + 安全性排除）

PC-DSP 提供 **Universal（Apple Silicon M1/M2/M3/M4 + Intel x86_64）** 原生套件，並**自帶免核心權限虛擬音訊驅動 `PC-DSP Audio.driver`**（已內附於 `.dmg` 與獨立驅動壓縮包中），無須關閉 SIP 或重新開機即可達成全系統常駐 DSP 處理！

---

## 1. 安裝 `PC-DSP.app` 與解除 macOS Gatekeeper 安全性封鎖

由於 PC-DSP 為免費開源專案，尚未付費加入 Apple Developer 公證（Notarization），首次打開時 macOS Gatekeeper 可能會跳出「**無法打開 PC-DSP，因為無法驗證開發者**」或「**已損毀，無法打開（其實僅為下載隔離屬性）**」。

### 解法 A（最快速、一勞永逸，推薦）

1. 打開下載的 **`PC-DSP_1.1.6_universal.dmg`**，將 **`PC-DSP.app`** 拖曳到 **`Applications`（應用程式）** 資料夾。
2. 開啟「終端機（Terminal）」，複製貼上以下指令移除下載隔離標記（`com.apple.quarantine`）：
   ```bash
   xattr -cr "/Applications/PC-DSP.app"
   ```
3. 接著即可直接從「應用程式」正常開啟 **PC-DSP**！

### 解法 B（透過系統設定介面）

1. 若顯示「無法驗證開發者」，先點「完成」關閉視窗。
2. 開啟「**系統設定 → 隱私權與安全性**」，往下捲動至「安全性」區塊，點擊「**仍要打開**」並輸入密碼確認。

---

## 2. 安裝虛擬音訊通道（讓系統音樂／瀏覽器進入 PC-DSP）

### 方案 A（⭐ 推薦）：使用 PC-DSP 內附原生驅動 `PC-DSP Audio.driver`

免核心擴充（Zero-Kext）、免重開機、免裝 Homebrew，並**完整保留 Mac 鍵盤音量加減與靜音控制**！

1. 在 **`PC-DSP_1.1.6_universal.dmg`** 內（或下載獨立檔 `PC-DSP-Audio-Driver-macos-universal.zip` 解壓後），找到 **`PC-DSP-Audio-Driver`** 資料夾。
2. 執行一鍵安裝腳本（擇一方式）：
   - **終端機執行（最穩定，不會被 Gatekeeper 攔截）**：
     將 `Install-PC-DSP-Audio-Driver.command` 拖進終端機視窗，或切換到該目錄執行：
     ```bash
     bash Install-PC-DSP-Audio-Driver.command
     ```
   - **或手動安裝**：
     ```bash
     sudo xattr -cr "PC-DSP Audio.driver"
     sudo cp -R "PC-DSP Audio.driver" /Library/Audio/Plug-Ins/HAL/
     sudo chown -R root:wheel "/Library/Audio/Plug-Ins/HAL/PC-DSP Audio.driver"
     sudo killall -9 coreaudiod
     ```
3. 輸入 macOS 密碼後，系統會自動重新啟動 CoreAudio（約 2 秒），即完成安裝！
4. （若未來想移除，執行資料夾內的 `Uninstall-PC-DSP-Audio-Driver.command` 即可。）

### 方案 B（替代方案）：使用開源 BlackHole 2ch

如果您電腦已經有安裝 **BlackHole 2ch**，PC-DSP 亦原生完全支援：
- 官方下載：[https://existential.audio/blackhole/](https://existential.audio/blackhole/)
- 或透過 Homebrew 安裝：`brew install blackhole-2ch`

---

## 3. macOS 關鍵權限與路由設定（必讀！避免無聲）

### ⚠️ 重要：一定要允許「麥克風」隱私權限！

macOS 將**所有音訊輸入裝置**（包含虛擬裝置 **`PC-DSP Audio`**、**`BlackHole 2ch`** 以及實體量測麥克風 **Dayton EMM-6**）皆歸類在「麥克風權限」底下。若未授權，PC-DSP 讀到的虛擬音訊會永遠是靜音！

- 首次啟動引擎時會自動彈出麥克風權限視窗，請點選「**允許**」。
- 若先前曾開啟過舊版 `v1.1.0` 或不小心按到拒絕，請於終端機執行下列指令重置權限快取並重新啟動 PC-DSP：
  ```bash
  tccutil reset Microphone com.pcdsp.desktop
  ```
- 亦可隨時於「**系統設定 → 隱私權與安全性 → 麥克風**」確認已勾選開啟 **`PC-DSP`**。

### 全域系統路由步驟

1. 開啟 macOS「**系統設定 → 聲音 → 輸出**」（或點擊右上角控制中心音量圖示），將系統輸出選擇為 **`PC-DSP Audio`**（或 `BlackHole 2ch`）。
2. 開啟 **PC-DSP** → 左側「**裝置與測試**」：
   - **輸入來源**：macOS 偵測到 `PC-DSP Audio` 後會**自動橋接綁定**（平常無需手動選擇；如需改選其他輸入可點「手動改選」）。
   - **實體硬體輸出**：鎖定選擇您的 **Audient EVO 4**、外接 DAC、耳機或 Mac 內建喇叭（系統已自動排除虛擬裝置防止誤選迴授）。
   - 勾選 **啟用 64-bit ASRC 自適應抗時鐘漂移重取樣** 與 **啟用 Profile 切換音量保護**。
3. 點擊「**套用並啟動 64-bit 路由**」即可開始常駐！關閉視窗後會縮至頂部 Menu Bar 繼續在背景處理所有系統音效。

---

## 4. 常見問題排解（macOS）

- **安裝完 `PC-DSP Audio.driver` 但聲音清單中沒有出現？**
  請於終端機執行一次重啟 CoreAudio 服務並確認權限：
  ```bash
  sudo xattr -cr "/Library/Audio/Plug-Ins/HAL/PC-DSP Audio.driver"
  sudo chown -R root:wheel "/Library/Audio/Plug-Ins/HAL/PC-DSP Audio.driver"
  sudo killall -9 coreaudiod
  ```
- **想把 Windows 上量測好的喇叭校正結果直接帶到 Mac 使用？**
  在 Windows 端匯出 `.pcdsp` 檔案，傳到 Mac 後點擊右上角預設選單 →「**新增 / 管理自訂預設**」→「**匯入預設 (.pcdsp)**」，立即套用同一組 64-bit 校正曲線！

---

## 5. DAW 監聽橋接外掛（CLAP）

1. 下載並解壓 `PC-DSP-Monitor-macos-universal.clap.zip`。
2. 解除隔離屬性並複製到使用者 CLAP 目錄：
   ```bash
   xattr -cr "PC-DSP Monitor.clap"
   mkdir -p ~/Library/Audio/Plug-Ins/CLAP
   cp -R "PC-DSP Monitor.clap" ~/Library/Audio/Plug-Ins/CLAP/
   ```
3. 於 Reaper / Bitwig / Studio One 等支援 CLAP 的 DAW 監聽匯流排掛載 **PC-DSP Monitor Bridge**，即會即時同步 `~/Library/Application Support/PC-DSP/active-profile.json`，並在離線匯出（Offline Render）時自動 Bypass。
