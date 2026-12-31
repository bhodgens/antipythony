# Dict ratio history (research notes, 2026-12-28)
- README band context: dict perf 0.10-0.22x CPython (band reported before the lever landings).
- gh #579 (comment posted with dict-parity decision document, 2026-12-24, M2 Ultra, CPython 3.14.7,
  main @ 9a73a9ad) p09 dict.getitem_32k median-of-3:
  tree interpreter 101.4 ns/op = 0.33x CPython (33.0);
  AOT fast-path ON 184.3 = 0.18x; AOT fast-path OFF 250.9 = 0.13x.
- gh #579b follow-up (2026-12-24): JIT seam treatment = NO material win (0.95x-1.09x, noise);
  worktree /Volumes/tmp/apwt/fix-579b preserved, recommend delete.
- gh #578 module-bytecode lane: dict.get module probe 743.7 -> 700.2 ns/item = 1.062x improvement;
  landed as rebased merge of f8f2fd66 lineage onto main.
- gh #579 proper: AOT typed dict fast paths (19879aed), fixer-measured medians
  getitem 261->124 ns (2.11x), get 269->121 (2.22x), iter 110->74 (1.50x), build 150->82 (1.84x);
  orchestrator independent single-run spot check 1.33x-1.55x per row, direction confirmed.
- Read from issue bodies via `gh issue view 578/579 --json body,comments` 2026-12-28.
