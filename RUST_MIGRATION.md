# Ideal Goggles — Rust-Native Desktop Migration Tracker

> **Single source of truth** for rebuilding **Ideal Goggles** as an offline-only, cross-platform Rust-native desktop application (**Tauri + Rust backend/services + Leptos frontend + SQLite**).

- **Repository:** `https://github.com/sarvarunajvm/ideal-goggles` (`origin`)
- **Baseline commit / tag:** `281d206` (`v1.1.26`)
- **License:** MIT (`Copyright (c) 2023-2024 Ideal Goggles Team`)
- **Last updated:** 2027-01-02
- **Current status:** **M3.1 DONE** — Bounded, cancellable incremental file crawler (`indexing/src/crawler.rs`) with canonical-path dedup, size+mtime fast path, fixed 64 KiB streaming SHA-256 hashing, 16-byte magic-header sniffing for all 8 supported formats, offline-root preservation, corrupted-file quarantine, and atomic SQLite diffing (`D-10`, `F-22`) verified.
- **Next task:** **M3.2** — Filesystem watcher with debounce & cancellation + background indexing state machine.

---

## 1. Session Protocol

At the start of every migration session:
1. Read this file (`RUST_MIGRATION.md`), §3.1 (`work` constraints), §4 (Milestone / Slice Roadmap), **§4.1 (Built-In Improvements Plan)**, and §5 (Feature / Migration Matrix).
2. Identify the first incomplete slice in §4 and collect every `IMP-*` item targeting that slice in §4.1.
3. Execute **only** that slice's deliverable (including its assigned `IMP-*` improvements). Do not redesign unrelated features.
4. Report before editing: current slice, assigned `IMP-*` improvements, expected files, acceptance checks, and migration/compatibility risks.

Before stopping every session:
1. Run the smallest relevant tests plus `cargo fmt --all -- --check` and `cargo clippy` (and `trunk build` when UI changes).
2. Update this file (`RUST_MIGRATION.md`): mark completed slice and `IMP-*` items, record any newly spotted performance/UX/reliability improvements in §4.1, and log changed files, exact test results, failures/blockers, and rollback/cleanup notes.
3. Do **not** delete legacy Node/Python code until the Rust replacement passes its tests (Milestone M6 cleanup).
4. Stop immediately after the slice deliverable and provide the exact prompt for the next session.

---

## 2. Target Architecture & Hard Constraints

- **Shell & UI:** Tauri desktop shell + Leptos frontend (WASM). No Electron, React, or TypeScript runtime in the final application.
- **Backend & Services:** Rust-native crawling, indexing, thumbnail generation, metadata extraction, OCR, search, vector similarity, face detection/recognition, and desktop integration. No Python or FastAPI runtime in the final application.
- **Persistence:** Local SQLite database with typed Rust models, explicit error types, structured logging (`tracing`), bounded concurrency, and versioned SQL migrations.
- **Privacy & Offline-only:** Zero cloud services, telemetry, analytics, subscriptions, or required external APIs. Runtime must never download model weights or dependencies silently from the internet.
- **Cross-platform:** macOS, Windows, and Linux installers + auto-update architecture.
- **Visual Direction:** Original technical-display interface (no official Nothing logos, branding, proprietary fonts, copyrighted assets, or protected artwork):
  - Near-black and warm off-white surfaces; light & dark themes with `prefers-reduced-motion` support
  - Sparse dot-grid textures, monospaced / dot-matrix-inspired open-source or system typography
  - Thin technical borders, red signal accents, sharp or lightly rounded rectangular geometry
  - Minimal shadows, restrained transitions, dense but readable layouts
  - Clear focus, hover, selected, loading, disabled, and error states; full keyboard accessibility; responsive desktop layouts
- **Honesty rule:** No mocks presented as evidence of real search, face recognition, OCR, indexing, or desktop behavior.

### Actual Rust Workspace Layout (created in M1.2)
```text
src-tauri/     # Tauri v2 shell (ideal-goggles-desktop), IPC commands, strict CSP, original icons
ui/            # Leptos 0.8 CSR/WASM frontend (ideal-goggles-ui), Trunk.toml, launch screen
core/          # Core errors, offline invariants, tracing bootstrap (ideal-goggles-core)
domain/        # Shared WASM-compatible typed models & contracts (ideal-goggles-domain)
database/      # SQLite persistence layer & repositories (ideal-goggles-database, M2)
migrations/    # Versioned SQLite migrations & legacy compat (ideal-goggles-migrations, M2)
indexing/      # Incremental crawler, watcher, drive aliases (ideal-goggles-indexing, M3)
search/        # FTS5 text, semantic, and reverse-image search (ideal-goggles-search, M4)
media/         # Decoding, thumbnails, EXIF, perceptual hash, export (ideal-goggles-media, M3)
face/          # Opt-in consent, encrypted face vectors, matching (ideal-goggles-face, M4)
ocr/           # Native offline OCR pipeline (ideal-goggles-ocr, M3)
tests/         # Workspace integration & migration tests (ideal-goggles-tests)
ci/            # dev.sh, original icon generator, Rust CI guide + .github/workflows/rust-ci.yml
```

---

## 3. Environment & Toolchain Baseline (Verified 2026-12-26)

| Component | Status | Verified Value / Path |
|---|---|---|
| Host OS / Resources | Ready | Ubuntu 24.04 (Linux VM), **4 vCPUs**, **15 GiB RAM** (14 GiB avail), **85 GiB free disk** (98G overlay) |
| Rust compiler | Installed | `rustc 1.100.0 (0ef1bc386 2026-11-09)` (workspace MSRV pinned to **`1.99.0`**) |
| Cargo | Installed | `cargo 1.100.0 (3acc79c0c 2026-11-05)` |
| Rust formatting / lint | Installed | `rustfmt 1.11.0-stable`, `clippy 0.1.100` |
| Rust targets | Ready | `x86_64-unknown-linux-gnu`, `wasm32-unknown-unknown` (added M1.2) |
| `trunk` WASM bundler | Installed | `trunk 0.22.3` (`~/.local/bin/trunk`) |
| Linux WebView/GTK libs | Installed (M1.2) | `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`, `libxdo-dev` |
| Node.js / pnpm | Installed | `node v22.23.5`, `pnpm 10.25.0` |
| Python | Installed | `Python 3.12.16` (Pillow `13.0.0`) |
| `pkg-config` | Installed | `1.8.1` |
| `sqlite3` CLI / dev | Installed | `/opt/android-sdk/platform-tools/sqlite3`, `libsqlite3-dev 3.45.1-1ubuntu2.9` |
| `libssl-dev` | Installed | `3.0.13-0ubuntu3.16` |
| **OCR native libs** | **Deferred (M3.8)** | `tesseract` / `leptonica` dev headers not installed (decide ONNX/pure-Rust vs. native bindings) |
| **Legacy envs** | **Missing** | `backend/.venv` and root `node_modules` are absent in this fresh clone |

### 3.1 Remote Sandbox Constraints & Access (Instabox `work` — Free Tier)
*Remote exec verified 2026-12-26 via HTTPS API (`Authorization: Bearer $INSTABOX_API_KEY`; note `X-API-Key` is not swapped by the outbound proxy and returns 401).*

| Constraint | Instabox `work` Value | Migration / Build Implication |
|---|---|---|
| OS / Arch | Debian GNU/Linux 13 (trixie), `x86_64` Firecracker VM (not macOS/ARM) | Verify Debian 13 package names (`libwebkit2gtk-4.1-dev`, etc.); macOS/Windows installers still require GitHub Actions or native hosts. |
| Compute / RAM | **4 vCPU, 8 GiB RAM** (fixed) | Bound Cargo build/link concurrency (`CARGO_BUILD_JOBS=2` for heavy WASM/Tauri/ONNX crates); keep `lto = false` in dev profiles. |
| Disk budget | `/` **16 GiB** (~8.5 GiB free), `/data` **20 GiB** (~16 GiB free) | Keep workspace, `CARGO_HOME`, `RUSTUP_HOME`, and `CARGO_TARGET_DIR` under `/data`; dev profile uses `debug = "line-tables-only"` and `debug = false` for deps; prune `target/` and Docker layers regularly. |
| Tooling | `cargo 1.99.0`, `node 22.23.5`, `pnpm 12.15.0`, `python 3.13.5`, `uv 0.12.23`, `docker 29.8.2`, `chromium 154` | Target **MSRV ≤ 1.99.0** (enforced via `rust-version = "1.99.0"` in root `Cargo.toml`). |
| GUI / Browser E2E | Xfce + Xvnc on `DISPLAY=:1` (or `INSTABOX_HEADLESS=1`); Chromium `--disable-quic` if org secrets proxy is used | Supports headed/headless E2E verification of web UI and Linux Tauri binary when desktop is started. |
| Runtime limits | 30 min idle auto-pause; 120 min initial cap (extends up to 480 min) | Prefer incremental workspace builds and small per-slice verification commands; avoid unbounded downloads or 1M-real-image storage on `/data`. |
| Security guardrails | `happyhome` user with passwordless `sudo` & `docker`; no root `chmod`/`chown`, no `/etc/ssh` edits, never print/commit secret values | Keep all secrets out of repo and logs; never print `INSTABOX_API_KEY`. |

---

## 4. Quality-First Migration Roadmap (6 Milestones / 48 Slices)

> Rebaselined 2026-12-26 from the compressed 20-day schedule: quality gates (no mocks, strict `clippy`/`fmt`, real tests, benchmarks) take precedence over calendar speed. Execute **one verified slice per session**.

### Milestone M1 — Foundation & Design System (7 slices)
| Slice | Deliverable | Status |
|---|---|---|
| M1.1 | Audit existing repo, SQLite/API/IPC/CI baselines, defect register (`D-01`–`D-21`), `RUST_MIGRATION.md` | **Done** |
| M1.2 | Tauri v2 + Leptos 0.8 workspace, lean profiles, MSRV `1.99.0`, `ci/dev.sh`, `rust-ci.yml`, original icons, launch screen | **Done** |
| M1.3 | Visual system & theme tokens (near-black/warm off-white, dot-grid, mono typography, light/dark toggle, reduced motion) | **Done** |
| M1.4 | Accessible core UI primitives (real modal dialog w/ focus trap, keyboard-navigable select, tabs, popover, toast) | **Done** |
| M1.5 | App shell layout, navigation router, status bar, error boundaries, responsive desktop breakpoints | **Done** |
| M1.6 | Structured logging/tracing appender with rotation & sanitized frontend error bridge | **Done** |
| M1.7 | M1 verification gate on Linux (incl. MSRV `1.99.0` check on Instabox `work`) | **Done** |

### Milestone M2 — Data, Config & Legacy Migration (6 slices)
| Slice | Deliverable | Status |
|---|---|---|
| M2.1 | Typed configuration store, folder roots validation (segment-aware), feature toggles, atomic persistence | **Done** |
| M2.2 | Authoritative SQLite schema + versioned Rust migrations (all 19 indexes, FKs on `exif`/`thumbnails`, `tags`, `ocr`, `consent_records`) | **Done** |
| M2.3 | `domain` & `database` repositories for photos, EXIF, embeddings, thumbnails, settings, drive aliases, tags (+ live `rusqlite` migration runner) | **Done** |
| M2.4 | Legacy DB compatibility reader & migration (`TEXT`→`REAL` timestamps, `sha1`→SHA-256 note, dual BLOB formats, rollback backup) | **Done** |
| M2.5 | Legacy `onboarding-storage` & config import compatibility tests | **Done** |
| M2.6 | M2 integration tests with real SQLite fixtures & M2 verification gate | **Done** |

### Milestone M3 — Ingestion, Media & Offline OCR (9 slices)
| Slice | Deliverable | Built-In Improvements | Status |
|---|---|---|---|
| M3.1 | Bounded incremental file crawler (canonical path + size + mtime + SHA-256 diffing, corrupted-file isolation) | `IMP-08` *(partial)* | **Done** |
| M3.2 | Filesystem watcher with debounce & cancellation + background indexing state machine | `IMP-01`, `IMP-09`, `IMP-18` | Pending |
| M3.3 | Drive alias detection & offline/disconnected drive handling | `IMP-08`, `IMP-10` | Pending |
| M3.4 | Cross-platform image decoder abstraction (JPEG/PNG/TIFF/WebP + HEIC/HEIF strategy decision & tests) | `IMP-03`, `IMP-21` | Pending |
| M3.5 | Bounded thumbnail generation pipeline (orientation-first, size-keyed shard cache, cache integrity validator) | `IMP-03`, `IMP-04`, `IMP-19`, `IMP-21` | Pending |
| M3.6 | Perceptual hashing (`phash`) & duplicate candidate calculation | `IMP-03` | Pending |
| M3.7 | EXIF metadata extraction keyed explicitly by `photo_id` (fixing legacy `D-03`) | `IMP-03` | Pending |
| M3.8 | Offline OCR engine decision & crate integration (zero runtime network downloads) | `IMP-19` | Pending |
| M3.9 | OCR indexing pipeline into SQLite FTS5 + M3 real-image benchmarks | `IMP-08` | Pending |

### Milestone M4 — Search & Local AI (10 slices)
| Slice | Deliverable | Built-In Improvements | Status |
|---|---|---|---|
| M4.1 | SQLite FTS5 text search (filenames, folders, EXIF, OCR) + exact `total_matches` & match indicators | `IMP-02`, `IMP-11` | Pending |
| M4.2 | Date, folder, and EXIF metadata filter engine + pagination | `IMP-11` | Pending |
| M4.3 | Text search benchmarks (10K / 100K / 1M synthetic rows, target `≤ 2 s`) | `IMP-02` | Pending |
| M4.4 | Offline CLIP / embedding engine integration (`ort`/ONNX or `candle`, explicit local model pack) | `IMP-19` | Pending |
| M4.5 | Native Rust vector index (replacing broken FAISS; safe serialization, no pickle, atomic rebuild) | `IMP-06` | Pending |
| M4.6 | Natural-language semantic search command + combined date/folder/metadata filtering | `IMP-06` | Pending |
| M4.7 | Reverse image search (upload/drop, crop region support, confidence scores, `≤ 5 s` benchmark) | `IMP-06`, `IMP-12` | Pending |
| M4.8 | Opt-in biometric consent records + AEAD-encrypted face vector storage + OS keyring integration | `IMP-20` | Pending |
| M4.9 | Offline face detection, enrollment, rename-without-reselect, and clustering/grouping (zero test mocks in prod) | `IMP-20` | Pending |
| M4.10 | Face search command enforcing consent & feature-toggle invariants across every mutation/query | `IMP-20` | Pending |

### Milestone M5 — Desktop UI Parity (10 slices)
| Slice | Deliverable | Built-In Improvements | Status |
|---|---|---|---|
| M5.1 | First-run onboarding wizard (folder picker, real indexing progress, honest stats, Escape/focus trap) | `IMP-09` | Pending |
| M5.2 | Virtualized photo grid (`≥ 10,000` loaded items, 60 fps target, lazy thumbnail protocol) | `IMP-04`, `IMP-05` | Pending |
| M5.3 | Search page (text/semantic/image/face `?face=` modes, filters, match indicators, crop dialog) | `IMP-11`, `IMP-12` | Pending |
| M5.4 | Preview drawer & batch selection store | `IMP-14` | Pending |
| M5.5 | Batch export (format-safe JPEG/PNG/WebP/original + resize), tagging, and cancellable job runner | `IMP-14`, `IMP-19` | Pending |
| M5.6 | Full-screen lightbox (keyboard nav, EXIF/OCR/tag overlay, clipboard feedback, viewer action) | `IMP-15` | Pending |
| M5.7 | Recoverable deletion via OS trash (`trash` crate) with transactional DB cleanup & recovery tests | `IMP-14`, `IMP-19` | Pending |
| M5.8 | People management page (consent flow, enroll/rename/delete, grouping, find-photos integration) | `IMP-16` | Pending |
| M5.9 | Statistics & system status views (live indexing phase, DB stats, accurate counts) | `IMP-09`, `IMP-13` | Pending |
| M5.10 | Settings, log viewer (paginated), dependency/model status, explicit dev mode (no fake passcode), reveal/open, updater UI | `IMP-10`, `IMP-13`, `IMP-17`, `IMP-18` | Pending |

### Milestone M6 — Parity, Packaging & Hardening (6 slices)
| Slice | Deliverable | Built-In Improvements | Status |
|---|---|---|---|
| M6.1 | Real end-to-end tests (zero assertionless stubs) covering critical user journeys & keyboard navigation | `IMP-22` | Pending |
| M6.2 | Feature-by-feature migration matrix audit against legacy behavior & zero-network/telemetry verification | `IMP-19`, `IMP-22` | Pending |
| M6.3 | Representative library + 1M-photo synthetic stress test (documenting VM disk/RAM ceiling honestly) | `IMP-22` | Pending |
| M6.4 | Cross-platform installers & CI release pipeline (macOS `.dmg`, Windows `.exe`/MSI, Linux `.AppImage`/`.deb`, consistent owner `sarvarunajvm/ideal-goggles`, signing hooks, opt-in updater) | `IMP-07`, `IMP-18` | Pending |
| M6.5 | Real legacy DB/config upgrade & rollback verification test suite | `IMP-22` | Pending |
| M6.6 | Remove obsolete Node/Python/Electron stacks, update README/setup/architecture/release docs, final release gate | — | Pending |

---

### 4.1 Built-In Improvements Plan (Performance · UX · Reliability · Privacy · Packaging)

> Standing policy: build and verify each assigned `IMP-*` directly inside its target slice — never defer polish, safety, or real measurements to the end. Add newly discovered opportunities here during any slice session.

