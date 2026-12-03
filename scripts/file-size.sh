#!/bin/sh
# Fail when a .rs file passes LIMIT lines — past that, split x.rs into x.rs + x/
# (see fael-core/src/query/). Big files already here may shrink, never grow.
set -eu
LIMIT=400
# ponytail: ratchet — path + today's size; delete the line once the file is split
ALLOW='
fael-crew/src/agent.rs 517
fael-crew/src/apply.rs 404
fael-crew/src/board_tests.rs 444
fael-crew/src/board.rs 1218
fael-crew/src/brief_tests.rs 653
fael-crew/src/brief.rs 522
fael-crew/src/chunk_tests.rs 520
fael-crew/src/chunk.rs 453
fael-crew/src/cli/board.rs 558
fael-crew/src/cli/chunk_run.rs 958
fael-crew/src/cli/chunk_scope.rs 576
fael-crew/src/cli/chunk.rs 520
fael-crew/src/handoff_tests.rs 578
fael-crew/src/handoff.rs 415
fael-crew/src/owner.rs 409
fael-crew/src/start_tests.rs 813
fael-crew/src/start.rs 732
fael-crew/tests/top/board_shape.rs 431
fael-crew/tests/top/board.rs 456
fael-crew/tests/top/chunk_status.rs 444
fael-crew/tests/top/chunk.rs 492
fael-crew/tests/top/done_scope.rs 463
fael-crew/tests/top/start_gates.rs 515
'
cd "$(dirname "$0")/.."
find fael-core/src fael-core/tests fael/src fael/tests fael-crew/src fael-crew/tests -name '*.rs' -exec wc -l {} + |
  ALLOW="$ALLOW" awk -v limit="$LIMIT" '
    BEGIN { n = split(ENVIRON["ALLOW"], a, "\n"); for (i = 1; i <= n; i++) if (split(a[i], p, " ") == 2) cap[p[1]] = p[2] }
    $2 == "total" { next }
    { max = ($2 in cap) ? cap[$2] : limit }
    $1 > max { printf "%s: %d lines (max %d) — split it, see AGENTS.md\n", $2, $1, max; bad = 1 }
    END { exit bad }'
