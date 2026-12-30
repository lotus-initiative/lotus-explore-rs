# shellcheck shell=bash
# Layer 3: Nightly sweeps, release dry-run, template selftest, and fallback dispatch.

run_llvm_cov() {
    need cargo-llvm-cov
    if command -v cargo-nextest >/dev/null 2>&1; then
        cargo llvm-cov nextest --workspace --all-features --locked --no-tests=pass "$@"
    else
        cargo llvm-cov --workspace --all-features --locked "$@"
    fi
}

# shellcheck disable=SC2154  # COVERAGE_FAIL_UNDER_LINES from mk/mk.local
cmd_coverage() {
    run_llvm_cov --lcov --output-path lcov.info --fail-under-lines "$COVERAGE_FAIL_UNDER_LINES"
}

format_llvm_cov_uncovered() {
    require_python3
    python3 -B - "$@" <<'EOF'
import json, os, sys

json_path = sys.argv[1]
filt = sys.argv[2] if len(sys.argv) > 2 else ""
with open(json_path, "r", encoding="utf-8") as fh:
    data = json.load(fh)

totals = data["data"][0]["totals"]["lines"]
pct = totals["percent"]
covered = totals["covered"]
count = totals["count"]
print(f"TOTAL line coverage: {pct:.2f}% ({covered}/{count})")

root = os.path.abspath(os.getcwd()) + os.sep
rows = []
for fobj in data["data"][0].get("files", []):
    fname = fobj["filename"]
    rel = fname[len(root):] if fname.startswith(root) else fname
    if filt and filt not in rel:
        continue
    # Segments: [line, col, count, has_count, is_region_entry, is_gap_region]
    uncovered = set()
    active = False
    prev_line = None
    for seg in fobj.get("segments", []):
        line, _col, cnt, has_cnt, _is_entry, is_gap = seg[0], seg[1], seg[2], seg[3], seg[4], seg[5]
        if prev_line is not None and active:
            for ln in range(prev_line, line):
                uncovered.add(ln)
        if has_cnt and not is_gap and cnt == 0:
            uncovered.add(line)
            active = True
        else:
            active = False
        prev_line = line
    if not uncovered:
        continue
    sorted_lines = sorted(uncovered)
    ranges = []
    start = end = sorted_lines[0]
    for ln in sorted_lines[1:]:
        if ln == end + 1:
            end = ln
        else:
            ranges.append(f"{start}-{end}" if start != end else str(start))
            start = end = ln
    ranges.append(f"{start}-{end}" if start != end else str(start))
    rows.append((len(sorted_lines), rel, ", ".join(ranges[:12]) + (" ..." if len(ranges) > 12 else "")))

rows.sort(key=lambda r: (-r[0], r[1]))
if not rows:
    print("No uncovered lines matching filter." if filt else "100% covered.")
else:
    for missed, rel, rng in rows[:35]:
        print(f"  {rel} ({missed} missed): {rng}")
    if len(rows) > 35:
        print(f"  ... ({len(rows) - 35} more files with uncovered lines)")
EOF
}

cmd_coverage_uncovered() {
    local tmp
    tmp="$(mktemp -t llvm-cov-XXXXXX.json)"
    # shellcheck disable=SC2064  # expand tmp now so the trap deletes this file
    trap "rm -f '$tmp'" EXIT
    run_llvm_cov --json --output-path "$tmp" >/dev/null
    format_llvm_cov_uncovered "$tmp" "${1:-}"
}

# shellcheck disable=SC2154  # COVERAGE_FAIL_UNDER_LINES from mk/mk.local
cmd_coverage_baseline() {
    local pct
    pct="$(run_llvm_cov --summary-only | awk '/^TOTAL/{sub(/%/, "", $10); print int($10)}')"
    [ -n "$pct" ] || die "could not read line coverage"
    upsert_kv_line mk.local COVERAGE_FAIL_UNDER_LINES "\"$pct\"" \
        "# Ratchet: may only go up (./mk ratchet). Set with ./mk coverage-baseline."
    echo "COVERAGE_FAIL_UNDER_LINES: $COVERAGE_FAIL_UNDER_LINES -> $pct (the ratchet gate rejects a decrease against the base branch)"
}

cmd_powerset() { need cargo-hack; cargo hack --workspace --feature-powerset --no-dev-deps check; }

# shellcheck disable=SC2154  # RUST_NIGHTLY and MIRI_PACKAGES from mk.versions/mk.local
cmd_miri() {
    cargo "+$RUST_NIGHTLY" miri --version >/dev/null 2>&1 || die "miri on $RUST_NIGHTLY is not installed; run ./mk setup nightly"
    export MIRIFLAGS="${MIRIFLAGS:--Zmiri-disable-isolation -Zmiri-tree-borrows}"
    if [ "${#MIRI_PACKAGES[@]}" -gt 0 ]; then
        cargo "+$RUST_NIGHTLY" miri test --all-features --locked "${MIRI_PACKAGES[@]/#/--package=}"
    else
        cargo "+$RUST_NIGHTLY" miri test --workspace --all-features --locked
    fi
}

cmd_outdated() { need cargo-outdated; cargo outdated --workspace --root-deps-only --exit-code 1; }

cmd_ci_release() {
    "$0" ci
    if meta_py has-publishable --locked; then
        cargo publish --workspace --dry-run --locked
    else
        echo "[skip] publish: every crate sets publish = false"
    fi
}

cmd_selftest() {
    [ -x tests/gate_selftest.sh ] || skip "the gate selftest lives in the rusti-graben template only"
    tests/gate_selftest.sh
}

# shellcheck disable=SC2154  # LOCAL_CI_GATES, LOCAL_NIGHTLY_GATES from mk/mk.local
cmd_fallback_task() {
    local target_cmd="$1"
    shift
    if declare -F "task_$target_cmd" >/dev/null || [ -f Makefile.toml ]; then
        cargo_make "$target_cmd" "$@"
        return 0
    fi
    echo "Usage: ./mk {$(print_task_list ${LOCAL_CI_GATES[@]+"${LOCAL_CI_GATES[@]}"} ${LOCAL_NIGHTLY_GATES[@]+"${LOCAL_NIGHTLY_GATES[@]}"} | grep -v '^(' | paste -sd'|' -)}"
    return 1
}