| ID | Category | Improvement | Target Slice(s) | Verification / Acceptance Signal | Status |
|---|---|---|---|---|---|
| `IMP-01` | Perf | **Coalesced watch events & idle-friendly indexing:** deduplicate rapid create/modify/rename bursts per canonical path with trailing debounce + max-batch cap; pause/resume + graceful shutdown drain | M3.2 | Burst of rapid writes triggers one batched pass; clean stop leaves zero dangling threads/partial DB state | Pending |
| `IMP-02` | Perf | **SQLite read tuning & writer isolation:** benchmark bounded `PRAGMA mmap_size` (64–256 MiB opt-in), `cache_size`, prepared-statement reuse, and read-only reader connections unblocked by indexing writes (`Tantivy` fallback only if FTS5 misses `≤ 2 s`) | M4.1, M4.3 | Measured p50/p95 query latency across 10K / 100K / 1M rows | Pending |
| `IMP-03` | Perf | **Single-decode media fan-out:** decode each new/modified image once (EXIF-transposed) to feed thumbnail generation, `phash`, and dimensions/metadata instead of re-decoding 3× | M3.4–M3.7 | Pipeline test confirms 1 decode pass per photo across thumb + hash | Pending |
| `IMP-04` | Perf | **Custom thumbnail protocol & scroll cancellation:** serve size-keyed sharded WebP thumbs via Tauri protocol (`ig-thumb://`), `decoding="async"`, immutable versioned cache keys, and abort off-screen requests during fast scroll | M3.5, M5.2 | No full-res decoding on grid scroll; stale scroll requests cancelled | Pending |
| `IMP-05` | Perf / UX | **Windowed virtual grid & scroll restoration:** fixed-row geometry with `ResizeObserver` column count, `< 200` live DOM tiles for 10K–1M photos, `60 fps` target, and scroll-position restore on route/lightbox return | M5.2 | Stress test with `≥ 10,000` items verifies DOM cap + frame timing | Pending |
| `IMP-06` | Perf | **Quantized / mmap-friendly vector index:** evaluate `f16` or `int8` quantization to cut 1M × 512-dim RAM from ~2 GiB `f32` to ~512 MiB–1 GiB with atomic rebuild and combined SQL metadata filtering | M4.5–M4.7 | Measured RAM, recall check vs `f32`, and `≤ 5 s` search target | Pending |
| `IMP-07` | Perf / Pkg | **Dedicated `[profile.wasm-release]` & favicon fix:** add `inherits = "release", strip = false` to eliminate the M1.7 `wasm-bindgen` `target_features` strip warning; add `ui/favicon.ico` (fixes harmless preview 404); track installer size | M6.4 | Zero `wasm-bindgen` strip warnings on release WASM build; 200 on favicon | Pending |
| `IMP-08` | Perf / Obs | **Real throughput metrics:** record `fast_path_skipped` vs `rehashed`, `files/s`, `MiB/s`, and peak RSS in crawl/indexing stats instead of hardcoded estimates | M3.1 *(partial)*, M3.3, M3.9 | M3.1 records `unchanged_files` & `duration_ms`; M3.9 adds throughput/RSS benchmark | In progress |
| `IMP-09` | UX | **Honest progress, rolling ETA & pause/resume/cancel:** replace legacy hardcoded `/ 30` ETA (`F-11`) with phase breakdown (`Discovering → Hashing → Thumbnails → EXIF → OCR`), rolling throughput ETA, and resumable state | M3.2, M5.1, M5.9 | Live phase transitions + accurate ETA calculation + cancel/resume tests | Pending |
| `IMP-10` | UX | **Offline-drive clarity & one-click relink:** badge disconnected volumes with last-seen date and photo count (never silently dropping photos) and offer a relink folder/mount action | M3.3, M5.10 | Disconnected drive stays visible; relinking updates mount cleanly | Pending |
| `IMP-11` | UX / A11y | **Instant search UX:** `/` or `Ctrl/Cmd+K` search focus, debounced query, removable filter chips (date, folder, camera/lens/ISO, has-OCR, duplicate, face), highlighted match source + exact global `total_matches`, and helpful zero-result actions | M4.1–M4.2, M5.3 | Keyboard focus + exact `total_matches` + filter-chip clear tests | Pending |
| `IMP-12` | UX | **Reverse image search drop & crop UX:** drag/drop + clipboard paste zone, interactive crop box, preview thumbnail, normalized confidence breakdown, and explicit upload-size limit error | M4.7, M5.3 | Crop region changes search query embedding; oversized input rejected clearly | Pending |
| `IMP-13` | UX | **Responsive layout polish (`1020×600` fix):** resolve the M1.7 `metrics` grid `4+1` wrap and verify zero horizontal overflow on compact laptop viewports | M5.9, M5.10 | Visual screenshot verification at `1020×600` and wide desktop | Pending |
| `IMP-14` | UX / Rel | **Recoverable actions & clear feedback:** trash confirmation with item count & total size, user-friendly toast errors (no raw stack traces), live batch-tag preview, and real cancellation | M5.4–M5.7 | Cancel halts active batch work; trash recovery verified on test files | Pending |
| `IMP-15` | UX / A11y | **Zero-friction lightbox:** preload `prev`/`next` images, zoom/pan/fit toggle, `?` shortcut overlay, copy-path / copy-EXIF feedback, reveal/open actions, and `Escape` restoring focus to the exact grid tile | M5.6 | Full keyboard navigation + focus-return E2E assertion | Pending |
| `IMP-16` | UX / Priv | **Clear People consent & rename ergonomics:** plain-language opt-in dialog (no pre-checked boxes), inline rename without re-selecting photos (`F-14`), merge/split grouping, and quarantine banner for legacy plaintext vectors | M5.8 | Rename works with 0 selected photos; consent gate blocks unconsented ops | Pending |
| `IMP-17` | UX / Sec | **Power-user Settings, Logs & Offline Model Packs:** paginated/filterable log viewer (copy sanitized bundle, open log folder, zero env/secret leaks), SHA-256 local model-pack verifier, and explicit `DEV MODE` without fake passcode `'1996'` (`D-18`) | M5.10 | Log pagination + model checksum check + no secret leakage | Pending |
| `IMP-18` | Rel | **Single-instance guard, quarantine recovery & DB maintenance:** `tauri-plugin-single-instance` against DB contention, corrupted-file quarantine viewer with "Retry failed", and manual `VACUUM` / `integrity_check` / backup-export actions | M3.2, M5.10, M6.4 | Second launch blocked cleanly; retry re-processes recovered file | Pending |
| `IMP-19` | Sec / Priv | **Strict path safety & zero-network runtime enforcement:** segment-aware root containment + symlink-escape checks on thumbnail serving, exports, and trash ops; zero outbound HTTP in default offline mode (updater strictly opt-in) | M3.5, M4.4, M5.7, M6.2 | Traversal/symlink escape tests pass; network audit confirms offline default | Pending |
| `IMP-20` | Sec / Priv | **Memory-safe encrypted biometric lifecycle:** AEAD envelope (`aes-gcm`/`chacha20poly1305`) + `zeroize` key buffers + OS keyring + centralized consent-revocation enforcement across every face query/mutation | M4.8–M4.10 | Ciphertext-at-rest check + revocation blocks all face operations | Pending |
| `IMP-21` | Rel / Sec | **Decoder allocation limits & crash isolation:** cap max image dimensions / pixel allocations (prevent decompression-bomb OOMs) and isolate malformed PNG/TIFF/WebP/HEIC inputs into quarantine | M3.4, M3.5 | Oversized/corrupt fixture fails gracefully with zero worker panic | Pending |
| `IMP-22` | QA | **Automated CI perf, a11y & migration regression guards:** non-flaky keyboard/focus-trap E2E tests, contrast/reduced-motion verification, search latency regression checks, and legacy upgrade/rollback suite | M6.1–M6.5 | All guards run in CI without `|| true` masking | Pending |

---

## 5. Feature / Migration Matrix

Legend for **Legacy Status**:
- **Working** = present & wired end-to-end in legacy repo (may still carry defects noted in §12).
- **Partial** = implemented partially or missing key sub-features.
- **Broken** = implemented with verified defect(s) preventing intended behavior.
- **Unmounted / Dead** = code exists (often unit-tested) but is never mounted/imported at runtime.
- **Removed** = previously planned/documented, removed from active runtime.
- **Missing** = required by rewrite prompt, not implemented in legacy repo.
- **Spec-Only** = documented in `specs/` (`002`–`004`), unimplemented.

| ID | Feature / Capability | Legacy Status | Legacy Location(s) | Target Rust Crate(s) | Target Day | Migration Status | Notes / Risks |
|---|---|---|---|---|---:|---|---|
| F-01 | Privacy-first local-only processing | Partial | `backend/src/core/config.py`, `embedding_worker.py`, `face_worker.py`, `dependencies.py` | `core`, `face`, `search`, `src-tauri` | 2–20 | Pending | CLIP/InsightFace download weights on first load; `POST /dependencies/install` invokes PyPI/GitHub pip; `electron-updater` polls GitHub 5s after launch. |
| F-02 | Natural-language / semantic photo search | Partial / Broken | `backend/src/api/search.py:531`, `workers/embedding_worker.py`, `services/vector_search.py`, `pages/SearchPage.tsx` | `search`, `app` | 11, 14 | Pending | Broken `VectorSearchService` import forces brute-force scan; PyTorch CLIP `"ViT-B/32"` ignores ONNX `CLIP_MODEL_PATH`; filters (`from`/`to`/`folder`) ignored on semantic search; `top_k` client max 1000 vs. backend max 200. |
| F-03 | Text search (filenames, folders, metadata) | Partial | `backend/src/api/search.py`, `services/text_search.py`, `pages/SearchPage.tsx` | `search`, `database`, `app` | 10, 14 | Pending | Uses SQL `LIKE '%q%'`, not FTS5 despite docstrings; `total_matches` returns page length instead of global total; match badges only cover `filename`/`folder`; `text_search.py` unused. |
| F-04 | OCR text extraction & search | Removed | `backend/src/api/dependencies.py:365`, `core/utils.py:72`, `SettingsPage.tsx` | `ocr`, `indexing`, `search`, `app` | 9, 10 | Pending | Tesseract removed from backend (`text_recognition: False`); `ocr` FTS5 table missing; `ocr_enabled`/`ocr_languages` silently dropped. Must rebuild offline OCR cleanly. |
| F-05 | Reverse image search (upload/drop/crop) | Partial | `backend/src/api/search.py` (`POST /search/image`), `pages/SearchPage.tsx` | `search`, `media`, `app` | 12, 14 | Pending | Upload has no size limit; ignores date/folder filters; **cropping** & confidence breakdown absent in legacy UI; falls back to brute-force. |
| F-06 | Face enrollment, grouping & face search | Partial / Broken | `backend/src/api/people.py`, `workers/face_worker.py`, `pages/PeoplePage.tsx` | `face`, `database`, `app` | 13, 16 | Pending | **CRITICAL mock leak** (`face_worker.py:79-102`). **No encryption** (`cryptography`/`keyring` unused). **No explicit consent record** beyond `face_search_enabled`. `PUT /people/{id}` skips toggle check. `PeoplePage` `/?face=<id>` unhandled by `SearchPage`. Grouping/clustering helper unused. |
| F-07 | EXIF metadata extraction | Broken | `backend/src/workers/exif_extractor.py`, `models/exif.py` | `media`, `database` | 9 | Pending | `as_completed()` zipped with input `photos` mismatches EXIF rows to wrong `photo_id`s; HEIC opener not registered; no FK on `exif`. |
| F-08 | Thumbnail generation & caching | Broken | `backend/src/workers/thumbnail_worker.py`, `models/thumbnail.py`, `api/indexing.py:368` | `media`, `database`, `app` | 8 | Pending | Aspect ratio computed before `exif_transpose`; cache hit fabricates `(512,512)`/`now()`; multi-size writes same path; `/index/thumbnails/validate` crashes on `settings.THUMBNAIL_DIR` typo; shard path uses reversed digits (`[-2:]/[-4:-2]`). |
| F-09 | Date and metadata filtering | Partial | `backend/src/api/search.py`, `pages/SearchPage.tsx`, dead `SearchFilters.tsx` | `search`, `app` | 10, 14 | Pending | `from`/`to`/`folder` only work on `GET /search`, ignored on semantic/image search; camera/lens/ISO/aperture/shutter/GPS filters absent from UI (detailed in `specs/003`). |
| F-10 | Virtualized photo grid (60 fps, 10k+ items) | Missing | `package.json` (`@tanstack/react-virtual` unused), `pages/SearchPage.tsx` | `app` | 8, 14 | Pending | `@tanstack/react-virtual` has **0 imports** in `frontend/src/`. Current `ResultsGrid` renders plain DOM items. |
| F-11 | First-run onboarding wizard | Working (bugs) | `components/OnboardingWizard/*`, `stores/onboardingStore.ts` | `app`, `core` | 6 | Pending | `IndexingStep` bypasses `apiClient` (`axios` to `localhost:5555`), ETA divides by hardcoded `30`, 409 leaves retry stuck; `CompleteStep` shows fake `tags = total_photos * 3` and wrong `faces_detected` key; missing dialog ARIA/Escape/focus trap. |
| F-12 | Library folder configuration | Partial / Buggy | `api/config.py`, `pages/SettingsPage.tsx` | `core`, `database`, `app` | 4, 6, 17 | Pending | `POST /config/roots` `LIKE path \|\| '%'` has prefix-collision delete bug; `DELETE /config/roots/{i}` doesn't prune photos; auto-save debounce races on load/unmount; `"Save Configuration"` text references nonexistent button. |
| F-13 | Duplicate / similar-image detection | Partial / Spec-Only | `models/photo.py` (`phash`), `services/vector_search.py`, `specs/002` | `media`, `search`, `app` | 8, 12, 14 | Pending | `imagehash` not in `pyproject.toml`; `phash` calculation silently returns `None`; two-stage duplicate grouping is spec-only (`002`). |
| F-14 | People management | Working (bugs) | `api/people.py`, `pages/PeoplePage.tsx` | `face`, `app` | 13, 16 | Pending | Rename requires selecting photos (resets selection to `[]`); displays raw `originalError`; missing keyboard accessibility on cards/tiles; dead `github.com/ideal-goggles` doc link. |
| F-15 | Statistics & system status | Working (bugs) | `api/indexing.py` (`/stats`, `/status`), `api/health.py`, `pages/StatsPage.tsx`, `components/StatusBar.tsx` | `core`, `database`, `app` | 16 | Pending | `apiClient.IndexStats` drifts from backend (`faces_detected` vs `total_faces`); `/settings` `<a>` breaks in `file://` hash router; `StatusBar` badge not keyboard-focusable; `health.py` leaks `PATH`/`PYTHONPATH`/`HOME`. |
| F-16 | Batch export, tagging, and deletion | Unmounted / Broken | `api/batch_operations.py`, `workers/batch_worker.py`, dead `components/BatchActions/*`, `stores/batchSelectionStore.ts` | `media`, `database`, `src-tauri`, `app` | 14, 17 | Pending | Router **not included** in `main.py`; UI calls `/api/batch/*` via hardcoded `localhost:5555`; `photos.tags` column missing; export passes `"JPG"` instead of `"JPEG"`; `SelectValue` returns `null`; delete leaves orphan `exif`/`thumbnails`; cancel doesn't stop running task. |
| F-17 | Photo preview drawer & full-screen lightbox | Partial / Dead | `components/Lightbox/*`, dead `components/PreviewDrawer.tsx`, `stores/lightboxStore.ts` | `app`, `src-tauri` | 14, 15 | Pending | `PreviewDrawer` unused (hardcoded light colors); Lightbox `Open Original` uses `/api/photos/...` (broken in `file://`), missing `role="dialog"`/focus trap/clipboard feedback; wrong `<MapPin />` icon for dimensions. |
| F-18 | Keyboard navigation & accessibility | Partial | `Lightbox.tsx`, `Navigation.tsx`, `SearchPage.tsx`, `ui/dialog.tsx`, `ui/select.tsx` | `app` | 3, 14, 15 | Pending | DIY `dialog.tsx` & `select.tsx` bypass Radix (no focus trap, ARIA roles, or keyboard nav); clickable `<div>`/`<Card>` elements lack roles/handlers; missing `aria-label`s and focus-visible states. |
| F-19 | Reveal-in-explorer & open-in-default-viewer | Partial | `electron/main.ts` (`reveal-in-folder`, `open-external`), `services/osIntegration.ts` | `src-tauri` | 17 | Pending | `revealInFolder` wired; `openExternal` (actually `shell.openPath`) unused in UI; `showFileProperties` throws unimplemented; fallback assumes `/` separator; `innerHTML` notification helper. |
| F-20 | Recoverable deletion (system trash) | Unmounted | `workers/batch_worker.py` (`send2trash`), no Electron IPC | `src-tauri`, `media`, `database` | 15, 17 | Pending | Unreachable in UI because `batch_operations` router is unmounted and no Electron trash IPC exists. Must preserve DB rollback/recoverability. |
| F-21 | Settings, logs, dependencies & developer mode | Partial / Buggy | `pages/SettingsPage.tsx`, `LogsPage.tsx`, `DependenciesPage.tsx`, `components/LogViewer.tsx`, `Navigation.tsx`, `stores/developerModeStore.ts` | `core`, `app`, `src-tauri` | 4, 17 | Pending | Dev mode uses hardcoded passcode `'1996'` & timer reset bug; `LogViewer` bypasses `apiClient` and lacks pagination; `logger.ts` posts to `/api/logs` (broken in `file://`); `Logs` allows log injection; `DependenciesPage` uses fake `setInterval` progress (leaks on error) and silent fallback. |
| F-22 | Background indexing & folder monitoring | Partial / Broken | `workers/crawler.py` (`watchdog`), `services/drive_manager.py`, `core/event_queue.py`, `api/indexing.py` | `indexing`, `core` | 7 | Pending | `crawler.py` never diffs against DB (`status` always `"new"`/`"modified"`); `get_statistics()` throws `AttributeError`; `drive_manager.py` has `UnboundLocalError` and missing `db.commit()`; `event_queue.py` unused (`enable_persistence` unimplemented); `photos.indexed_at` stores TEXT breaking incremental re-index. |
| F-23 | Auto-update support | Partial | `electron/updater.ts`, root `package.json` `build.publish` | `src-tauri`, `app` | 17, 19 | Pending | Disabled in dev; channel `'stable'`/`'beta'` is in-memory only; no Settings UI; manual check dialog bug; wrong GitHub owner (`ideal-goggles`); unsigned updates (`verifyUpdateCodeSignature: false`). Must keep opt-in/offline-safe. |
| F-24 | Cross-platform installers & signing hooks | Partial | root `package.json` (`build`), `build-resources/*`, `.github/workflows/release.yml`, `scripts/verify-signatures.sh` | `src-tauri`, `ci` | 19 | Pending | `release.yml` omits Linux job despite docs; no signing/notarization configured; `create-release` expects `.blockmap`/`latest*.yml` not uploaded; `verify-signatures.sh` stale. |
| F-25 | 1M-photo scalability & perf targets | Missing | `services/faiss_manager.py` (unused), `tests/performance/test_search_performance.py` | `database`, `indexing`, `search`, `app` | 10, 12, 20 | Pending | Text perf test uses `time.sleep` mocks; vector perf max 10k; `faiss_manager.py` unused & path mismatches `vector_search.py`; no 100k/1M test exists. |
| F-26 | Smart collections, auto-tagging, events (`002`) | Spec-Only | `specs/002-smart-collections-with/` | Post-v1 backlog | — | Deferred | 0/72 tasks checked; deps missing (`scikit-learn`, `imagehash`, `@tanstack/react-query`). Out of scope for v1 parity unless requested (except duplicate detection F-13 & basic batch tagging F-16). |
| F-27 | Multi-modal, color search, saved searches (`003`) | Spec-Only | `specs/003-advanced-multi-modal/` | Post-v1 backlog | — | Deferred | `spec.md` only; no plan/tasks/contracts. |
| F-28 | AI photo enhancement / editing (`004`) | Spec-Only | `specs/004-ai-powered-photo/` | Post-v1 backlog | — | Deferred | `spec.md` only; no plan/tasks/contracts. |

