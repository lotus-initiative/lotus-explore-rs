#!/usr/bin/env bash
# Install every tool the other tasks call, at a pinned version.
#
# `cargo binstall` is used where available because compiling these from source is
# minutes each and they are prebuilt binaries. It is not a requirement:
# `cargo install --locked --version` produces the same binary, just slower, so a
# contributor without binstall gets the same set, later.
#
# Versions are pinned rather than floating. A tool that changes its output between
# releases changes what a task prints, and a task whose output is asserted on --
# `opt-levels` and the JUnit report both are -- is a task whose failure is a
# version bump rather than a defect.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

# The toolchain itself, from rust-toolchain.toml. rustup reads that file, so this
# is one line and it cannot disagree with the pin.
echo "==> toolchain"
rustup show active-toolchain || rustup toolchain install

have_binstall=false
if command -v cargo-binstall >/dev/null 2>&1; then
  have_binstall=true
fi

install_tool() {
  local crate="$1" version="$2"
  local spec="$crate@$version"
  echo "==> $spec"
  if $have_binstall; then
    # `--no-confirm` because this is a script, and a prompt nobody is there to answer
    # is a hang rather than a question.
    if cargo binstall --no-confirm "$spec"; then
      return
    fi
    echo "    binstall could not provide $spec; falling back to cargo install" >&2
  fi
  cargo install --locked "$crate" --version "$version"
}

# Lints and manifest hygiene.
install_tool cargo-edit 0.13.13     # `cargo upgrade`, `cargo add`, `cargo rm`
install_tool cargo-msrv 0.19.3       # the real MSRV, rather than the asserted one

# Supply chain.
# `cargo geiger` for transitive unsafe audit, `cargo udeps` for unused
# dependencies across cfgs (optional `./mk udeps`, separate from `./mk machete`).
install_tool cargo-geiger 0.13.0
install_tool cargo-udeps 0.1.61

# Native binary size profiling.
install_tool cargo-bloat 0.12.1

echo
echo "Installed. Also run './mk setup' for CI/gate tools (including dx). The tasks are:"
echo
./mk --list
