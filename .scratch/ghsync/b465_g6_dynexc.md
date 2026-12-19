Extracted from the gh #465 battery triage (landed 8ec8d531, 2026-12-17). triage evidence: leg runs via scripts/ce-s1-battery.sh CE_S1_LEGS=g6_dynexc against a debug ap-cli bin; classification method: A/B both arms (CPython-compiled twin vs antipythony) + git-blame of the pin window; per-leg reason now encoded in scripts/ce-s1-battery.sh known_red_reason.

## Finding (triaged)
exception-class roundtrip identity False on BOTH shapes (state.rs is_exception_class arm not holding post-gh93 heaptype)

## Acceptance
Fix so the leg passes its committed pin byte-exact, then REMOVE its row from known_red_reason (the leg joins the 22-enforcing set; CI step = scripts/ce-s1-battery.sh <debug-bin>).

## Revisit condition
Fix lanes dispatched same-day under the stretch-ladder follow-up wave (gh #465 parent tracking).