#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build
echo
echo "Dev build ready: target/debug/cut"
