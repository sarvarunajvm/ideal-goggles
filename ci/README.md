# Rust Workspace CI & Development Commands

Legacy Node/Python workflows remain untouched during migration. New Rust checks live in `.github/workflows/rust-ci.yml` and `ci/dev.sh`.

## Prerequisites

- **Rust:** `rust-version = "1.99.0"` (target `x86_64-unknown-linux-gnu` / host target + `wasm32-unknown-unknown`)
- **Bundler:** `trunk` (`0.22.x`) for building `ui/` into `ui/dist/`
- **Linux (Ubuntu 24.04 / Debian 13 trixie):**
  ```sh
  sudo apt-get install -y --no-install-recommends \
    libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
    librsvg2-dev patchelf libxdo-dev
  ```
- **Instabox `work` (4 vCPU, 8 GiB RAM, 16 GiB `/data`):**
  Keep caches and build output on `/data`:
  ```sh
  export CARGO_HOME=/data/cargo
  export RUSTUP_HOME=/data/rustup
  export CARGO_TARGET_DIR=/data/target-ideal-goggles
  export CARGO_BUILD_JOBS=2
  ```

## Common Commands

```sh
./ci/dev.sh fmt          # cargo fmt --all -- --check
./ci/dev.sh ui-build     # trunk build --config ui/Trunk.toml
./ci/dev.sh clippy       # clippy (-D warnings) for native + wasm32
./ci/dev.sh test         # cargo test across native workspace crates
./ci/dev.sh desktop-check
./ci/dev.sh check        # runs all gates above strictly (no masked failures)
```

To regenerate the original geometric Tauri icon set:

```sh
python3 ci/generate_icons.py
```
