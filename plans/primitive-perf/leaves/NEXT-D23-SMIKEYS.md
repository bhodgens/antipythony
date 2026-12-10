# P09 D2+D3 session record (branch plan/d23-smikeys, UNMERGED)

Landed: de89e613 (D2+D3 dict.rs) + 39a06a57 (ap-run differential battery).
Base: abba4646 (D1's dict-cursor leaf tip). Both commits left on
plan/d23-smikeys; never merged.

## D2 — smi-key specialized read/insert terminal (crates/ap-obj/src/dict.rs)

- get_hashed/set_hashed gained a smi-key arm: inline identity hash
  (CPython probed live: hash(v)==v for smis except -1 -> -2), ONE
  try_lock acquisition, no hash_of re-dispatch, no per-entry
  eq_pair_can_block pre-checks, no abstain/replay. #172-safe by
  construction: smi-vs-smi equality is a pure i64 payload compare and
  cannot lock (comment cites the argument).
- EXACTNESS CONSTRAINT DISCOVERED: a non-Smi entry in the probe chain
  (Bool true == 1, Float 1.0 == 1, IntEnum int-payload Obj) can legally
  EQUAL a smi query — the arm ABORTS on any non-Smi entry (zero
  mutation) and the generic locked path owns the verdict. Pins cover
  these collapse shapes.
- Kill-switch APX_DICT_SMI_TERMINAL=0 (OnceLock; hash.rs:106 /
  jit_hook.rs:53 precedent): routes every key to the old bodies
  verbatim — set_hashed_generic IS the pre-D2 body (extracted verbatim,
  byte-identical A/B). Default ON.
- Pins: crates/ap-obj/tests/dict_smi_terminal.rs (11 tests) — hit/miss/
  overwrite first-key-object, -1 remap, SMI_MIN/MAX edges, mixed
  smi/str, collapse shapes, 400-key collision chain, tombstone
  re-insert, dict.build route, concurrent readers/writer stress,
  unhashable, probe-cache epoch interop.

## D3 — dict.build fast path + nursery audit

- The dictcomp insert route (dict_out.set -> set_hashed) shares the D2
  arm; no separate code needed.
- AUDIT (no change warranted): the brief's "interp.rs:12853 dictcomp
  merge" line drifted — current sites: mint interp.rs:12966
  (`PyDict::new()`, registered), clause-0 sized-source reserve(n) at
  interp.rs:13104-13112 (issue #66 pre-growth), insert at :13083. The
  32k dictcomp DOES pre-size via reserve => growth reallocs are NOT the
  build cost; residual cost is the boxed per-insert ABI (D4/D5
  territory). The new_nursery_sized path is JSON-parse-only by design.

## Differential battery (crates/ap-run/tests/)

- dict_smi_terminal_differential.rs + probes/dict_smi_terminal_probe.py:
  12-mode battery (env-only D2_PROBE), recorded CPython 3.14.7 truth
  (probed live 2026-12-06) + live reference compare, tree + adaptive,
  kill-switch ON and OFF = 48 engine runs, all byte-exact (stdout and
  rc compared separately).

## Gates (CARGO_TARGET_DIR=/private/tmp/d23-target, CARGO_INCREMENTAL=0)

- cargo test -p ap-obj --release: 127 passed / 0 failed (incl
  probe_cache_stagec 8/8, dict_cursor_exact, dict_smi_terminal 11/11).
- issue172_dict 13/0 (serial), issue179 21/0.
- dict_cursor_differential 12/0, tier_seam 12/0, ic_invalidation 17/0
  (needed the release antipythony helper built in the fresh target dir
  — the first ic_invalidation run RED was SETUP, not product).
- THE GATE: cargo test -p ap-run --release -- --test-threads=1:
  701 passed / 0 failed / 1 ignored, 77 suite results. (First run RED
  on 12 fix_pass/io19/classx tests = missing DEBUG ap-run-eval helper
  in the fresh target dir; built it, re-ran, all green.)

## BENCH (3-run medians, p09_dict.py, load <10, release fresh build)

- vs CPython: dict.get 0.088x, dict.getitem 0.099x, dict.build 0.218x,
  dict.iter 0.088x — all within the committed baseline bands
  (get 0.078-0.085, getitem 0.066-0.104, build 0.19-0.22).
- ON vs OFF (kill-switch A/B, 5-run medians): get/getitem 1.00-1.03x,
  build 1.02-1.10x, iter 1.00x.
- HONEST VERDICT: NO-WIN on the bench rows. The get/getitem rows are
  boxed-ABI-loop-floor-bound (~340 ns/elem; the read terminal is a
  few-ns slice — exactly the P09 pricing doc's attribution). Build is
  marginal and not reliably above noise. The smi terminal's value is
  structural (removes hash dispatch + abstain machinery from the
  insert/read path for the future typed loop, D5), not a bench-row win
  today. D2's "cheaper single-lock probe" hypothesis did NOT move the
  rows because the probe was never the dominant term.

## Gotchas hit

- Fresh CARGO_TARGET_DIR needs: cargo build -p ap-cli --bin
  antipythony (release, for ic_invalidation/tier_seam helpers) AND
  --bin ap-run-eval (debug, for fix_pass/io19 suites) before the full
  battery, else SETUP REDs.
- re_fuzz FUZZ_SEEDS.txt writeback appeared after ap-obj release suite
  runs — reverted, NOT committed (test artifact, per task contract).
- Sibling D4 lane was active (d4-target builds observed); load gate
  honored (waited at load >= 10; 1-2 polite sleeps total).