---

## 6. SQLite Schema, Storage Paths & Data Compatibility Baseline

### 6.1 Database File & Pragmas (`backend/src/db/connection.py`)
- Default DB path: `<DATA_DIR>/photos.db` (`<backend>/data/photos.db` in dev; `<userData>/data/photos.db` in Electron prod).
- Pragmas: `foreign_keys = ON`, `journal_mode = WAL`, `synchronous = NORMAL`, `cache_size = -2000` (2 MB), `temp_store = MEMORY`.
- Dual migration path exists: Alembic (`backend/alembic/versions/20251213_214438_a1b2c3d4e5f6_initial_schema.py`) and raw SQL (`backend/src/db/migrations/001_initial_schema.sql` + embedded `INITIAL_SCHEMA` copy in `connection.py`).

### 6.2 Tables (8 total)
| Table | Columns (exact SQL types / constraints) | Migration / Code Divergence |
|---|---|---|
| `photos` | `id INTEGER PRIMARY KEY`, `path TEXT UNIQUE NOT NULL`, `folder TEXT NOT NULL`, `filename TEXT NOT NULL`, `ext TEXT NOT NULL`, `size INTEGER NOT NULL`, `created_ts REAL NOT NULL`, `modified_ts REAL NOT NULL`, `sha1 TEXT NOT NULL`, `phash TEXT`, `indexed_at REAL`, `index_version INTEGER DEFAULT 1` | **`sha1` actually stores 64-char SHA-256 hex.** `indexed_at` receives ISO `TEXT` from `api/indexing.py:996` (breaks REAL comparison). No `tags` column (expected by `batch_worker.py`). |
| `exif` | `file_id INTEGER PRIMARY KEY`, `shot_dt TEXT`, `camera_make TEXT`, `camera_model TEXT`, `lens TEXT`, `iso INTEGER`, `aperture REAL`, `shutter_speed TEXT`, `focal_length REAL`, `gps_lat REAL`, `gps_lon REAL`, `orientation INTEGER` | **No FK** to `photos(id)` — deleting photos orphans rows unless manually deleted. |
| `embeddings` | `file_id INTEGER PRIMARY KEY`, `clip_vector BLOB NOT NULL`, `embedding_model TEXT NOT NULL`, `processed_at REAL NOT NULL`, `FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE` | **Blob format:** raw little-endian/native `float32` bytes, **no header**, strictly 512 dims (2048 B) in `_numpy_to_blob`/`_blob_to_numpy` (though `validate()` allows 512/768/1024). Model string mismatch: `"clip-vit-b-32"` (`models/embedding.py`) vs `"ViT-B/32"` (`embedding_worker.py`). |
| `people` | `id INTEGER PRIMARY KEY`, `name TEXT UNIQUE NOT NULL`, `face_vector BLOB NOT NULL`, `sample_count INTEGER NOT NULL`, `created_at REAL NOT NULL`, `updated_at REAL NOT NULL`, `active BOOLEAN DEFAULT TRUE` | **Blob format differs from `embeddings`:** 4-byte `<I` uint32 dim header + `float32[]`. Plaintext (no encryption). `updated_at` written as TEXT `datetime('now')` by `api/people.py`. |
| `faces` | `id INTEGER PRIMARY KEY`, `file_id INTEGER NOT NULL`, `person_id INTEGER`, `box_xyxy TEXT NOT NULL`, `face_vector BLOB NOT NULL`, `confidence REAL NOT NULL`, `verified BOOLEAN DEFAULT FALSE`, `FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE`, `FOREIGN KEY (person_id) REFERENCES people(id) ON DELETE SET NULL` | Same `<I` header + `float32[]` blob format as `people`. `box_xyxy` is JSON array string `[x1, y1, x2, y2]`. Plaintext (no encryption). |
| `thumbnails` | `file_id INTEGER PRIMARY KEY`, `thumb_path TEXT NOT NULL`, `width INTEGER NOT NULL`, `height INTEGER NOT NULL`, `format TEXT NOT NULL`, `generated_at REAL NOT NULL` | **No FK** to `photos(id)`. Actual path sharding in `models/thumbnail.py`: `str(file_id)[-2:] / str(file_id)[-4:-2] / {file_id}.{fmt}` (comment falsely says `12/34/12345.webp`). |
| `settings` | `key TEXT PRIMARY KEY`, `value TEXT NOT NULL`, `updated_at REAL NOT NULL` | Seeds `schema_version='1'`, `index_version='1'` with TEXT `datetime('now')` in `REAL` column. `api/config.py` also writes `datetime('now')`. Dead `db/utils.py` queries nonexistent table `config`. |
| `drive_aliases` | `device_id TEXT PRIMARY KEY`, `alias TEXT NOT NULL`, `mount_point TEXT`, `last_seen REAL NOT NULL` | `drive_manager.py` uses `$alias$/relative_path` format; `_save_drive_mapping()` never commits. |

### 6.3 Indexes: `001_initial_schema.sql` (19) vs. Alembic (8)
- **Present in both (8):** `idx_photos_sha1`, `idx_photos_folder`, `idx_photos_ext`, `idx_photos_indexed_at`, `idx_exif_shot_dt`, `idx_faces_person_id`, `idx_faces_confidence`, `idx_thumbnails_format`.
- **Missing in Alembic (11):** `idx_photos_filename`, `idx_photos_modified_ts`, `idx_photos_created_ts`, `idx_photos_folder_indexed`, `idx_faces_file_id`, `idx_exif_camera_make`, `idx_exif_camera_model`, `idx_exif_gps`, `idx_embeddings_model`, `idx_people_active`, `idx_people_name`.

### 6.4 Other Legacy Storage & Cache Formats
- **FAISS indexes (conflicting paths):**
  - `vector_search.py`: `<CACHE_DIR>/faiss_index.bin` + `faiss_index_metadata.json` (plus unsafe `pickle.load()` fallback for legacy `_metadata.pkl`).
  - `faiss_manager.py`: `<DATA_DIR>/faiss/index.faiss` + `metadata.json` + `backups/` + `stats.json`.
- **Browser storage:** `localStorage['onboarding-storage']` (Zustand persist v1: `completed`, `currentStep`, `selectedFolders`, `indexingStarted`, `skipOnboarding`); `sessionStorage['config-banner-dismissed']`.
- **Logs:** `<cwd>/logs/ideal-goggles-api{,.error,.performance}.log` (10 MB × 10 rotations); Electron `<userData>/logs/backend.log`.
- **Supported photo extensions (code):** `.jpg`, `.jpeg`, `.png`, `.tiff`, `.tif`, `.webp`, `.heic`, `.heif` (note: `embedding_worker.py`, `exif_extractor.py`, and `face_worker.py` fail to decode HEIC; `api/search.py` lacks MIME mappings for `.tiff/.tif/.heic/.heif`).

### 6.5 Incompatible Data & Explicit Migration Strategy (for Days 4–5, 13)
1. **Timestamp coercion:** Legacy DBs may contain SQLite `TEXT` values (ISO strings or `datetime('now')`) inside `photos.indexed_at`, `settings.updated_at`, `people.updated_at`, and `embeddings.processed_at`. Rust migration must parse and normalize them to Unix `REAL` (or `INTEGER` epoch ms/s — documented in Day 5 schema).
2. **`photos.sha1` semantic mismatch:** Preserve column name/compatibility reader for legacy DBs while introducing/documenting `content_hash_sha256` (64 hex chars).
3. **Embedding/face BLOB formats:** Keep a legacy decoder for raw 512×`f32` (`embeddings`) and `<I` length-prefixed `f32[]` (`people`, `faces`).
4. **Plaintext face vectors → encrypted storage:** Legacy face vectors are unencrypted and lack recorded consent. Rust migration must **never** silently keep plaintext biometric vectors active; require explicit opt-in consent and re-encrypt into AEAD envelope (key stored in OS keyring / derived keystore) with backup & rollback path.
5. **FAISS `.bin` / `.pkl` files:** Do **not** load Python `pickle` files. Rebuild native Rust vector index from `embeddings` table on upgrade.
6. **Schema additions needed in Rust:** Add FK constraints (via table rebuild) on `exif` & `thumbnails`; add `photos_tags` / `tags` table (or JSON/normalized join) for batch tagging; add FTS5 virtual table for fast filename/folder/EXIF/OCR search; add `consent_records`, `ocr_text`, and missing 11 indexes.
7. **Thumbnail cache:** Optionally migrate existing `<CACHE_DIR>/thumbs` paths or regenerate deterministically using Rust cache layout.

---

## 7. Configuration Baseline

### 7.1 `backend/src/core/config.py` (`Settings`, 27 env vars, `.env` case-sensitive)
| Key | Default (`core/config.py`) | `.env.example` / Other Conflict | Used in `src/`? |
|---|---|---|---|
| `HOST` | `"127.0.0.1"` | `.env.example`: `"0.0.0.0"` | Yes |
| `PORT` | `5555` | — | Yes |
| `DEBUG` | `false` | — | Yes |
| `LOG_LEVEL` | `"INFO"` | Overridden by `main.py` (`DEBUG` if `DEBUG` else `INFO`) | Partial |
| `DATABASE_URL` | `"sqlite+aiosqlite:///./data/photos.db"` | Electron sets it, backend ignores it | **Unused** |
| `DATA_DIR` | `<backend>/data` | `.env.example`: `./data` | Yes |
| `CACHE_DIR` | `<backend>/cache` | `.env.example`: `./cache` | Yes |
| `THUMBNAILS_DIR` | `<CACHE_DIR>/thumbs` | `indexing.py:368` typo `THUMBNAIL_DIR` | Yes |
| `MODELS_DIR` | `./models` | Electron sets `<resourcesPath>/models` | **Unused** |
| `CLIP_MODEL_PATH` | `./models/clip-vit-b32.onnx` | Code uses PyTorch `"ViT-B/32"` | **Unused** |
| `ARCFACE_MODEL_PATH` | `./models/arcface-r100.onnx` | Code uses InsightFace `"buffalo_l"` | **Unused** |
| `MAX_WORKERS` | `4` | — | **Unused** |
| `BATCH_SIZE` | `32` | `api/config.py`: `50` | **Unused** |
| `MAX_MEMORY_MB` | `512` | — | **Unused** |
| `FACE_SEARCH_ENABLED` | `false` | `api/config.py`: `true` | **Unused** |
| `TELEMETRY_ENABLED` | `false` | — | **Unused** |
| `NETWORK_MONITORING` | `true` | — | **Unused** |
| `DB_CONNECTION_TIMEOUT` | `30.0` | — | Yes |
| `HTTP_REQUEST_TIMEOUT` | `5.0` | — | Yes |
| `ML_INSTALL_TIMEOUT` | `600.0` | — | Yes |
| `ML_VERIFY_TIMEOUT` | `120.0` | — | Yes |
| `WORKER_SHUTDOWN_TIMEOUT` | `30.0` | — | **Unused** |
| `THREAD_JOIN_TIMEOUT` | `5.0` | — | Yes |
| `QUEUE_GET_TIMEOUT` | `0.1` | — | Yes |
| `SLOW_REQUEST_THRESHOLD_MS` | `1000` | `RequestLoggingMiddleware` hardcodes `1000` | Yes |
| `ALLOW_NULL_ORIGIN` | `false` | Electron sets `true` | Yes |
| `EXTRA_ALLOWED_ORIGINS` | `None` | — | Yes |

### 7.2 SQLite `settings` Table Keys & Frontend Constants
- Backend `api/config.py`: `roots` (JSON string[]), `face_search_enabled` (default `true` — conflicts with `core/config.py` `false`), `semantic_search_enabled` (`true`), `batch_size` (`50`, range `1..500`), `thumbnail_size` (`"medium"` vs frontend `constants.ts` `[100, 200, 400]`), `thumbnail_quality` (`85`, range `50..100` vs frontend `80`), `schema_version` (`'1'`), `index_version` (`'1'`).
- Frontend `apiClient.ts` / `SettingsPage.tsx` still send `ocr_enabled`, `ocr_languages` (silently dropped by backend).
- Default roots: `~/Pictures` (or `%USERPROFILE%\Pictures` on Windows) if present.

---

## 8. API & Electron IPC Behavior Baseline

### 8.1 Mounted HTTP Endpoints (34 + 2 static mounts + 6 unmounted = 40 handlers)
| Group | Method & Path | Key Params / Body | Response / Status | Notes / Legacy Defects |
|---|---|---|---|---|
| Root | `GET /` | — | `{message, version: "1.1.26", ui, docs}` (200) | Version drift vs `health.py` (`"1.0.8"`) |
| Static | `/thumbnails`, `/ui` | — | Static files | `/thumbnails` only mounted if dir existed at import |
| Health | `GET /health` | — | `{status, timestamp, version: "1.0.8", service, system, database, dependencies}` (200/503) | Subprocess checks `tesseract` |
| Health | `GET /health/detailed` | — | + counts, DB size, `diagnostics` (200/503) | **Leaks `PATH`, `PYTHONPATH`, `HOME`, `cwd`** |
| Health | `GET /health/ready`, `GET /health/live` | — | `{ready, checks}` / `{alive: true}` (200) | — |
| Config | `GET /config` | — | `ConfigurationResponse` (200/500) | Conflicts with `core/config.py` defaults |
| Config | `POST /config/roots` | `{roots: string[]}` | `{message, roots, removed_roots, updated_at}` (200/400/422) | `LIKE path \|\| '%'` prefix collision; doesn't reset indexing |
| Config | `PUT /config` | partial config | `{message, updated_fields, configuration, updated_at}` (200/400) | Drops `ocr_enabled`/`ocr_languages` |
| Config | `GET /config/defaults` | — | Hardcoded defaults (200) | — |
| Config | `DELETE /config/roots/{root_index}` | path idx | `{message, removed_root, remaining_roots, updated_at}` (200/404) | Does NOT delete photos for removed root |
| Config | `POST /config/reset` | — | `{message, configuration, reset_at}` (200) | Omits `batch_size` |
| Deps | `GET /dependencies` | — | `{core, ml, features, is_frozen, can_install}` (200) | `text_recognition: false`; omits `faiss`; uses Unix `SIGALRM` |
| Deps | `GET /dependencies/verify` | — | `{summary, models: {clip, face}, system, recommendations}` (200) | Blocking sync in `async def`; may trigger internet downloads |
| Deps | `POST /dependencies/install` | `{components}` | `{status, message, output, errors?}` (200/504/500) | Ignores `components`; runs pip/GitHub installs; conflicts `numpy<2.0` vs `>=2.5.2` |
| Index | `POST /index/start` | optional `{full: bool}` | `{message, full_reindex, started_at}` (200/409) | Skips phases 3–5 when `E2E_TEST` set |
| Index | `GET /index/status` | — | `{status, progress, errors, started_at, estimated_completion}` (200) | In-memory state |
| Index | `POST /index/stop` | — | `{message, stopped_at}` (200/400) | Cancels asyncio task |
| Index | `GET /index/thumbnails/validate` | `?sample_size=100` | `{cache_statistics, validation, health, recommendations}` | **500 `AttributeError`**: `settings.THUMBNAIL_DIR` typo |
| Index | `GET /index/diagnostics` | — | `{models, dependencies, errors, overall_status, recommendation}` | Heavy / may download models |
| Index | `GET /index/stats` | — | `{database, current_indexing, database_info}` (200) | Key is `total_faces` (UI reads `faces_detected`) |
| Logs | `POST /logs`, `POST /logs/errors` | `LogEntry` / `ErrorReport` | Empty `204` | Unsanitized log injection; UI calls `/api/logs*` (fails in `file://`) |
| Logs | `GET /logs/fetch` | `source, level, limit, offset, search` | `{logs, total, has_more, sources}` (200) | Reads whole file; ignores rotated logs & `electron` source |
| People | `GET /people`, `GET /people/{id}` | — | `PersonResponse` (200/404) | Omits `updated_at` |
| People | `POST /people` | `{name, sample_file_ids (1..10)}` | `PersonResponse` (201/400/403/503) | `E2E_TEST` generates dummy vector |
| People | `PUT /people/{id}` | `{name?, active?, additional_sample_file_ids?}` | `PersonResponse` (200/400/404/503) | Does NOT check `face_search_enabled` |
| People | `DELETE /people/{id}` | — | `204` (404) | Sets `faces.person_id = NULL` (if FK enabled) |
| People | `GET /people/{id}/photos` | `limit, offset` | `{person_id, person_name, total_photos, photos, limit, offset}` | — |
| Search | `GET /search` | `q, from, to, folder, limit (1..200), offset` | `{query, total_matches, items, took_ms}` (200) | `LIKE` only; `total_matches` = page len; no OCR |
| Search | `POST /search/semantic` | `{text, top_k (1..200)}` | `SearchResults` (200/503) | Broken FAISS import → brute-force chunks of 5k |
| Search | `POST /search/image` | multipart `file`, `top_k` | `SearchResults` (200/400/503) | No upload size limit; brute-force |
| Search | `POST /search/faces` | `{person_id, top_k}` | `SearchResults` (200/403/404) | `confidence >= 0.5`; unhandled by `SearchPage` |
| Media | `GET /photos/{photo_id}/original` | path `photo_id` | `FileResponse` (200/404) | No root containment check; lacks `.tiff/.heic/.heif` MIME |
| **Batch (UNMOUNTED)** | `POST /batch/{export,delete,tag}`, `GET /batch/status/{job_id}`, `GET /batch/jobs`, `DELETE /batch/jobs/{job_id}` | `Batch*Request` | `{job_id, status}` / `BatchJobStatus` | **Never mounted in `main.py`!** UI hits `/api/batch/*`. `cancel` doesn't cancel task; `tag` fails (no `tags` col); `export` `"JPG"` bug. |

