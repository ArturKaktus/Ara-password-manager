#!/usr/bin/env bash
# Сборка ara-cli для macOS (работает на Intel и Apple Silicon).
# Нужен установленный Rust: https://rustup.rs
set -euo pipefail
cd "$(dirname "$0")/../rust"
cargo build --release -p ara-cli
echo "Готово: $(pwd)/target/release/ara-cli"
echo "Проверка: ./target/release/ara-cli ports"
