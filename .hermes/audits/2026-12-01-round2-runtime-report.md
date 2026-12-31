# Runtime execution bughunt — ap-run (interp/frame/classes/iter/generators/bytecode_interp/ce_bridge)

- Worktree: `/Users/caimlas/.git/worktrees/bughunt-20261201-round2/runtime`, detached at HEAD `1ed079e011ececaebe07c5d1e928438beb1c7e98` (clean).
- Window audited: base `7a6d1365a9008c5d4cb027ab022a93175d7c7cc2` .. HEAD `1ed079e0` (915 commits; 10,523 insertions across the seven in-scope files).
- Method: static source read + `git show`/`git grep` over the window. **No live probe, build, test, or interpreter run was performed** (host under load; read-only rule). Every finding below is source-confirmed; any finding not executed says so explicitly.
- Dedupe source: `/tmp/open-issues.json` (70 open issues). Findings already covered there are labelled; only genuinely-new items are promoted.

Files actually under audit (HEAD line numbers are the window worktree's):
`crates/ap-run/src/{interp.rs, frame.rs, classes.rs, iter.rs, generators.rs, bytecode_interp.rs, ce_bridge.rs}`.
Supporting (read for caller tracing only, not in scope): `runtime_state.rs`, `threading.rs`, `sre.rs`, `crates/ap-obj/src/object.rs`, `crates/ap-ce/src/{exports.rs,exports_errtb.rs,state.rs}`.
Excluded by scope instruction: `builtins*.rs`, `methods*.rs`, `importer*.rs`, codecs.

---

## Findings (severity-ranked)

### RT-01 — HIGH — The issue-#35 def-time default fix is reverted at HEAD (silent regression)
- **File:line (HEAD):** `crates/ap-run/src/interp.rs:10979` and `:10999` (positional + kw-only default binding); dead field `crates/ap-obj/src/object.rs:107` (`pub defaults: Mutex<Vec<Value>>`).
- **Status:** **NEW regression** (re-opens a previously-filed, previously-fixed bug). Related in title only to known-open #35, which is not present in `/tmp/open-issues.json` and is described in `AGENTS.md` as *fixed* by this fix; call it a re-opened known bug, not a duplicate of any of the 70.
- **Evidence (HEAD):** default binding re-evaluates the AST expr on every call:
  ```rust
  } else if let Some(d) = &p.default {
      let v = eval_default(interp, o, d)?;   // interp.rs:10979 — evaluated PER CALL
      set(&mut locals, &p.name, v);
  ```
  `grep default_ordinals crates/ap-run/src/interp.rs` → **0 hits**; `grep '\.defaults' interp.rs frame.rs` → **0 hits**. `eval_default` (interp.rs:11232) re-evaluates the defining-frame AST each call.
- **Trigger / minimal repro:** the repo's own RED-first pins now contradict the source:
  - `tests/corpus/closures/SD01-def-default-loop-snapshot.py` expects `0 1 2`; per-call eval of `def g(k=i)` in a loop yields `2 2 2`.
  - `tests/corpus/closures/SD02-def-default-mutable-shared.py` (`def f(x, acc=[]): acc.append(x); return acc`) expects `[1, 2] [1, 2]`; per-call eval mints a fresh `[]` → `[1] [2]`.
  - `tests/corpus/closures/SD03-def-default-eval-order-once.py` expects the side-effecting default to evaluate once; per-call eval evaluates it on every call.
- **Why silent:** the `closures` corpus family is **not wired into any gate**. `grep -rn "corpus/closures|closures/" tests` (excluding the files themselves) → 0 hits; the pin fixtures exist but nothing executes them.
- **Introduced by:** fix `7b56a1f3` ("defaults evaluated ONCE at def time … issue #35") landed the storage + `default_ordinals` + `__kwdefaults__` machinery; it was then silently deleted by `755863d0` ("WIP (parked 2026-11-29): sibling-session uncommitted state, verbatim"). Both are ancestors of HEAD; `git grep` at HEAD confirms the fix is gone. (The same parked-WIP commit is blamed by known-open **#64** for deleting T5 work, but #64's title does not cover the #35 loss.)
- **Fix direction:** re-land `7b56a1f3` — evaluate defaults once at `Stmt::LocalDef` / `exec_module` eager path / `Expr::Lambda`, store on `PyObject.defaults` + the `__kwdefaults__` attr, and bind missing positionals from the stored tuple via a stable per-param ordinal. The machinery's data shapes (`Param.default_index`, the ap-obj `defaults` field) survive; only the ap-run side was removed. Critically, also **wire the `closures` family into a hard gate** (remove SD01–SD03 from xfail) so a re-revert cannot pass silently.

### RT-02 — MED — `exec(code, g, l)` module-scope `except … as e:` leaves a dead local slot → spurious `UnboundLocalError`
- **File:line (HEAD):** `crates/ap-run/src/interp.rs:20011-20014` (exec frame sets `class_ns`), `interp.rs:2430-2434` (except-as bind), `crates/ap-run/src/frame.rs:589-592` (empty slot retained), `frame.rs:608-610` (module short-circuit requires `class_ns.is_none()`).
- **Status:** **NEW** (interaction regression; no issue covers it).
- **Evidence:**
  ```rust
  // interp.rs:20011 — exec frame: a distinct locals dict becomes class_ns
  if let Some(loc) = &locals { if !Gc::ptr_eq(loc, &globals) { frame_proto.class_ns = Some(loc.clone()); } }
  // interp.rs:2430 — module-scope except-as routes to GLOBAL only when class_ns is None
  if frame.is_module && frame.class_ns.is_none() { frame.store_global(name, exc_obj); } else { frame.store_local(name, exc_obj); }
  // frame.rs:589 — F9 keeps the del'd local slot as EMPTY
  Loc::Slot(slot) => { *slot.borrow_mut() = None; return true; }
  ```
  An `exec` frame with `locals != globals` is `is_module == true` **and** `class_ns == Some`, so the except-as bind takes the `store_local` branch (writes the frame's private `locals` map) instead of the module dict. The post-handler implicit unbind then leaves an **empty** `Loc::Slot` (frame.rs:589), and the module-scope removal at frame.rs:608 is skipped because `class_ns` is `Some`. A later `e = 5` writes the exec locals dict, but `Frame::lookup` consults `self.locals` first (frame.rs:419) and hits the dead slot.
- **Trigger / minimal repro:** `g={}; l={}; exec("try:\n raise ValueError\nexcept ValueError as e:\n pass\ne = 5\nprint(e)", g, l)`. CPython prints `5`; HEAD raises `UnboundLocalError: cannot access local variable 'e'`.
- **Introduced by:** `85fca530` (gh #77, sets `class_ns` for exec frames) interacting with `aadc0ae3` (module-scope except-as fix, which assumed module frames always have `class_ns == None`), layered on `644bfed0`'s F9 empty-slot change. The existing pin `import_differential.rs:250` `except_as_module_scope_rebinding` does **not** cover the exec-with-locals shape.
- **Fix direction:** decide module scope from a property independent of `class_ns` (e.g. route except-as through the same store target plain assignment uses, or treat `is_module` frames with a distinct `locals` as module scope); make `delete_name`'s module empty-slot removal (frame.rs:608) also apply to exec module frames.

### RT-03 — MED — `finally`'s `return`/`break`/`continue` override is discarded on the exception paths (residual beyond #99)
- **File:line (HEAD):** `crates/ap-run/src/interp.rs:2525` (handler body raised), `:2530` (no handler matched); correct sibling at `:2544-2548`.
- **Status:** **partly known** — expands known-open **#99**. #99's title covers "a raise inside a finally is swallowed / does not replace the in-flight exception (break+finally-raise loses the exception)". The `return`/`break`/`continue`-inside-finally-on-the-exception-path case is the same `let _ =` root but is **not** literally described there → report as residual of #99.
- **Evidence (HEAD):**
  ```rust
  // 2530 (None branch)
  let _ = exec_block(interp, frame, &t.finalbody, reg);
  Ok(StmtOut::Unwind(Flow::Raise(exc)))
  // 2525 (handler body raised)
  let _ = exec_block(interp, frame, &t.finalbody, reg);
  Ok(StmtOut::Unwind(f))
  ```
  The `Err(other)` path at :2544 *does* propagate a finally-produced `Flow`; these two arms throw it away.
- **Trigger:** `def f():\n try:\n  raise ValueError\n finally:\n  return 42` → CPython returns `42`; HEAD propagates `ValueError`.
- **Introduced by:** the exception-rework lineage (`be3a9321` region and earlier); the `let _ =` arms predate the window but the sibling arm at :2544 was (correctly) rewritten in-window, leaving the asymmetry.
- **Fix direction:** in both arms, if `exec_block(finalbody)` yields any `Flow` (Raise/Return/Break/Continue), that flow wraps the outcome; only a clean `Ok` preserves the in-flight exception. No live probe was run.

### RT-04 — MED — task-context recursion limit uses `limit.max(hard_cap)` (inverted): `sys.setrecursionlimit` ignored under scheduler tasks
- **File:line (HEAD):** `crates/ap-run/src/frame.rs:1210`.
- **Status:** **NEW** (no issue covers it).
- **Evidence:**
  ```rust
  if task_d as usize > limit.max(hard_cap) {   // frame.rs:1210
  ```
  vs the sibling non-task path (frame.rs:1223): `if d > *recursion_limit || d > hard_cap` (i.e. `min` semantics). `native_frame_cap()` (frame.rs:1240) = 256 MiB / 50 KiB ≈ **5242** in release. So under a mounted scheduler task the effective limit is `max(user_limit, ~5242)` — `sys.setrecursionlimit(1000)` (the default) is ignored and recursion runs to ~5242, a ~5× divergence; lowering the limit is a silent no-op.
- **Trigger:** any program running as a 02.10 scheduler task that relies on `RecursionError` / `sys.getrecursionlimit()`. No live probe was run.
- **Introduced by:** `b60640eb` ("feat(sched) 2c.5: per-task recursion accounting").
- **Fix direction:** use `limit.min(hard_cap)` (or `task_d > limit || task_d > hard_cap`) to match the sibling path. Flag as "verify intent": the comment suggests the over-permissive `max` may have been a deliberate over-correction for spurious RecursionErrors, but it diverges from CPython's per-thread-limit semantics.

### RT-05 — MED — `collect()` swallows exceptions raised by an `iter(callable, sentinel)` callable → truncated `list()`/`tuple()`/`sorted`
- **File:line (HEAD):** `crates/ap-run/src/iter.rs:504-508`.
- **Status:** **NEW** (the CallFn eager-pull path was added in-window; nothing in `/tmp/open-issues.json` covers it).
- **Evidence:**
  ```rust
  loop {
      match crate::interp::pull_iter_pub(&interp, id) {
          Ok(Some(v)) => out.push(v),
          _ => break,          // Err(Flow) from the callable is dropped → partial list
      }
  }
  ```
  `pull_iter_*` returns `Err(other)` for a non-`StopIteration` raise; direct `next(it)` propagates, only the collector swallows.
- **Trigger:** `def f():\n raise ValueError\ndef g():\n yield 1\ndef h():\n return next(...)`; concretely `list(iter(f, 0))` (or `tuple`/`sorted`) where `f` raises → CPython propagates `ValueError`; HEAD returns a partial/empty list and drops the error.
- **Introduced by:** `32386960` (02.08f — `iter(callable, sentinel)` CallFn support).
- **Fix direction:** special-case `CallFn` so `collect` surfaces the `Err` (or have the `list`/`tuple`/`sorted` callers drive `pull_iter` and propagate). No live probe was run.

### RT-06 — MED — address-keyed `SLOT_STORAGE` registry is never swept; stale slot reads on object-address reuse
- **File:line (HEAD):** read `crates/ap-run/src/classes.rs:3643`; write+pin `classes.rs:4675-4680`; teardown-only removal `crates/ap-run/src/runtime_state.rs:358-359`.
- **Status:** **NEW** (latent; allocator-dependent, no issue covers it).
- **Evidence:** `slot_read` keys by `Arc::as_ptr(o) as usize` and returns the stored value with **no liveness check**:
  ```rust
  let v = rs::with_active(rs::SLOT_STORAGE_T_acc(), |m| m.get(&key).and_then(|s| s.get(&slot_name)).cloned());
  ```
  The pin registry stores `Weak<PyObject>` (runtime_state.rs:218-221) but is only *written* (classes.rs:4679) and removed at teardown (runtime_state.rs:358-359); it is never read to validate a row. `evict_stale_tables_inner` (threading.rs:1594) sweeps the SRE table (`sre::sre_match_evict_dead`) but does **not** touch `SLOT_STORAGE`.
- **Trigger:** a `__slots__` class that also has an instance dict, in a loop where a fresh instance lands on a recycled address and reads a slot before writing it:
  ```python
  class C: __slots__ = ("x", "__dict__")
  for _ in range(N):
      c = C(); print(c.x)   # CPython: AttributeError; possible stale prior-C value here
  ```
- **Introduced by:** `e7503ac7` (fix(c018) vars()/`__dict__` slots).
- **Fix direction:** validate the `Weak` pin on read (drop stale rows, like the SRE pattern) or add a `slot_storage_evict_dead` to `evict_stale_tables_inner`. No live probe was run (address reuse is allocator-dependent).

### RT-07 — MED — `object.__getattribute__` no-hook suppression spans nested getter calls (over-suppresses `__getattr__`)
- **File:line (HEAD):** guard at `crates/ap-run/src/classes.rs:3861`; counter pushed/popped around the entire `attr_get_protocol` call at `crates/ap-run/src/interp.rs:8931-8934`.
- **Status:** **NEW** (reachability requires a property + `__getattr__` pair; no issue covers it).
- **Evidence:** `getattribute_no_hook_push()` … `attr_get_protocol(...)` … `getattribute_no_hook_pop()` wraps the whole protocol call, so a nested missing-attribute read *inside* a property/descriptor getter also sees the hook suppressed.
- **Trigger:** `class C: @property\n def p(self): return self.missing\n def __getattr__(self, n): return "FALLBACK"` then `object.__getattribute__(C(), "p")` → CPython returns `"FALLBACK"`; here AttributeError.
- **Introduced by:** the issue-#20 follow-up guard; the spanning scope is the concern.
- **Fix direction:** scope the suppression to the single top-level slot invocation, not nested getter calls. No live probe was run.

### RT-08 — LOW/MED — `runtime_pycall` derefs `args` with no NULL/minted guard while its sibling path was hardened
- **File:line (HEAD):** `crates/ap-run/src/ce_bridge.rs:195`, contrasted with the guarded sibling `ce_bridge.rs:92`.
- **Status:** **NEW** (hardening inconsistency).
- **Evidence:**
  ```rust
  // ce_bridge.rs:195
  let arg_handles: Vec<CeHandle> = match (&*(args as CeHandle)).payload.borrow().as_ref() { ... };
  ```
  The sibling `tuple_arg_values` (ce_bridge.rs:91-93) was hardened in-window with exactly this gate:
  ```rust
  if args.is_null() || !ap_ce::state::is_minted(args as CeHandle) { return Vec::new(); }
  ```
  The general path is reached for every non-property callable via `PyObject_Call` (which forwards `args` unvalidated), so a native caller passing NULL/unminted `args` triggers a raw `CeObject` deref (UB) where the property path now degrades safely.
- **Introduced by:** the guard was added by `e94c3bc3` (MED-7) to one reader only; the general path moved in-window under `63b72c5f`.
- **Fix direction:** apply the same `is_null() || !is_minted` gate (or reuse `tuple_arg_values`) before the deref. No live probe was run; exploitability requires a misbehaving C caller.

### RT-09 — LOW — dormant `YIELDERS` process-global map leaks an entry per abandoned suspended generator
- **File:line (HEAD):** `crates/ap-run/src/generators.rs:104` (map), `:140` (`run_fiber_body` unstash after `f()`), `:161-170` (`stash`/`unstash`).
- **Status:** **NEW** (unbounded growth; ids are never reused so no use-after-free; no issue covers it).
- **Evidence:** `run_fiber_body` = `stash_yielder(id, y); let r = f(); unstash_yielder(id); r` — the unstash is a plain statement after `f()`, so a fiber force-dropped or unwound mid-suspension skips it, and nothing else removes `YIELDERS[id]`.
- **Trigger:** abandon a suspended generator repeatedly (e.g. `for x in gen(): break`), growing the map for the process lifetime.
- **Introduced by:** `f74f0374` (gen(2a) resumable frames).
- **Fix direction:** unstash via a `Drop` guard inside the closure, or on generator retire / registry removal. No live probe was run.

### RT-10 — LOW — `SetCursor` snapshots at first pull, not at `iter()` (divergence)
- **File:line (HEAD):** `crates/ap-run/src/iter.rs:358-370`.
- **Status:** **NEW**, minor. Both old and new diverge from CPython (`RuntimeError: Set changed size during iteration`); only the snapshot point moved.
- **Introduced by:** `4d875c92` (lazy IterState arms for str/bytes/set).
- **Fix direction:** match CPython by detecting size change, or at minimum document the intended snapshot point consistently.

---

## Known-open confirmations (NOT new — do not re-file)

- **#99** (raise-in-finally swallowed): confirmed live at `interp.rs:2544-2548` (finally-`raise` on the break/return path discards the in-flight exception) and, more broadly, RT-03 above. Superseded-in-part by `be3a9321` for the JIT side; the tier-0 residual stands.
- **#133** SuperStackGuard truncate-only: the guard struct lives in `crates/ap-run/src/importer.rs` (out of scope); the interp side only push/pops `interp.super_stack` (interp.rs:10746-10758) with no guard struct. Not re-derived.
- **#135** `code.co_qualname`: `interp.rs:18550` returns `None` on `<code>` (rest lives in `classes.rs`).
- **#79** deep-recursion overflow: the non-task `enter_call` path (frame.rs:1223) is unchanged in-window; no new residual attributed.
- **#97** ABC `_abc_registry` isinstance/issubclass: unchanged; not re-derived here.
- **#31** wasm bigint, **#33/#40** bytecode default flip, **#81** BoundMethod mint perf: out of this scope.
- **CE-01…CE-11 / #102-#110** (bridge memory safety): already open; only caller-side items are in scope, and RT-08 is the single new caller-side inconsistency. `ce_bridge.rs:662-714` (CE-07 minted-`PyCMethod` `m_self` loss) is a minting defect in `exports_pydantic.rs` (out of scope); the caller side now fails loudly via `FastcallAbi::MethodUnsupported`.

## Checked and found sound (no finding)
- `be3a9321` bytecode_interp.rs change is a message-string only (`:676`); the exception-staging logic lives in `ap-codegen-native`.
- `a3247fd3` (G8 frame-buffer fill) and `5015ed85` (G10 tp_new return) verified correct against CPython semantics.
- `iter.rs` `StrChars` at HEAD is surrogate-safe (the `4d875c92` `as_str()` panic was fixed by `fdf6b75f`); `special_lookup` non-`Obj` gate is behavior-identical; `resume_live` releases `gen_end_running` on every reachable path; `dab78c50`'s `remove_pending_generator_error_for` is id-scoped and safe.

---

## Coverage limits and disclosure
- **Files reviewed:** `crates/ap-run/src/interp.rs`, `frame.rs`, `classes.rs`, `iter.rs`, `generators.rs`, `bytecode_interp.rs`, `ce_bridge.rs` (all seven in scope). Supporting reads (caller tracing only): `runtime_state.rs`, `threading.rs`, `sre.rs`, `crates/ap-obj/src/object.rs`, `crates/ap-ce/src/{exports.rs,exports_errtb.rs,state.rs}`.
- **Not exhaustively read:** `interp.rs` is 20,235 lines with ~5,000 changed lines in the window; the audit was targeted (exception/control-flow, scope/closure/defaults, dispatch, iterators/generators, bridge callers, hot-path lookups) rather than line-by-line. `classes.rs` and `bytecode_interp.rs` were likewise sampled at high-risk seams, not fully re-read.
- **No live probe, build, test, or interpreter run was performed** on any finding. Every finding is source-confirmed only; reachability reasoning for RT-06/RT-07 is allocator/runtime-dependent and unproven without execution.
- **No repo file was modified; no commit, push, or `gh` call was made.** Only this report file was written.
- Depth split: this report consolidates three parallel read-only passes (interp/frame; classes/iter/generators; bytecode_interp/ce_bridge) plus parent verification of RT-01 (revert confirmed at HEAD via `git grep`), RT-02 (source chain at interp.rs:20011/2430 + frame.rs:589/608), RT-03 (interp.rs:2525/2530/2544), RT-04 (frame.rs:1210 vs 1223), RT-05 (iter.rs:504), RT-06 (classes.rs:3643/4675 + runtime_state.rs:358), and RT-07 (interp.rs:8931-8934). RT-09 (YIELDERS) and RT-10 (SetCursor) are child-reported and not parent-verified.