*(In Rust/Tauri, these become strongly typed `#[tauri::command]` IPC handlers + Tauri events, eliminating the local HTTP port 5555, CORS/null-origin hacks, `X-Forwarded-For` rate-limit spoofing, and `/api` vs non-`/api` path mismatches.)*

### 8.2 Electron IPC Channels (`frontend/electron/main.ts` & `preload.ts`)
- **Implemented (14):** `reveal-in-folder`, `open-external` (actually calls `shell.openPath`), `get-version`, `get-platform`, `check-for-updates`, `get-update-channel`, `set-update-channel`, `get-backend-log-path`, `get-backend-port` (fixed `5555`), `read-backend-log` (reads full file despite comment), `show-error-dialog`, `show-info-dialog`, `select-folder` (+ `selectDirectory` alias), `select-files`.
- **Exposed in `preload.ts` / `global.d.ts` but NOT implemented (5 dead):** `minimize-window`, `maximize-window`, `close-window`, `is-maximized`, `window-state-changed`.
- **Main → Renderer events (3, unused in `src/`, missing in `global.d.ts`):** `update-available`, `update-download-progress`, `update-downloaded`.
- **Missing:** Trash/recoverable-delete IPC; channel allowlist on `removeAllListeners`; URL scheme allowlist on `shell.openExternal`; CSP in `frontend/index.html` (commented out).
- **Preload type drift:** `global.d.ts` has wrong return types for `selectFiles`, `showErrorDialog`, `showInfoDialog`.

### 8.3 Contract Drift vs. `specs/001-core-features-mandatory/contracts/search-api.yaml`
- OpenAPI doc (`version: 2.0.0`) omits `/config/reset`, `/config/roots/{index}`, `/people/{id}` GET/PUT, `/people/{id}/photos`, `/health/detailed`, `/health/features/*`, and `/batch/*`.
- `snippet` is documented as null (`"OCR not implemented"`).
- `test-config.ts` probes nonexistent `/health/features/{ocr,face-search,semantic-search,image-search}`.
- `backend/README.md` documents nonexistent endpoints (`GET /search/photos?mode=semantic`, `POST /index/start {"paths":[...]}`) and nonexistent module paths.

---

## 9. Dependencies Baseline & Rust Replacement Direction

*(Exact crate versions will be resolved and locked via Cargo starting Day 2.)*

### 9.1 Python Backend (`backend/pyproject.toml`, `requires-python = ">=3.12"`)
- **Active runtime deps (19):** `fastapi`, `uvicorn[standard]`, `sqlalchemy` (alembic only), `alembic`, `python-multipart`, `pillow`, `pillow-heif`, `numpy (>=2.5.2,<3.0.0)`, `faiss-cpu`, `onnxruntime`, `watchdog`, `pydantic`, `pydantic-settings`, `psutil`, `opencv-python-headless`, `insightface`, `send2trash`, `exifread`, `matplotlib`.
- **Declared but unused in `src/`/`scripts/` (6):** `cryptography`, `keyring`, `arq`, `fakeredis`, `python-magic`, `aiosqlite`.
- **Imported but undeclared (10+):** `torch`, `torchvision`, `torchaudio`, `clip` (`git+https://github.com/openai/CLIP.git`), `ftfy`, `regex`, `tqdm`, `imagehash`, `pytesseract`, `face_recognition` (wrong check in `core/utils.py`), `scipy`/`sklearn` (`.spec` hiddenimports), `win32api`/`win32file` (optional Windows fallback).
- **Dev deps (8):** `pytest`, `pytest-asyncio`, `pytest-cov`, `httpx`, `black`, `ruff`, `mypy`, `pyinstaller`.
- **Version conflict:** `pyproject.toml` requires `numpy>=2.5.2,<3.0.0` while `scripts/setup_ml_models.py` & `api/dependencies.py` install `numpy<2.0.0`; `opencv-python-headless` vs `opencv-python`.

### 9.2 Frontend / Electron (root `package.json`, `node >=22`, `pnpm >=10`)
- **Runtime (26):** `@radix-ui/react-{checkbox,collapsible,dialog,label,popover,progress,scroll-area,select,separator,slot,switch,tabs,toast}`, `@tanstack/react-virtual` (**unused**), `axios`, `class-variance-authority`, `clsx`, `electron-log`, `electron-updater`, `framer-motion`, `lucide-react`, `react`/`react-dom` 19, `react-router-dom` 7, `tailwind-merge`, `zustand` 5.
- **Dev (39):** `electron` 43, `electron-builder` 26, `vite` 8, `tailwindcss` 4 (+ unused v3 `tailwind.config.js`), `typescript` 6, `eslint` 10, `jest` 30, `ts-jest`, `msw` (**unused**), `@playwright/test`, `@codecov/vite-plugin`, etc.
- **Note:** `frontend/package.json` and `func_tests/package.json` do **not** exist despite references in `pnpm-workspace.yaml`, `package.json`, and CI.

### 9.3 Planned Rust Crate Strategy (high-level, finalized per day)
- **Desktop & UI:** `tauri` (v2) + plugins (`dialog`, `opener`/`shell`, `updater` opt-in, `single-instance`), `leptos` (CSR/WASM) + `leptos_router`
- **Core & Persistence:** `tokio`, `serde`/`serde_json`, `thiserror`/`anyhow`, `tracing`/`tracing-subscriber`/`tracing-appender`, `rusqlite` (bundled + FTS5) or `sqlx`, `directories`, `config`/TOML or JSON
- **Indexing & Watchers:** `walkdir` / `ignore` + `rayon` bounded pools, `notify` + debounce, `sha2` (SHA-256), `sysinfo` (drives/stats)
- **Media & EXIF:** `image`, `fast_image_resize`, `webp`, HEIC decoder (`libheif-rs` or gated optional decoder — verify cross-platform packaging Day 8), `kamadak-exif` / `rexif`, `img_hash` (perceptual hashing)
- **Search & Vectors:** SQLite FTS5 (text/metadata/OCR), exact/HNSW/IVF-PQ native Rust vector index (e.g., `usearch` / `instant-distance` / custom partitioned SIMD flat+PQ evaluated Day 11–12), `ort` (ONNX Runtime) or `candle` for offline CLIP embeddings
- **Face & Encryption:** `ort`/ONNX face detection+recognition (explicit offline bundled/user-supplied model pack, zero silent downloads), `aes-gcm` or `chacha20poly1305` + `zeroize` + `keyring`
- **OCR:** Decision gate on Day 9 — evaluate offline pure-Rust/ONNX OCR vs. optional native Tesseract/Leptonica so installers stay self-contained and cross-platform
- **OS Trash:** `trash` crate (macOS Finder Trash, Windows Recycle Bin, Linux XDG Trash)
- **Network audit:** Zero telemetry/analytics crates; updater only hits configured release endpoint when explicitly enabled/triggered by user.

### 9.4 External Network / Download Audit in Legacy Repo
- Runtime `clip.load("ViT-B/32")` and `FaceAnalysis("buffalo_l")` download weights from the internet on first run.
- `POST /dependencies/install` and `scripts/setup_ml_models.py` download from `download.pytorch.org`, PyPI, and `github.com/openai/CLIP.git`.
- `electron-updater` polls GitHub Releases (`ideal-goggles/ideal-goggles` — wrong owner) 5s after production start.
- `PeoplePage.tsx` & `StatsPage.tsx` link to `https://github.com/ideal-goggles/ideal-goggles/blob/main/docs/ML_SETUP.md` (wrong owner).
- `README.md` embeds a Codecov badge token query param (`token=<redacted>`, see `README.md` lines 9 & 11).
- `vite.config.ts` uploads bundle stats via `@codecov/vite-plugin` only when `CODECOV_TOKEN` is set.

---

## 10. Legacy Tests, CI, Scripts & Packaging Baseline

### 10.1 Test Suite Inventory
| Suite | Files | Tests | Honest Execution & Quality Notes |
|---|---:|---:|---|
| Backend unit (`backend/tests/unit/`) | 31 | 1,358 | **Cannot run in this VM** (no `.venv`; pipx pytest fails `ModuleNotFoundError: fastapi`). `conftest.py` globally mocks `numpy`, `scipy`, `cv2`, `faiss`, `torch`, `insightface` — tests do **not** exercise real ML/FAISS binaries. No `contract/` or `integration/` dirs exist. |
| Backend perf (`backend/tests/performance/`) | 1 | 9 | Text search tests use in-memory dicts + `time.sleep(random.uniform(0.01, 0.05))`; `test_filename_search_performance` calls nonexistent `_get_database()`; vector scaling maxes at 10,000 and leaks to default `CACHE_DIR`. |
| Frontend Jest (`frontend/tests/`) | 34 | 738 (202 `describe`) | **Cannot run in this VM** (no `node_modules`). **0 tests** for `frontend/electron/*`, `App.tsx`, `main.tsx`, `logger.ts`, `CompleteStep`, `WelcomeStep`, `Lightbox{Image,Metadata,Navigation}`, `ui/*`. `jest.config.js` sets `diagnostics: false`. `eslint.config.mjs` skips `electron/` and omits TS rules on `tests/`. |
| Playwright E2E (`func_tests/e2e/`) | 11 | 102 | **22+ stub/assertionless tests** (`06-preview-drawer.test.ts`: 9/10, `07-dependencies.test.ts`: 8/16, `02-search.test.ts`: 6+). Mocks use legacy `{results: [...]}` shape. `test-suites.json` omits `00-p0-critical`, `09-lightbox`, `10-onboarding`. `E2E_TEST=1` disables embeddings/thumbs/faces & mocks face vectors. |
| Playwright perf (`func_tests/performance/virtual-scroll-perf.test.ts`) | 1 | 9 | Excluded by `testDir: './e2e'`. **Broken**: Python format syntax `${i:06}` in JS template literal; wrong Electron path (`frontend/dist/electron/main.js`). |

### 10.2 CI Workflows, Scripts & Packaging (`build-resources/`, `.github/`, `scripts/`)
- **`build-resources/` (7 files, ~1.2 MB):** `icon.png` (1024×1024), `icon.ico` (single 256×256 entry embedding 1024×1024 PNG), `icon.icns` (479K), `dmg-background.png` (600×400), `installer-sidebar.bmp` (164×314), `entitlements.mac.plist`, `installer.nsh`. *(Check copyright/originality before reusing branding assets in Rust app; prompt requires original visual identity.)*
- **`.github/workflows/` defects:**
  - `ci-quick.yml`: swallows failures via `|| true` / `continue-on-error: true` / `|| echo ...`; `quality-checks` runs ESLint `--fix` instead of check.
  - `e2e.yml`: runs `PROJECT=chrome` (only `chromium` exists); sets `BASE_URL`/`API_URL` env vars ignored by Playwright/`APIClient`; runs `from src.main import app` from repo root without `cd backend`; swallows failures via `|| true`.
  - `release.yml`: builds `[macos-latest, windows-latest]` only (**no Linux job**); **no signing/notarization**; uploads only `*.dmg` and `*.exe` yet `create-release` expects `.blockmap`/`latest*.yml`; `workflow_dispatch` `tag` input is never checked out.
  - `auto-release.yml`: triggers `release.yml` with `skip_ci_check="true"` (bypasses CI on weekly releases).
  - `auto-merge.yml`: auto-approves & squash-merges Dependabot and `*automerge*` PRs on `pull_request_target`.
- **`package.json` signing/publish:** `owner: "ideal-goggles"` (**mismatch** vs `sarvarunajvm/ideal-goggles`); Windows `verifyUpdateCodeSignature: false`, `signAndEditExecutable: false`; macOS `hardenedRuntime: false`, `gatekeeperAssess: false`, `identity: null`, `dmg.sign: false`; CI passes `--publish never`.
- **`scripts/` defects:** `create-tag.js` & `post-tag` forget to stage `backend/src/main.py`; `pre-push` checks `package.json` 3× and skips `main.py`; `pre-commit` masks ESLint exit code via pipe to `grep -v` without `pipefail`; `verify-signatures.sh` checks stale paths/names/bash loops; `kill-ports.sh` cites stale `cd tests`.
- **Docs drift:** `README.md` cites nonexistent root `make` / `pnpm` commands and OCR; `DEVELOPER_GUIDE.md` duplicates Database Migrations section verbatim (lines 806–1050); `USER_MANUAL.md` stuck at `v1.0.8` (2025-11-02) advertising unimplemented features (albums, CLI flags, CSV/HTML export, `.rpm`, face encryption); `001/tasks.md` over-claims `[x]` for nonexistent files/contract tests/signing/OCR and hardcodes `/Users/sarkalimuthu/...`.

---

## 11. Benchmark Targets Baseline

| Metric | Prompt Target | `specs/001` / Legacy Perf Test Target | Legacy Reality | Rust Measurement Plan |
|---|---|---|---|---|
| Library scale | **1,000,000 photos** | `100K+`–`1M` (`001`); legacy tests max `10K` | Unverified (>10K untested) | Day 10/20 SQLite + index synthetic benchmark; document VM RAM/disk limits for 1M real images |
| Text search latency | **~≤ 2 s** | `< 2 s` (`001`); mock `mean < 0.05s / p95 < 0.1s` | SQL `LIKE` only; test mocked | Day 10 real SQLite FTS5 benchmark (10K / 100K / 1M rows) |
| Reverse image / semantic search | **~≤ 5 s** | `< 5 s` (`001`); FAISS 1K `mean < 0.1s`, 10K `< 0.2s` | Broken FAISS import → brute-force | Day 11–12 real vector index benchmark (10K / 100K / 1M 512-dim f32) |
| Virtualized grid rendering | **60 fps @ ≥10,000 photos** | `avgFps > 55`, jank `< 5%`, DOM `< 200`, initial `< 500 ms` | Not virtualized (`0` imports) | Day 8/14 real virtual grid stress test (`≥10K` items) |
| Memory ceiling | Low / bounded | `< 512 MB` (`< 500 MB` w/ 50K virtual grid) | Unmeasured | Day 10, 14, 20 RSS tracking during indexing & scrolling |
| Indexing throughput | Bounded / incremental | `≥ 250 photos/min` onboarding; `100K/day` | Broken incremental check & EXIF zip | Day 7–9 real crawl + thumbnail + EXIF + OCR benchmark |
| Lightbox open / switch | Fast / responsive | `< 100 ms` (`001`) / `< 500 ms` (`09-lightbox`) | Unmeasured | Day 15 measurement |
| Batch ops | Bounded | Export `≥100/m`, Delete `≥400/m`, Tag `≥600/m` | Router unmounted | Day 14/17 benchmark |
| Installer size | Compact | `< 150 MB` (`001`) vs `3–4.5 GB` (`ML_SETUP.md`) | Full PyTorch bundle bloated | Day 19 measure base vs optional model pack |
| First launch | Fast | `< 3 s` (`001`) | Blocked on Python backend spawn (up to 90s) | Day 2/19 measure Tauri startup |

---

## 12. Verified Legacy Defects Register (Do Not Port)

