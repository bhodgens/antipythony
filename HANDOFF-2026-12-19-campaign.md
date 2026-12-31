# HANDOFF — antipythony gh-closure campaign (2026-12-19, session end)

Owner: caimlas. Written by the Hermes session running the gh-closure goal
("complete all recommended next steps and all remaining gh bugs").

## 1. Where things stand

- **origin/main tip: `0e327518`** — every push gated first-hand (build +
  differential suites + oracle A/B probes) before landing. Linear history
  only: repo ruleset **"protek"** (created 2026-12-18,
  `current_user_can_bypass: never`) enforces `required_linear_history`.
  NEVER push a merge commit; land via rebase or cherry-pick.
- **Open issues: 26** (was ~50 at session start). Full list with titles in
  section 5.
- **Closed this campaign: 26+ issues** (#465, #471-#482, #483, #486-#491,
  #492, #496, #501, #502, #512-#518, #522 dup, #523, #524, #526; #498/#508
  narrowed with comments). Every closure carries first-hand live-binary
  evidence in its closing comment.
- **Primary checkout** `/Users/caimlas/git/antipythony` on
  `fix/91-sharedtarget` carries the owner's dirty WIP (15 files, incl.
  mbc_tables.rs 224K-line generated tables) — **do not touch, do not
  commit, do not stash**. It is not campaign work.

## 2. What landed this campaign (newest first)

| commit | what |
|---|---|
| 0e327518 | **#526** class `__qualname__`/`__name__` reads follow the LIVE gh #470 slot (eff_qualname/eff_name) |
| 4eaf6c72 | **T5 R49** post-miss wrap divergence (numpy dtypes registration keys) |
| 1da5539a | **T5 R52** residual crash families (junk-tp_dict guard; state.rs + value_conv.rs + ce_bridge add_docstring skip) |
| 8a44d680 | **#492** list/tuple non-reentrant compare deadlock + pin (18/0) |
| 9b64ce7e | **#496** coroutine-family isinstance on Namespace subjects + pin (15/15) |
| c70bfff3 | **union pins** from sl lanes (union_fwdref 18/0, bc_tb 18/0); product code kept main's newer canonicalization |
| d97f3250 | docs/tests/CI stack: handoff + worktree-rule docs, README tier map, PR #510 greening (deny.toml advisories, DEVIATIONS re-declare, line-token masks), battery harness hardening, probe-sweep2 batteries (13 stdlib faces) |
| 8b694d28 | **#524** traceback/frame/code type faces: `__name__`/`__module__`/`__class__` oracle-exact |
| 35be7fac | **GenericAlias attr face**: oracle-exact setattr reject + `__origin__` read delegation (the pydantic chain wall) |
| b50773d3 | **#523** export `PyExc_BaseExceptionGroup` data symbol (pydantic_core dlopen unblocked) |
| 7f8d59b0 | **#465** `CE_S1_ENFORCE_ALL=1` — all 33 ce-s1 battery legs now blocking in CI |
| 9ec87c50 and earlier | wave landings: #483 array module, #501/#502 frame/tb faces, #512-#514 capwords/memview, #517 wasmtime bump, #20/#450 typing-pydict, #508/#498 OSError/dict faces, #515/#516, #486-#490, #518 |

## 3. Gates (how to verify a tip before landing)

Rebuild **everything per-tree** — stale binaries are the #1 false signal:

```
export CARGO_TARGET_DIR=/Users/caimlas/.cache/aptarget/<tree>
export PATH=/opt/homebrew/bin:$PATH
cargo build --release -p ap-cli --bin antipythony
touch crates/ap-run/src/lib.rs && cargo build -p ap-cli --bin ap-run-eval  # HELPER: rebuild every tree
cargo test -p ap-run --lib          # 37/0
cargo test -p ap-obj --lib          # 62/0
cargo test -p ap-ce --lib           # 28/0
cargo test -p ap-run --test attrs_faces_differential          # 18/0 (was red since #470; green at 0e327518)
cargo test -p ap-run --test union_member_identity_differential # 13/0 (same fix)
cargo test -p ap-run --test async_with_differential           # 24/0/1 — best regression canary
cargo test -p ap-run --test union_fwdref_differential         # 18/0
cargo test -p ap-run --test list_cmp_deadlock_differential    # 18/0
cargo test -p ap-run --test abc_coroutine_hook_differential   # 15/15
cargo test -p ap-run --test traceback_lifecycle_differential  # 15/0
cargo test -p ap-run --test add_note_differential             # 22/0
cargo fmt -p ap-run -- --check
```

Oracle for all A/B probes: `/opt/homebrew/bin/python3.14` (3.14.7).
A probe result is only trustworthy if the helper was rebuilt AFTER the
last product change — a stale `ap-run-eval` produces SETUP-panic "FAILs"
that look like product regressions. This bit me 3+ times.

## 4. Landmines learned this campaign (all first-hand)

1. **`type(x)` dispatches through the UserClass-callee arm**
   (`interp.rs` ~13403, `t.name == "type"` + `args.len()==1`; generic
   `tn` fallthrough ~14019). NOT `builtin_type` (builtins.rs:3153), NOT
   the BuiltinFn "type" block (interp.rs ~9414). `type` is a
   UserClass-kind value; the BuiltinFn blocks are dead for it. One
   instrumented build (`eprintln!` in call_value_inner_impl) finds any
   dispatch route in one step — map the route BEFORE writing the fix.
