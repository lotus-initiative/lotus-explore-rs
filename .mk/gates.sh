# shellcheck shell=bash
# Layer 3: Individual gate command handlers (inner-loop, hygiene, security,
# supply-chain, and ratchet gates).

run_for_affected_packages() {
    local subcmd="$1" empty_mode="$2" empty_msg="$3" base names p
    shift 3
    if base="$(base_ref)"; then
        local -a pkgs=()
        names="$(affected_packages "$base")"
        while IFS= read -r p; do [ -n "$p" ] && pkgs+=("$p"); done <<<"$names"
        if [ "${#pkgs[@]}" -eq 0 ]; then
            if [ "$empty_mode" = skip ]; then skip "$empty_msg against $base"; fi
            echo "[skip] $empty_msg against $base"
            return 0
        fi
        "$0" "$subcmd" "${pkgs[@]/#/--package=}" "$@"
    else
        "$0" "$subcmd" "$@"
    fi
}

cmd_check() {
    "$0" fmt
    "$0" tombi
    "$0" typos
    "$0" lint "$@"
}

cmd_check_changed() {
    "$0" fmt
    "$0" tombi
    "$0" typos
    run_for_affected_packages lint echo "lint: no affected Rust packages" "$@"
}

# shellcheck disable=SC2154  # TOMBI_VERSION from mk.versions
cmd_fix() {
    cargo fmt
    require tombi "$TOMBI_VERSION"
    tombi format
    need typos-cli
    typos --write-changes || true
    cargo clippy --workspace --all-targets --all-features --locked --fix --allow-dirty --allow-staged -- -D warnings
}

cmd_test_fast() {
    local -a scope=(--workspace)
    if has_pkg_flag "$@"; then scope=(); fi
    if command -v cargo-nextest >/dev/null 2>&1; then
        cargo nextest run ${scope[@]+"${scope[@]}"} --all-features --locked --no-tests=pass "$@"
    else
        cargo test ${scope[@]+"${scope[@]}"} --lib --bins --tests --all-features --locked "$@"
    fi
}

cmd_test_changed() {
    run_for_affected_packages test-fast skip "no affected Rust packages" "$@"
}

cmd_watch() {
    if command -v bacon >/dev/null 2>&1; then
        bacon "${1:-check}"
    elif command -v cargo-watch >/dev/null 2>&1; then
        cargo watch -s "./mk ${1:-check}"
    else
        die "install bacon (cargo binstall bacon) or cargo-watch to use ./mk watch"
    fi
}

cmd_bench() { cargo bench --workspace --all-features --locked --no-run "$@"; }

# shellcheck disable=SC2154  # RUST_NIGHTLY from mk.versions
cmd_udeps() {
    command -v cargo-udeps >/dev/null 2>&1 || skip "cargo-udeps not installed (./mk machete covers unused deps in ci)"
    cargo "+$RUST_NIGHTLY" udeps --workspace --all-targets --all-features --locked
}

cmd_actions() {
    [ -d .github ] || skip "no .github directory"
    need zizmor
    zizmor --offline .github
}

# shellcheck disable=SC2154  # SHELLCHECK_VERSION from mk.versions
cmd_shell() {
    require shellcheck "$SHELLCHECK_VERSION"
    local f files
    local -a scripts=()
    files="$(git ls-files)"
    while IFS= read -r f; do
        [ -f "$f" ] || continue
        case "$f" in
            *.sh) scripts+=("$f") ;;
            *) if head -n1 "$f" 2>/dev/null | grep -Eq '^#!.*[/ ](bash|sh)([[:space:]]|$)'; then scripts+=("$f"); fi ;;
        esac
    done <<<"$files"
    [ "${#scripts[@]}" -gt 0 ] || skip "no shell scripts"
    shellcheck --external-sources --severity=style "${scripts[@]}"
}

# Every allowed lint as `[lints.table] lint`, sorted, the same for workspace and single-crate tables.
lint_allows() {
    awk '/^\[(workspace\.)?lints\./{s=$1;sub(/workspace\./,"",s);next} /^\[/{s=""}
        s && $0 !~ /^[[:space:]]*#/ && /[[:space:]]*=[[:space:]]*["'\'']allow["'\'']/{sub(/^[[:space:]]*/,"");sub(/[[:space:]]*=.*/,"");print s, $0}' | LC_ALL=C sort -u
}