| Severity | ID | Location | Defect | Fix in Rust Rewrite |
|---|---|---|---|---|
| **Critical** | D-01 | `backend/src/workers/face_worker.py:79-102` | Production mock leak emits random dummy face vectors (conf 0.99) for `test-`, `image-`, `/tmp/`, `test-photos`. | Never include test mocks in production crates. |
| **Critical** | D-02 | `backend/src/api/search.py:531` | Imports nonexistent `VectorSearchService` (and `.id_map`); FAISS is never used. | Direct typed Rust vector index service, tested end-to-end. |
| **Critical** | D-03 | `backend/src/workers/exif_extractor.py:111,328` | `asyncio.as_completed()` zipped with input `photos` writes EXIF to wrong `photo_id`s. | Key results explicitly by `photo_id`. |
| **Critical** | D-04 | `backend/src/api/indexing.py:996` | Stores ISO `TEXT` in `photos.indexed_at REAL`, breaking incremental re-index query. | Strict Rust numeric timestamp types & schema tests. |
| **Critical** | D-05 | `backend/src/api/indexing.py:808-811` | Double-saves embeddings (overwrites blob with raw ndarray). | Single repository write path with typed `Vec<f32>`. |
| **Critical** | D-06 | `backend/src/api/batch_operations.py` + `main.py` | Batch router unmounted; UI calls `/api/batch/*`; `photos.tags` missing; `"JPG"` export crash. | First-class Tauri batch commands + normalized tags table + explicit format enum. |
| **Critical** | D-07 | `backend/src/` (no encryption/consent) | Plaintext face vectors, zero encryption (`cryptography`/`keyring` unused), `PUT /people/{id}` bypasses toggle. | Mandatory opt-in consent record + AEAD-encrypted face data + OS keyring (Day 13). |
| **High** | D-08 | `backend/src/api/indexing.py:368` | `settings.THUMBNAIL_DIR` typo causes 500 on `/index/thumbnails/validate`. | Typed config struct (compile-time checked). |
| **High** | D-09 | `backend/src/workers/thumbnail_worker.py:139,232,329` | Aspect ratio pre-transpose; fake `(512,512)`/`now()` cache hit; multi-size path overwrite. | Apply EXIF orientation first; query DB/file metadata; size-keyed cache paths. |
| **High** | D-10 | `backend/src/workers/crawler.py:251-255,389` | Never queries DB (always `"new"`/`"modified"`); `CrawlResult.to_dict()` missing. | Real DB diffing by canonical path + size + mtime + SHA-256. |
| **High** | D-11 | `backend/src/api/config.py` (`POST`/`DELETE /roots`) | `LIKE path \|\| '%'` prefix collision delete; `DELETE` skips pruning; `reset` omits `batch_size`. | Segment-aware path matching; transactional cleanup; typed config reset. |
| **High** | D-12 | `backend/src/services/drive_manager.py:255,277` | `UnboundLocalError` on `alias`; missing `db.commit()`. | Rust compiler + explicit transaction helper. |
| **High** | D-13 | `backend/src/services/vector_search.py` | `pickle.load()` fallback (unsafe deserialization) + path mismatch vs `faiss_manager.py`. | Safe binary/JSON index format only; single path config. |
| **High** | D-14 | `backend/src/api/health.py`, `middleware.py`, `logs.py`, `search.py` | `/health/detailed` leaks env/paths; spoofable `X-Forwarded-For`; log injection; unbounded upload; `/photos/{id}/original` lacks root containment check. | Eliminate HTTP surface via Tauri IPC; validate canonical path containment inside configured roots; structured tracing logs. |
| **High** | D-15 | `frontend/src/components/ui/{dialog,select}.tsx` | Bypass Radix; `SelectValue` returns `null`; no focus trap/ARIA/keyboard nav. | Accessible Leptos primitives with full ARIA + keyboard navigation (Day 3). |
| **High** | D-16 | `frontend/src/` (`file://` / hash router bugs) | `/settings` `<a>`, `/api/logs*`, `/api/photos/*/original`, hardcoded `localhost:5555` break in packaged Electron. | Tauri `invoke` commands + custom asset protocol; zero hardcoded HTTP ports. |
| **Medium** | D-17 | `frontend/src/pages/SearchPage.tsx`, `PeoplePage.tsx`, `CompleteStep.tsx` | `?face=` ignored; semantic/image ignore filters; `top_k` 1000 vs 200; rename requires re-picking photos; fake `tags = total_photos * 3`; `faces_detected` vs `total_faces`. | Typed shared contracts between Rust backend & Leptos UI. |
| **Medium** | D-18 | `frontend/src/components/Navigation.tsx`, `electron/main.ts` | Hardcoded dev passcode `'1996'`; 5 dead window-control IPCs; no URL scheme allowlist; CSP commented out. | Explicit developer mode toggle (no fake password), strict Tauri CSP & capabilities. |
| **Medium** | D-19 | `backend/alembic/...` vs `001_initial_schema.sql` | 11 missing indexes; TEXT in REAL cols; no FKs on `exif`/`thumbnails`; stale `__version__ = "1.0.8"`. | Single authoritative Rust `migrations/` source of truth + workspace version. |
| **Medium** | D-20 | `package.json`, `.github/workflows/*`, `scripts/*` | Owner mismatch (`ideal-goggles` vs `sarvarunajvm`), missing Linux release, masked CI failures, unsigned builds, `create-tag.js` omits `main.py`, `verify-signatures.sh` stale. | Clean Rust CI workflows with real failing checks, all 3 OS targets, consistent repo owner. |
| **Low** | D-21 | `backend/src/db/utils.py`, `core/event_queue.py`, `scripts/generate_embeddings.py`, dead UI files | Dead/broken unused modules (`config` table query, wrong `sys.path`, unused `SearchBar`/`SearchFilters`/`PreviewDrawer`/`DependenciesManager`). | Do not port dead modules; build clean single implementations. |

---

## 13. Session Log

### Day 1 — Audit and Baseline (2026-12-26)
- **Task:** Inventory features, SQLite data/schema, API/IPC behavior, tests, dependencies, CI/scripts/docs, toolchain readiness, defects, and benchmark targets.
- **Files created/changed:**
  - `RUST_MIGRATION.md` (created)
  - *No legacy files modified or deleted.*
- **Checks & tests run:**
  - Toolchain & environment check (`rustc`, `cargo`, `rustup target list`, `rustfmt`, `cargo clippy`, `node`, `pnpm`, `python3`, `pkg-config`, `dpkg -l`, `nproc`, `free -h`, `df -h`): succeeded; missing Tauri/Leptos/GTK/WebKit/WASM tools recorded in §3.
  - Full read-only audit of `backend/`, `frontend/`, `func_tests/`, `.github/`, `scripts/`, `build-resources/`, `docs/`, `specs/`, `package.json`, `README.md`, `LICENSE`, `.gitignore`, `.nvmrc`, `.npmrc`, `pnpm-workspace.yaml`.
  - Direct spot-checks verified critical findings: `001_initial_schema.sql`, `backend/src/main.py` router mounts, `backend/src/api/search.py:515-550` FAISS import bug, `backend/src/workers/face_worker.py:70-110` mock leak, `frontend/src/components/ui/select.tsx` `SelectValue` returning `null`, `git remote -v`.
  - Legacy `pytest` / `jest` / `playwright`: **not run** because `backend/.venv` and `node_modules` are absent in this fresh clone (no Rust workspace exists yet until Day 2).
- **Acceptance checks completed:**
  - [x] Existing repository audited strictly from files (no invented behavior).
  - [x] Feature / migration matrix created covering all required capabilities and `002`–`004` specs.
  - [x] SQLite schema, 19 vs. 8 indexes, BLOB formats, and incompatible-data notes documented.
  - [x] API (34 mounted + 2 static + 6 unmounted) and Electron IPC (14 implemented + 5 dead + 3 events) inventoried.
  - [x] Dependencies, external network downloads, tests, CI, scripts, and benchmark targets recorded.
  - [x] Verified legacy defects register created (D-01 through D-21).
  - [x] `RUST_MIGRATION.md` written; zero legacy code deleted or altered.
- **Unresolved blockers & risks for Day 2+:**
  1. Linux Tauri/Leptos prerequisites missing (`wasm32-unknown-unknown`, `trunk`, `cargo-tauri`, `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libsoup-3.0-dev`, `libjavascriptcoregtk-4.1-dev`, `patchelf`, `fuse`/`libfuse2`). Requires `rustup target add`, `cargo install`, and `sudo apt-get install` on Day 2 (check network/sudo access in VM).
  2. OCR library choice deferred to Day 9 (native Tesseract/Leptonica C deps vs. self-contained ONNX/pure-Rust OCR).
  3. Local VM has 4 vCPUs / 15 GiB RAM / 85 GiB free disk — 1-million-photo stress test (Day 20) can test DB/index/metadata scale synthetically, but storing 1M multi-MB real JPEGs exceeds 85 GiB disk (must document clearly in Day 20).
  4. `build-resources/` icon/image assets should be reviewed/replaced with original artwork matching the new technical-display identity before final packaging (Day 19).
  5. GitHub publish owner must be unified to `sarvarunajvm/ideal-goggles` (Day 19).
- **Rollback / cleanup note:** To revert Day 1 completely, remove `RUST_MIGRATION.md` (`rm RUST_MIGRATION.md`).

### M1.2 — Rust Workspace & Initial Launch Screen (2026-12-26)
- **Task:** Rebaseline roadmap to 6 milestones / 48 quality-gated slices, install Linux Tauri/Leptos prerequisites, scaffold all 12 Cargo workspace crates with MSRV `1.99.0` and lean dev/release profiles, add `ci/dev.sh` + `.github/workflows/rust-ci.yml`, generate original geometric icons, and build the initial Leptos + Tauri v2 launch screen wired to `get_app_info`.
- **Files created/changed:**
  - Modified: `.gitignore` (added `/target/`, `/ui/dist/`, `/src-tauri/gen/`, `**/*.rs.bk`), `RUST_MIGRATION.md`.
  - Created: `Cargo.toml`, `Cargo.lock`, `.github/workflows/rust-ci.yml`, `ci/dev.sh`, `ci/README.md`, `ci/generate_icons.py`.
  - Created crates: `domain/`, `core/`, `migrations/`, `database/`, `indexing/`, `search/`, `media/`, `face/`, `ocr/`, `tests/`, `ui/` (`Trunk.toml`, `index.html`, `styles.css`, `src/main.rs`, `src/tauri_bridge.rs`), `src-tauri/` (`build.rs`, `tauri.conf.json`, `capabilities/default.json`, `src/lib.rs`, `src/commands.rs`, `src/main.rs`, `icons/*`).
  - *Zero legacy Node/Python/Electron files modified or deleted.*
- **Environment & checks:**
  - Installed `wasm32-unknown-unknown`, `trunk 0.22.3` (`~/.local/bin/trunk`), `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`, `libxdo-dev`.
  - Generated original geometric dot-grid icons (no Nothing or legacy artwork) via `python3 ci/generate_icons.py`.
  - Verified `./ci/dev.sh check` (**exit 0**):
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `2.2M`)
    - `cargo clippy --workspace --exclude ideal-goggles-ui --all-targets -- -D warnings`: **PASS** (`unsafe_code = "forbid"`, `missing_docs = "warn"`)
    - `cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings`: **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **PASS** (8 passed, 0 failed: `core` 1, `desktop` 1, `domain` 2, `tests/workspace_smoke.rs` 4)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - Lean build footprint: `target/` = **`2.1G`** (native + WASM debug artifacts combined).
- **Acceptance checks completed:**
  - [x] Workspace matches planned layout (`src-tauri/`, `ui/`, `core/`, `domain/`, `database/`, `indexing/`, `search/`, `media/`, `face/`, `ocr/`, `migrations/`, `tests/`, `ci/`).
  - [x] Strict offline CSP, minimal `core:default` capabilities, zero telemetry/network deps, honest `CapabilityState::NotYetMigrated` reporting.
  - [x] MSRV `1.99.0` pinned and lean dev profiles configured for Instabox `work`.
  - [x] Rust CI workflow has zero masked failures (`|| true` / `continue-on-error` removed) and targets Linux, macOS, and Windows.
  - [x] Formatting, clippy (`-D warnings`), WASM build, native tests, and desktop check all passed.
- **Unresolved notes / blockers:**
  - Actual Tauri binary GUI window launch and `cargo 1.99.0` / Debian 13 build verification on Instabox `work` (`DISPLAY=:1`) are scheduled for **M1.7** (this VM is headless Ubuntu 24.04 with `rustc 1.100.0`).
  - Daily trigger (`a0ce33f8-246f-500a-b216-e2d986436112`) is **active** (`0 9 * * *` `Asia/Kolkata`, ending `2027-03-07`, resuming this conversation).
  - Working tree left uncommitted as a clean reviewable checkpoint (`git status -s` shows only `.gitignore` modified + new Rust workspace files).
- **Rollback / cleanup note:** Revert M1.2 via `git checkout -- .gitignore` and deleting the newly created Rust directories.

### M1.3 — Visual System & Theme Tokens (2026-12-27)
- **Task:** Build the shared original technical-display visual system (`ui/tokens.css`, `ui/styles.css`), add typed `ThemePreference` to `domain/`, add a CSP-safe FOUC-prevention script (`ui/theme-init.js`), implement the reactive 3-state `ThemeSelector` (`System (Light/Dark)` / `Light` / `Dark`) in `ui/src/theme.rs`, verify WCAG contrast ratios across light and dark modes, and add reduced-motion opt-in + forced-colors fallbacks.
- **Files created/changed:**
  - Modified: `domain/src/lib.rs` (added `ThemePreference` enum + unit test), `tests/tests/workspace_smoke.rs` (added `ThemePreference` contract test), `ui/index.html` (linked `theme-init.js`, `tokens.css`, `styles.css`), `ui/styles.css` (token-backed styles + full control/semantic state classes), `ui/src/main.rs` (wired `ThemeSelector` + token/state preview panel + glyph/text status labels), `RUST_MIGRATION.md`.
  - Created: `ui/tokens.css`, `ui/theme-init.js`, `ui/src/theme.rs`.
  - *Zero legacy Node/Python/Electron files modified or deleted.*
- **Verification results:**
  - WCAG contrast script: **22 / 22 PASS** (text `≥ 4.5:1`, UI borders/focus `≥ 3.0:1`; e.g. light ink/surface `16.45:1`, light signal/panel `6.50:1`, dark ink/surface `17.24:1`, dark signal/panel `5.26:1`, dark border-strong/panel `3.61:1`).
  - `./ci/dev.sh check` (**exit 0**):
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `2.9M`: `theme-init.js` `481B`, `tokens-*.css` `8.5K`, `styles-*.css` `9.6K`, WASM `2.9M`)
    - `cargo clippy --workspace --exclude ideal-goggles-ui --all-targets -- -D warnings`: **PASS**
    - `cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings`: **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **PASS** (**10 passed, 0 failed**: `core` 1, `desktop` 1, `domain` 3, `workspace_smoke` 5)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - Built `ui/dist/index.html` verified: `theme-init.js` runs immediately after `<meta name="color-scheme">`, and `tokens-*.css` loads before `styles-*.css`.
  - Lean build footprint: `target/` = **`2.2G`** (well inside Instabox `work`'s 16 GiB `/data`).
- **Acceptance checks completed:**
  - [x] Near-black and warm off-white surfaces, sparse dot-grid backdrop, system monospace typography (zero CDN fonts), hairline borders, red signal accents, minimal elevation.
  - [x] Light/dark/system 3-state selector persists `"light"` / `"dark"` in `localStorage["ig-color-scheme"]`, removes key on `System`, reflects into `<meta name="color-scheme">`, listens to OS `change` and `storage` events without deleting explicit overrides.
  - [x] Restrained transitions opt in via `@media (prefers-reduced-motion: no-preference)`; `scrollbar-color` is never animated; `@media (forced-colors: active)` fallbacks included; status states pair color with text/glyphs.
  - [x] Clear focus-visible, hover, selected (`aria-pressed`), loading (`role="status"`), disabled, warning, and error (`role="alert"`) states.
- **Unresolved notes / blockers:**
  - Note for **M1.7**: `trunk` emits an inline `<script type="module">` bootstrap in `ui/dist/index.html` for WASM init; verify Tauri's automatic CSP hash injection (`dangerousDisableAssetCspModification: false`) yields zero CSP console errors inside WebKit2GTK on Instabox `work` (`DISPLAY=:1`).
  - Note on transient `rustc 1.100.0` incremental ICE seen once during initial compile-error run of `ui/src/theme.rs` (did not recur after fixing extern bindings; if ever seen again, clean only `target/wasm32-unknown-unknown/debug/incremental`).
  - Working tree left uncommitted as a clean reviewable checkpoint (`git status -s` shows only `.gitignore` modified + Rust workspace files).
- **Rollback / cleanup note:** Revert M1.3 via `git revert` on commit `c03d579` or removing `ui/tokens.css`, `ui/theme-init.js`, and `ui/src/theme.rs`.

### M1.4 — Accessible Core UI Primitives (2026-12-27)
- **Task:** Build keyboard-accessible native-HTML Leptos primitives (`ModalDialog`, `StyledSelect`, `Tabs`, `PopoverPanel`, `ToastRegion` + `ToastController`) on `tokens.css`, fixing legacy defect `D-15` (DIY `dialog.tsx`/`select.tsx` bypassing accessibility and `SelectValue` returning `null`). Zero external JS polyfills or new Cargo dependencies.
- **Files created/changed:**
  - Created: `ui/components.css` (zero hardcoded hex colors), `ui/src/components.rs`.
  - Modified: `ui/index.html` (linked `components.css` after `styles.css`), `ui/src/main.rs` (mounted `ToastRegion` + interactive `Core UI Primitives` verification panel exercising all 4 `ToastLevel` variants, select, modal, popover, and tabs), `RUST_MIGRATION.md`.
  - *Zero legacy Node/Python/Electron files modified or deleted. `Cargo.lock` unchanged.*
- **Verification results:**
  - Prior PR #662 CI (`19f5070`): **10 / 10 PASS** (Linux, macOS, Windows Rust CI + legacy Quick CI + Codecov).
  - Hardcoded hex check (`ui/components.css`): **0 matches (`ZERO_HEX_OK`)**.
  - `./ci/dev.sh check` (**exit 0**):
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `6.6M` unoptimized debug; `tokens` → `styles` → `components` order verified in `ui/dist/index.html`)
    - `cargo clippy --workspace --exclude ideal-goggles-ui --all-targets -- -D warnings`: **PASS**
    - `cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings`: **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **PASS** (**10 passed, 0 failed**: `core` 1, `desktop` 1, `domain` 3, `workspace_smoke` 5)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - Lean build footprint: `target/` = **`2.2G`** (unchanged vs M1.3).
- **Acceptance checks completed:**
  - [x] `ModalDialog`: native `<dialog>` via `showModal()`, `aria-labelledby`, `autofocus` safe Close button, `returnValue` read & cleared on `close`, `overscroll-behavior: contain` on `dialog:modal` and `::backdrop` (`overflow: hidden`), `closedby="any"` + `pointerdown`/`pointerup` outside-rect fallback.
  - [x] `StyledSelect`: native `<select>` + `<label for>` + `name`, real reactive selected value readout, `@supports (appearance: base-select)` progressive styling.
  - [x] `Tabs`: WAI-ARIA `tablist`/`tab`/`tabpanel`, roving `tabindex`, `ArrowLeft`/`ArrowRight`/`Home`/`End` wrapping, forced-colors-safe border underline on `[aria-selected="true"]::after`, inner panel wrapper padding.
  - [x] `PopoverPanel`: native `popover="auto"` + `popovertarget` + explicit Close button.
  - [x] `ToastRegion`: `role="region" aria-label="Notifications"`, `popover="manual"` (hardened with `#[wasm_bindgen(catch)]`), `aria-live="polite"` fallback container, modal-open suppression queue, text-glyph severity prefixes (`[i]`, `[●]`, `[▲]`, `[!]`), keyboard-focusable dismiss button.
- **Unresolved notes / blockers:**
  - `ToastController::return_focus_id` is initialized to `None` (capture `document.activeElement.id` on trigger when wiring full app flows in M1.5/M5 and verify live focus restoration on Instabox `work` X11 in M1.7).
  - Live WebKit2GTK runtime testing of `<dialog>`, `popover`, `closedby`, and `appearance: base-select` scheduled for **M1.7** on Instabox `work` (`DISPLAY=:1`).
