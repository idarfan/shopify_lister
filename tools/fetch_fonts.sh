#!/usr/bin/env bash
# 下載圖片換字（translation-spec P6b）用的繁中字型到 assets/fonts/（不進版控，打包時內建）。
# 來源：Noto CJK 官方 repo（notofonts/noto-cjk），授權 SIL OFL 1.1。下載後比對 sha256，不符就中止。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIR="$ROOT/assets/fonts"
BASE="https://github.com/notofonts/noto-cjk/raw/main"
mkdir -p "$DIR"

fetch() {
  local path="$1" sha="$2" out="$DIR/$(basename "$1")"
  if [[ ! -s "$out" ]]; then
    curl -sSfL -o "$out.part" "$BASE/$path"
    mv "$out.part" "$out"
  fi
  if [[ -n "$sha" ]]; then
    echo "$sha  $out" | sha256sum -c --quiet || { echo "sha256 不符：$out" >&2; exit 1; }
  fi
  sha256sum "$out"
}

# sha256 為 2026-12-06 首次下載時記錄
fetch Sans/SubsetOTF/TC/NotoSansTC-Regular.otf 5bab0cb3c1cf89dde07c4a95a4054b195afbcfe784d69d75c340780712237537
fetch Sans/SubsetOTF/TC/NotoSansTC-Bold.otf 55420b259eb119bf5f2a0aadba10cf9d736c12d64ab93e78546d69ef5f43558b
fetch Serif/SubsetOTF/TC/NotoSerifTC-Regular.otf 63515eb0622d589a2f4062e8757c598b3da3bffd053f69abd181c210158ef10c
fetch Serif/SubsetOTF/TC/NotoSerifTC-Bold.otf 3ca2b3294ec84b795d0a45695e78e3612a44dce50f9fc776cd40206340a5768d
# 細體：2026-12-13 加入（x-post 裁示 56，原圖細字用細體畫）
fetch Sans/SubsetOTF/TC/NotoSansTC-Light.otf 961c9a8945fc18b924795f42d17a24d50abcaad8f8724aafdc94cf255b001ed1
fetch Sans/LICENSE 6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2
