Landed 2026-12-17 on branch stretch-ladder-202612 (leaf sl-tb, rebased tip merged 849ce00b; reaches main at campaign closeout). This issue's reclassification comment above is the spec; all four fixes landed:

1. render_traceback: per-section renderers - every cause/context link renders from ITS exception's exc.tb (global deque = top-level-only fallback); empty-tb chained link renders footer-only (CPython `tb is None` shape); `from None` silence preserved via is_context_suppressed.
2. Catch-arm push guarded: tb_frames.push_front inside !already - the #443 S5 stderr shrank 13068B -> 926B, Console.size repeats 27 -> 0.
3. Truncation direction fixed at all five push_front sites (tree + 3 bc mirrors + suppress path) + exec_try restores the unwind line on same-exception propagate (probe_j's second root cause).
4. run_loaded Err arm prepends the <module> frame - probe_a 1 -> byte-exact 4.

Evidence (orchestrator re-ran the flagship suite first-hand): traceback_lifecycle_differential 15/0 (live-spawn oracle); probe battery 10/10 byte-exact; gates ap-run lib 37/0, re 50/0, classes 37/0, method_surface 42/0, import+import_guard 32/0, ap-cli stdlib 60/0, gh222 17/0, exception-path battery 98/0; fmt clean.

Residuals (verdict .scratch-441audit/441-sl-tb-verdict.md, filed separately):
- F1: bytecode-tier CHAINED links still diverge (bc frame-exit never appends to exc.tb; strictly better than trunk, full parity = exc.tb propagation in call_body_bytecode) -> new issue.
- F2: vendored traceback.print_exc of a fresh caught-cause link still prints a header (module renderer off-limits to the leaf) -> same successor issue.
- F3: 3.14 caret anchors out of scope by design.