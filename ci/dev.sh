#!/usr/bin/env bash
set -euo pipefail

# Unified Rust workspace development and verification commands.
# Honors CARGO_BUILD_JOBS (e.g. CARGO_BUILD_JOBS=2 on 8 GiB sandboxes like Instabox).

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export PATH="$HOME/.local/bin:$PATH"

cmd="${1:-check}"

case "$cmd" in
  fmt)
    cargo fmt --all -- --check
    ;;
  fmt-fix)
    cargo fmt --all
    ;;
  ui-build)
    trunk build --config ui/Trunk.toml
    ;;
  ui-build-release)
    trunk build --release --config ui/Trunk.toml
    ;;
  ui-clippy)
    cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings
    ;;
  clippy)
    cargo clippy --workspace --exclude ideal-goggles-ui --all-targets -- -D warnings
    cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings
    ;;
  test)
    cargo test --workspace --exclude ideal-goggles-ui
    ;;
  desktop-check)
    test -d ui/dist || trunk build --config ui/Trunk.toml
    cargo check -p ideal-goggles-desktop
    ;;
  check)
    "$0" fmt
    "$0" ui-build
    "$0" clippy
    "$0" test
    "$0" desktop-check
    ;;
  *)
    echo "Usage: $0 {fmt|fmt-fix|ui-build|ui-build-release|ui-clippy|clippy|test|desktop-check|check}" >&2
    exit 2
    ;;
esac
