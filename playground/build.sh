#!/usr/bin/env bash
# Build the page into playground/dist. Needs: rustup target add wasm32-unknown-unknown
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release --target wasm32-unknown-unknown
rm -rf dist
cp -r web dist
cp target/wasm32-unknown-unknown/release/kazsearch_playground.wasm dist/kazsearch.wasm
cp ../data/tsearch_data/kaz_stems.dict ../data/tsearch_data/kaz_stems.dict.verbs dist/
