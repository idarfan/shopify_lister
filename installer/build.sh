#!/usr/bin/env bash
# 建置 Windows 11 安裝程式：交叉編譯 Windows exe（x86_64-pc-windows-gnu）→ strip → makensis。
# 需要：rustup target x86_64-pc-windows-gnu、mingw-w64、nsis（皆在 WSL 端）。
# v0.9.0 起介面是 Tauri 2（src-tauri + ui/ 前端）：exe 由 src-tauri crate 產出，
# 前端檔案編譯時打包進 exe，不需要另外附。Windows 端需要 WebView2 runtime
# （Windows 11 內建；沒有的話程式開不起來，要先裝 Microsoft Edge WebView2 Runtime）。
# 產出：dist/ShopifyLister-Setup-<版本>.exe
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET=x86_64-pc-windows-gnu
VERSION="$(awk -F'"' '/^version *=/{print $2; exit}' "$ROOT/Cargo.toml")"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Cargo.toml 版本格式不符：$VERSION" >&2; exit 1; }

cd "$ROOT"
# P6b 換字字型：沒有就先下載（tools/fetch_fonts.sh 會驗 sha256）
[[ -f assets/fonts/NotoSansTC-Light.otf ]] || tools/fetch_fonts.sh
# x-post 裁示 60 照片大字修補：LaMa 模型與 ONNX Runtime 每次都驗 sha256（已有檔不重新下載）
tools/fetch_lama.sh
command cargo build --release --target "$TARGET" --manifest-path src-tauri/Cargo.toml

mkdir -p dist
EXE="dist/shopify_lister.exe"
x86_64-w64-mingw32-strip -o "$EXE" "src-tauri/target/$TARGET/release/shopify_lister.exe"

OUT="dist/ShopifyLister-Setup-$VERSION.exe"
makensis -V2 -DVERSION="$VERSION" -DFONTS_DIR="$ROOT/assets/fonts" -DLAMA_DIR="$ROOT/assets/lama" -DEXE_PATH="$ROOT/$EXE" -DOUT_FILE="$ROOT/$OUT" installer/shopify_lister.nsi
ls -la "$OUT"
sha256sum "$OUT"
