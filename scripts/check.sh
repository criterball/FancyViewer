#!/usr/bin/env bash
# Local quality gate: format, lint, tests. Needs Rust (rustup) and, for the ExifTool tests,
# scripts/fetch_exiftool.sh run once.
set -euo pipefail
cd "$(dirname "$0")/.."
echo "== fmt";    cargo fmt --all -- --check
echo "== clippy"; cargo clippy --workspace --all-targets -- -D warnings
echo "== test";   cargo test --workspace -q
echo "ALL CHECKS PASSED"
