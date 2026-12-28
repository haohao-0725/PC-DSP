# macOS 使用與設定指南（Apple Silicon / Intel + BlackHole + CoreAudio）

## 1. 安裝與首次開啟

1. 下載最新 `PC-DSP_<版本>_universal.dmg`，將 **PC-DSP.app** 拖入「應用程式」。
2. 若未經 Apple 公證而觸發 Gatekeeper 提示，請至「**系統設定 → 隱私權與安全性 → 仍要打開**」，或執行：
   ```bash
   xattr -cr "/Applications/PC-DSP.app"
   ```

## 2. 全域系統路由（CoreAudio + BlackHole）

1. 安裝開源免核心權限虛擬音訊驅動 **BlackHole 2ch**（`brew install blackhole-2ch`）。
2. 將 macOS 系統輸出設為 **BlackHole 2ch**。
3. 開啟 **PC-DSP** →「**裝置與路由**」：
   - **輸入來源**：選擇 `BlackHole 2ch`。
   - **實體硬體輸出**：鎖定選擇您的 **Audient EVO 4**（或外接 DAC）。
   - 勾選 **64-bit ASRC** 與 **切換音量保護** 後啟動路由引擎，關閉主視窗即可常駐於頂部 Menu Bar。

## 3. DAW 監聽橋接外掛（CLAP）

將 `PC-DSP Monitor.clap` 複製至 `~/Library/Audio/Plug-Ins/CLAP/`，即可於 DAW 監聽匯流排直接同步 `~/Library/Application Support/PC-DSP/active-profile.json`，離線匯出自動 Bypass。
