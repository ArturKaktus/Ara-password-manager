#!/usr/bin/env bash
# Сборка ara-cli для macOS (работает на Intel и Apple Silicon).
# Версия берётся из файла VERSION в корне репозитория (единственный источник).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(tr -d '[:space:]' < "$ROOT/VERSION")"
# Синхронизируем версию в rust/Cargo.toml (cargo не умеет читать её из файла).
sed -i '' "s/^version = \".*\"/version = \"$VERSION\"/" "$ROOT/rust/Cargo.toml"
cd "$ROOT/rust"
cargo build --release -p ara-cli
echo "Готово: $(pwd)/target/release/ara-cli (версия $VERSION)"