ratchet_old_value() {
    sed -n "s/^$1=\"*\([0-9][0-9]*\)\"*.*/\1/p" <<<"$2" | tail -1
}

# shellcheck disable=SC2154  # ratchet vars from mk/mk.local
validate_ratchet_inputs() {
    [[ "$COVERAGE_FAIL_UNDER_LINES" =~ ^[0-9]+$ ]] && [ "$COVERAGE_FAIL_UNDER_LINES" -le 100 ] ||
        die "COVERAGE_FAIL_UNDER_LINES must be an integer 0..=100, got '$COVERAGE_FAIL_UNDER_LINES'"
    local key
    for key in ECHOES_MAX_APPROXIMATE ECHOES_MAX_REUSE MAX_RUST_FILE_LINES; do
        [[ "${!key}" =~ ^[0-9]+$ ]] || die "$key must be a non-negative integer, got '${!key}'"
    done
}

# shellcheck disable=SC2154  # ratchet vars from mk/mk.local
cmd_ratchet() {
    validate_ratchet_inputs
    local base mb base_cargo new_allows base_local old key
    base="$(base_ref)" || skip "no base branch to compare with (set MK_BASE)"
    mb="$(merge_base "$base")"
    base_cargo="$(git show "$mb:./Cargo.toml" 2>/dev/null || true)"
    if grep -Eq '^\[(workspace\.)?lints\.' <<<"$base_cargo"; then
        new_allows="$(LC_ALL=C comm -13 <(lint_allows <<<"$base_cargo") <(lint_allows <Cargo.toml))"
        [ -z "$new_allows" ] ||
            die "Cargo.toml has new lint allows (use #[expect(.., reason)] at the site): $new_allows"
    fi
    base_local="$(git show "$mb:./mk.local" 2>/dev/null || true)"
    old="$(ratchet_old_value COVERAGE_FAIL_UNDER_LINES "$base_local")"
    if [ -z "$old" ] && git cat-file -e "$mb:./mk" 2>/dev/null; then old=100; fi
    if [ -n "$old" ] && [ "$COVERAGE_FAIL_UNDER_LINES" -lt "$old" ]; then
        die "COVERAGE_FAIL_UNDER_LINES went down from $old to $COVERAGE_FAIL_UNDER_LINES"
    fi
    for key in ECHOES_MAX_APPROXIMATE ECHOES_MAX_REUSE; do
        old="$(ratchet_old_value "$key" "$base_local")"
        if [ -z "$old" ] && git cat-file -e "$mb:./.echoes.toml" 2>/dev/null; then old=0; fi
        if [ -n "$old" ] && [ "${!key}" -gt "$old" ]; then die "$key went up from $old to ${!key}"; fi
    done
    old="$(ratchet_old_value MAX_RUST_FILE_LINES "$base_local")"
    if [ -n "$old" ] && [ "$old" -gt 0 ]; then
        if [ "$MAX_RUST_FILE_LINES" -eq 0 ] || [ "$MAX_RUST_FILE_LINES" -gt "$old" ]; then
            die "MAX_RUST_FILE_LINES weakened from $old to $MAX_RUST_FILE_LINES"
        fi
    fi
}

# shellcheck disable=SC2154  # MAX_RUST_FILE_LINES from mk/mk.local
cmd_file_sizes() {
    [[ "$MAX_RUST_FILE_LINES" =~ ^[0-9]+$ ]] || die "MAX_RUST_FILE_LINES must be a non-negative integer, got '$MAX_RUST_FILE_LINES'"
    [ "$MAX_RUST_FILE_LINES" -gt 0 ] || skip "MAX_RUST_FILE_LINES=0 (opt in via mk.local)"
    local f lines bad=0
    while IFS= read -r -d '' f; do
        [ -f "$f" ] || continue
        lines="$(wc -l <"$f" | tr -d ' ')"
        if [ "$lines" -gt "$MAX_RUST_FILE_LINES" ]; then
            echo "oversized Rust file ($lines > $MAX_RUST_FILE_LINES lines): $f"
            bad=1
        fi
    done < <(git ls-files -z '*.rs')
    [ "$bad" = 0 ] || die "Rust file(s) exceed MAX_RUST_FILE_LINES=$MAX_RUST_FILE_LINES"
}

