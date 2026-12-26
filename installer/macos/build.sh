#!/usr/bin/env bash
# Сборка macOS-инсталлятора «Менеджера паролей Ara» (стандартный .pkg).
#
# Шаги:
#   1. Версия - из файла VERSION в корне репозитория (единый источник).
#   2. Сборка моста ядра ara-bridge для macOS (cargo).
#   3. Публикация UI self-contained (dotnet publish, RID osx-arm64/osx-x64).
#   4. Сборка .app-бандла (Info.plist + бинарь + ресурсы + мост).
#   5. pkgbuild -> payload, productbuild -> финальный .pkg в dist\.
#
# Запускать на macOS (нужны Xcode Command Line Tools, dotnet, cargo).
#
#   ./installer/macos/build.sh            # arm64 (Apple Silicon)
#   ./installer/macos/build.sh x86_64    # Intel
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(tr -d '[:space:]' < "$ROOT/VERSION")"
ARCH="${1:-arm64}"
# .NET RID для Intel Mac - osx-x64 (не osx-x86_64, иначе NETSDK1003)
case "$ARCH" in
    x86_64|intel) RID="osx-x64" ;;
    arm64|aarch64) RID="osx-arm64" ;;
    *) RID="osx-$ARCH" ;;
esac
UI="$ROOT/ui/AraPM.Desktop"
APP_NAME="Ara Password Manager"
BUNDLE_ID="com.arturkaktus.arapm"
BUILD="$ROOT/build/macos"
APP="$BUILD/$APP_NAME.app"

echo "=== macOS installer build ==="
echo "Version: $VERSION  Arch: $ARCH"

# --- 1. Мост ядра ---
echo "--- Building ara-bridge (macOS) ---"
cd "$ROOT/rust"
cargo build --release -p ara-bridge
BRIDGE="$ROOT/rust/target/release/ara-bridge"
[ -f "$BRIDGE" ] || { echo "ara-bridge not built"; exit 1; }

# --- 2. Публикация UI ---
echo "--- Publishing UI (self-contained $RID) ---"
cd "$ROOT"
dotnet publish "$UI/AraPM.Desktop.csproj" -c Release -r "$RID" \
    --self-contained true -o "$BUILD/publish"
[ -d "$BUILD/publish" ] || { echo "dotnet publish failed"; exit 1; }

# --- 3. .app-бандл ---
echo "--- Assembling .app bundle ---"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp -R "$BUILD/publish/." "$APP/Contents/MacOS/"
cp "$BRIDGE" "$APP/Contents/MacOS/ara-bridge"
cp "$UI/Assets/ara-transparent.png" "$APP/Contents/Resources/app-icon.png"
cp -R "$UI/Drivers/." "$APP/Contents/Resources/Drivers/" 2>/dev/null || true

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$APP_NAME</string>
    <key>CFBundleDisplayName</key><string>$APP_NAME</string>
    <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleExecutable</key><string>AraPM.Desktop</string>
    <key>CFBundleIconFile</key><string>app-icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# --- 4. Payload (.pkg) ---
echo "--- Building payload (pkgbuild) ---"
pkgbuild --root "$APP" --identifier "$BUNDLE_ID" --version "$VERSION" \
    --install-location /Applications "$BUILD/payload.pkg"

# --- 5. Финальный .pkg ---
echo "--- Building final .pkg (productbuild) ---"
mkdir -p "$ROOT/dist"
# Собственный Distribution.xml с <title>: --synthesize оставляет title пустым,
# и установщик показывает «Добро пожаловать в Установщик <>!».
cat > "$BUILD/Distribution.xml" <<DIST
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="1">
    <title>$APP_NAME</title>
    <options customize="never" require-scripts="false" hostArchitectures="$ARCH"/>
    <choices-clear/>
    <pkg-ref id="$BUNDLE_ID"/>
</installer-gui-script>
DIST
productbuild --distribution "$BUILD/Distribution.xml" --package-path "$BUILD" \
    "$ROOT/dist/AraPM-$VERSION-macos-$ARCH.pkg"

echo "=== Done ==="
echo "Installer: $ROOT/dist/AraPM-$VERSION-macos-$ARCH.pkg"