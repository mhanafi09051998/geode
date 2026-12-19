#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build -p geode-web --target wasm32-unknown-unknown --profile wasm
rm -rf web/dist
mkdir -p web/dist/pkg
cp -r web/static/. web/dist/
wasm-bindgen --target web --no-typescript --out-dir web/dist/pkg \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm/geode_web.wasm"
echo "web/dist ready"
