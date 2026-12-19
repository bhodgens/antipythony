# gh #441 pre-audit — traceback-attribution defect classification (leaf 06)

Date: 2026-12-17. Trunk binary: `/Volumes/tmp/aptarget/sl-wave1/release/antipythony` (0.1.0, ce85c1ef band).
Oracle: `/opt/homebrew/bin/python3.14`. Probes + captures: `.scratch/441audit/`.
Read-only audit; no trunk edits, no cargo runs.

## Verdict (one line)

**#441 is NOT primarily a file-attribution bug.** Per-frame FILE strings are correct on
trunk in every probe (incl. vendored+library frames, probe_k/c). The live "scrambled"
signature is THREE distinct frame-lifecycle defects:

1. **Chained-render bug** — `render_traceback` (interp.rs:486) renders the GLOBAL
   `interp.tb_frames` table for the final exception AND recursively for every
   `cause`/`context` link (interp.rs:526, 534). CPython renders each exception's OWN tb.
   Result: the "During handling of the above exception" section shows the NEW exception's
   frames (probe_d, probe_h: byte-diff proves the context section is wrong).
2. **Global-table doubling** — the catch-arm (interp.rs:25849-25858): the `already`
   dedupe guards only `exc.tb`; `interp.tb_frames.push_front` at 25857 is UNCONDITIONAL.
   Every repeated caught exception re-pushes the catching frame into the global deque →
   the `Console.size` ×N repeat blocks in the #443 S5 stderr (probe_b: 27 Console.size
   lines / 161 APTB2 catch-events vs 43 FEXIT2 exits).
3. **Truncation inversion** — handled-path `split_off(at = tb_snapshot.min(len))`
   (interp.rs:25925) treats the deque as push-APPEND, but all writers are push_FRONT:
   `[0..snapshot)` keeps the NEWEST entries and drops the pre-existing OUTER frames.
   Proof: probe_j — final uncaught RuntimeError traceback contains the *caught*
   KeyError frames (line 6/17, `pass` at line 8) and has LOST `b()`/`d()`; oracle shows
   the exact inverse.

Plus a separate gap: **import-chain module frames are dropped entirely** (probe_a:
oracle shows driver → `__init__.py:1` → `level1.py:1` → `level2.py:4`; AP shows only
driver + RuntimeError line). Imported module bodies run via `run_loaded`
(importer.rs:1102) which pushes `py_frames` but has no tb_frames hook; the `<module>`
prepend at interp.rs:1150 only fires for the driver frame.

## Survey hypothesis scorecard (Q6 anchors)

| Suspect | Verdict |
|---|---|
| fn_exit source `fn_entry_file` (interp.rs:14181, def 2997) | NOT a wrong-file source on any probe; keep as canonical file getter |
| catch-arm source `frame.globals["__file__"]` else script (25841-25852) | file value correct (globals IS defining ns); the bug is the UNCONDITIONAL global push beside it (25857) |
| module prepend (1150) | driver path correct; importer never records inner-module `<module>` frames (probe_a) |
| `already` dedupe (25853-25858) | frame-DOUBLING bug on the global table (guards exc.tb only) — confirmed by probe_b repeat pattern + source read |
| repeated Console.size pattern | DOUBLING (2) + INVERSION (3), not file misattribution |

## Probe battery results (byte-exact captures in this dir)