- **Rollback / cleanup note:** Revert the M1.4 commit on `feat/rust-rewrite` via `git revert <commit>` (removes `ui/components.css` and `ui/src/components.rs` and restores `ui/index.html` and `ui/src/main.rs`).
- **Exact next task:** **M1.5** — App shell layout, client-side navigation router (fixing legacy hash-router/`file://` `<a>` defect `D-16`), persistent header/nav/status bar, keyboard-accessible routes (`Search`, `People`, `Stats`, `Settings`, plus explicit dev-mode `Dependencies`/`Logs` without fake passcode `D-18`), error fallback UI, and responsive desktop breakpoints.

### M1.5 — App Shell, Hash Router, Status Bar & Error Boundary (2026-12-28)
- **Task:** Build the persistent desktop application shell layout, dependency-free client-side hash router (`AppRoute` + `RouterState`, addressing legacy `file://` navigation defect `D-16`), responsive single-tree header navigation (`popover="auto"` below `760px`, inline row at `≥ 760px`), persistent status bar with real `get_app_info` IPC state and explicit keyboard-accessible `DEV MODE` toggle (replacing legacy hardcoded `'1996'` passcode `D-18`), theme-aware `<ErrorBoundary>` fallback (`RouteErrorFallback`), honest per-route views (no fake photos/stats/logs), and responsive desktop breakpoints (`< 760px`, `760px`, `1200px`).
- **Files created/changed:**
  - Modified: `domain/src/lib.rs` (added `AppRoute` enum with `PRIMARY`, `ALL`, `hash()`, `label()`, `is_dev_only()`, `target_slice()`, `visible_routes(dev_mode)`, `parse_hash(&str)` handling `#/` and `#/search?face=...`, and unit test `app_route_parses_hashes_and_filters_dev_routes`), `tests/tests/workspace_smoke.rs` (added `app_route_roundtrips_and_handles_search_alias`), `ui/index.html` (linked `shell.css` after `components.css`), `ui/src/main.rs` (wired `RouterState`, `AppHeader`, `<main>` + `<ErrorBoundary>` + `RouteErrorFallback`, `StatusBar`, `ToastRegion`, and per-route views), `RUST_MIGRATION.md`.
  - Created: `ui/src/router.rs` (`current_route`, `RouterState` syncing `window.location.hash` + `hashchange` listener with `on_cleanup`), `ui/src/shell.rs` (`ShellLoadState`, `AppHeader`, `StatusBar`, `RouteErrorFallback`), `ui/src/pages.rs` (`SearchView`, `PeopleView`, `StatsView`, `SettingsView` hosting M1.3 `ThemeSelector` + token swatches + M1.4 `Core UI Primitives`, dev-guarded `DependenciesView` and `LogsView`, shared `RuntimeStatusCard` and `SubsystemTableCard`), `ui/shell.css` (zero hardcoded palette hexes).
  - *Zero legacy Node/Python/Electron files modified or deleted. `Cargo.lock` unchanged.*
- **Verification results:**
  - Hardcoded hex check (`ui/shell.css`): **0 matches (`ZERO_HEX_OK`)**.
  - Secret / ID scan across changed and added files: **clean** (only doc-comment mention of legacy `'1996'` defect `D-18` in `ui/src/shell.rs:177`).
  - `./ci/dev.sh check` (**exit 0**):
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = **`11M`** unoptimized debug; `ideal-goggles-ui-*_bg.wasm` = `11M`, JS = `48K`, `shell-*.css` = `5.8K`)
    - `cargo clippy --workspace --exclude ideal-goggles-ui --all-targets -- -D warnings`: **PASS**
    - `cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings`: **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **PASS** (**12 passed, 0 failed**: `core` 1, `desktop` 1, `domain` 4, `workspace_smoke` 6)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - Built `ui/dist/index.html` stylesheet order verified: `tokens-*.css` → `styles-*.css` → `components-*.css` → `shell-*.css`.
  - Lean build footprint: `target/` = **`2.2G`** (unchanged vs M1.3–M1.4).
- **Acceptance checks completed:**
  - [x] Hash routing (`#/`, `#/search`, `#/search?face=...`, `#/people`, `#/stats`, `#/settings`, `#/dependencies`, `#/logs`) decouples navigation from the Tauri asset protocol (`D-16`), and unknown fragments fall back to `Search`.
  - [x] Single semantic `<nav aria-label="Primary">` of `<a>` links with `aria-current="page"` and forced-colors-safe bottom underline; native `popover="auto"` menu below `760px` synced via `matchMedia("(min-width: 760px)")` removing `popover` when wide.
  - [x] Persistent `StatusBar` (`role="status" aria-live="polite"`) reflects real `get_app_info` IPC state, `OFFLINE-ONLY`, active route, and an explicit keyboard-accessible `DEV MODE` toggle (`aria-pressed`) replacing the hidden `'1996'` passcode (`D-18`).
  - [x] `DependenciesView` and `LogsView` guard direct hash navigation when `dev_mode` is off and render zero fabricated data or logs.
  - [x] Theme-aware `RouteErrorFallback` wired to Leptos `<ErrorBoundary>` with `Go to Search` and `Retry View` recovery buttons.
  - [x] Responsive desktop breakpoints (`< 760px`, `760px`, `1200px`), `prefers-reduced-motion: no-preference`, and `@media (forced-colors: active)` fallbacks implemented strictly with `tokens.css` variables.
- **Unresolved notes / blockers:**
  - `AppHeader` uses `matchMedia("(min-width: 760px)")` rather than dynamic `ResizeObserver` link-overflow measurement; revisit only if future routes exceed horizontal space at `>= 760px`.
  - Debug WASM binary (`data-wasm-opt="0"`) grew from `6.5M` (M1.4) to `11M` (M1.5); release optimization + `wasm-opt` sizing will be verified in **M1.7** / **M6**.
  - Live WebKit2GTK runtime verification of `anchor()`, `popover="auto"`, `matchMedia` mode switching, `<dialog>`, `closedby`, `appearance: base-select`, CSP hashes, and `cargo 1.99.0` / Debian 13 build on Instabox `work` (`DISPLAY=:1`) remains scheduled for **M1.7**.
  - Standalone browser preview returns a harmless 404 for `/favicon.ico` (no icon linked in `ui/index.html` yet; consider copying original icon in M1.7 or packaging).
- **Post-M1.5 runtime fix (2026-12-28):** Real-browser preview caught `Uncaught TypeError: window.location.hash is not a function` in `ui/src/router.rs` (`js_namespace = ["window", "location"], getter/setter` called `hash()` as a function). Replaced with an opaque `WindowLocation` receiver type (`thread_local_v2` static + `method, getter` / `method, setter`). Audited all other `wasm_bindgen` `getter`/`setter` bindings in `ui/src/` (all use `method`). Verified with `./ci/dev.sh check` (exit `0`, 12 passed / 0 failed) and live Chromium screenshots across `#/` and `#/settings` (light & dark, `DEV MODE` on/off, `420x720` popover menu) with zero JS/WASM/CSS errors.
- **Rollback / cleanup note:** Revert the M1.5 commit (`0b23d63`) and follow-up router fix on `feat/rust-rewrite` via `git revert`.
- **Exact next task:** **M1.6** — Structured logging/tracing appender with rotation & sanitized frontend error bridge (`core/`, `src-tauri/`, `ui/`).

### M1.6 — Structured Rotating Logger & Sanitized Frontend Error Bridge (2026-12-29)
- **Task:** Build a zero-new-dependency size-bounded rotating `tracing` file appender (`10 MiB × 10` rotated backups, private Unix permissions), log-injection sanitizer (`D-14`), sliding-window rate limiter, Tauri `report_frontend_error` IPC command replacing legacy HTTP `POST /api/logs` (`D-16`), and frontend forwarding from `RouteErrorFallback` and the WASM panic hook.
- **Files created/changed:**
  - Created: `core/src/logging.rs` (`LogConfig`, `LogHandle`, `RotatingFileWriter`, `SharedRotatingWriter`, `init_file_logging`, `FrontendErrorRateLimiter`, `record_frontend_error`, `record_frontend_error_limited`, plus 5 real filesystem/rate-limit/sanitizer unit tests).
  - Modified: `domain/src/lib.rs` (added `LogLevel`, `FrontendErrorReport`, `sanitize_log_field`, `MAX_LOG_*_CHARS`, updated `AppRoute::Logs` `target_slice` to `"M5.10"`, added sanitizer unit test), `core/src/lib.rs` (exported `logging` module, added `LoggingConfig`/`LoggingIo` error variants, updated `milestone` to `"M1.6 — Logging & Error Bridge"`), `src-tauri/src/commands.rs` (added `report_frontend_error` IPC command + unit test), `src-tauri/src/lib.rs` (resolved `app.path().app_log_dir()` in `.setup()` with graceful stderr fallback, managed `FrontendErrorRateLimiter`), `ui/src/tauri_bridge.rs` (added `tauri_invoke_with_args` + `invoke_report_frontend_error`), `ui/src/shell.rs` (deduplicated sanitized forwarding in `RouteErrorFallback`), `ui/src/pages.rs` (updated `LogsView` status copy honestly), `ui/src/main.rs` (installed re-entrancy-guarded `install_panic_bridge`), `tests/tests/workspace_smoke.rs` (added `frontend_error_report_contract_sanitizes_and_validates_log_config`), `RUST_MIGRATION.md`.
  - *Zero legacy Node/Python/Electron files modified or deleted. `Cargo.lock` unchanged.*
- **Verification results:**
  - Secret / ID scan across all changed and added files: **clean (`SECRET_SCAN_CLEAN`)**.
  - Generated JS glue check (`ui/dist/ideal-goggles-ui-3411e240410be84f.js`): verified `window.__TAURI__.core.invoke(cmd)` and `window.__TAURI__.core.invoke(cmd, args)` bindings.
  - `cargo fmt --all && ./ci/dev.sh check` (**exit 0**):
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = **`11M`** unoptimized debug; JS `49K`, WASM `11M`)
    - `cargo clippy --workspace --exclude ideal-goggles-ui --all-targets -- -D warnings`: **PASS**
    - `cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings`: **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **PASS** (**20 passed, 0 failed**: `core` 6, `desktop` 2, `domain` 5, `workspace_smoke` 7)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - Lean build footprint: `target/` = **`2.2G`** (unchanged vs M1.3–M1.5).
- **Acceptance checks completed:**
  - [x] `RotatingFileWriter` rotates `.1`..`.N`, prunes backups beyond `max_rotated_files`, handles single writes larger than `max_file_bytes` without looping, tolerates poisoned mutexes, and enforces `0o700` dir / `0o600` file permissions on Unix.
  - [x] `LogConfig::validate()` rejects empty paths, zero byte limits, and path separators / `..` traversal in `file_name`.
  - [x] `sanitize_log_field` strips ANSI CSI/OSC sequences, bidi override controls, and C0/C1 control chars (`D-14`), collapses CR/LF/TAB, and truncates safely on UTF-8 char boundaries.
  - [x] Rate-limited `report_frontend_error` IPC command replaces legacy `/api/logs` HTTP POST (`D-16`); `RouteErrorFallback` and the WASM panic hook forward sanitized reports best-effort with zero network fallback and re-entrancy protection.
  - [x] Startup falls back cleanly to stderr-only logging if `app_log_dir()` or file creation fails.
- **Unresolved notes / blockers:**
  - Live desktop runtime verification of `app.path().app_log_dir()` file creation, `report_frontend_error` end-to-end IPC, WebKit2GTK rendering (`<dialog>`, `popover`, `anchor()`, `closedby`, `appearance: base-select`, CSP hashes), release WASM size, and `cargo 1.99.0` / Debian 13 build on Instabox `work` (`DISPLAY=:1`) are all scheduled for **M1.7**.
  - Paginated log file reading/viewer UI remains scoped to **M5.10** (deliberately omitted here so full host paths are not exposed via IPC prematurely).
- **Rollback / cleanup note:** Revert the M1.6 commit on `feat/rust-rewrite` via `git revert <commit>` (removes `core/src/logging.rs` and restores the modified `domain/`, `core/`, `src-tauri/`, `ui/`, and `tests/` files).
- **Exact next task:** **M1.7** — M1 verification gate on Linux (incl. MSRV `1.99.0` check and live WebKit2GTK Tauri desktop test on Instabox `work`).

### M1.7 — M1 Verification Gate on Linux & Instabox `work` (2026-12-30)
- **Task:** Close **Milestone M1 — Foundation & Design System** by measuring release WASM size, verifying local Linux Tauri launch and private log file creation under `xvfb-run`, confirming Debian GNU/Linux 13 (`trixie`) + MSRV `rustc 1.99.0` full build/lint/test on Instabox `work`, and visually verifying the real embedded Tauri v2 + WebKit2GTK `2.54.5` desktop window (`DISPLAY=:1`), strict CSP, live `get_app_info` IPC, and `#/settings` route navigation.
- **Files created/changed:**
  - Modified: `RUST_MIGRATION.md` only.
  - *Zero Rust/UI/legacy source files modified or deleted. `Cargo.lock` unchanged.*
- **Verification results:**
  - **Prior PR #662 CI (`50189c2`, M1.6):** `Rust Workspace CI` (`52442000639`) and `Quick CI` (`52442000636`) **SUCCESS** (all OS matrix checks green).
  - **Local Ubuntu 24.04 (`rustc 1.100.0`, `webkit2gtk-4.1 2.52.6`, `gtk+-3.0 3.24.41`):**
    - `./ci/dev.sh ui-build-release`: **exit 0** (`1m 32s`) — WASM dropped from `11M` (debug) to **`447K`** (`ui/dist/` total **`548K`**: JS `45K`, `tokens` `8.5K`, `styles` `9.6K`, `components` `8.2K`, `shell` `5.8K`, `theme-init.js` `481B`).
    - `cargo build -p ideal-goggles-desktop`: **exit 0** (`36M` debug binary w/ embedded release assets); `target/` = **`2.7G`** (native debug + WASM debug + WASM release).
    - Live launch under `xvfb-run` (`WEBKIT_DISABLE_DMABUF_RENDERER=1`, isolated XDG dirs): exited cleanly via `timeout 6` (`124`), empty stderr, created `com.idealgoggles.app/logs` (`drwx------` `0o700`) and `ideal-goggles.log` (`-rw-------` `0o600`, no ANSI codes) with both startup `INFO` entries.
    - Final `./ci/dev.sh check`: **exit 0** (`fmt`, debug `ui-build` `11M`, `clippy` native + WASM `-D warnings`, **20 passed / 0 failed**: `core` 6, `desktop` 2, `domain` 5, `workspace_smoke` 7, `desktop-check`).
  - **Instabox `work` (`Debian GNU/Linux 13 trixie`, `rustc 1.99.0` / `cargo 1.99.0`, `trunk 0.22.3` SHA-256 verified, `webkit2gtk-4.1 2.54.5`, `gtk+-3.0 3.24.49`, `sqlite3 3.46.1`):**
    - Installed Debian 13 build deps (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`, `libxdo-dev`, `pkg-config`, `libsqlite3-dev`) + `wasm32-unknown-unknown` target; cloned `feat/rust-rewrite` at `50189c2` under `/data/workspace/ideal-goggles` (`CARGO_BUILD_JOBS=2`).
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`45.54s`, `ui/dist/` = `11M` debug)
    - `cargo clippy` (native workspace + `wasm32-unknown-unknown`, `-D warnings`): **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **PASS** (`6 + 2 + 5 + 7 = 20 passed, 0 failed`)
    - `cargo build -p ideal-goggles-desktop`: **PASS** (`0.51s` incremental); `target/` = **`2.2G`**; disk free `/` **`8.0G`**, `/data` **`13G`**.
    - Embedded build (`--features tauri/custom-protocol`, `9.10s`) launched live on **`DISPLAY=:1`**: mapped `1020×600` (`IsViewable`), rendered original dot-grid dock icon, enforced strict CSP with zero errors, resolved live `get_app_info` IPC (`VERSION: 1.1.26`, `PLATFORM: linux`, `OFFLINE ONLY: TRUE`, `TELEMETRY: DISABLED`, `MILESTONE: M1.6 — Logging & Error Bridge`), created private `0o700`/`0o600` log files, and navigated cleanly to `#/settings` on `SETTINGS` click (`ThemeSelector`, swatches, badges, `Core UI Primitives` tabs rendered).
- **Acceptance checks completed:**
  - [x] Release WASM size measured (`447K` WASM / `548K` total `ui/dist/`).
  - [x] MSRV `1.99.0` + Debian 13 build/clippy/test gate passed on Instabox `work`.
  - [x] Strict CSP + custom asset protocol + live `get_app_info` IPC + private rotating log creation verified in real WebKit2GTK `2.54.5` on `DISPLAY=:1`.
  - [x] Hash navigation (`#/` → `#/settings`) verified interactively inside the native Tauri window.
  - [x] **Milestone M1 (M1.1–M1.7) complete.**
- **Unresolved notes / non-blocking observations:**
  - `[profile.release]` `strip = "symbols"` triggers a `wasm-bindgen` warning that the `target_features` custom section is stripped on `--release` WASM builds; add a dedicated `[profile.wasm-release]` (`inherits = "release"`, `strip = false`) when finalizing packaging / **M6.4**.
  - Plain `cargo build -p ideal-goggles-desktop` points at `devUrl` (`127.0.0.1:1420`); launching standalone embedded `ui/dist/` requires `--features tauri/custom-protocol` (or `tauri build`).
  - At `1020×600`, the 5-card `metrics` grid wraps `MILESTONE` onto row 2 (`4 + 1`); cosmetic refinement deferred to **M5.9**.
  - Deep automated interaction checks for `<dialog>`, `closedby`, `appearance: base-select`, `anchor()`, and `report_frontend_error` IPC remain scoped to **M6.1** E2E tests.
  - Standalone browser preview still sees a harmless `/favicon.ico` 404 (can copy an icon into `ui/` during packaging / **M6.4**).
  - Note: Instabox `exec` HTTPS calls enforce ~60s synchronous cap; longer remote builds should use `nohup` + log file polling.
- **Rollback / cleanup note:** Docs-only commit; revert via `git revert <commit>` on `feat/rust-rewrite`. All temporary test XDG dirs/screenshots/logs on both local VM and `work` were removed (`/data/workspace/ideal-goggles/target` intentionally retained for fast incremental M2+ checks on `work`).
- **Exact next task:** **M2.1** — Typed configuration store, folder roots validation (segment-aware, fixing legacy prefix-collision bug `D-11`), feature toggles, and atomic persistence (`domain/`, `core/`, `src-tauri/`).

### M2.1 — Typed Config Store, Segment-Aware Roots & Atomic Persistence (2026-12-31)
- **Task:** Build typed WASM-compatible configuration models (`domain/src/config.rs`), segment-aware folder root validation and atomic JSON persistence (`core/src/config.rs`), and Tauri IPC wiring (`src-tauri/`) reconciling legacy `backend/src/core/config.py` vs `backend/src/api/config.py` contradictions and fixing `D-08`, `D-11`, and `D-14` containment helpers.
- **Files created/changed:**
  - Created: `domain/src/config.rs` (`ThumbnailSize`, `FeatureToggles`, `AppConfig`, `AppConfigPatch`, `ConfigUpdateOutcome`, `StorageLayout`, bounds/default constants + 2 unit tests), `core/src/config.rs` (`resolve_storage_layout`, `path_is_within_root`, `path_is_within_any_root`, `validate_root_syntax`, `normalize_root_path`, `validate_and_dedup_roots`, `root_diff`, `validate_config`, `save_config_atomic`, `load_config`, `ConfigStore` + 5 unit tests).
  - Modified: `domain/src/lib.rs` (exported `config` module), `core/Cargo.toml` (added existing workspace `serde_json`), `Cargo.lock` (`+ "serde_json"` under `ideal-goggles-core` — zero new external crates), `core/src/lib.rs` (exported `config`, added `ConfigValidation`/`ConfigParse`/`ConfigIo`/`InvalidRootPath` variants to `CoreError`, updated `milestone` to `"M2.1 — Typed Config Store"`), `src-tauri/src/commands.rs` (added `ManagedConfig`, `get_config`, `update_config`, `set_library_roots`, `remove_library_root`, `reset_config` + unit test), `src-tauri/src/lib.rs` (initialized `ManagedConfig` from `app.path().app_config_dir()` preserving corrupt files on startup), `tests/tests/workspace_smoke.rs` (added `config_store_contract_enforces_segment_safety_and_full_reset`), `RUST_MIGRATION.md`.
  - *Zero legacy Node/Python/Electron files modified or deleted.*
- **Verification results:**
  - Prior PR #662 CI (`8dd5857`, M1.7): `Rust Workspace CI` (`52672711918`) and `Quick CI` (`52672711888`) **SUCCESS**.
  - Secret / ID scan across changed and created files: **clean (`SECRET_SCAN_CLEAN`)**.
  - Initial `./ci/dev.sh check` caught 2 clippy lints in `core/src/config.rs` (`while_let_on_iterator`, `field_reassign_with_default`); both fixed cleanly.
  - Final `./ci/dev.sh check` (**exit 0**):
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `11M` debug)
    - `cargo clippy --workspace --exclude ideal-goggles-ui --all-targets -- -D warnings`: **PASS**
    - `cargo clippy -p ideal-goggles-ui --target wasm32-unknown-unknown --all-targets -- -D warnings`: **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **PASS** (**29 passed, 0 failed**: `core` 11, `desktop` 3, `domain` 7, `workspace_smoke` 8)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - `target/` = **`2.9G`** (includes cached M1.7 WASM release artifacts); `Cargo.lock` added zero new crates.
