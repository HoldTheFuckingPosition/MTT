#!/usr/bin/env bash
# Build with cargo-build-sbf 4.1.0, platform-tools v1.54 and Anchor CLI 0.32.1.
set -euo pipefail
cd "$(dirname "$0")/.."
deploy="$PWD/target/deploy"
mkdir -p "$deploy" "$deploy/route-v2"
args=(--arch v3 --tools-version v1.54)
build() {
    cargo build-sbf "${args[@]}" --manifest-path "$1" --sbf-out-dir "$2" "${@:3}" -- --locked
}
build programs/mtt-verifier/Cargo.toml "$deploy"
build programs/mtt-verifier/Cargo.toml "$deploy/route-v2" --features route-v2
cp "$deploy/route-v2/mtt_verifier.so" "$deploy/mtt_verifier_v2.so"
build programs/mtt-core/Cargo.toml "$deploy"
build tests/successor/Cargo.toml "$deploy"
for program in mtt_core mtt_verifier; do
    anchor idl build -p "$program" -o "$PWD/idl/$program.json"
done
sha256sum "$deploy"/*.so
