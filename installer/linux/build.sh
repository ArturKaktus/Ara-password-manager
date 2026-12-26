#!/usr/bin/env bash
# Сборка Linux-инсталлятора «Менеджера паролей Ara» (Flatpak).
#
# Шаги:
#   1. Версия - из файла VERSION в корне репозитория (единый источник).
#   2. Публикация UI self-contained для linux-x64 (dotnet publish).
#   3. flatpak-builder собирает пакет из манифеста
#      com.arturkaktus.AraPM.yml в dist\.
#
# Запускать на Linux (нужны flatpak, flatpak-builder, dotnet, cargo).
#
#   ./installer/linux/build.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(tr -d '[:space:]' < "$ROOT/VERSION")"
UI="$ROOT/ui/AraPM.Desktop"
PUBLISH="$UI/bin/publish-linux-x64"
DIST="$ROOT/dist"

echo "=== Linux flatpak build ==="
echo "Version: $VERSION"

command -v flatpak-builder >/dev/null || { echo "flatpak-builder not installed"; exit 1; }
command -v dotnet >/dev/null || { echo "dotnet not installed"; exit 1; }

# --- 1. Публикация UI (self-contained linux-x64) ---
echo "--- Publishing UI (self-contained linux-x64) ---"
dotnet publish "$UI/AraPM.Desktop.csproj" -c Release -r linux-x64 \
    --self-contained true -o "$PUBLISH"
[ -d "$PUBLISH" ] || { echo "dotnet publish failed"; exit 1; }

# --- 2. Сборка flatpak-пакета ---
echo "--- Building flatpak bundle ---"
mkdir -p "$DIST"
flatpak-builder --force-clean --repo="$DIST/repo" "$ROOT/build/flatpak" \
    "$ROOT/installer/linux/com.arturkaktus.AraPM.yml"

# --- 3. Экспорт в однофайловый bundle ---
flatpak build-bundle "$DIST/repo" "$DIST/AraPM-$VERSION-linux.x86_64.flatpak" \
    com.arturkaktus.AraPM "$VERSION"

echo "=== Done ==="
echo "Installer: $DIST/AraPM-$VERSION-linux.x86_64.flatpak"
echo "Установка: flatpak install $DIST/AraPM-$VERSION-linux.x86_64.flatpak"