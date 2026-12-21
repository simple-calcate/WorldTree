#!/usr/bin/env bash
set -uo pipefail

# Master opaque-box E2E test runner for WorldTree / KnowledgeMap.
# Supports:
#   --tier  1|2|3|4|all        (default: all)
#   --suite core|desktop|mobile|packaging|all (default: all)

export PATH="/usr/bin:$PATH"
export RUSTC="/usr/bin/rustc"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
RUST_MANIFEST="$SCRIPT_DIR/rust/Cargo.toml"
RUST_TESTS_DIR="$SCRIPT_DIR/rust/tests"
TAURI_MANIFEST="$SCRIPT_DIR/tauri/Cargo.toml"
TAURI_TESTS_DIR="$SCRIPT_DIR/tauri/tests"
WEB_DIR="$SCRIPT_DIR/web"
TSX_LOADER="$REPO_ROOT/node_modules/tsx/dist/loader.mjs"

ORIG_TMPDIR="${TMPDIR:-/tmp}"
RUN_TMPDIR="$(mktemp -d "${ORIG_TMPDIR%/}/worldtree_e2e_run.XXXXXX")"
export TMPDIR="$RUN_TMPDIR"

cleanup_e2e_tmp() {
  rm -rf "$RUN_TMPDIR" "$SCRIPT_DIR/.tmp_e2e"
}
trap cleanup_e2e_tmp EXIT INT TERM
rm -rf "$SCRIPT_DIR/.tmp_e2e"

TIER="all"
SUITE="all"

usage() {
  cat <<'EOF'
Usage: tests/e2e/run_e2e.sh [OPTIONS]

Options:
  --tier <1|2|3|4|all>                    Select test tier to run (default: all)
  --suite <core|desktop|mobile|packaging|all>
                                          Select test suite to run (default: all)
  -h, --help                              Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tier)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --tier requires an argument" >&2
        exit 2
      fi
      TIER="$2"
      shift 2
      ;;
    --suite)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --suite requires an argument" >&2
        exit 2
      fi
      SUITE="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

case "$TIER" in
  1|2|3|4|all) ;;
  *)
    echo "ERROR: Invalid --tier '$TIER' (expected 1|2|3|4|all)" >&2
    exit 2
    ;;
esac

case "$SUITE" in
  core|desktop|mobile|packaging|all) ;;
  *)
    echo "ERROR: Invalid --suite '$SUITE' (expected core|desktop|mobile|packaging|all)" >&2
    exit 2
    ;;
esac

declare -A TIER_PASSED=( [1]=0 [2]=0 [3]=0 [4]=0 )
declare -A TIER_FAILED=( [1]=0 [2]=0 [3]=0 [4]=0 )
declare -A TIER_RAN=( [1]=0 [2]=0 [3]=0 [4]=0 )

OVERALL_FAILED=0

should_run_tier() {
  local t="$1"
  [[ "$TIER" == "all" || "$TIER" == "$t" ]]
}

should_run_suite() {
  local s="$1"
  [[ "$SUITE" == "all" || "$SUITE" == "$s" ]]
}

record_cargo_output() {
  local tier="$1"
  local output="$2"
  local rc="$3"

  TIER_RAN[$tier]=1

  local passed=0
  local failed=0
  while IFS= read -r line; do
    if [[ "$line" =~ test\ result:\ (ok|FAILED)\.\ ([0-9]+)\ passed\;\ ([0-9]+)\ failed ]]; then
      passed=$((passed + BASH_REMATCH[2]))
      failed=$((failed + BASH_REMATCH[3]))
    fi
  done <<< "$output"

  if [[ $rc -ne 0 && $failed -eq 0 ]]; then
    failed=1
    OVERALL_FAILED=1
  fi
  if [[ $failed -gt 0 ]]; then
    OVERALL_FAILED=1
  fi

  TIER_PASSED[$tier]=$((TIER_PASSED[$tier] + passed))
  TIER_FAILED[$tier]=$((TIER_FAILED[$tier] + failed))
}

