#!/usr/bin/env bash
set -euo pipefail

app=$1
arch=$2
case "$arch" in
  arm64) platform="Apple Silicon" ;;
  x86_64) platform="Intel" ;;
  *) echo "Unsupported macOS architecture: $arch" >&2; exit 1 ;;
esac

temp=$(mktemp -d)
mount="$temp/mount"
mounted=false
cleanup() {
  if "$mounted"; then
    hdiutil detach "$mount" -quiet || { sleep 2; hdiutil detach "$mount" -force -quiet || return; }
  fi
  rm -rf -- "$temp"
}
trap cleanup EXIT

bundle=$(basename "$app")
image="gradient-native-macos-$arch.dmg"
mkdir -p "$temp/image" "$mount"
ditto "$app" "$temp/image/$bundle"
ln -s /Applications "$temp/image/Applications"
for attempt in 1 2 3 4 5; do
  if hdiutil create -srcfolder "$temp/image" -volname "Gradient Launcher ($platform)" \
    -fs HFS+ -format UDZO -ov "$image"; then
    break
  fi
  if [ "$attempt" -eq 5 ]; then
    echo "hdiutil create failed after 5 attempts" >&2
    exit 1
  fi
  rm -f -- "$image"
  sleep 5
done

hdiutil verify "$image"
hdiutil attach "$image" -readonly -nobrowse -mountpoint "$mount" -quiet
mounted=true
test "$(readlink "$mount/Applications")" = /Applications
test -f "$mount/$bundle/Contents/Info.plist"
test -s "$mount/$bundle/Contents/Resources/InterfaceStrings.json"
test -s "$mount/$bundle/Contents/Resources/Launcher.icns"
codesign --verify --deep --strict --verbose=2 "$mount/$bundle"
lipo "$mount/$bundle/Contents/Frameworks/Sparkle.framework/Versions/Current/Sparkle" -verify_arch "$arch"
for binary in Gradient gradient-core; do
  test "$(lipo -archs "$mount/$bundle/Contents/MacOS/$binary")" = "$arch"
done
hdiutil detach "$mount" -quiet || { sleep 2; hdiutil detach "$mount" -force -quiet; }
mounted=false