# shellcheck disable=SC2154  # MAX_TRACKED_FILE_KB from mk/mk.local
cmd_large_files() {
    [[ "$MAX_TRACKED_FILE_KB" =~ ^[0-9]+$ ]] || die "MAX_TRACKED_FILE_KB must be a non-negative integer, got '$MAX_TRACKED_FILE_KB'"
    [ "$MAX_TRACKED_FILE_KB" -gt 0 ] || skip "MAX_TRACKED_FILE_KB=0 (disabled)"
    local max_bytes=$((MAX_TRACKED_FILE_KB * 1024)) f bytes attr base bad=0 staged=0
    if [ "${1:-}" = "--staged" ]; then staged=1; fi
    local -a files=()
    if [ "$staged" = 1 ]; then
        while IFS= read -r f; do [ -n "$f" ] && files+=("$f"); done < <(git diff --cached --name-only --diff-filter=AM)
    else
        base="$(base_ref)" || skip "no base branch to compare with (set MK_BASE)"
        while IFS= read -r f; do [ -n "$f" ] && files+=("$f"); done < <(git_changed_files "$base")
    fi
    for f in ${files[@]+"${files[@]}"}; do
        [ -f "$f" ] || continue
        attr="$(git check-attr filter -- "$f" 2>/dev/null || true)"
        if [[ "$attr" == *": filter: lfs" ]]; then continue; fi
        bytes="$(wc -c <"$f" | tr -d ' ')"
        if [ "$bytes" -gt "$max_bytes" ]; then
            echo "oversized non-LFS file ($((bytes / 1024)) KiB > ${MAX_TRACKED_FILE_KB} KiB): $f"
            bad=1
        fi
    done
    [ "$bad" = 0 ] || die "non-LFS file(s) exceed MAX_TRACKED_FILE_KB=$MAX_TRACKED_FILE_KB"
}

