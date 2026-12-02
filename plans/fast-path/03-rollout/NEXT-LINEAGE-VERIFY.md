# NEXT — post-merge verification of the reconciled main (bench + gates)

Branch `main-lineage-reconcile` @ `417c247a` (local `main` + `origin/main`:
perf #67 json memchr/SWAR, #68 int borrow-magnitude + one-pass hex, #83 dict
pre-hashed containment, #88 GC Fx hasher + adaptive young trigger; CI hygiene
#89/#90). Worktree `/Users/caimlas/.git/worktrees/main-lineage-reconcile`.
Owned files only: `tests/bench/primitive/bench_report.json`,
`docs/primitive-perf-chart.svg`, `docs/fast-path-speedup-vs-cpython.svg`,
`docs/fast-path-report.md`, the README perf section, and this note. No Rust
source, probe, harness, gate file or HANDOFF doc was touched.

## 1. Fresh binary

```sh
env -u APX_TIER -u APX_TIER_STATS CARGO_BUILD_JOBS=4 \
  CARGO_TARGET_DIR=/Users/caimlas/.git/worktrees/main-lineage-reconcile/target-lineage-reconcile \
  cargo build --release -p ap-cli --bin antipythony
```

- Binary: `target-lineage-reconcile/release/antipythony`, 49,366,592 bytes,
  **mtime 2026-12-01 11:34:04 MST**, SHA-256
  `d8f3a71a2c44a727bdca118fb87ba15788d8e9adbdb8b851ce4c956f99ade822`.
- Newest source in the tree: `crates/ap-run/src/ce_objproto.rs` at 11:31:06
  MST (the merge-conflict file, where the local T5 `APX_CE_TRACE`
  else-branch was kept). **Binary is newer than every source** — verified by
  walking `crates/**/*.rs|*.toml` + `Cargo.toml`/`Cargo.lock` for max mtime.
- Two more bins built into the same target dir for the gates:
  `ap-conform` (release), `ap-run-eval`/`ap-obj-eval` (release for the
  `ap-conform` legs) and `ap-run-eval`/`ap-run-probe` (**debug** — several
  `ap-run` differential suites resolve `$CARGO_TARGET_DIR/debug/...`; see
  §5).
- Host at bench start: loadavg 12.44 (three sibling cargo lanes active),
  77 GB free on `/`. Every command ran with `workdir` = this worktree.

## 2. tier_seam_differential (issue #52 preflight)

```sh
env -u APX_TIER -u APX_TIER_STATS -u APX_TIER_SEAM_OVERRIDE -u APX_BP_STATS \
  -u APX_OSR_STATS -u APX_CALLDBG CARGO_BUILD_JOBS=4 \
  CARGO_TARGET_DIR=$PWD/target-lineage-reconcile \
  cargo test -p ap-run --release --test tier_seam_differential
```

`test result: ok. 3 passed; 0 failed` — `test_bad_override_is_loud_not_silent`,
`test_mixed_chain_four_threads_sorted_three_way`,
`test_mixed_chain_forward_and_inverse_three_way`. The #52 preflight
(`free + inactive + speculative`, page size parsed from `vm_stat`) is present
and did not refuse the run.

## 3. Full 64-row primitive bench — bytecode mode

```sh
env -u APX_TIER_STATS -u APX_TIER_SEAM_OVERRIDE -u APX_BP_STATS -u APX_OSR_STATS \
  -u APX_CALLDBG APX_TIER=bytecode python3.14 tests/bench/primitive/run_bench.py \
    --antipythony $PWD/target-lineage-reconcile/release/antipythony \
    --python /opt/homebrew/bin/python3.14 \
    --out tests/bench/primitive/bench_report.json
```

- `APX_TIER=bytecode` SET (mode under test); `APX_TIER_STATS` and every other
  diagnostic key unset.
- Result: **64 rows, 22 PASS / 42 FAIL / 0 ERROR**, generated
  `2026-12-01T18:40:04Z`, CPython 3.14.7.
- Aggregates over the 64 rows: simple mean vs CPython **2.528x** (>= 1.5x
  clause PASS), geomean **0.855x**; simple mean vs target 1.162x, geomean
  0.554x.

## 4. Charts

Both regenerated from the new JSON with the committed generators, no hand
numbers:

```sh
python3 tests/bench/primitive/gen_chart.py          # docs/primitive-perf-chart.svg (60 groups, gmax=27.6 GB/s)
python3 tests/bench/primitive/gen_speedup_chart.py  # docs/fast-path-speedup-vs-cpython.svg (64 rows)
```

## 5. Standard battery (clean env, `env -u` on every APX key)

| gate | result |
|---|---|
| `fix_bytecode.py --other <fresh binary>` | **13/13, 0 mismatches** |
| `diff_b64.py` | 2132 cases, 0 mismatches |
| `diff_hex.py` | 1976 cases, 0 mismatches |
| `fix_int.py` (CPython vs engine) | 18653 lines each side, **byte-identical** |
| `fix_json.py` | 146 cases, 0 mismatches (corpus grew 127 → 146 with #67) |
| `fix_sort.py` | 42 cases, 0 mismatches |
| `fix_random.py` | `pass=true`, rc=0 |
| `fix_sha_zlib.py` (818 lines) | tree0 vs bytecode **0 diff**; vs CPython 30 changed rows, **all CORRUPT** (zlib-rs "repeated call with bad state" vs libz "invalid distance too far back"), zero non-CORRUPT divergences |
| `ap-conform values` tree0 / bytecode | **53/53 / 53/53** |
| `ap-conform stdlib` tree0 / bytecode | **49/53 / 49/53** (same 4 failures in both tiers — code gaps, not mode) |
| `cargo test -p ap-bytecode -p ap-run --release` | __CARGO__ |

`fix_sha_zlib` needs its gitignored `pfz_data.bin` beside the probe; it was
regenerated deterministically (xorshift64, 2 MiB) for this run — the
differential is between two interpreters reading the same file, so the exact
bytes do not change semantics.

The four `ap-conform stdlib` failures, characterised by hand:

- `s016_collections_abc_isinstance` — one ABC `isinstance` prints `False 18`
  where CPython prints `True 18`.
- `s031_numbers_abc` — 7 of 8 numbers-tower ABC `isinstance` checks print
  `False`.
- `tb001_traceback_frame_shapes` — frame qualnames come out `C.m` /
  `outer.inner` where CPython prints `m` / `inner`, plus a default-notes repr
  divergence. (Corpus row added 2026-11-29.)
- `tb003_struct_os_error_wording` — `struct.error: bad char in struct format`
  escapes the corpus `try/except` and aborts rc=1 instead of printing the
  message. (Corpus row added 2026-11-29.)

## 6. Exit gate — 18 rows, exact identity, >= 1.0x

**0 of 18 rows reach 1.0x. Parity clause RED.**

| row | ratios (bytecode / CPython) | verdict |
|---|---|---|
| `dict.getitem` ×3 | 0.259x, 0.347x, 0.349x | 0/3 |
| `dict.build` ×3 | 0.164x, 0.165x, 0.165x | 0/3 |
| `list.sort` ×3 | 0.841x, 0.781x, 0.717x | 0/3 |
| `sorted(list[int])` ×3 | 0.802x, 0.906x, 0.782x | 0/3 |
| `str.join` ×2 | 0.444x, 0.577x | 0/2 |
| `str.split` ×2 | 0.076x, 0.077x | 0/2 |
| `json.loads` ×2 | 0.444x, 0.343x | 0/2 |

Supporting series (same JSON, exact identity):

- **dict 6 rows:** build 0.164/0.165/0.165, getitem 0.259/0.347/0.349 — all
  FAIL, but a 2.5-5x lift versus the 2026-11-28 JSON (merged #83).
- **sort 6 rows:** `list.sort` 0.841/0.781/0.717, `sorted()` 0.802/0.906/0.782
  — all FAIL; `sorted()` 1 MiB is the closest row to parity on the board.
- **join/split 4 rows:** join 0.444/0.577, split 0.076/0.077 — all FAIL.
- **json 2 rows (loads):** 0.444/0.343 — both FAIL. (`json.dumps` is PASS at
  1.168x/1.231x, the merged #67 win.)

## 7. Honest gaps

1. **P06 string family collapsed versus the pre-merge (fp-lineage) JSON and it
   is real.** `str.upper` 0.017x, `str.replace` 0.033x, `str.split` 0.076x,
   `str.find` 0.22x (they were 4.12x / 1.79x / 0.47x / 4.45x). Measured
   mode-independent (1 MiB `upper`: 20.5 ms tier0 and 20.6 ms bytecode).
   Cause, read without editing: reconciled `main` contains `fdf6b75f`
   (2026-11-29, CPython-exact surrogate handling) whose `Str "upper"` arm
   walks `code_points()` and allocates a `Vec<u32>` **per code point**
   (`crates/ap-run/src/methods.rs:1840`). The fp-lineage branches do not
   contain `fdf6b75f`; a 11-27 fp-lineage binary measures `upper` 13.7 GB/s,
   `find` 7.95 GB/s, `replace` 16.6 GB/s on the same probe. So this is the
   cost of correctness that landed on main, not something the merge broke —
   but it needs an ASCII-scan fast path (unfiled at write time) before the
   parity gate can be re-argued.
2. **P01 b64 48 KiB rows read ~3x lower and 1 MiB ~30% lower than the
   2026-11-28 JSON** (4.06-6.25x vs 12.9-16.6x at 48 KiB). Not investigated
   (no source edits allowed here); the host ran at loadavg ~12 with three
   sibling cargo lanes, so run-to-run depression is plausible but not proven.
   No gate consequence: all four rows FAIL the M5-Max target either way and
   are 4.1-23.4x faster than CPython.
3. **`ap-conform stdlib` is 49/53, not 48/48.** The corpus grew (53 cases) and
   four rows are red in both tiers (§5). Two are brand-new traceback-shape
   rows; two are ABC `isinstance` gaps. Not bytecode-related; need their own
   leaves.
4. **`ap-run` differential suites need debug probe binaries.** 40 tests in
   `fix_pass`, `gh41_errno_subclass`, `import`, `import_guard` panic with
   `spawn fenced cmd: No such file or directory` on a release-only target
   dir because they resolve `$CARGO_TARGET_DIR/debug/ap-run-probe` /
   `debug/ap-run-eval`. That is an environment/harness artifact:
   `bughunt_builtinsfix` (16/16) went green the moment the debug probe
   existed. Both resolutions should probably read `CARGO_BIN_EXE_*` like
   `tier_seam_differential` does.
5. **Lane contention.** Three sibling lanes (`bh-i86`, `leaf-t5-pyident`,
   a `cargo test --workspace`) ran concurrently and hold the cross-process
   heavy-gate `flock`; a long debug probe from `leaf-t5-pyident` blocked one
   `import_differential` case for 9+ minutes at 0% CPU. Any "quiet window"
   claim for the numbers below is false; the ratios are same-run and
   internally consistent, but absolute GB/s may be depressed.
6. **No parity claim is made anywhere.** Default tier stays tree0; the flip
   remains the USER GATE in `03-rollout/01`.

## 8. Reproduce

See §1-§5 commands verbatim. Logs during the run:
`.logs/build.log`, `.logs/tier_seam.log`, `.logs/bench.log`,
`.logs/battery.log`, `.logs/cargo-test3.log` (worktree-local, not committed).
