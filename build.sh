#!/bin/bash
# 배포 파일을 만든다: dist/droidex-x86_64.tar.gz, dist/droidex-windows-x86_64.zip   (필요: podman, curl, unzip)
set -euo pipefail
cd "$(dirname "$0")"

# 버전을 올릴 때는 src/dex.rs의 BUNDLE_VERSION과 src/windows.rs의 BUNDLE도 함께 바꾼다.
VERSION=5.2
SHA256=b5a13b73dd82d39dd2816b68e28c2f1ef8944d116b29b21b7f0ffd4cda174a9d
NAME=scrcpy-linux-x86_64-v$VERSION
WIN_SHA256=f5f70ed1f7fa09577f1b6d79743623bfd52f325c5e4d3c37eec6771d8234e0fa
WIN_NAME=scrcpy-win64-v$VERSION

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [ "$(cat assets/scrcpy/VERSION 2>/dev/null)" != "$VERSION" ]; then
    curl -fL "https://github.com/Genymobile/scrcpy/releases/download/v$VERSION/$NAME.tar.gz" -o "$tmp/scrcpy.tar.gz"
    echo "$SHA256  $tmp/scrcpy.tar.gz" | sha256sum -c -
    tar xzf "$tmp/scrcpy.tar.gz" -C "$tmp"
    mkdir -p assets/scrcpy
    cp "$tmp/$NAME"/{adb,scrcpy,scrcpy-server,scrcpy.png,disconnected.png,LICENSE} assets/scrcpy/
    echo "$VERSION" > assets/scrcpy/VERSION
fi
if [ "$(cat assets/scrcpy-win/VERSION 2>/dev/null)" != "$VERSION" ]; then
    curl -fL "https://github.com/Genymobile/scrcpy/releases/download/v$VERSION/$WIN_NAME.zip" -o "$tmp/scrcpy.zip"
    echo "$WIN_SHA256  $tmp/scrcpy.zip" | sha256sum -c -
    unzip -q "$tmp/scrcpy.zip" -d "$tmp"
    mkdir -p assets/scrcpy-win
    cp "$tmp/$WIN_NAME"/{*.exe,*.dll,scrcpy-server,scrcpy.png,disconnected.png} assets/scrcpy-win/
    echo "$VERSION" > assets/scrcpy-win/VERSION
fi

podman build -t droidex-build -f Containerfile .
podman run --rm --security-opt label=disable -v "$PWD":/src -v droidex-cargo:/root/.cargo/registry \
    droidex-build sh -c 'cargo build --release --locked --target-dir target/dist &&
        cargo build --release --locked --target-dir target/dist --target x86_64-pc-windows-gnu'

out=dist/droidex
mkdir -p "$out/licenses"
cp --remove-destination target/dist/release/droidex README.md "$out/"
cp assets/scrcpy/LICENSE "$out/licenses/scrcpy-LICENSE.txt"
cp assets/fonts/OFL.txt "$out/licenses/Pretendard-OFL.txt"
cp assets/fonts/NotoEmoji-LICENSE.txt "$out/licenses/NotoEmoji-OFL.txt"
cp assets/LGPL-2.1.txt "$out/licenses/FFmpeg-libusb-LGPL-2.1.txt"
tar czf dist/droidex-x86_64.tar.gz --owner=0 --group=0 --numeric-owner -C dist droidex

win=dist/droidex-windows
mkdir -p "$win/licenses"
cp target/dist/x86_64-pc-windows-gnu/release/droidex.exe "$win/"
# 메모장에서 한글이 깨지지 않고 줄이 나뉘게 한다.
{ printf '\xEF\xBB\xBF'; sed 's/$/\r/' README-windows.txt; } > "$win/README.txt"
cp "$out"/licenses/* "$win/licenses/"
rm -f dist/droidex-windows-x86_64.zip
podman run --rm --security-opt label=disable -v "$PWD/dist":/src droidex-build zip -qr droidex-windows-x86_64.zip droidex-windows
ls -lh dist/*.gz dist/*.zip