# shellcheck disable=SC2154  # CONVENTIONAL_COMMIT_RE from .mk/catalog.sh
cmd_commits() {
    local subject author body rec base mb bad=0
    local bad_author_re='^(--get|Claude|Jcode)$'
    local ai_trailer_re='^Co-Authored-By:.*(noreply@anthropic\.com|Claude|Copilot|noreply@openai\.com)'
    if [ $# -gt 0 ] && [ -f "$1" ]; then
        subject="$(grep -v '^#' "$1" | head -1 || true)"
        grep -Eq "$CONVENTIONAL_COMMIT_RE" <<<"$subject" || die "not a conventional commit: $subject"
        if grep -Eiq "$ai_trailer_re" "$1"; then
            die "AI Co-Authored-By trailer is forbidden in commit messages"
        fi
        return 0
    fi
    base="$(base_ref)" || skip "no base branch to compare with (set MK_BASE)"
    mb="$(merge_base "$base")"
    while IFS= read -r -d $'\x1e' rec; do
        rec="${rec#"${rec%%[![:space:]]*}"}"
        [ -n "$rec" ] || continue
        author="$(printf '%s' "$rec" | awk -F $'\x1f' '{print $1}')"
        subject="$(printf '%s' "$rec" | awk -F $'\x1f' '{print $2}')"
        body="$(printf '%s' "$rec" | awk -F $'\x1f' '{for(i=3;i<=NF;i++) printf "%s%s", (i>3?FS:""), $i}')"
        if ! grep -Eq "$CONVENTIONAL_COMMIT_RE" <<<"$subject"; then
            echo "not a conventional commit: $subject"
            bad=1
        fi
        if grep -Eq "$bad_author_re" <<<"$author"; then
            echo "disallowed commit author '$author' on: $subject"
            bad=1
        fi
        if grep -Eiq "$ai_trailer_re" <<<"$body"; then
            echo "disallowed AI Co-Authored-By trailer on: $subject"
            bad=1
        fi
    done < <(git log --no-merges --format='%an%x1f%s%x1f%b%x1e' "$mb..HEAD")
    [ "$bad" = 0 ]
}

cmd_fmt() { cargo fmt -- --check; }

# shellcheck disable=SC2154  # TOMBI_VERSION from mk.versions
cmd_tombi() {
    require tombi "$TOMBI_VERSION"
    tombi format --check
    # Also fails on a config tombi cannot parse (format only warns and uses defaults).
    tombi lint --error-on-warnings
}

cmd_typos() { need typos-cli; typos; }

cmd_lint() {
    local -a scope=(--workspace)
    if has_pkg_flag "$@"; then scope=(); fi
    cargo clippy ${scope[@]+"${scope[@]}"} --all-targets --all-features --locked "$@" -- -D warnings
}

cmd_lints_inherit() {
    local sec manifest manifests missing=0
    if ! grep -q '^\[workspace\.lints' Cargo.toml; then
        for sec in clippy rust rustdoc; do
            grep -q "^\[lints\.$sec\]" Cargo.toml || die "Cargo.toml is missing [lints.$sec]"
        done
        return 0
    fi
    for sec in clippy rust rustdoc; do
        grep -q "^\[workspace\.lints\.$sec\]" Cargo.toml || die "Cargo.toml is missing [workspace.lints.$sec]"
    done
    manifests="$(meta_py manifests --locked)"
    while IFS= read -r manifest; do
        awk '/^\[lints\]/{s=1;next} /^\[/{s=0} s && /^workspace *= *true/{f=1} END{exit !f}' "$manifest" ||
            { echo "missing '[lints] workspace = true' in $manifest"; missing=1; }
    done <<<"$manifests"
    [ "$missing" = 0 ]
}

cmd_test() {
    need cargo-nextest
    local -a nextest_args=(--workspace --all-features --locked --no-tests=pass)
    if [ -n "${CI:-}" ] && [ -f .config/nextest.toml ] && grep -Eq '^\[profile\.ci\]' .config/nextest.toml; then
        nextest_args+=(--profile ci)
    fi
    cargo nextest run "${nextest_args[@]}" "$@"
    if meta_py has-lib --locked; then cargo test --workspace --doc --all-features --locked; fi
}

cmd_doc() { RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --document-private-items --locked; }
cmd_deny() { need cargo-deny; cargo deny --all-features --locked check; }
cmd_audit() { need cargo-audit; cargo audit --deny warnings; }
cmd_machete() { need cargo-machete; cargo machete; }

# Checks each crate on the rust-version it declares.
cmd_msrv() {
    local msrvs v names active_rustc=""
    local -a pkgs
    msrvs="$(meta_py msrv --locked)"
    [ -n "$msrvs" ] || die "set rust-version in Cargo.toml"
    if [ "${MK_NESTED:-0}" = 1 ] && [ "${MK_LINT_PASSED:-0}" = 1 ]; then
        active_rustc="$(rustc --version 2>/dev/null | awk '{print $2}')"
        [ "${msrvs%% *}" != "$active_rustc" ] || [[ "$msrvs" == *$'\n'* ]] || skip "already verified by lint on rustc $active_rustc"
    fi
    while read -r v names; do
        if [ "$v" = "$active_rustc" ]; then continue; fi
        rustup run "$v" true 2>/dev/null || die "MSRV toolchain $v is not installed; run ./mk setup"
        read -ra pkgs <<<"$names"
        cargo "+$v" check "${pkgs[@]/#/--package=}" --all-targets --all-features --locked
    done <<<"$msrvs"
}

echoes_metric() {
    grep -oE "[0-9]+ $2" <<<"$1" | head -1 | cut -d' ' -f1
}

# shellcheck disable=SC2154  # ECHOES_MAX_* from mk/mk.local
cmd_echoes() {
    need echoes
    local key rc=0 out exact approximate reuse
    for key in 'functions = true' 'context-blocks = true' 'fail-on-findings = true'; do
        grep -q "^$key" .echoes.toml 2>/dev/null || die ".echoes.toml must set '$key'"
    done
    grep -Eq '^depth = [1-9]' .echoes.toml || die ".echoes.toml must set [context-dependencies] depth > 0"
    if [ "${GITHUB_ACTIONS:-}" = true ]; then set -- --github "$@"; fi
    out="$(cargo echoes --all-targets --config .echoes.toml --no-fail "$@" 2>&1)" || rc=$?
    printf '%s\n' "$out"
    [ "$rc" = 0 ] || die "echoes could not complete its analysis (exit $rc)"
    exact="$(echoes_metric "$out" "duplicated groups")"
    approximate="$(echoes_metric "$out" "approximate groups")"
    reuse="$(echoes_metric "$out" "dependency reuse")"
    [ -n "$exact" ] && [ -n "$approximate" ] && [ -n "$reuse" ] || die "could not read the echoes summary"
    [ "$exact" = 0 ] || die "$exact exact duplicate group(s): delete all but one copy"
    [ "$approximate" -le "$ECHOES_MAX_APPROXIMATE" ] ||
        die "$approximate approximate duplicate groups, more than ECHOES_MAX_APPROXIMATE=$ECHOES_MAX_APPROXIMATE in mk.local"
    [ "$reuse" -le "$ECHOES_MAX_REUSE" ] ||
        die "$reuse dependency reuse opportunities, more than ECHOES_MAX_REUSE=$ECHOES_MAX_REUSE in mk.local"
    if [ "$approximate" -lt "$ECHOES_MAX_APPROXIMATE" ] || [ "$reuse" -lt "$ECHOES_MAX_REUSE" ]; then
        echo "note: lower the echoes ratchet in mk.local to approximate=$approximate reuse=$reuse (./mk echoes-baseline)"
    fi
}

cmd_echoes_baseline() {
    local out approximate reuse kv
    out="$(MK_NESTED=0 "$0" echoes 2>&1 || true)"
    approximate="$(echoes_metric "$out" "approximate groups")"
    reuse="$(echoes_metric "$out" "dependency reuse")"
    [ -n "$approximate" ] && [ -n "$reuse" ] || die "could not read the echoes summary"
    for kv in "ECHOES_MAX_APPROXIMATE=$approximate" "ECHOES_MAX_REUSE=$reuse"; do
        upsert_kv_line mk.local "${kv%%=*}" "${kv#*=}"
    done
    echo "echoes ratchet: approximate=$approximate reuse=$reuse (mk.local)"
}

cmd_refquiem() {
    need refquiem
    local key arg has_range=0 base mb
    [ "$(git rev-parse --is-shallow-repository)" = false ] || die "refquiem needs full git history (fetch-depth: 0)"
    for key in 'scan-commented-code = true' 'level = "deny"'; do
        grep -q "^$key" .refquiem.toml 2>/dev/null || die ".refquiem.toml must set '$key'"
    done
    ! grep -Eq '^since *=' .refquiem.toml || die ".refquiem.toml must not truncate history with 'since'"
    if [ "${GITHUB_ACTIONS:-}" = true ]; then set -- --github "$@"; fi
    cargo refquiem --config .refquiem.toml "$@"
    for arg in "$@"; do
        case "$arg" in --base | --base=* | --since | --since=*) has_range=1 ;; esac
    done
    if [ "$has_range" = 0 ] && base="$(base_ref)"; then
        mb="$(merge_base "$base")"
        if [ "$mb" != "$(git rev-parse HEAD)" ] || ! git diff --quiet HEAD; then
            cargo refquiem --config .refquiem.toml --base "$mb" "$@"
        fi
    fi
}

