# PC-DSP Audio.driver (macOS CoreAudio HAL AudioServerPlugIn)

免核心擴充（Zero-Kext）、零第三方相依的 macOS 原生使用者空間虛擬音訊驅動程式（Universal: Apple Silicon `arm64` + Intel `x86_64`）。

## 特色

- **免重開機、免關閉 SIP**：遵循 Apple 官方 CoreAudio `AudioServerPlugIn` 架構，安裝至 `/Library/Audio/Plug-Ins/HAL/` 並重啟 `coreaudiod` 即可使用。
- **支援多取樣率**：`44.1 kHz`、`48 kHz`、`96 kHz`（2 聲道立體聲 Float32 PCM）。
- **原生鍵盤音量與靜音控制**：內建 `Volume` 與 `Mute` 控制節點，將 macOS 系統輸出切換為 `PC-DSP Audio` 後，鍵盤音量加減與靜音鍵仍可正常運作。
- **無鎖環狀緩衝區迴路**：透過 C11 `_Atomic` 追蹤寫入端點，無播放時自動輸出完全靜音（避免迴圈殘音）。

## 一鍵安裝方式

1. 解壓縮 `PC-DSP-Audio-Driver-macos-universal.zip`。
2. 對 `Install-PC-DSP-Audio-Driver.command` 按右鍵選擇「**打開**」（若跳出安全性提示，或直接於終端機執行 `bash Install-PC-DSP-Audio-Driver.command`）。
3. 輸入 macOS 密碼完成安裝並自動重啟 CoreAudio。
4. 於 macOS「**系統設定 → 聲音 → 輸出**」選擇 **`PC-DSP Audio`**，再於 PC-DSP 的「**裝置與測試**」選擇輸入 `PC-DSP Audio` → 輸出至您的喇叭／耳機／EVO 4 即可。

## 手動從原始碼建置（macOS）

```bash
chmod +x build-macos.sh
./build-macos.sh
```
