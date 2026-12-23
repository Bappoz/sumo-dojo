#!/bin/sh
# Builds the page into web/dist (or the folder given as the first argument).
set -e
cd "$(dirname "$0")/.."
out=${1:-web/dist}
cargo build --release --lib --target wasm32-unknown-unknown
mkdir -p "$out"
cp web/site/* "$out/"
cp target/wasm32-unknown-unknown/release/dojo.wasm "$out/"
