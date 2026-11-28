#!/usr/bin/env bash
# Run entirely against local binaries and ephemeral in-memory player wallets.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --workspace --lib --locked
python3 -m unittest discover -s tests -p 'test_*.py' -v
