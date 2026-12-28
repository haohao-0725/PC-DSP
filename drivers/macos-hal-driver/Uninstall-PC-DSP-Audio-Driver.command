#!/usr/bin/env bash
set -euo pipefail

DEST_DRIVER="/Library/Audio/Plug-Ins/HAL/PC-DSP Audio.driver"

echo "============================================================"
echo "  移除 PC-DSP Audio.driver（macOS CoreAudio 虛擬音訊裝置）"
echo "============================================================"
echo ""

if [ -d "${DEST_DRIVER}" ]; then
  echo "1) 移除 ${DEST_DRIVER} （需要輸入 macOS 密碼）..."
  sudo rm -rf "${DEST_DRIVER}"
  echo "2) 重新啟動 macOS CoreAudio 服務 (coreaudiod)..."
  sudo killall -9 coreaudiod 2>/dev/null || sudo launchctl kickstart -kp system/com.apple.audio.coreaudiod || true
  sleep 2
  echo "[完成] 已完整移除 PC-DSP Audio 虛擬音訊裝置。"
else
  echo "系統中未安裝 ${DEST_DRIVER} ，無須移除。"
fi
echo ""
read -r -p "按 Enter 鍵關閉視窗..."