| Probe | Case | oracle | AP | Classification |
|---|---|---|---|---|
| probe_a_driver | 3-deep local pkg, raise in module body | 4 frames | 1 frame | missing import-chain frames |
| probe_b_rich | staged rich 15.0.0, ConsoleOptions wall | renders OK | 13083 B stderr | doubling+inversion dominant (same wall as #445) |
| probe_c_driver | runtime raise thru functools.reduce | correct files/lines | correct files/lines; lacks 3.14 caret anchors (`~~~^^`) | clean vs trunk (attribution OK) |
| probe_d/h | catch→rethrow uncaught (chained) | ctx section = ValueError frames | ctx section = RuntimeError frames (global table) | chained-render bug |
| probe_e/f/g2 | caught-then-uncaught, non-overlapping | clean | clean | snapshot==0 masks bugs |
| probe_j | catch INSIDE a live unwind (finally) | RuntimeError frames only | caught KeyError frames leak, b/d lost | truncation inversion |
| probe_k | uncaught deep in vendored shutil | correct | correct per-file vendored paths | file attribution fixed since 11-23 |

## Minimal fix shape (source convergence point)

Make **`exc.tb` the single render source; the global table serves only sys.exc_info/
`__traceback__`/cross-exception context**:

1. `render_traceback`: iterate `exc.tb` (outermost-first order already maintained by
   the insert(0) sites; driver prepend at 1151 feeds exc.tb too) instead of
   `interp.tb_frames`; recursion over `exc.cause`/`exc.context` then naturally renders
   each link's own frames. Keep the global-table fallback ONLY when `exc.tb` is empty
   (bytecode-tier parity check needed — bytecode_interp.rs:3091-3095 mirror sites).
2. Catch-arm: move `interp.tb_frames.push_front` INSIDE `if !already` (kills doubling);
   fix truncation to `let at = d.len().saturating_sub(tb_snapshot); d.split_off(at);`
   (keeps the older outer entries on a push_front deque). Apply the same audit to
   25965/25977 and the 1971 arm.
3. Import-chain frames: in `exec_compiled`'s Err arm (importer.rs ~2509 run_loaded),
   prepend `( "<module>", last_line, loaded.file )` to the propagating exc.tb (mirrors
   interp.rs:1150 for nested module frames).
4. Converge file sources as hygiene: catch-arm should call the same helper as fn_exit
   (`fn_entry_file` semantics on `frame.globals`) — one function, two call sites,
   identical empty→script fallback (already equal today; pin it so it stays equal).

Out of scope note: CPython 3.14 caret anchors (`~~~~^^`) are never emitted by AP —
separate cosmetic divergence, do NOT bundle into leaf 06.

## Differential pin shape (live-spawn oracle, platform rule)

`crates/ap-cli/tests/gh441_tb_attribution_differential.rs`:
- For each committed probe fixture (`tests/t5-probe/gh441_{a,d,h,j}.py` — port the
  scratch ones; j is the highest-sensitivity pin): live-spawn
  `/opt/homebrew/bin/python3.14 probe.py` (skip-if-absent guard like existing suites),
  run same file via the in-test interpreter, parse BOTH stderrs into
  `Vec<(file_basename, line, qualname)>` tuples, drop the absolute-path prefix up to
  `site-packages/`/`vendored_stdlib/`/fixture dir (AP vendors its own stdlib — compare
  basenames only), strip caret lines from oracle.
- Assertions per probe: same frame TUPLE sequence (not byte string), context section
  of a chained report lists the CONTEXT exception's frames (probe_d/h), no consecutive
  duplicate (qualname,line,file) triples (kills the Console.size doubling regression),
  import-chain depth >= oracle depth (probe_a).
- Gate set to run on the fix leaf (Q9): `cargo test -p ap-run` traceback tests +
  the ap-cli differential suites touching tb (S-06-7/8 pins, gh222_importlib_metadata,
  t5_*_differential) — full inventory in survey-anchors Q9.

## Reproduce

```
cd .scratch/441audit
AP=/Volumes/tmp/aptarget/sl-wave1/release/antipythony
PY=/opt/homebrew/bin/python3.14
for p in probe_*driver probe_*rich probe_*catch probe_*leak probe_*rethrow probe_*repeat probe_*inverted probe_*vendored probe_*finally; do
  $PY $p.py >$p.oracle.out 2>$p.oracle.err; $AP run $p.py >$p.ap.out 2>$p.ap.err; done
APX_TBDBG=1 $AP run probe_b_rich.py 2>probe_b_rich.tbdbg.err   # 161 APTB2 vs 43 FEXIT2
```
