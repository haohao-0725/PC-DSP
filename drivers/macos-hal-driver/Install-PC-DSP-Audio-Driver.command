#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC_DRIVER="${SCRIPT_DIR}/PC-DSP Audio.driver"
DEST_DIR="/Library/Audio/Plug-Ins/HAL"
DEST_DRIVER="${DEST_DIR}/PC-DSP Audio.driver"

echo "============================================================"
echo "  PC-DSP Audio.driver 安裝程式（macOS CoreAudio 虛擬音訊裝置）"
echo "============================================================"
echo ""

if [ ! -d "${SRC_DRIVER}" ]; then
  echo "[錯誤] 找不到 ${SRC_DRIVER} ，請確認已完整解壓縮整個資料夾後再執行。"
  exit 1
fi

echo "1) 解除 macOS 下載隔離屬性 (com.apple.quarantine)..."
xattr -cr "${SRC_DRIVER}" 2>/dev/null || true

echo "2) 安裝至 ${DEST_DIR} （需要輸入您的 macOS 登入密碼）..."
sudo mkdir -p "${DEST_DIR}"
sudo rm -rf "${DEST_DRIVER}"
sudo cp -R "${SRC_DRIVER}" "${DEST_DRIVER}"
sudo xattr -cr "${DEST_DRIVER}" 2>/dev/null || true
sudo chown -R root:wheel "${DEST_DRIVER}"
sudo chmod -R 755 "${DEST_DRIVER}"

echo "3) 重新啟動 macOS CoreAudio 服務 (coreaudiod)..."
sudo killall -9 coreaudiod 2>/dev/null || sudo launchctl kickstart -kp system/com.apple.audio.coreaudiod || true
sleep 2

echo ""
echo "[完成] PC-DSP Audio 虛擬音訊裝置已安裝成功！"
echo "接下來請："
echo "  1. 在 macOS「系統設定 → 聲音 → 輸出」選擇「PC-DSP Audio」。"
echo "  2. 開啟 PC-DSP（程式會自動偵測並綁定 PC-DSP Audio 虛擬輸入），"
echo "     若跳出「麥克風權限」視窗請務必按「允許」，接著選好實體輸出喇叭／耳機並按啟動即可！"
echo ""
read -r -p "按 Enter 鍵關閉視窗..."
