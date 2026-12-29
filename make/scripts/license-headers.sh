#!/usr/bin/env bash
# Every tracked `.rs` file must carry both AGPL-3.0-only headers on lines 1 and 2.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
missing=0
while IFS= read -r -d '' f; do
  l1="" l2=""
  { IFS= read -r l1 || true; IFS= read -r l2 || true; } < "$f"
  if [ "$l1" != '// SPDX-License-Identifier: AGPL-3.0-only' ] \
     || [ "$l2" != '// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project' ]; then
    echo "missing or misplaced SPDX header: $f" >&2
    missing=1
  fi
done < <(git ls-files -z '*.rs')
exit $missing