# shellcheck disable=SC2154  # MODULA_PACKAGES from mk/mk.local
modula_packages_in_scope() {
    if [ "${#MODULA_PACKAGES[@]}" -gt 0 ]; then
        printf '%s\n' "${MODULA_PACKAGES[@]}"
    else
        meta_py packages --locked
    fi
}

modula_translate_args() {
    local expect_pkg=0 arg
    _MK_MODULA_ARGS=()
    for arg in "$@"; do
        if [ "$expect_pkg" = 1 ]; then
            _MK_MODULA_ARGS+=("$arg")
            expect_pkg=0
            continue
        fi
        case "$arg" in
            -p)
                _MK_MODULA_ARGS+=(--package)
                expect_pkg=1
                ;;
            -p=*) _MK_MODULA_ARGS+=("--package=${arg#-p=}") ;;
            *) _MK_MODULA_ARGS+=("$arg") ;;
        esac
    done
}

run_modula_for_packages() {
    local pkg count=0 failed=0
    local -a args=("$@")
    while IFS= read -r pkg; do
        [ -n "$pkg" ] || continue
        count=$((count + 1))
        echo "modula: $pkg"
        cargo modula --package "$pkg" "${args[@]}" || failed=1
    done
    [ "$count" -gt 0 ] || die "no packages in modula scope"
    return "$failed"
}

