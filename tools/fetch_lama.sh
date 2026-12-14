#!/usr/bin/env bash
# 下載照片大字修補（x-post 裁示 60）用的 LaMa 模型與 ONNX Runtime 到 assets/lama/（不進版控，打包時內建）。
# 來源與授權：
# - 模型：Carve/LaMa-ONNX lama_fp32.onnx（Hugging Face，Apache-2.0；原模型 advimman/lama，Apache-2.0）
# - 執行環境：microsoft/onnxruntime v1.32.0 官方釋出（MIT）
# 下載的壓縮檔與解出、要打包的檔每次執行都比對 sha256，不符就中止。Linux 版 .so 只給開發機跑測試用，不打包。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIR="$ROOT/assets/lama"
ORT_VER=1.32.0
ORT_BASE="https://github.com/microsoft/onnxruntime/releases/download/v$ORT_VER"
mkdir -p "$DIR/linux"
TMP="$(mktemp -d)"
trap 'rm -r "$TMP"' EXIT

check() {
  echo "$2  $1" | sha256sum -c --quiet || { echo "sha256 不符：$1" >&2; exit 1; }
}

# sha256 為 2026-12-14 首次下載時記錄
if [[ ! -s "$DIR/lama_fp32.onnx" ]]; then
  curl -sSfL -o "$TMP/lama_fp32.onnx" https://huggingface.co/Carve/LaMa-ONNX/resolve/main/lama_fp32.onnx
  mv "$TMP/lama_fp32.onnx" "$DIR/lama_fp32.onnx"
fi
check "$DIR/lama_fp32.onnx" 1faef5301d78db7dda502fe59966957ec4b79dd64e16f03ed96913c7a4eb68d6

if [[ ! -s "$DIR/onnxruntime.dll" ]]; then
  curl -sSfL -o "$TMP/win.zip" "$ORT_BASE/onnxruntime-win-x64-$ORT_VER.zip"
  check "$TMP/win.zip" aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127
  unzip -q -j -o "$TMP/win.zip" "onnxruntime-win-x64-$ORT_VER/lib/onnxruntime.dll" \
    "onnxruntime-win-x64-$ORT_VER/LICENSE" "onnxruntime-win-x64-$ORT_VER/ThirdPartyNotices.txt" -d "$DIR"
  mv "$DIR/LICENSE" "$DIR/ONNXRUNTIME-LICENSE.txt"
fi
# 解出的檔每次都比對（P23 r1 審查：已存在的檔不會重下載，打包前要擋下被換掉或損壞的 DLL）
check "$DIR/onnxruntime.dll" 348c3d29d6995eee37e3451825eaddb7ea7400be3afda6ca2286b12bc775f042
check "$DIR/ONNXRUNTIME-LICENSE.txt" c250d6278f0b47a6439fb7592b08b58a55eb9f535aa49a1db63211c3f982b674
check "$DIR/ThirdPartyNotices.txt" bf8073fd6a112ac2a656bb60799652127e881689e51d37ad20df446cd5188b2d

if [[ ! -s "$DIR/linux/libonnxruntime.so" ]]; then
  curl -sSfL -o "$TMP/linux.tgz" "$ORT_BASE/onnxruntime-linux-x64-$ORT_VER.tgz"
  check "$TMP/linux.tgz" bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503
  tar xzf "$TMP/linux.tgz" -C "$TMP"
  cp -L "$TMP/onnxruntime-linux-x64-$ORT_VER/lib/libonnxruntime.so" "$DIR/linux/libonnxruntime.so"
fi
check "$DIR/linux/libonnxruntime.so" 4213d6d8c42ac4754865849cb139d31fc39127db6a326babf90bbc81a6eb52fc

cat > "$DIR/MODEL-LICENSE.txt" <<'EOF'
lama_fp32.onnx — LaMa: Resolution-robust Large Mask Inpainting with Fourier Convolutions
Original model: https://github.com/advimman/lama (Apache License 2.0)
ONNX export: https://huggingface.co/Carve/LaMa-ONNX (Apache License 2.0)
Full license text: https://www.apache.org/licenses/LICENSE-2.0
EOF
echo "assets/lama：模型、DLL、Linux .so、授權檔 sha256 全部相符"