- **Acceptance checks completed:**
  - [x] Privacy-first defaults enforced: `face_search_enabled = false`, `offline_only = true`, `telemetry_enabled = false`, `batch_size = 32` (`1..=500`), `ocr_enabled = false`, `ocr_languages = ["eng"]` retained instead of dropped.
  - [x] Segment-aware `path_is_within_root` prevents prefix collision (`/photos/2024` does not match `/photos/2024_vacation/img.jpg`, fixing `D-11`).
  - [x] `remove_root` removes by canonical/exact path (never fragile numeric index); `reset()` restores **all** fields including `batch_size` (`D-11`).
  - [x] Typed `StorageLayout.thumbnails_dir` eliminates legacy `THUMBNAIL_DIR` typo (`D-08`).
  - [x] Atomic persistence (`create_new` sibling temp file w/ `0o600` on Unix + `sync_all` + `rename` + dir `fsync`, `0o700` dir); corrupt JSON fails explicitly without overwriting user data; disconnected external drive roots remain loadable without wiping config.
  - [x] Minimal Tauri IPC commands (`get_config`, `update_config`, `set_library_roots`, `remove_library_root`, `reset_config`) wired with honest `ManagedConfig` error preservation.
- **Unresolved notes / blockers:**
  - Database-side transactional pruning of photos when `set_library_roots` / `remove_library_root` / `reset_config` returns `removed_roots` will be connected once SQLite repositories ship in **M2.2–M2.3**.
  - Legacy `onboarding-storage` and legacy SQLite `settings` import compatibility tests remain scoped to **M2.4–M2.5**.
  - Settings UI controls for library roots and toggles remain scoped to **M5.1 / M5.10**.
- **Rollback / cleanup note:** Revert the M2.1 commit on `feat/rust-rewrite` via `git revert <commit>` (removes `domain/src/config.rs` and `core/src/config.rs` and restores modified manifests/sources).
- **Exact next task:** **M2.2** — Authoritative SQLite schema + versioned Rust migrations (all 19 indexes, FKs on `exif`/`thumbnails`, `tags`, `ocr`, `consent_records`, FTS5 virtual table).

### M2.2 — Authoritative SQLite Schema & Versioned Rust Migrations (+ M2.1 Windows CI Fix) (2027-01-01)
- **Task:** Establish the single authoritative SQLite schema (`0001` core + `0002` v2 extensions + rowid-keyed FTS5 index) and SHA-256-checksummed migration registry in `migrations/`, verify it end-to-end against real SQLite engines, and fix the M2.1 `windows-latest` CI `dead_code` error (`52894909371`).
- **Files created/changed:**
  - Created:
    - `migrations/sql/0001_authoritative_schema.sql` (144 lines: `schema_migrations`, 8 core tables `photos`, `exif`, `embeddings`, `people`, `faces`, `thumbnails`, `settings`, `drive_aliases`; strict numeric `CHECK (typeof(...) IN ('real', 'integer'))` on timestamp columns fixing `D-04`; `vector_dim`/`blob_format` on `embeddings` (`D-05`), `encrypted` flag on `people`/`faces` (`D-07`), `size_preset` on `thumbnails` (`D-09`), `ON DELETE CASCADE` FKs on `exif`/`thumbnails` (`D-19`); all **19** legacy indexes; seeded `schema_version='1'` / `index_version='1'` with `CAST(strftime('%s', 'now') AS REAL)`).
    - `migrations/sql/0002_tags_ocr_consent_fts.sql` (189 lines: `tags`, `photo_tags` (`D-06`), `ocr_text` (`F-04`), `consent_records` (`D-07`), 3 extension indexes `idx_photo_tags_tag_id` / `idx_ocr_text_language` / `idx_consent_records_feature_time`, standalone rowid-keyed `photos_fts` FTS5 virtual table w/ `unicode61 remove_diacritics 2`, **12** sync triggers across `photos`/`exif`/`ocr_text`/`photo_tags`/`tags`, bumps `schema_version='2'`).
    - `migrations/tests/schema_sqlite.rs` (real SQLite engine verification via `python3`/`python` `sqlite3` with `.status.success()` probe for Windows CI safety, `isolation_level=None`, explicit `BEGIN IMMEDIATE; ... COMMIT;`).
  - Modified:
    - `core/src/config.rs` (added `#[cfg(unix)]` on `fn sync_parent_dir` at line 276, fixing M2.1 `windows-latest` CI `-D dead-code` failure `52894909371`).
    - `Cargo.toml` (exposed already-locked `sha2 = "0.10.9"` in `[workspace.dependencies]`).
    - `Cargo.lock` (`+ "sha2 0.10.9"` and `+ "thiserror 2.0.24"` under `ideal-goggles-migrations` only — **zero new external crates**).
    - `migrations/Cargo.toml` (added `sha2.workspace = true`, `thiserror.workspace = true`).
    - `migrations/src/lib.rs` (implemented `LATEST_SCHEMA_VERSION = 2`, `CONNECTION_PRAGMAS`, `AUTHORITATIVE_CORE_INDEXES` (19), `V2_EXTENSION_INDEXES` (3), `Migration`, `MIGRATIONS`, `MigrationError`, `sha256_hex`, `validate_registry`, `plan_pending_migrations`, token-scanning `contains_top_level_tx_control` + 3 unit tests; `status()` remains `CapabilityState::NotYetMigrated` until M2.3–M2.6 complete).
    - `tests/tests/workspace_smoke.rs` (added `authoritative_migrations_registry_contract`).
    - `RUST_MIGRATION.md`.
  - *Zero legacy Node/Python/Electron files modified or deleted.*
- **Verification results:**
  - **M2.1 CI check (`cca4c3f`):** `Quick CI` (`52894909357`) **SUCCESS**; `Rust Workspace CI` (`52894909371`) **FAILURE** on `windows-latest` (`sync_parent_dir` unused on non-Unix; `Format Check` and `ubuntu-latest` passed, `macos-latest` cancelled). Fixed in this commit with `#[cfg(unix)]`.
  - **Initial `migrations --lib` failure caught & fixed:** Line-based `contains_top_level_tx_control` rejected `CREATE TRIGGER`'s `BEGIN` body as a top-level transaction. Replaced with a lightweight SQL token scanner tracking `CREATE [TEMP|TEMPORARY] TRIGGER`, `CASE...END`, comments (`--` / `/* */`), and quoted strings/identifiers, plus expanded unit tests for bare `BEGIN;`, `COMMIT;`, `ROLLBACK;`, `COMMIT;` after trigger `END;`, and `CASE` inside a `TEMP TRIGGER`.
  - **`cargo fmt --all && CARGO_NET_OFFLINE=true ./ci/dev.sh check` (exit 0):**
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `11M` debug)
    - `cargo clippy` (native workspace + `wasm32-unknown-unknown`, `-D warnings`): **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **34 passed, 0 failed** (`core` 11, `desktop` 3, `domain` 7, `migrations` 3 unit + 1 real-SQLite `schema_sqlite`, `workspace_smoke` 9)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - **Extra explicit lint & CLI checks:**
    - `cargo fmt --all -- --check`, `cargo clippy --workspace --exclude ideal-goggles-ui --exclude ideal-goggles-desktop --all-targets -- -D warnings`, and `cargo clippy -p ideal-goggles-desktop --all-targets -- -D warnings`: **exit 0**.
    - Python `sqlite3` (`3.45.1` w/ FTS5, `schema_sqlite` test): **PASS** (`0.69s` — idempotent re-apply, `PRAGMA integrity_check = ok`, `PRAGMA foreign_key_check = []`, all 19+3 indexes, numeric `REAL` timestamps, `TEXT` timestamp rejection, orphan `exif`/`thumbnails` FK rejection, roundtrip across all tables, FTS5 queries across filename/camera/OCR/tag + tag-rename trigger, `ON DELETE CASCADE` cleanup preserving `people`/`tags`).
    - `/opt/android-sdk/platform-tools/sqlite3` CLI (`3.50.6`, compiled **without FTS5**): `0001_authoritative_schema.sql` **PASS** (`cli_0001_integrity=ok`, `cli_0001_fk_violations=0`, `cli_0001_schema_version=1`, `cli_0001_index_count=19`); `0002` errors at line 52 (`no such module: fts5`) only on that Android platform-tools binary (system `libsqlite3` `3.45.1` has FTS5).
  - Secret / ID scan: **clean** (only match in new files was `tokenize = 'unicode61 remove_diacritics 2'`).
  - `target/` = **`3.1G`**, `ui/dist/` = **`11M`**.
- **Acceptance checks completed:**
  - [x] M2.1 `windows-latest` CI `dead_code` error fixed (`#[cfg(unix)]` on `sync_parent_dir`).
  - [x] Authoritative SQLite schema defines all 19 legacy core indexes + 3 v2 extension indexes, strict numeric timestamp `CHECK` constraints (`D-04`), `ON DELETE CASCADE` FKs on `exif` and `thumbnails` (`D-19`), `tags`/`photo_tags` (`D-06`), `ocr_text` (`F-04`), `consent_records` (`D-07`), and `photos_fts` FTS5 + 12 sync triggers (`F-03`).
  - [x] SHA-256-checksummed `MIGRATIONS` registry rejects non-monotonic versions, duplicates, empty bodies, drift, newer DB versions, and top-level `BEGIN`/`COMMIT`/`ROLLBACK` while allowing SQL trigger `BEGIN...END` bodies.
  - [x] Embedded SQL executes idempotently and passes all integrity, FK, FTS5, and cascade checks against real SQLite `3.45.1` (`0001` also verified on `3.50.6` CLI).
- **Unresolved notes / blockers:**
  - **M2.3+ prerequisite blocker (`crates.io` egress):** DNS lookup for `crates.io` fails on this VM (`Could not resolve host: crates.io`), and fetching crates through Instabox `work` was intentionally avoided to respect egress policy. Consequently, `rusqlite` (`bundled` SQLite + FTS5) could not be added in this session; wiring the live Rust `rusqlite` migration runner is queued as the first step of **M2.3** once `crates.io` access (or pre-vendored `rusqlite` crates in `/opt/cargo`) is available.
  - `migrations::status()` intentionally remains `CapabilityState::NotYetMigrated` until the Rust `rusqlite` runner and compatibility tests land in M2.3–M2.6.
  - Legacy `TEXT`→`REAL` coercion, dual BLOB format readers, and rollback backup remain scoped to **M2.4**.
- **Rollback / cleanup note:** Revert the M2.2 commit on `feat/rust-rewrite` via `git revert <commit>` (removes `migrations/sql/` and `migrations/tests/schema_sqlite.rs`, and restores `Cargo.toml`, `Cargo.lock`, `core/src/config.rs`, `migrations/Cargo.toml`, `migrations/src/lib.rs`, `tests/tests/workspace_smoke.rs`).
- **Exact next task:** **M2.3** — Wire live `rusqlite` (`bundled` + FTS5) migration runner in `migrations/` & implement `domain`/`database` repositories for photos, EXIF, embeddings, thumbnails, settings, drive aliases, tags, OCR, and consent records (**requires `crates.io` access or pre-vendored `rusqlite`**).