check_modula_sysroot() {
    local sysroot
    sysroot="$(rustc --print sysroot 2>/dev/null)" || die "could not locate rustc sysroot"
    [ -d "$sysroot/lib/rustlib/src/rust/library" ] ||
        die "rust-src component is missing on active toolchain; run ./mk setup"
}

cmd_modula() {
    require_modula
    local key arg has_base=0 base mb cfg_changed touched scope_pkgs selected
    local -a args=() extra=()
    for key in 'new-cycle = "deny"' 'over-exposed = "deny"'; do
        grep -q "^$key" .modula.toml 2>/dev/null || die ".modula.toml must set '$key'"
    done
    check_modula_sysroot
    modula_translate_args "$@"
    args=("${_MK_MODULA_ARGS[@]}")
    for arg in "${args[@]}"; do
        case "$arg" in
            --base | --base=*) has_base=1 ;;
        esac
    done
    if has_pkg_flag "${args[@]}"; then
        if [ "$has_base" = 0 ]; then
            base="$(base_ref)" || skip "no base branch to compare with (set MK_BASE)"
            mb="$(merge_base "$base")"
            extra=(--base "$mb")
            if [ "${GITHUB_ACTIONS:-}" = true ]; then extra+=(--github); fi
        fi
        cargo modula "${extra[@]}" "${args[@]}"
        return
    fi
    scope_pkgs="$(modula_packages_in_scope)"
    if [ "$has_base" = 1 ]; then
        run_modula_for_packages "${args[@]}" <<<"$scope_pkgs"
        return
    fi
    base="$(base_ref)" || skip "no base branch to compare with (set MK_BASE)"
    mb="$(merge_base "$base")"
    cfg_changed="$(git_changed_files "$base" -- .modula.toml)"
    if [ -n "$cfg_changed" ]; then
        selected="$scope_pkgs"
    else
        touched="$(changed_rust_packages "$base")"
        selected="$(LC_ALL=C comm -12 <(LC_ALL=C sort -u <<<"$touched") <(LC_ALL=C sort -u <<<"$scope_pkgs") | awk 'NF')"
    fi
    [ -n "$selected" ] ||
        skip "no Rust or .modula.toml changes in modula scope against $base (run './mk modula-audit' to score the full workspace)"
    extra=(--base "$mb")
    if [ "${GITHUB_ACTIONS:-}" = true ]; then extra+=(--github); fi
    run_modula_for_packages "${extra[@]}" "${args[@]}" <<<"$selected"
}

cmd_modula_audit() {
    require_modula
    check_modula_sysroot
    local scope_pkgs
    local -a args=()
    modula_translate_args "$@"
    args=("${_MK_MODULA_ARGS[@]}")
    if has_pkg_flag "${args[@]}"; then
        cargo modula "${args[@]}"
        return
    fi
    scope_pkgs="$(modula_packages_in_scope)"
    run_modula_for_packages "${args[@]}" <<<"$scope_pkgs"
}

cmd_semver() {
    need cargo-semver-checks
    local base names p
    local -a pkgs=()
    names="$(meta_py stable-libs --locked)"
    while IFS= read -r p; do [ -n "$p" ] && pkgs+=("$p"); done <<<"$names"
    [ "${#pkgs[@]}" -gt 0 ] || skip "no library crate at 1.0.0 or later; pre-1.0 crates are in development, so breaking changes are allowed"
    # Without the suffix setting git sorts v1.0.0-rc.1 after v1.0.0.
    base="$(git -c versionsort.suffix=- tag --merged HEAD --no-contains HEAD --list 'v[0-9]*' --sort=-v:refname | head -1)"
    [ -n "$base" ] || skip "no earlier v* release tag to compare against"
    cargo semver-checks "${pkgs[@]/#/--package=}" --all-features --baseline-rev "$base"
}

cmd_wasm() {
    has_wasm || skip "no wasm32 target declared in rust-toolchain.toml or Cargo.toml"
    rustup target add wasm32-unknown-unknown
    cargo check --workspace --target wasm32-unknown-unknown --all-features --locked
}
