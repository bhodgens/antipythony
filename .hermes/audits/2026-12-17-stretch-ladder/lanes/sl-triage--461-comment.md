# Disposition pass: all 5 rows classified — every one is a PRODUCT REGRESSION (pin is VALID; not stale, not accepted divergence)

Triage leaf sl-triage, tree sl/triage-453-461 @ af1e972d. Re-verified
first-hand this session (fresh debug build, CARGO_TARGET_DIR=/Volumes/tmp/
aptarget/sl-triage):

- CPython 3.14.7 arm (same weakdict.c dual-compiled): **byte-exact vs the
  committed pin** (`expected/weakdict_cpython314_stdout.txt`, diff clean) —
  the pin records genuine CPython behavior, so regenerating it is NOT the
  answer for any row.
- antipythony arm on tip reproduces the 5 divergences EXACTLY as the slice
  B/C verdict recorded (wd_new vs wd_base A/B also re-confirmed identical —
  pre-existing, not introduced by gh #439 leaves).

Exact diff (pin "<" vs tip ">"):

    < TypeError: cannot create weak reference to 'int' object      (row 1)
    < SystemError: Objects/weakrefobject.c:1015: bad argument to internal function  (row 2)
    6c4  < W4 True   ---   > W4 False                              (row 3)
    14c12 < D2 0,1,2,4 --- > D2 0,1,2                              (row 4)
    15c13 < D3 unwatch before=4 --- > D3 unwatch before=3           (row 5)

## Row-by-row root causes (3 buckets, none fixable inside exports_weakdict.rs)

### Rows 1-2 — PyErr_PrintEx/PyErr_Print swallowed again (exports_pydantic.rs / exports_t5r4.rs)
The driver's W2/W6 print via PyErr_Print -> PyErr_PrintEx. The tip body
(crates/ap-ce/src/exports_pydantic.rs:1985) is the OLD swallow-and-clear:

    pub unsafe extern "C" fn PyErr_PrintEx(_exit_on_error: c_int) {
        crate::state::err_clear();   // <- prints nothing
    }

9ab9673c (L10-S2 slice 3, 2026-11-29) had FIXED this to the CPython
print-and-clear contract (`if let Some((class,msg)) = state::err_take() {
println!("{class}: {msg}") }` — stdout, per the driver's merged-stream pin;
the exact removed/added hunk is in `git show 9ab9673c --
crates/ap-ce/src/exports_pydantic.rs`). The revert 4412a874 + re-land
fa6093c7 restored exports_weakdict.rs itself but brought back the
PRE-fix exports_pydantic.rs hunk — `git blame` shows the tip lines still
authored by f056ccb8 (2026-11-23). PyErr_Print (exports_t5r4.rs:310) has
the same swallow posture. **Fix = restore the 9ab9673c body (a ~6-line
patch, verbatim available in git).** Blast radius note for the fixer:
printing errors that were previously silent can add stdout lines to OTHER
differentials that set-and-forget errors on the green path — run the full
ap-ce battery + stdlib 60 after.

### Row 3 — W4: ce-minted weakref token type-name resolves to "object"
W4 asserts `type(r).__name__ in ("ReferenceType","_weakref_token",
"_weakref_proxy","weakref")`. Probed first-hand on tip: the C-minted token
prints `name: object` (repr correctly shows `<_weakref_token object at
0x...>`, so the token IS minted — only the type-NAME face is wrong), and
even the Python-side `weakref.ref(t)` type name answers `object` in this
runtime. Candidate site: crates/ap-ce/src/state.rs:3443-3444 (`_ =>
"object", // refined at to_value` — the refinement bridge evidently no
longer applies for the token/instance shapes). SAME FAMILY as gh #453's
g10 `type: object` row — one root-cause issue filed jointly
(453-issue-draft / 461-issue-draft cross-ref).

### Rows 4-5 — D2/D3: the pydict.clear mutator chokepoint lost its CLEARED fire
The driver's `d.clear()` routes through the builtins `("pydict","clear")`
arm in crates/ap-run/src/builtins_modules.rs:38035, which pops keys WITHOUT
firing. methods.rs:3501-3507 (the attr-call route) HAS the fire (added by
9ab9673c); builtins_modules.rs's twin fire line — present at fa6093c7
(`git show fa6093c7:crates/ap-run/src/builtins_modules.rs | grep
fire_dict_watch` = 1 hit) — was DROPPED in later merge churn (count is 0 at
tip; the loss commits include the t5-openfd merge 8f1e5de4 and the
76e2fd25/6be64e5e merge sweeps). **Fix = re-add the one call, mirroring
methods.rs:3505-3507:**

    crate::weakrefs::fire_dict_watch(&Value::Dict(d.clone()), None, None, 4);

before `return Ok(Value::None);` in the pydict.clear arm. This is the
"second clear route the first differential round missed" that the slice-3
report explicitly names — it regressed silently because no CI gate covers
the pydict.clear watcher route.

## Disposition per the task's buckets
- product gap: ALL 5 rows.
- stale pin: 0 rows (CPython arm re-verified byte-exact this session).
- accepted divergence: 0 rows (pin text is CPython truth; slice-3 landed
  byte-exact against it).
- In-scope fixes applied: NONE — no row's cause is a one-liner inside
  crates/ap-ce/src/exports_weakdict.rs (rows 1-2 live in
  exports_pydantic.rs/exports_t5r4.rs, row 3 in the state.rs/bridge
  type-name face, rows 4-5 in ap-run builtins_modules.rs). Per the
  one-worktree-scope rule I did not edit those files; fix patches are
  ready verbatim in the issue draft (.scratch/triage/461-issue-draft.md)
  and each is small + git-recoverable. No code touched => ap-ce battery /
  stdlib gates not required this leaf; evidence runs performed: g10 leg,
  weakdict both arms, CPython dual-compiles, build_ext_gate g10new test
  (1/0), clearprobe isolation probe.
