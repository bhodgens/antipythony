# Alias-Class Audit — ap-run registry prune/deregister sites (2026-12-06)

Leaf: alias-class audit for gh #200 (READ-ONLY). Branch `fix/200-alias-audit` @ 0a7ae52c,
clean. Baseline fix: 2e49ca26 (`register_iter_tracked` + `!aliased` gate in tree-tier
`Stmt::For`). Method: grep sweep of every prune/deregister/evict/retire site touching
interpreter registries (iterator table, generator table, weakref/gc token tables,
threading/sre/slot-storage/xpath registries), source read of each site, live probes on
the 2026-12-06 release binary (built post-2e49ca26) for the suspected same-class sites.

## Audit table

| # | Site (file:line) | What it removes | Classification | Evidence |
|---|------------------|-----------------|----------------|----------|
| 1 | `crates/ap-run/src/interp.rs:1586-1594` — tree `Stmt::For` early-exit prune | iterator-table entry on break/unwind | **ALREADY-GUARDED** | 2e49ca26: `let (id, aliased) = register_iter_tracked(...)` (interp.rs:1560); prune fires only `if id % 2 == 0 && !aliased` (interp.rs:1586). Pins: `crates/ap-run/tests/gh200_cursor_sticky_tree.rs` (5 shapes x 3 tiers). |
| 2 | `crates/ap-run/src/bytecode_interp.rs:2755-2763` — bytecode **frame-exit** prune over `frame_iter_ids` | every even id the frame GetIter'd | **ALIAS-RISK → gh #254** | `Instr::GetIter` (:2234-2242) pushes every even id regardless of freshness; `register_iter` aliases user-held iterator objects to their own gen_id (interp.rs:13514-13525). Live repro verified: cross-frame `def run(d): it=iter(d); for k in it: break; return it` → `APX_TIER=bytecode` gives StopIteration (both pulls, sticky lost); `tree` correct. Same-frame OK; generator (odd) ids excluded. |
| 3 | `crates/ap-run/src/bytecode_interp.rs:2621-2629` — bytecode ForNext exhaustion prune | entry on natural exhaustion | SAFE-ON-FRESH (+ aliased-exhaustion behaviorally exact) | Removal on exhaustion matches CPython (a later `next()` on an exhausted iterator must raise StopIteration — delivered via the missing-id path). Odd ids excluded. Only a fresh *empty* answer would be wrong; exhaustion is the correct answer. |
| 4 | `crates/ap-run/src/interp.rs:13870-13880` — `pull_iter_inner` exhaustion prune | entry when a pull answers None | SAFE-ON-FRESH | Same reasoning as row 3; D1 dict-cursor rejection converted BEFORE the prune (interp.rs:13852-13869), so poisoned cursors keep their entry. |
| 5 | `crates/ap-run/src/interp.rs:13607-13641` — `prune_dropped_iters` (F5, drained from `iter::DEAD_ITER_IDS`) | entries whose PyIterator handle DROPPED | ALREADY-GUARDED | Drop hook fires only at last-Arc-drop (iter.rs:159-171); the id recorded is only valid if the table entry still points at that object; odd ids preserved while `interp.generators` holds the frame (interp.rs:13620-13628). Ids monotonic, never recycled. |
| 6 | `crates/ap-run/src/interp.rs:13838-13844` — `pull_iter_inner` **missing-id guard** | (inverse) re-INSERTS a fresh empty Seq under any missing id | **ALIAS-RISK (amplifier) → gh #255** | Not a prune itself, but it converts every alias-class prune into a SILENT wrong answer (fresh empty Seq → silent StopIteration) instead of a loud error. 02.08f legitimized it for `iter(callable, sentinel)` re-pulls (zip(f.args.args, defaults)). Fix shape: scope re-insert to CallFn re-pull only; otherwise SystemError. |
| 7 | `crates/ap-run/src/generators.rs:664-667` — G8 exhaustion-retire (`resume_live`, fiber.done) | `interp.generators.remove(&id)` | SAFE-ON-FRESH | Removes only after the fiber is done; later resumes hit the documented absent-entry arm = StopIteration/re-throw (generators.rs:452-470). Running placeholder re-inserted under the same lock (generators.rs:429-442). |
| 8 | `crates/ap-run/src/generators.rs:180-196`, `:1045` — gen_begin/gen_end_running, running_lock().remove | fiber running-marker slots | SAFE-ON-FRESH | Re-entrancy bookkeeping keyed by fiber id; the 02.10-2a same-lock discipline documented at generators.rs:415-429. |
| 9 | `crates/ap-run/src/jit_hook.rs:695-720` — JIT `set_iter_new_fn` (tier-1/tier-2 iter seam) | (no prune — registration only, via `register_iter_pub`) | SAFE-ON-FRESH | JIT'd loops never prune at break/exit (verified: no remove site in ap-codegen-native); cleanup is F5 Drop + exhaustion prune only, both CPython-exact (rows 3-5). Shares the same table but inherits none of the early-exit prunes. |
| 10 | `crates/ap-codegen-native/src/region.rs:73-78` + `clif.rs:3045-3053` — boxed-prefix IterNew re-run discipline | (documented G1 discipline, no host-table prune implemented) | SAFE-ON-FRESH | A re-run mints a second registered iterator only when the first is unreachable (ctx slot overwritten); unreachable entries die via F5 when the slot drops. No user-held id is ever removed. |
| 11 | `crates/ap-run/src/threading.rs:1576-1660+` — `evict_stale_tables` (major-GC sweep) | THREADS entries + OBJ_MIRROR pins | ALREADY-GUARDED | Main-os-thread + SWEEPING re-entrancy gates; drops only `done && !mirror_live` (nobody can hold the Thread object). |
| 12 | `crates/ap-run/src/sre.rs:2321-2350` — `sre_match_evict_dead` | MATCH_TABLE rows | ALREADY-GUARDED | Weak pin to the owning Match object; rows drop only when the object is dead (`upgrade().is_none()`). |
| 13 | `crates/ap-run/src/classes.rs:3634-3662` — `slot_storage_evict_dead` | SLOT_STORAGE rows + pins | ALREADY-GUARDED | Same Weak-pin liveness oracle (#142). |
| 14 | `crates/ap-run/src/lxml.rs:3101-3106` — `prune_xpath_registry` | XPATH_OBJECTS rows | ALREADY-GUARDED | `retain(marker.upgrade().is_some())` — Weak liveness. |
| 15 | `crates/ap-run/src/gcsupport.rs:389-471` — weakref fired-callback prune (`weakref_prune_fired` + WEAK_TOKENS) | fired weakref/token entries | ALREADY-GUARDED | Prunes only entries whose callback FIRED (object already dead); CPython-matching death-time semantics, documented at gcsupport.rs:1190. |
| 16 | `crates/ap-run/src/gcsupport.rs:1348+` — `prune_dict` (WeakValueDictionary/WeakKeyDictionary at-access prune) | dead weakref dict rows | ALREADY-GUARDED | CPython prunes at access too; only entries whose Weak died. |
| 17 | `crates/ap-run/src/threading.rs:1086-1106`, `threading_call.rs` (17 sites) — `park_unregister` | park slots | SAFE-ON-FRESH | Task-scoped teardown of slots the runtime itself created (key+task_id+seq). |
| 18 | `crates/ap-run/src/runtime_state.rs:329` — `retire_runtime_state` | per-interp (c)-class registry rows | SAFE-ON-FRESH | Run-exit teardown only. |
| 19 | `crates/ap-run/src/frame.rs:660`, `importer.rs:1960` — `retire_module_frame_cells` | module frame line cells | SAFE-ON-FRESH | Frame/module lifecycle teardown. |
| 20 | `crates/ap-run/src/builtins.rs:2596-2604` — `next_registered` dead-id drain | entries whose handle dropped | ALREADY-GUARDED | Same F5 contract as row 5 (only Drop-recorded ids). |
| 21 | `crates/ap-run/src/builtins.rs:3267`, `builtins_modules.rs:853-863`, `:21222-21227`, `interp.rs:16541-16556` — registration surfaces (`builtin_iter`/`make_iter`/`register_shared_iter_pub`) | (insert-only; cleanup via rows 3/4/5) | SAFE-ON-FRESH | Every insert tags `table_id` for the F5 Drop prune; no early-exit prune anywhere on these paths. |

## Tier answers (the fix landed in interp.rs only)

- **bytecode tier shares the table** (`interp.iterators`) but does NOT share the guard:
  `bytecode_interp.rs` has zero references to `register_iter_tracked`/`aliased`. Its
  break-time behavior is CPython-exact (it never removes on break — the handle stays on
  the operand stack), but its **frame-exit** prune (row 2) fires the gh #200 class the
  moment the loop and the later `next(it)` live in different frames. **gh #254**.
- **JIT tier** (`ap-codegen-native` via `jit_hook.rs`): shares the table, prunes only at
  exhaustion/F5 — no early-exit prune, no alias exposure (row 9).
- **wasm host** (`ap-codegen-wasm`): NO shared table — the WasmGC module has its own
  self-contained `$generator` heap objects (prelude_gen.rs `iter_of`/`iter_next`); the
  container iterator is a snapshot struct, generators are `$generator` structs. Nothing
  registers into `interp.iterators` at runtime; no prune sites exist. N/A.

## Issues filed (ALIAS-RISK)

- **#254** — bytecode-tier frame-exit prune destroys ALIASED user iterators
  (`GetIter`/`frame_iter_ids`). Repro + fix shape (mirror `register_iter_tracked`) in the
  issue. Verified live: tree=correct, bytecode=StopIteration x2.
- **#255** — `pull_iter_inner` missing-id guard re-inserts a fresh EMPTY iterator under a
  user's live id — the silent-StopIteration amplifier that made #200 look like a raw
  StopIteration instead of a loud invariant break. Fix shape: scope the re-insert to the
  CallFn re-pull path, SystemError otherwise.

## Provenance

- Live probes: `/Volumes/tmp/target-0304c/release/antipythony` (2026-12-06 15:30, main
  clone @ 5f8bf9aa whose bytecode_interp.rs is byte-identical to this worktree's for the
  GetIter/frame-exit path; the 2e49ca26 fix touched interp.rs only). Probe sources:
  cross-frame alias (`StopIteration` on bytecode, `b` + sticky `RuntimeError` on tree),
  same-frame alias (correct on both), generator alias (correct on both, odd-id
  exclusion confirmed).
- No product or test files edited; no commits. This note is the leaf's only artifact.
