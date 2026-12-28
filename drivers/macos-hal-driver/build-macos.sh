#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${1:-$SCRIPT_DIR/build}"
BUNDLE_DIR="${OUT_DIR}/PC-DSP Audio.driver"

rm -rf "${BUNDLE_DIR}"
mkdir -p "${BUNDLE_DIR}/Contents/MacOS"

echo "==> Syntax-checking macOS installer scripts with stock /bin/bash..."
/bin/bash -n "${SCRIPT_DIR}/Install-PC-DSP-Audio-Driver.command"
/bin/bash -n "${SCRIPT_DIR}/Uninstall-PC-DSP-Audio-Driver.command"

echo "==> Building Universal (arm64 + x86_64) PC-DSP Audio.driver..."
clang -O2 -Wall -Wextra -Werror \
  -arch arm64 -arch x86_64 \
  -mmacosx-version-min=11.0 \
  -dynamiclib \
  -framework CoreAudio \
  -framework CoreFoundation \
  -o "${BUNDLE_DIR}/Contents/MacOS/PC-DSP Audio" \
  "${SCRIPT_DIR}/PCDSPAudioDriver.c"

cp "${SCRIPT_DIR}/Info.plist" "${BUNDLE_DIR}/Contents/Info.plist"

echo "==> Verifying architectures and exported CoreAudio factory symbol..."
lipo -info "${BUNDLE_DIR}/Contents/MacOS/PC-DSP Audio"
nm -gU "${BUNDLE_DIR}/Contents/MacOS/PC-DSP Audio" | grep -q "PCDSPAudio_Create"

echo "==> Running CoreAudio HAL AudioServerPlugIn loopback self-test..."
TEST_BIN="${OUT_DIR}/test_driver_macos"
clang -O2 -Wall -Wextra -Werror \
  -framework CoreAudio \
  -framework CoreFoundation \
  -o "${TEST_BIN}" \
  "${SCRIPT_DIR}/test_driver_macos.c"
"${TEST_BIN}" "${BUNDLE_DIR}/Contents/MacOS/PC-DSP Audio"
rm -f "${TEST_BIN}"

echo "==> Ad-hoc code signing PC-DSP Audio.driver..."
codesign --force --deep --sign - "${BUNDLE_DIR}"
codesign --verify --deep --strict "${BUNDLE_DIR}"

echo "==> Staging installer package..."
PKG_STAGE="${OUT_DIR}/PC-DSP-Audio-Driver-macos-universal"
rm -rf "${PKG_STAGE}"
mkdir -p "${PKG_STAGE}"
cp -R "${BUNDLE_DIR}" "${PKG_STAGE}/"
cp "${SCRIPT_DIR}/Install-PC-DSP-Audio-Driver.command" "${PKG_STAGE}/"
cp "${SCRIPT_DIR}/Uninstall-PC-DSP-Audio-Driver.command" "${PKG_STAGE}/"
cp "${SCRIPT_DIR}/README.md" "${PKG_STAGE}/README.md"
chmod +x "${PKG_STAGE}/Install-PC-DSP-Audio-Driver.command" "${PKG_STAGE}/Uninstall-PC-DSP-Audio-Driver.command"

(cd "${OUT_DIR}" && zip -qry "PC-DSP-Audio-Driver-macos-universal.zip" "PC-DSP-Audio-Driver-macos-universal")
echo "==> Built & Verified: ${OUT_DIR}/PC-DSP-Audio-Driver-macos-universal.zip"
