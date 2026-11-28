# memperf Wave M2 — session record (2026-11-28)

Branch: `fix-memperf-m2` (worktree `~/.git/worktrees/leaf-memperf-m2`, base
`main` @ 752a77e). Four items, one leaf. All gates green first-hand in this
worktree; probes byte-exact vs CPython 3.14.7 (`/opt/homebrew/bin/python3.14`).

## Commits (concern-split, explicit paths)

| commit | item |
|---|---|
| 4d875c9 | M05 lazy IterState arms (iter.rs + bytecode_interp.rs) |
| 3fd1b09 | L09 bounded globals retry + __anext__ hoist (frame.rs + interp.rs) |
| d523f80 | M14 importer get_str adoption (importer.rs) |
| 33ed874 | L05 dict-view live back-pointer + eager-repr drop (methods.rs, builtins_modules.rs, ap-obj/object.rs, builtins.rs, interp.rs) |
| d7e8f29 | probes (probes/m2_memperf_probe.py, probes/m2_set_order_probe.py) |

## Item evidence (before = release binary built at 752a77e in /tmp/m2-baseline; after = this branch)

### M05 — lazy iter arms str/bytes/set
- Sites: iter.rs:146-158 (str/bytes eager `.collect()` of one Value per
  element) + :164-165 (set/frozenset eager full snapshot).
- Fix: `IterState::StrChars` (byte-offset cursor over the shared PyString,
  mints one char Value per next()), `BytesCursor` (same over the shared
  `Gc<Vec<u8>>`), `SetCursor` (shared-set handle; handle-clone snapshot built
  at the FIRST pull, not at iter() time). Fast-path mirrors in both
  bytecode_interp for-loop pull sites.
- Evidence: 10M-char str for-loop probe
  (`/tmp/m2_perf_str.py`): RSS **939.2 MB → 20.4 MB (46×)**; wall 9.78s →
  9.42s on the combined probe. Byte-exactness: `probes/m2_memperf_probe.py`
  str/bytes/set sections diff-clean vs CPython (incl. `a\ud800b` WTF-8
  surrogate iteration; set element types/membership; empty frozenset).
  Set internal order is C-26-unspecified both sides — asserted via the
  order-independent facts in `probes/m2_set_order_probe.py` (len/round-trip/
  sum/types), which are also diff-clean.

### L09(a) — frame.rs unbounded retry
- Site: frame.rs:390-398 `loop { try_get; None => sleep(50us) }` — a
  genuinely absent global name spun forever (~13M try_locks/s + a minted
  key per retry).
- Fix: 1000 retries with brief backoff (50us×2^n up to 200us flat, ~0.2s
  worst-case window) then MISS.
- Evidence: `missing_name_xyz` raises NameError promptly on the after binary
  (timed probe prints "miss took 0.0 s", matches CPython); a before-binary
  run of the same probe spins at 100% CPU (not runnable to completion —
  the hang IS the defect). Probe in probes/m2_memperf_probe.py (NameError
  section) diff-clean vs CPython.

### L09(b) — async-for __anext__ hoist
- Site: interp.rs:1378-1380: `special_lookup(interp, &it, "__anext__")` ran
  an MRO walk on EVERY per-step pull while `__aiter__` was already hoisted.
- Fix: bind `__anext__` once at loop start; missing-__anext__ still raises
  the byte-identical TypeError text at the same point.
- Evidence: async probes (asyncgen as async-iter, user `__aiter__`/
  `__anext__` class, break-mid-loop — the W110 scrapy shapes) all diff-clean
  vs CPython: "agen total 30", "aiter vals [1, 2, 3, 4]", "agen break
  ['x', 'y']".

### M14 — importer get_str adoption
- Site: importer.rs:68 `fn s()` minted a fresh GC PyString per dict-key op
  at ~13 get/has call sites (attr_on_module is the hot one — every module
  attribute read).
- Fix: adopt `PyDict::get_str` (dict.rs:351, probed-equal key semantics) at
  all 13 get/has sites; `s()` kept for value-side minting (set/insert paths).
