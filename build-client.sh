#!/bin/sh
# Собирает клиент в web/game.wasm. Нужен Rust с целью wasm32-unknown-unknown (rustup target add wasm32-unknown-unknown).
set -e
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT/client"
# без этого в файл попадают полные пути сборки вместе с именем пользователя
RUSTFLAGS="--remap-path-prefix=$ROOT=." cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/osobnyak_client.wasm ../web/game.wasm
ls -l ../web/game.wasm
