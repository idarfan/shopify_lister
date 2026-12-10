#!/usr/bin/env bash
# 建置 Windows 11 安裝程式：交叉編譯 Windows exe（x86_64-pc-windows-gnu）→ strip → makensis。
# 需要：rustup target x86_64-pc-windows-gnu、mingw-w64、nsis（皆在 WSL 端）。
# 產出：dist/ShopifyLister-Setup-<版本>.exe
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET=x86_64-pc-windows-gnu
VERSION="$(awk -F'"' '/^version *=/{print $2; exit}' "$ROOT/Cargo.toml")"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Cargo.toml 版本格式不符：$VERSION" >&2; exit 1; }

cd "$ROOT"
# P6b 換字字型：沒有就先下載（tools/fetch_fonts.sh 會驗 sha256）
[[ -f assets/fonts/NotoSerifTC-Bold.otf ]] || tools/fetch_fonts.sh
command cargo build --release --target "$TARGET"

mkdir -p dist
EXE="dist/shopify_lister.exe"
x86_64-w64-mingw32-strip -o "$EXE" "target/$TARGET/release/shopify_lister.exe"

OUT="dist/ShopifyLister-Setup-$VERSION.exe"
makensis -V2 -DVERSION="$VERSION" -DFONTS_DIR="$ROOT/assets/fonts" -DEXE_PATH="$ROOT/$EXE" -DOUT_FILE="$ROOT/$OUT" installer/shopify_lister.nsi
ls -la "$OUT"
sha256sum "$OUT"