2. **Never touch the `<code>` face** when changing frame-family faces:
   putting `<code>` in a `__class__` arm broke `import asyncio`
   (vendored types.py:401 coroutine decorator needs the raw `<code>`
   surface; async_with fell 9/15). traceback/frame are safe.
3. **`__name__`/`__qualname__` are gh #470 SLOTS, not dict keys**:
   writes land via `gh470_name_slot_set` (classes.rs:6560) ->
   `TypeRef::set_name_slot` -> `slots.name/qualname`. Read arms must
   answer `t.eff_name()`/`t.eff_qualname()`; the raw `t.name`/`t.qualname`
   mint fields freeze the pre-rename face. This one read-side swap fixed
   #526 AND the union_member_identity metaclass-rename rows (9/4 -> 13/0).
4. **`-X theirs` cherry-picks silently revert main's newer code.** Two
   union-region cherry-picks were resolved blind and both clobbered
   main's canonicalization; caught only by gate runs. Conflicted product
   hunks need per-hunk review: keep main's side unless the lane commit is
   provably newer for THAT hunk.
5. **Embedded stdlib faces diverge from `vendored_stdlib/*.py`**: the
   runtime loads baked copies (see #525). `inspect.getsource` shows the
   disk .py, execution uses the embedded face — file audits are
   unreliable for functools et al. Executing byte-identical source from
   the module's own globals is the honest A/B.
6. **`git cherry` over-flags**: rebased lanes carry different patch-ids
   for landed work. Trust only the cherry-pick dry-run (`--no-commit` +
   `diff --cached --stat`): 0 files changed = already landed.
7. **UserClass "type" root is UserClass-kind** (methods.rs ~951),
   subprocess calls route through `call_type_ctor` (interp.rs:14805).

## 5. Open ledger (26) with dispositions

Owner-gated / lane-bound:
- **#436** T5 R52 dtype instance-attr face — owner-gated T5 lane
- **#444, #448, #438** T5 head walls (PyInit multi-phase, numpy ufunc
  SIGSEGV band, pydantic_core real shim) — T5 lane; the R52/R49 landed
  pieces came from the same band, R48/R53 remain on their sl branches
  (`fix-t5-r48`, `fix-t5-r53`) and conflict structurally on
  ce_bridge/classes — needs per-hunk merge, not cherry-pick
- **#525** embedded functools face stale vs vendored_stdlib — belongs to
  the stdlib-embed lane; dispatch map in the issue comment
- **#494/#492-scrapy** — needs owner decision on lxml shim scope
  (APX-CEXT policy forbids vendoring lxml)

Highest-value actionable:
- **#527** 3 T4 walls on frame-scoped super state: instance `__call__`
  super staging (`B()(1)` -> `super(): no arguments`), dict-subclass
  `.copy()` arm, Thread-subclass surface. Reference implementation:
  `sl/t4-cross-thread-race` @ cf079b4d (pin 14/14 on the lane); pin runs
  10/4 on main. Port the 3 walls onto main's frame.rs super_stack; the
  pin file is the acceptance target. ALSO fixes fastapi/opentelemetry/anyio shapes.
- **#520** module-level def hoisting (blocks 5 inspect/types rows)
- **#521** class/function `__qualname__` in function scope (mk.<locals>)
- **#445** instance `__dict__` assignment rebind
- **#468** property setter on `__slots__` class (data-descriptor precedence)
- **#469** namedtuple field writes + AttributeError .name/.obj
- **#446** httpx ParseResult repr; **#449** numpy overrides getargs;
  **#447** importlib relative-import off-by-one; **#441** tb frame
  attribution; **#451** bc-tier tb propagation; **#452** fw2 posix pin;
  **#460** memoryview spec-slot exporters; **#432** JIT try/finally;
  **#440** `--pure` staging seam; **#439** bf_getbuffer band
- **#498/#508** disclosed residuals (intentionally open)
- **#519** print(flush=True) no-op; **#504** ast faces

## 6. Not landing / deliberately dropped

- T5 R48 rich-compare (`fix-t5-r48`, b7e22cf1) and R53 SIGSEGV catcher
  (`fix-t5-r53`, 41cdef75+892b1930): cherry-picks conflict on
  ce_bridge.rs/methods.rs/lib.rs against main's evolved band. They belong
  to the T5 lane's own merge. bee4858b is WIP - never land.
- cf079b4d (#497) product hunks: main carries a DIFFERENT (frame-scoped)
  super-state implementation; direct cherry-pick broke the build
  (Interpreter::super_stack does not exist on main). Only its pin file
  matters now - it is the #527 acceptance target.
- 8374cf3a (probe_bin CI fix): obsolete - e4d23200 landed the same fix,
  then aa6c6b11 generalized it; main's probe_bin.rs is newer.

## 7. Environment facts

- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Worktrees: only under
  `/Volumes/tmp/apwt/` (owner rule; repo scratch = `<repo>/.scratch/`).
- gh mutations: `gh api` + `--body-file` (heredoc bodies hit the consent
  gate). Closure body files archived in `.scratch/closures/`.
- Delegation children: approvals (worktree add, scratch resets) are
  auto-denied - run owner-gated commands in the parent.
- No pip installs without explicit owner OK (blocked the end-to-end
  pydantic chain probe; the dlopen + attr-face halves are proven via
  hand-built probes instead).

## 8. Suggested next session order

1. #527 port (highest value; reference impl exists; pin = acceptance).
2. #520/#521 (inspect band; #520 unblocks 5 rows).
3. #445/#468/#469 attr-protocol singles (same code region, batchable).
4. Owner: lxml scope call for #494; T5 lane merge for R48/R53.