- Evidence: import-heavy probe (json/csv/configparser/pathlib/typing/
  unittest/dataclasses/enum/inspect/ast): RSS 61.7 → 61.4 MB (allocation-
  side win; RSS is dominated by module payloads, the minted-key churn is
  allocator churn — the win shows under GC pressure, cf. M05's alloc-rate
  effect). All import differential suites green (import_differential,
  import_guard_differential pass in the gate).

### L05 — dict views: live back-pointer + eager-repr gate
- Sites: methods.rs:2301-2334 (snapshot Vec + `<dict>` back-pointer,
  re-snapshotted per iterate) + NEW aggravation builtins_modules.rs:22071+
  (make_dict_view_of eagerly `repr()`ed EVERY payload element at view
  construction).
- Fix: (1) the dict-view arms mint a pure back-pointer (no snapshot Vec);
  iteration reads the dict at iterate time via the existing native_iter
  `<dict>`-first resolution. (2) eager repr deleted; ap-obj `default_repr`
  gains a lazy dict-view arm (identical output at repr time). (3) len/bool/
  membership arms now read the live `<dict>` (builtin_len, builtin_bool,
  interp::contains). (4) BUG FOUND BY THE PROBE: interp::contains's
  dict-view arm chained `.get("<items>").or_else(|| .get("<payload>"))` in
  ONE statement — the closure re-locked the already-held `view.attrs`
  Mutex = guaranteed self-deadlock the moment views stopped carrying
  `<payload>` (lldb-confirmed: `Option::or_else` → `__psynch_mutexwait`).
  Rewritten to sequential reads. (5) `make_dict_view_of` builds the payload
  Vec only when there is no live back-pointer.
- Evidence: view-then-mutate probe (`v = d.keys(); d["c"]=3; del d["a"]`)
  is DYNAMIC both sides — "keys ['b', 'c'] / vals [2, 3] / items
  [('b', 2), ('c', 3)] / len 2 2 2", `bool(empty view) False`,
  reprs `dict_keys([1, 3])` etc., membership through the live view, and
  two-iterates-same-view `[1] [1, 2]` — ALL diff-clean vs CPython 3.14.7.
  100k-entry view iteration: RSS 29.6 → 23.6 MB (snapshot Vec + PyList
  eliminated; remaining delta is the dict itself).

## Combined probe
`/tmp/m2_perf.py` (10M str + 5M bytes + 100k view + 50k set in one run):
RSS **1101.7 MB → 51.0 MB (21.6×)**, wall 9.78s → 9.42s.

## Gates (first-hand, this worktree)
- `cargo test -p ap-run -p ap-obj`: **26 suites, 298 passed, 0 failed,
  1 ignored** (helper bins `target/debug/{ap-run-eval,ap-run-probe,
  antipythony}` pre-built + `target/release/*` — the fix_pass/ic_invalidation
  spawn gotcha hit once with release-only bins; debug bins are what the
  suites spawn).
- tier_seam_differential initially refused (memory-pressure preflight,
  1.5 GiB free < 2 GiB threshold with llama-server residents); after
  `sudo purge` it passes 3/3. Not a code issue.
- Byte-exact probes: `probes/m2_memperf_probe.py` diff-clean vs
  `/opt/homebrew/bin/python3.14` (35/35 output lines identical),
  `probes/m2_set_order_probe.py` diff-clean on order-independent facts.
- rustfmt --edition 2021 on every touched file; zero `unsafe` on '+' lines.

## GOTCHAs hit (documented for the next leaf)
- cargo did NOT relink the release binary after an interp.rs edit in one
  incremental build (the L05 membership deadlock "persisted" in a stale
  binary; mtime check + explicit rebuild resolved). Trust binary mtime over
  build completion messages.
- The dict-view or_else self-deadlock pattern: any `a.lock().get(...).or_else(|| a.lock().get(...))`
  on the same Mutex is a latent self-deadlock. There may be more of these —
  grep for `.or_else(||` following a `.lock().get(` in one statement before
  the next wave touches views.
