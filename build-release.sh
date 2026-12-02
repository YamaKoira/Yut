#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
echo
echo "Release build ready: target/release/yut"
