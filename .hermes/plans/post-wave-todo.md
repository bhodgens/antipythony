# Post-wave queue (owner directive, 2026-12-07)

After ALL of the following complete, in order:

1. All 5 stdlib leaves (gh #230/#232/#228/#226/#233) report → verify first-hand, merge each into fix-189 stack, close issues.
2. R21 (numpy SIGBUS) reports → verify, merge; classify next stop or IMPORT COMPLETES.
3. MERGE TO MAIN (owner-authorized this turn): clean detached worktree, merge fix-189 stack, re-gate on merged tree (values 53/53 + stdlib_modules 60/60 + t5 battery + gh-suites), update SIBLING-NOTICE with the 12-file conflict list (readiness audit 7914d2ae).
4. Comparative benchmark: quiet window (load <4), primitive bench suite vs CPython 3.14, fresh JSON.
5. Regenerate docs/primitive-relative-chart.html from the fresh JSON (committed generator scripts, NOT hand-transcribed).
6. Update README.md for the current project state: features (stdlib coverage incl. all the new faces, numpy chain state, no-GIL scaling, tier-1, AOT, Wasm), benchmarks (fresh numbers from step 4), supported platforms, build instructions, ecosystem targets status (scrapy T1 / pytest T2 / hermes T3 / fastapi T4 gated on numpy / comfyui T5), honest gaps. Verify every number against tool output before writing it.
