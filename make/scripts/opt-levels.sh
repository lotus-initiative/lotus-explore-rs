#!/usr/bin/env bash
# The optimisation level is declared in four places (`Cargo.toml`,
# `Dioxus.toml`, `make/*.toml`, and `Dockerfile`), and `dx` passes
# `--rustc-args=-Copt-level=` last, so the task/container arg wins over
# `[profile.release]` if they ever disagree.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

profile=$(sed -n 's/^opt-level = "\(.\)"/\1/p' Cargo.toml | head -1)
wasmopt=$(sed -n '/^\[web.wasm_opt\]/,/^\[/ s/^level = "\(.\)"/\1/p' apps/lotus-explore-rs/Dioxus.toml | head -1)
# Only non-comment lines so prose naming `-Copt-level=` is ignored.
levels=$(grep -hv '^\s*#' make/*.toml | grep -ho -- '-Copt-level=.' | sed 's/.*=//' | sort -u | tr '\n' ' ')
docker_levels=$(grep -hv '^\s*#' Dockerfile | grep -ho -- '-Copt-level=.' | sed 's/.*=//' | sort -u | tr '\n' ' ')

printf 'Cargo.toml [profile.release]   opt-level = %s\n' "$profile"
printf 'Dioxus.toml [web.wasm_opt]     level     = %s\n' "$wasmopt"
printf 'make/*.toml --rustc-args                 = %s\n' "${levels% }"
printf 'Dockerfile --rustc-args                  = %s\n' "${docker_levels% }"
fail=0
[ -n "$profile" ] || { echo "MISMATCH: no opt-level found in Cargo.toml" >&2; fail=1; }
[ -n "$wasmopt" ] || { echo "MISMATCH: no level found in Dioxus.toml" >&2; fail=1; }
[ "$profile" = "$wasmopt" ] || { echo "MISMATCH: wasm_opt level '$wasmopt' != profile opt-level '$profile'" >&2; fail=1; }
[ "$(printf '%s' "$levels" | wc -w | tr -d ' ')" -eq 1 ] || { echo "MISMATCH: more than one -Copt-level is passed in make/*.toml: $levels" >&2; fail=1; }
[ "${levels% }" = "$profile" ] || { echo "MISMATCH: make/*.toml -Copt-level='${levels% }' != profile '$profile'" >&2; fail=1; }
[ "$(printf '%s' "$docker_levels" | wc -w | tr -d ' ')" -eq 1 ] || { echo "MISMATCH: expected one -Copt-level in Dockerfile, got: $docker_levels" >&2; fail=1; }
[ "${docker_levels% }" = "$profile" ] || { echo "MISMATCH: Dockerfile -Copt-level='${docker_levels% }' != profile '$profile'" >&2; fail=1; }
exit $fail
