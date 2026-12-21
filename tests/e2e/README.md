# WorldTree / KnowledgeMap Opaque-Box E2E Test Suite

This directory contains the requirement-driven, opaque-box End-to-End (E2E) test harness for **WorldTree / KnowledgeMap**, verifying features `F1`–`F17` across Tiers 1–4 without touching or depending on internal private code.

## Coverage Summary (200 Tests Total)

| Suite | Tier 1 | Tier 2 | Tier 3 | Tier 4 | Total |
|---|---:|---:|---:|---:|---:|
| `core` (`F1`–`F8`) | 40 | 40 | 8 | 7 | **95** |
| `desktop` (`F9`–`F12`) | 20 | 20 | 4 | 1 | **45** |
| `mobile` (`F13`–`F14`) | 10 | 10 | 4 | 1 | **25** |
| `packaging` (`F15`–`F17`) | 15 | 15 | 4 | 1 | **35** |
| **Total** | **85** | **85** | **20** | **10** | **200** |

## Directory Layout

- `run_e2e.sh` — Master test runner supporting `--tier <1|2|3|4|all>` and `--suite <core|desktop|mobile|packaging|all>`, pre-building binaries sequentially, scoping `TMPDIR` cleanly with exit trap cleanup, and printing a structured Tier 1–4 pass/fail summary table.
- `fixtures/` — Valid and adversarial Markdown/YAML corpus fixtures:
  - `valid_extra/` — Extra valid concepts (all 4 `DialogueType`s + `anchor` with `observableCriterion`) & logic cards (all 5 `LogicType`s)
  - `cycle_abc/` — 3-node cycle (`alpha -> beta -> gamma -> alpha`)
  - `cycle_self/` — Direct self-loop (`self_ref -> self_ref`)
  - `invalid_anchor/` — `status: anchor` missing `## 观测判据`
  - `invalid_boundary/` — Concept missing both `[正例]` and `[反例]`
  - `invalid_style/` — Metaphor & buzzword redlines across concept & logic cards
  - `invalid_logic/` — Empty premise, `<2` steps, empty conclusion, duplicate logic IDs
  - `malformed/` — Malformed YAML frontmatter, missing frontmatter, and broken `[[` brackets
- `rust/` — Standalone Cargo workspace (`tests/e2e/rust/Cargo.toml`) testing `worldtree-core`, `worldtree-cli`, pure-HTTP GitHub/Gitee REST flows (`MockGitServer`), and `worldtree-desktop` (`--features desktop`):
  - `src/lib.rs` — `TempWorkspace`, `run_worldtree_cli`, `MockGitServer`
  - `tests/tier1_core_cli.rs` — Tier 1 happy-path tests for F1–F6, F8 (`35`)
  - `tests/tier1_git_api_mock.rs` — Tier 1 happy-path tests for F7 (`5`)
  - `tests/tier2_core_boundaries.rs` — Tier 2 boundary & error-handling tests for F1–F8 (`40`)
  - `tests/tier3_core_pairwise.rs` — Tier 3 cross-feature pairwise tests `T3-01`–`T3-08` (`8`)
  - `tests/tier4_core_scenarios.rs` — Tier 4 real-world scenarios `S1`–`S6`, `S9` (`7`)
  - `tests/tier1_desktop.rs`, `tier2_desktop_boundaries.rs`, `tier3_desktop_pairwise.rs`, `tier4_desktop_scenarios.rs` — Desktop GPUI & Stitch workbench E2E tests for F9–F12 (`20 + 20 + 4 + 1 = 45`)
- `tauri/` — Isolated Cargo workspace (`tests/e2e/tauri/Cargo.toml`) testing `src-tauri` sandbox storage, command contracts, and stdio IPC bridge:
  - `src/bin/tauri_ipc_harness.rs` — Real `AppStateCore` JSON-over-stdio IPC harness used by mobile web/React integration tests
  - `tests/tier1_tauri.rs`, `tier2_tauri_boundaries.rs`, `tier3_tauri_pairwise.rs` — Tauri v2 backend E2E tests for F13 (`5 + 5 + 1 = 11`)
- `web/` — Node 24 (`--import tsx`) + `dom_shim.mjs` + React 19 + `390×844` mobile layout + packaging/CI E2E tests:
  - `dom_shim.mjs` — Pure-JS DOM/Window/Storage/Observer shim + `tauri_ipc_harness` bridge client
  - `packaging_helpers.mjs` — Release binary, Linux `.deb`/`.AppImage`, Windows/Android config, and YAML helpers
  - `tier1_mobile.mjs`, `tier2_mobile_boundaries.mjs`, `tier3_mobile_pairwise.mjs`, `tier4_mobile_scenarios.mjs` — Mobile/Android React 19 & Express/Tauri IPC E2E tests for F14 (`5 + 5 + 3 + 1 = 14`)
  - `tier1_packaging.mjs`, `tier2_packaging_boundaries.mjs`, `tier3_packaging_pairwise.mjs`, `tier4_packaging_scenarios.mjs` — Linux packaging, Windows/Android config, and GitHub Actions CI/Release E2E tests for F15–F17 (`15 + 15 + 4 + 1 = 35`)

## How to Run

Make sure Rust `1.100.1` (`/usr/bin`) is used (`run_e2e.sh` automatically prepends `/usr/bin` to `PATH` and sets `RUSTC=/usr/bin/rustc`):

```bash
# Run individual suites across all tiers
./tests/e2e/run_e2e.sh --suite core
./tests/e2e/run_e2e.sh --suite desktop
./tests/e2e/run_e2e.sh --suite mobile
./tests/e2e/run_e2e.sh --suite packaging

# Run a specific tier across all suites
./tests/e2e/run_e2e.sh --tier 1 --suite all
./tests/e2e/run_e2e.sh --tier 2 --suite all
./tests/e2e/run_e2e.sh --tier 3 --suite all
./tests/e2e/run_e2e.sh --tier 4 --suite all

# Run the entire 200-test Tiers 1–4 E2E suite
./tests/e2e/run_e2e.sh --tier all --suite all
```