### M2.3 — Live `rusqlite` Migration Runner & Typed Repositories (+ Windows Test Fixes) (2027-01-01)
- **Task:** Add `rusqlite 0.44.0` (`bundled` SQLite + `ENABLE_FTS5`, MSRV `1.89.0` ≤ `1.99.0`), implement the live atomic migration runner in `migrations/`, add typed WASM-compatible record models in `domain::records`, implement `Database` and parameterized SQLite repositories in `database/`, and fix the Windows-path unit tests surfaced by CI run `53083099926` on `6efcad3` (`Format Check`, `ubuntu-latest`, and `macos-latest` all passed).
- **Files created/changed:**
  - Created:
    - `domain/src/records.rs` (`NewPhoto`, `PhotoRecord`, `ExifRecord`, `EmbeddingBlobFormat`, `EmbeddingRecord`, `ThumbnailRecord`, `SettingRecord`, `DriveAliasRecord`, `TagRecord`, `OcrTextRecord`, `ConsentFeature`, `NewConsentRecord`, `ConsentRecord` + roundtrip unit test).
    - `migrations/src/runner.rs` (`MigrationReport`, `now_epoch_secs`, `apply_connection_pragmas`, `sqlite_compile_options`, `has_fts5`, `read_applied_migrations`, `run_migrations`, `run_migrations_with` using `TransactionBehavior::Immediate` per pending migration).
    - `migrations/tests/runner_sqlite.rs` (3 live bundled-SQLite tests: idempotency + FTS5 + all 19+3 indexes, checksum drift / newer version / invalid timestamp refusal, atomic rollback on failing migration DDL).
    - `database/src/error.rs` (`DatabaseError`).
    - `database/src/repos.rs` (parameterized repositories for `photos` incl. PK-preserving `upsert_photo` & segment-aware `delete_photos_under_root` escaping `\`, `%`, `_`, `exif`, `embeddings`, `thumbnails`, `settings`, `drive_aliases`, `tags`/`photo_tags`, `ocr_text`, and append-only `consent_records`).
    - `database/tests/repositories.rs` (3 live bundled-SQLite tests: private on-disk `0o700`/`0o600` open/reopen, full CRUD + FTS5 trigger sync + tag rename + cascade delete + consent audit trail, segment-aware root delete across POSIX/Windows paths + `%`/`_` literal escaping + pagination + transaction rollback).
  - Modified:
    - `Cargo.toml` (`rusqlite = { version = "0.44.0", features = ["bundled"] }`), `Cargo.lock` (`+80` lines: `rusqlite 0.44.0`, `libsqlite3-sys 0.41.0`, minimal transitive deps).
    - `core/src/config.rs` (`#[cfg(unix)]` / `#[cfg(windows)]` absolute paths in `segment_aware_root_containment_prevents_prefix_collision`, `validation_enforces_bounds_offline_invariants_and_ocr_codes`, and `corrupt_config_returns_error_without_overwriting_and_offline_root_loads`).
    - `domain/src/config.rs` (`ThumbnailSize::from_db_str`), `domain/src/lib.rs` (exported `records` module).
    - `migrations/Cargo.toml` (added `rusqlite`), `migrations/src/lib.rs` (exported `runner`, added `InvalidTimestamp`/`Sqlite` variants to `MigrationError`, extracted `plan_pending_migrations_with`).
    - `database/Cargo.toml`, `database/src/lib.rs` (`Database` handle: `open`, `open_in_memory`, `with_transaction`, `fts5_enabled`, `schema_version`, `integrity_check`, `foreign_key_violations`).
    - `tests/tests/workspace_smoke.rs` (platform-appropriate absolute paths in config contract test + `database_open_in_memory_and_migrate_smoke`).
    - `RUST_MIGRATION.md`.
  - *Zero legacy Node/Python/Electron files modified or deleted.*
- **Verification results:**
  - **Prior M2.2 CI (`6efcad3`):** `Quick CI` (`53083099918`) **SUCCESS**; `Rust Workspace CI` (`53083099926`): `Format Check`, `ubuntu-latest`, and `macos-latest` **SUCCESS**; `windows-latest` **FAILURE** solely due to hardcoded Unix test paths in `core/src/config.rs` (fixed here).
  - **Bug caught & fixed by real SQLite test:** First run of `database/tests/repositories.rs` caught an escaping bug in `delete_photos_under_root` (`win_pattern` used a single `\` before `%` under `ESCAPE '\'`, matching literal `%` instead of backslash + wildcard). Fixed to `format!("{escaped}\\\\%")`.
  - **`cargo fmt --all && ./ci/dev.sh check` (exit 0):**
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `11M` debug)
    - `cargo clippy` (native workspace + `wasm32-unknown-unknown`, `-D warnings`): **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **42 passed, 0 failed** (`core` 11, `database` 3 `repositories`, `desktop` 3, `domain` 8, `migrations` 3 unit + 3 `runner_sqlite` + 1 `schema_sqlite`, `workspace_smoke` 10)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - Secret / ID scan: **clean** (`"/photos/../secret"` test path, existing comment, `"Image format token"` docstring only).
  - `target/` = **`3.4G`** (`+0.3G` vs M2.2 for bundled `libsqlite3-sys`), `ui/dist/` = **`11M`**, `Cargo.lock` = `+80` insertions.
- **Acceptance checks completed:**
  - [x] `crates.io` accessible; `rusqlite 0.44.0` (`bundled` SQLite, `ENABLE_FTS5` confirmed via `PRAGMA compile_options`) integrated with MSRV `1.89.0` ≤ `1.99.0`.
  - [x] Atomic `BEGIN IMMEDIATE` migration runner verifies SHA-256 checksums, refuses newer versions without mutating `schema_migrations`, rejects invalid timestamps, rolls back failed DDL atomically, and is idempotent.
  - [x] Typed WASM-compatible `domain::records` and parameterized `database::repos` pass real bundled-SQLite CRUD, pagination, `ON DELETE CASCADE`, FTS5 trigger sync, tag rename, append-only `consent_records`, transaction rollback, and Unix `0o700`/`0o600` file-mode tests.
  - [x] `delete_photos_under_root` enforces segment boundaries across POSIX and Windows separators and escapes SQL `LIKE` metacharacters (`\`, `%`, `_`), fixing `D-11`.
  - [x] Hardcoded Unix paths removed from `core/src/config.rs` and `tests/tests/workspace_smoke.rs` tests for `windows-latest` CI compatibility.
- **Unresolved notes / blockers:**
  - `migrations::status()` and `database::status()` intentionally remain `CapabilityState::NotYetMigrated` until legacy compatibility migration (**M2.4**), config import (**M2.5**), and the **M2.6** verification gate complete.
  - Encrypted `people` / `faces` repositories remain scoped to **M4.8–M4.10** (do not store plaintext biometric vectors in new code paths).
  - Instabox `work` (Debian 13 / `rustc 1.99.0`) rebuild check with bundled `libsqlite3-sys` C compilation should be verified during **M2.6** gate.
- **Rollback / cleanup note:** Revert the M2.3 commit on `feat/rust-rewrite` via `git revert <commit>` (removes `domain/src/records.rs`, `migrations/src/runner.rs`, `migrations/tests/runner_sqlite.rs`, `database/src/error.rs`, `database/src/repos.rs`, `database/tests/repositories.rs`, and restores modified manifests/sources).
- **Exact next task:** **M2.4** — Legacy DB compatibility reader & migration (`TEXT`→`REAL` timestamps, `sha1`→SHA-256 note, dual BLOB formats, rollback backup).

### M2.4–M2.6 — Legacy DB Migration, Onboarding/Config Import & Milestone M2 Verification Gate (2027-01-01)
- **Task:** Complete the remainder of **Milestone M2 — Data, Config & Legacy Migration** (`M2.4`, `M2.5`, `M2.6`) on branch `feat/rust-rewrite` (`130b966`), promote `migrations::status()` and `database::status()` to `CapabilityState::Ready`, and verify across Ubuntu 24.04, GitHub Actions (`ubuntu-latest`, `macos-latest`, `windows-latest`), and Debian GNU/Linux 13 (`trixie`) MSRV `rustc 1.99.0` on Instabox `work`.
- **Files created/changed (`130b966`):**
  - Created:
    - `migrations/src/legacy.rs` (**M2.4**: `LegacyMigrationReport`, pure-Rust proleptic Gregorian `parse_legacy_timestamp_str` & `coerce_legacy_timestamp`, dual BLOB decoders `decode_legacy_clip_embedding_blob` & `decode_legacy_face_vector_blob`, read-only source `VACUUM INTO` private `0o600` `create_rollback_backup`, atomic `migrate_legacy_database` & `migrate_legacy_into_connection` enforcing `integrity_check == "ok"`, zero FK violations, orphan filtering, deterministic duplicate `drive_aliases` renaming, plaintext `people`/`faces` quarantine w/ `encrypted = 0, active/verified = 0`, explicit `granted = 0` consent record, and `face_search_enabled = 'false'` override; never loads Python `pickle` or FAISS `.bin` files).
    - `migrations/tests/legacy_migration.rs` (2 real-SQLite tests using exact `backend/src/db/migrations/001_initial_schema.sql`).
    - `domain/src/legacy.rs` (**M2.5**: WASM-compatible `LegacyOnboardingState`, `LegacyOnboardingImportResult`, `LegacyConfigImportResult`).
    - `core/src/legacy_import.rs` (**M2.5**: `parse_legacy_onboarding_json` handling Zustand persist v1 envelope + bare state object, `import_legacy_settings_entries` enforcing `face_search_enabled = false` / `offline_only = true` / `telemetry_enabled = false`, retaining OCR fields, preserving disconnected roots with warnings while rejecting existing non-directories & traversal, `merge_legacy_onboarding_into_config` + 2 unit tests).
    - `tests/tests/m2_gate.rs` (**M2.6**: end-to-end real-SQLite legacy fixture gate across M2.4 → `Database::open` → M2.5 → `save_config_atomic` / `ConfigStore` → FTS5 filename/EXIF/OCR/tag queries → segment-aware `delete_photos_under_root`).
  - Modified:
    - `migrations/src/lib.rs` (exported `legacy`, added `InvalidData`/`Io` variants to `MigrationError`, promoted `status()` to `CapabilityState::Ready`).
    - `database/src/lib.rs` (promoted `status()` to `CapabilityState::Ready`).
    - `domain/src/lib.rs` (exported `legacy`).
    - `core/src/lib.rs` (exported `legacy_import`, updated `build_app_info` `milestone` to `"M2.6 — Data & Migration Gate"` and `"database"` subsystem to `CapabilityState::Ready`).
    - `tests/Cargo.toml` / `Cargo.lock` (`+1` line exposing already-locked `rusqlite` as dev-dependency — **zero new external crates**).
    - `tests/tests/workspace_smoke.rs` (updated `migrations` and `database` status assertions to `CapabilityState::Ready`).
    - `RUST_MIGRATION.md`.
  - *Zero legacy Node/Python/Electron files modified or deleted.*
- **Verification results:**
  - **Prior M2.3 CI (`d3e826c`):** `Rust Workspace CI` (`53093049162`) and `Quick CI` (`53093049164`) **SUCCESS** across `Format Check`, `ubuntu-latest`, `macos-latest`, and `windows-latest`.
  - **Local Ubuntu 24.04 (`rustc 1.100.0`):** `cargo fmt --all && ./ci/dev.sh check` (**exit 0**):
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `11M` debug)
    - `cargo clippy` (native workspace + `wasm32-unknown-unknown`, `-D warnings`): **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **47 passed, 0 failed** (`core` 13, `database` 3 `repositories`, `desktop` 3, `domain` 8, `migrations` 3 unit + 2 `legacy_migration` + 3 `runner_sqlite` + 1 `schema_sqlite`, `tests` 1 `m2_gate` + 10 `workspace_smoke`)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
    - `target/` = **`3.5G`**, `ui/dist/` = **`11M`**, `Cargo.lock` = `+1` line; secret / ID scan clean.
  - **M2.4–M2.6 GitHub Actions CI (`130b966`):**
    - `Rust Workspace CI` (`53094425428`): **SUCCESS** (`Format Check`, `ubuntu-latest`, `macos-latest`, `windows-latest` all **PASS**).
    - `Quick CI` (`53094425400`): **SUCCESS**.
  - **Instabox `work` (`Debian GNU/Linux 13 trixie`, `rustc 1.99.0 (b940084d7 2026-09-28)`, `cargo 1.99.0`, `CARGO_BUILD_JOBS=2`):**
    - `FMT_OK`, `CLIPPY_OK` (native workspace + `wasm32-unknown-unknown`, `-D warnings`), `TEST_OK` (**47 passed, 0 failed**), `EXIT=0`.
    - `target/` = **`2.9G`**; disk free `/` **`8.0G`**, `/data` **`12G`**; temporary `/data/tmp/m26.log` and `/data/tmp/run_m26.sh` removed.
- **Acceptance checks completed:**
  - [x] M2.4 rollback backup (`VACUUM INTO`, private `0o600` on Unix) leaves source legacy DB byte-for-byte untouched.
  - [x] M2.4 coerces `TEXT` (`datetime('now')`, ISO-8601 w/ TZ & fraction) → Unix `REAL`, preserves legacy `sha1` while reporting non-64-hex counts, decodes raw `f32` embedding blobs & `<I`-prefixed face headers, drops orphan `exif`/`thumbnails`/`embeddings`/`faces`, renames duplicate `drive_aliases.alias`, quarantines plaintext `people`/`faces` (`encrypted = 0, active/verified = 0`) with explicit `granted = 0` consent record, and overrides `face_search_enabled = 'true'` to `'false'`.
  - [x] M2.5 imports Zustand `onboarding-storage` v1 JSON (and bare state) + legacy SQLite `settings`, independently blocks `face_search_enabled = true`, retains OCR settings, preserves disconnected drive roots with warning, and rejects existing non-directories & traversal.
  - [x] M2.6 end-to-end real-SQLite fixture test passes; `migrations::status()` and `database::status()` promoted to `CapabilityState::Ready`.
  - [x] **Milestone M2 (M2.1–M2.6) complete across Linux, macOS, Windows, and Debian 13 MSRV `1.99.0`.**
- **Unresolved notes / non-blocking observations:**
  - `libsqlite3-sys` bundled build enforces `FOREIGN KEY` constraints cleanly; test fixtures seeding legacy orphan rows must explicitly run `PRAGMA foreign_keys = OFF;` before inserting orphans (already done in `legacy_migration.rs`).
  - Encrypted `people`/`faces` repositories remain scoped to **M4.8–M4.10**; Tauri DB startup / IPC wiring connects as crawler/search/settings UI slices land in M3–M5.
  - Prior non-blocking M1.7 notes remain scheduled for **M5.9** (`1020×600` `4+1` `metrics` wrap) and **M6.4** (`[profile.wasm-release]` w/ `strip = false`, `/favicon.ico`).
- **Rollback / cleanup note:** Revert `130b966` (and the accompanying `RUST_MIGRATION.md` commit) on `feat/rust-rewrite` via `git revert`.
- **Exact next task:** **M3.1** — Bounded incremental file crawler (canonical path + size + mtime + SHA-256 diffing, corrupted-file isolation) in `indexing/`.

### M3.1 — Bounded Incremental File Crawler (2027-01-02)
- **Task:** Implement the bounded, cancellable incremental filesystem crawler in `indexing/src/crawler.rs` with real SQLite fingerprint diffing (fixing legacy `D-10` / `F-22`), canonical-path deduplication across overlapping roots, fixed 64 KiB streaming SHA-256 hashing, lightweight 16-byte magic-header sniffing for all 8 supported formats, corrupted-file quarantine, and offline-root preservation.
- **Files created/changed:**
  - Created:
    - `indexing/src/crawler.rs` (`CrawlConfig`, `CrawlError`, `CrawlIssue`, `CrawlIssueKind`, `CrawlReport`, `MAX_CRAWL_WORKERS`, `sniff_image_header`, `crawl_roots`, `crawl_roots_cancellable` using `std::thread::scope`, atomic work stealing, 64 KiB streaming `Sha256`, `WalkDir`, and atomic `db.with_transaction` commit gated by `AtomicBool` cancellation).
    - `indexing/tests/crawler_sqlite.rs` (3 real-filesystem + real-SQLite tests covering all 8 format magic headers, overlapping-root dedup, hidden-file skipping, zero-byte/disguised-header quarantine, offline-drive preservation, touched-file same-SHA-256 preservation of `indexed_at`, content-modified re-index clearing, deleted-file removal, corrupting an already-indexed file without deleting its DB row, invalid config bounds, and cancellation before DB commit).
  - Modified:
    - `Cargo.toml` (exposed already-locked `walkdir = "2.5.1"` in `[workspace.dependencies]`).
    - `Cargo.lock` (`+5` lines exposing already-locked deps under `ideal-goggles-indexing` — **zero new external crates**).
    - `domain/src/records.rs` & `domain/src/lib.rs` (added & re-exported `PhotoFingerprint`).
    - `database/src/repos.rs` (added segment-aware `list_photo_fingerprints_under_root` and `touch_photo_metadata` preserving `phash`/`indexed_at` on unchanged-content files).
    - `indexing/Cargo.toml` & `indexing/src/lib.rs` (wired deps & exported `crawler`; `status()` remains `CapabilityState::NotYetMigrated` until M3.2–M3.3 finish).
    - `tests/tests/workspace_smoke.rs` (added `crawler_config_and_header_sniff_contract`).
    - `RUST_MIGRATION.md`.
  - *Zero legacy Node/Python/Electron files modified or deleted.*
- **Verification results:**
  - **Prior Milestone M2 CI (`52843d0`):** `Rust Workspace CI` (`53127229652`) and `Quick CI` (`53127229550`) **SUCCESS**.
  - **Initial clippy lint caught & fixed:** Boxed `WorkerOutcome::Hashed` payload to resolve `clippy::large_enum_variant` (`-D warnings`).
  - **`cargo fmt --all && CARGO_NET_OFFLINE=true ./ci/dev.sh check` (exit 0):**
    - `cargo fmt --all -- --check`: **PASS**
    - `trunk build --config ui/Trunk.toml`: **PASS** (`ui/dist/` = `11M` debug)
    - `cargo clippy` (native workspace + `wasm32-unknown-unknown`, `-D warnings`): **PASS**
    - `cargo test --workspace --exclude ideal-goggles-ui`: **51 passed, 0 failed** (`core` 13, `database` 3 `repositories`, `desktop` 3, `domain` 8, `indexing` 3 `crawler_sqlite`, `migrations` 3 unit + 2 `legacy_migration` + 3 `runner_sqlite` + 1 `schema_sqlite`, `tests` 1 `m2_gate` + 11 `workspace_smoke`)
    - `cargo check -p ideal-goggles-desktop`: **PASS**
  - Secret / ID scan: **clean** (only benign `".cache/secret.jpg"` test path and `"cancellation token"` comment).
  - `target/` = **`3.5G`**, `ui/dist/` = **`11M`**, `Cargo.lock` = `+5` lines.
- **Acceptance checks completed:**
  - [x] Incremental DB diffing fixes legacy `D-10` (`new`, `modified`, `unchanged` via size+mtime fast path or identical SHA-256, `deleted` strictly under reachable roots).
  - [x] Canonical-path deduplication across overlapping roots & bounded `std::thread::scope` workers (`1..=64`) with fixed 64 KiB streaming `Sha256` buffers.
  - [x] All 8 supported image extensions checked by magic header; zero-byte and disguised/corrupted files isolated without aborting crawl or deleting existing DB rows.
  - [x] Disconnected/offline roots recorded as `DisconnectedRoot` without deleting their indexed photos.
  - [x] `AtomicBool` cancellation aborts cleanly before committing partial DB state.
- **Unresolved notes / blockers:**
  - Full image decoding & HEIC/HEIF strategy remain scoped to **M3.4** (`sniff_image_header` checks leading 16 bytes only).
  - Live filesystem watching, debouncing, and the background indexing state machine are scheduled for **M3.2**.
  - Drive alias detection & portable `$alias$/relative_path` resolution are scheduled for **M3.3**.
  - `indexing::status()` intentionally remains `CapabilityState::NotYetMigrated` until M3.2–M3.3 complete.
  - **M3.1 CI (`cd3d2d8`):** `Rust Workspace CI` (`53242714772`) and `Quick CI` (`53242714805`) **SUCCESS**.
- **Rollback / cleanup note:** Revert the M3.1 commit on `feat/rust-rewrite` via `git revert <commit>`.
- **Exact next task:** **M3.2** — Filesystem watcher with debounce & cancellation + background indexing state machine in `indexing/` (built-in improvements: `IMP-01`, `IMP-09`, `IMP-18` from §4.1).

### Exact Prompt for Next Session (M3.2)
```text
Continue the Rust rewrite of this repository.

Read RUST_MIGRATION.md (§3.1, §4 Milestone/Slice Roadmap, §4.1 Built-In Improvements Plan, §5 Feature Matrix, §6 SQLite Schema) first.
Execute only the next incomplete slice (M3.2: Filesystem watcher with debounce & cancellation + background indexing state machine in indexing/, including assigned §4.1 improvements IMP-01, IMP-09, and the quarantine/retry state hooks for IMP-18) on branch feat/rust-rewrite (PR #662).
Do not redesign unrelated features and do not delete legacy Node/Python code.

Before editing, report:
- The current slice and assigned IMP-* improvements
- Files you expect to change
- Acceptance checks
- Any migration or compatibility risk

After editing:
- Run the smallest relevant tests plus ./ci/dev.sh check (fmt, trunk build, clippy native+wasm, cargo test, desktop-check)
- Update RUST_MIGRATION.md, mark completed slice and IMP-* items, add any newly spotted improvements to §4.1, record failures/blockers
- Verify no secrets/IDs or build artifacts are staged, commit and push cleanly to origin feat/rust-rewrite, and update Draft PR #662 checklist
- Stop immediately after the slice deliverable
- Give the exact prompt for the next session
```
