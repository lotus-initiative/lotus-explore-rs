#!/usr/bin/env bash
# Every tracked `.rs` file must carry both AGPL-3.0-only headers on lines 1 and 2.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
missing=0
while IFS= read -r -d '' f; do
  if ! head -1 "$f" | grep -qxF '// SPDX-License-Identifier: AGPL-3.0-only' \
     || ! head -2 "$f" | tail -1 | grep -qxF '// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project'; then
    echo "missing or misplaced SPDX header: $f" >&2
    missing=1
  fi
done < <(git ls-files -z '*.rs')
exit $missing
