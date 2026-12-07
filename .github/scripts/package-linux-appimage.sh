#!/usr/bin/env bash
set -euo pipefail

stage_dir="${1:?Usage: package-linux-appimage.sh <stage_dir> <output_dir> [arch]}"
output_dir="${2:?Usage: package-linux-appimage.sh <stage_dir> <output_dir> [arch]}"
arch="${3:-x86_64}"

appdir="$output_dir/GradientLauncher.AppDir"
out_name="gradient-native-linux-${arch}.AppImage"
out_appimage="$output_dir/$out_name"

rm -rf "$appdir"
mkdir -p \
  "$appdir/usr/bin" \
  "$appdir/usr/share/applications" \
  "$appdir/usr/share/icons/hicolor/256x256/apps"

install -m 0755 "$stage_dir/gradient-linux" "$appdir/usr/bin/gradient-linux"
install -m 0755 "$stage_dir/gradient-core" "$appdir/usr/bin/gradient-core"
install -m 0644 "$stage_dir/com.gradient.launcher.native.desktop" "$appdir/com.gradient.launcher.native.desktop"
install -m 0644 "$stage_dir/com.gradient.launcher.native.desktop" "$appdir/usr/share/applications/com.gradient.launcher.native.desktop"
install -m 0644 "$stage_dir/com.gradient.launcher.native.png" "$appdir/com.gradient.launcher.native.png"
install -m 0644 "$stage_dir/com.gradient.launcher.native.png" "$appdir/usr/share/icons/hicolor/256x256/apps/com.gradient.launcher.native.png"
ln -sf "com.gradient.launcher.native.png" "$appdir/.DirIcon"

cat > "$appdir/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(dirname "$(readlink -f "$0")")"
export GRADIENT_CORE="$HERE/usr/bin/gradient-core"
exec "$HERE/usr/bin/gradient-linux" "$@"
EOF
chmod 0755 "$appdir/AppRun"

tool="$output_dir/appimagetool-${arch}.AppImage"
if [[ ! -x "$tool" ]]; then
  curl -fsSL "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${arch}.AppImage" -o "$tool"
  chmod 0755 "$tool"
fi

ARCH="$arch" APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream "$appdir" "$out_appimage"
chmod 0755 "$out_appimage"
test -s "$out_appimage"

(
  cd "$output_dir"
  sha256sum "$out_name" > "${out_name}.sha256"
)
test -s "${out_appimage}.sha256"