record_node_output() {
  local tier="$1"
  local output="$2"
  local rc="$3"

  TIER_RAN[$tier]=1

  local passed=0
  local failed=0
  while IFS= read -r line; do
    if [[ "$line" =~ ^#\ pass\ ([0-9]+) || "$line" =~ ^ℹ\ pass\ ([0-9]+) ]]; then
      passed=$((passed + BASH_REMATCH[1]))
    elif [[ "$line" =~ ^#\ fail\ ([0-9]+) || "$line" =~ ^ℹ\ fail\ ([0-9]+) ]]; then
      failed=$((failed + BASH_REMATCH[1]))
    fi
  done <<< "$output"

  if [[ $passed -eq 0 && $failed -eq 0 ]]; then
    if [[ $rc -eq 0 ]]; then
      passed=1
    else
      failed=1
    fi
  fi
  if [[ $rc -ne 0 ]]; then
    OVERALL_FAILED=1
    if [[ $failed -eq 0 ]]; then
      failed=1
    fi
  fi

  TIER_PASSED[$tier]=$((TIER_PASSED[$tier] + passed))
  TIER_FAILED[$tier]=$((TIER_FAILED[$tier] + failed))
}

run_cargo_test_target() {
  local tier="$1"
  local target="$2"
  shift 2
  local extra_args=("$@")
  local test_file="$RUST_TESTS_DIR/${target}.rs"

  if [[ ! -f "$test_file" ]]; then
    echo "[Tier $tier] MISSING test target: $test_file" >&2
    TIER_RAN[$tier]=1
    TIER_FAILED[$tier]=$((TIER_FAILED[$tier] + 1))
    OVERALL_FAILED=1
    return
  fi

  echo "==> [Tier $tier] Running cargo test --test $target${extra_args[*]+ ${extra_args[*]}}"
  local out
  local rc=0
  out="$(cd "$REPO_ROOT" && cargo test --manifest-path "$RUST_MANIFEST" --test "$target" ${extra_args[@]+"${extra_args[@]}"} -- --test-threads=1 2>&1)" || rc=$?
  echo "$out"
  record_cargo_output "$tier" "$out" "$rc"
}

run_tauri_test_target() {
  local tier="$1"
  local target="$2"
  shift 2
  local extra_args=("$@")
  local test_file="$TAURI_TESTS_DIR/${target}.rs"

  if [[ ! -f "$test_file" ]]; then
    echo "[Tier $tier] MISSING Tauri test target: $test_file" >&2
    TIER_RAN[$tier]=1
    TIER_FAILED[$tier]=$((TIER_FAILED[$tier] + 1))
    OVERALL_FAILED=1
    return
  fi

  echo "==> [Tier $tier] Running cargo test (tauri) --test $target${extra_args[*]+ ${extra_args[*]}}"
  local out
  local rc=0
  out="$(cd "$REPO_ROOT" && cargo test --manifest-path "$TAURI_MANIFEST" --test "$target" --offline ${extra_args[@]+"${extra_args[@]}"} -- --test-threads=1 2>&1)" || rc=$?
  echo "$out"
  record_cargo_output "$tier" "$out" "$rc"
}

run_node_test_file() {
  local tier="$1"
  local filename="$2"
  local script_path="$WEB_DIR/$filename"

  if [[ ! -f "$script_path" ]]; then
    echo "[Tier $tier] MISSING web/packaging test file: $script_path" >&2
    TIER_RAN[$tier]=1
    TIER_FAILED[$tier]=$((TIER_FAILED[$tier] + 1))
    OVERALL_FAILED=1
    return
  fi

  if [[ ! -f "$TSX_LOADER" ]]; then
    echo "[Tier $tier] MISSING tsx loader: $TSX_LOADER" >&2
    TIER_RAN[$tier]=1
    TIER_FAILED[$tier]=$((TIER_FAILED[$tier] + 1))
    OVERALL_FAILED=1
    return
  fi

  echo "==> [Tier $tier] Running node --import tsx --test $filename"
  local out
  local rc=0
  out="$(cd "$REPO_ROOT" && node --import "$TSX_LOADER" --test --test-reporter=tap --test-concurrency=1 "$script_path" 2>&1)" || rc=$?
  echo "$out"
  record_node_output "$tier" "$out" "$rc"
}

echo "WorldTree E2E Runner (tier=$TIER, suite=$SUITE)"
echo "Using cargo: $(command -v cargo) ($(cargo --version 2>/dev/null || echo unknown))"
echo "Using rustc: $(command -v rustc) ($(rustc --version 2>/dev/null || echo unknown))"
echo "Using TMPDIR: $TMPDIR"

# Sequential pre-builds (avoids Cargo lock contention across suites)
if should_run_suite "core" || should_run_suite "mobile"; then
  echo "==> Building worldtree-cli binary for CLI E2E tests..."
  if ! (cd "$REPO_ROOT" && cargo build --offline -p worldtree-cli); then
    echo "ERROR: Failed to build worldtree-cli" >&2
    OVERALL_FAILED=1
  fi
  export WORLDTREE_CLI_BIN="$REPO_ROOT/target/debug/worldtree-cli"
fi

if should_run_suite "desktop"; then
  echo "==> Building worldtree-desktop binary for Desktop E2E tests..."
  if ! (cd "$REPO_ROOT" && cargo build --offline -p worldtree-desktop); then
    echo "ERROR: Failed to build worldtree-desktop" >&2
    OVERALL_FAILED=1
  fi
  export WORLDTREE_DESKTOP_BIN="$REPO_ROOT/target/debug/worldtree-desktop"
fi

if should_run_suite "mobile"; then
  echo "==> Building tauri_ipc_harness binary for Mobile E2E tests..."
  if ! (cd "$REPO_ROOT" && cargo build --manifest-path "$TAURI_MANIFEST" --bin tauri_ipc_harness --offline); then
    echo "ERROR: Failed to build tauri_ipc_harness" >&2
    OVERALL_FAILED=1
  fi
  export TAURI_IPC_HARNESS_BIN="$SCRIPT_DIR/tauri/target/debug/tauri_ipc_harness"
fi

if should_run_suite "packaging"; then
  echo "==> Building release worldtree-desktop & worldtree-cli for Packaging E2E tests..."
  if ! (cd "$REPO_ROOT" && cargo build --release --offline -p worldtree-desktop -p worldtree-cli); then
    echo "ERROR: Failed to build release binaries for packaging" >&2
    OVERALL_FAILED=1
  fi
  export WORLDTREE_RELEASE_CLI_BIN="$REPO_ROOT/target/release/worldtree-cli"
  export WORLDTREE_RELEASE_DESKTOP_BIN="$REPO_ROOT/target/release/worldtree-desktop"
fi

# Tier 1 (85 tests: core 40, desktop 20, mobile 10, packaging 15)
if should_run_tier "1"; then
  if should_run_suite "core"; then
    run_cargo_test_target 1 "tier1_core_cli"
    run_cargo_test_target 1 "tier1_git_api_mock"
  fi
  if should_run_suite "desktop"; then
    run_cargo_test_target 1 "tier1_desktop" --features desktop
  fi
  if should_run_suite "mobile"; then
    run_tauri_test_target 1 "tier1_tauri"
    run_node_test_file 1 "tier1_mobile.mjs"
  fi
  if should_run_suite "packaging"; then
    run_node_test_file 1 "tier1_packaging.mjs"
  fi
fi

# Tier 2 (85 tests: core 40, desktop 20, mobile 10, packaging 15)
if should_run_tier "2"; then
  if should_run_suite "core"; then
    run_cargo_test_target 2 "tier2_core_boundaries"
  fi
  if should_run_suite "desktop"; then
    run_cargo_test_target 2 "tier2_desktop_boundaries" --features desktop
  fi
  if should_run_suite "mobile"; then
    run_tauri_test_target 2 "tier2_tauri_boundaries"
    run_node_test_file 2 "tier2_mobile_boundaries.mjs"
  fi
  if should_run_suite "packaging"; then
    run_node_test_file 2 "tier2_packaging_boundaries.mjs"
  fi
fi

# Tier 3 (20 tests: core 8, desktop 4, mobile 4, packaging 4)
if should_run_tier "3"; then
  if should_run_suite "core"; then
    run_cargo_test_target 3 "tier3_core_pairwise"
  fi
  if should_run_suite "desktop"; then
    run_cargo_test_target 3 "tier3_desktop_pairwise" --features desktop
  fi
  if should_run_suite "mobile"; then
    run_tauri_test_target 3 "tier3_tauri_pairwise"
    run_node_test_file 3 "tier3_mobile_pairwise.mjs"
  fi
  if should_run_suite "packaging"; then
    run_node_test_file 3 "tier3_packaging_pairwise.mjs"
  fi
fi

# Tier 4 (10 tests: core 7, desktop 1, mobile 1, packaging 1)
if should_run_tier "4"; then
  if should_run_suite "core"; then
    run_cargo_test_target 4 "tier4_core_scenarios"
  fi
  if should_run_suite "desktop"; then
    run_cargo_test_target 4 "tier4_desktop_scenarios" --features desktop
  fi
  if should_run_suite "mobile"; then
    run_node_test_file 4 "tier4_mobile_scenarios.mjs"
  fi
  if should_run_suite "packaging"; then
    run_node_test_file 4 "tier4_packaging_scenarios.mjs"
  fi
fi

TOTAL_PASSED=$((TIER_PASSED[1] + TIER_PASSED[2] + TIER_PASSED[3] + TIER_PASSED[4]))
TOTAL_FAILED=$((TIER_FAILED[1] + TIER_FAILED[2] + TIER_FAILED[3] + TIER_FAILED[4]))

echo ""
echo "============================================================"
echo "WorldTree / KnowledgeMap E2E Summary"
echo "Filter: tier=$TIER | suite=$SUITE"
echo "------------------------------------------------------------"
printf "%-8s | %8s | %8s | %s\n" "Tier" "Passed" "Failed" "Status"
echo "---------+----------+----------+--------"
for t in 1 2 3 4; do
  if [[ ${TIER_RAN[$t]} -eq 0 ]]; then
    status="SKIP"
  elif [[ ${TIER_FAILED[$t]} -gt 0 ]]; then
    status="FAIL"
  elif [[ ${TIER_PASSED[$t]} -eq 0 ]]; then
    status="FAIL"
    OVERALL_FAILED=1
  else
    status="PASS"
  fi
  printf "Tier %-3s | %8d | %8d | %s\n" "$t" "${TIER_PASSED[$t]}" "${TIER_FAILED[$t]}" "$status"
done
echo "---------+----------+----------+--------"
if [[ $OVERALL_FAILED -eq 0 && $TOTAL_FAILED -eq 0 && $TOTAL_PASSED -gt 0 ]]; then
  FINAL_STATUS="PASS"
else
  FINAL_STATUS="FAIL"
fi
printf "%-8s | %8d | %8d | %s\n" "Total" "$TOTAL_PASSED" "$TOTAL_FAILED" "$FINAL_STATUS"
echo "============================================================"

if [[ "$FINAL_STATUS" != "PASS" ]]; then
  exit 1
fi
exit 0
