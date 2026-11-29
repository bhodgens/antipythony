# Plan 10 S2, second slice — the capsule tier (fix-plan10-caps)

Date: 2026-11-28. Worktree `~/.git/worktrees/leaf-plan10-caps`, branch
`fix-plan10-caps` off main f11795d. CPython oracle:
/opt/homebrew/bin/python3.14 (3.14.7). ONE cargo lane held (helper bins
pre-built: `cargo build -p ap-cli --bin ap-run-eval --bins` both profiles
— the documented GOTCHA; the first gate run failed 12 fix_pass tests on
the missing debug bins before the build).

## 1. Survey — the exact demand

`tests/t5-probe/torch_symbol_delta.json` bucket S2-capsule (8 members):
PyCapsule_New / PyCapsule_GetPointer / PyCapsule_IsValid /
PyCapsule_GetDestructor / PyCapsule_SetDestructor /
PyCapsule_GetContext / PyCapsule_SetContext / PyCapsule_GetName.
In-family additions landed with them: PyCapsule_SetName (abi3 setter;
NEXT-S2-BUFFER's survey listed SetName as the 8th — the delta json's 8
includes GetDestructor instead; both setters are in the landed face) +
PyCapsule_CheckExact + the PyCapsule_Type token (S1-token bucket had
PyCapsule_Type listed; the header token fn + macro now exist). The
pre-existing PyCapsule_Import stub (exports_pydantic.rs, S3-loud-fail)
is unchanged — capsule NAMESPACES are the S3 member, not the object.

CPython 3.14.7 dialects probed first-hand with ctypes.pythonapi BEFORE
implementation (every message byte-pinned):
- GetPointer wrong name -> ValueError `PyCapsule_GetPointer called with
  incorrect name`; non-capsule -> ValueError `PyCapsule_GetPointer
  called with invalid PyCapsule object` (ValueError NOT TypeError on
  3.14 — the S1-era assumption would have been wrong).
- Every getter/setter over a non-capsule: ValueError `PyCapsule_<op>
  called with invalid PyCapsule object`. IsValid never raises (0).
- PyCapsule_New(NULL, ...) -> ValueError `PyCapsule_New called with null
  pointer`.
- NULL-name capsules: GetName -> NULL, IsValid matches name==NULL only,
  GetPointer(c, NULL) works, SetName(NULL) is a no-op rc=0 (name stays
  NULL), SetName over a NULL-name capsule ADOPTS the name (probed).
- Destructor: fires on GC (probe: c with C dtor, del + gc.collect() ->
  fired=1); GetDestructor returns the raw fn pointer; SetDestructor rc=0.
- Object surface: repr `<capsule object "n" at 0x...>` (NULL-name prints
  `NULL` unquoted); str == repr; bool always True; identity eq; hashable;
  NOT subclassable (`type 'PyCapsule' is not an acceptable base type`);
  NOT weakrefable (`cannot create weak reference to 'PyCapsule' object`);
  AttributeError dialect `'PyCapsule' object has no attribute 'x'`;
  memoryview(capsule) -> the standard bytes-like TypeError naming
  'PyCapsule'.

## 2. What landed

### C-API face (crates/ap-ce/src/exports_capsule.rs, 11 symbols)
PyCapsule_New/GetPointer/IsValid/GetDestructor/SetDestructor/
GetContext/SetContext/GetName/SetName + PyCapsule_CheckExact +
apx_PyCapsule_Type (the header `PyCapsule_Type` macro dereferences it).
Errors ride the S1 err_set thread-state; every dialect string is the
probed CPython byte-exact text. Header: include/apx_python.h gains the
9 decls + the PyCapsule_Type/CheckExact macros (stable-abi3 shape).

### Seam (crates/ap-ce/src/capsule_ctx.rs)
The BufferOp pattern verbatim: one CapsuleFn registered-fn-pointer
installed by ap-run's ce_bridge (`install_capsule`), ten total ops
(MakeCapsule/NameOf/ContextOf/SetContext/DestructorOf/SetDestructor/
SetName/TakePointer/NamePtr/TypeValue). Zero unsafe added in the seam.

### Runtime face (crates/ap-run/src/capsules.rs)
The memoryview pattern (A-4 no-Value-arm): Opaque "PyCapsule" over
attrs (<ptr>, <name>, <context>, <dtor>, <consumed>). Python-visible
surfaces wired: builtins ctor ("PyCapsule" — the pure-Python shim
shape: pointer as int, name optional), type-name arms (the three
call_value_builtin sites + isinstance type list), __module__ builtins
row, truthiness (ALWAYS True — the user_truthiness arm + the bool()
class-protocol arm), repr (ap-obj default_repr PyCapsule arm rendering
live state: `<capsule object "n" at 0x...>` / NULL), attr-miss dialect
(classes::display_type_name PyCapsule arm), weakref rejection
(gcsupport::weakrefable false arm), subclass rejection
(classes::exec_class_def base walk TypeError).

### Destructor-at-dealloc (the 2-attempt story)
Attempt 1: the gc seam — ap-gc/weakbridge.rs gains capsule_has_dtor +
capsule_fire_dtor (set_capsule_bridge; additive, the 5-slot set_bridge
untouched); gcmod has_del answers true for capsules with <dtor> and the
finalizer loop fires the C fn pointer through the seam (transmute to
`extern "C" fn(usize)`, the capsule handle rides as a minted CeHandle —
probe_dtor contracts stay valid because ce handles are never freed).
Has a unit gate (crates/ap-gc/tests/capsule_seam.rs) proving the seam
wiring without the interpreter. RESULT: seam worked but the destructor
never fired — the leaked ce handle (the ce ownership model never frees
handles) holds one immortal Arc strong ref, so the subtract-refs seeding
(scut > internal + 1) saw every capsule as externally-referenced and it
never entered garbage.

Attempt 2: gcmod's seeding skips capsules (they cannot participate in
cycles — attrs reference only the name string + raw ints — and nothing
is kept alive THROUGH a capsule), so a capsule is judged garbage exactly
when no root-reachable object points at it. RESULT: P10 fired=1,
byte-matching CPython. 2 attempts used, within budget; honest-stop NOT
triggered.

### memoryview-over-capsule
RECORDED NOT LANDED (the honest scope call): CPython memoryview(capsule)
rejects with the bytes-like TypeError (probed — capsules are NOT buffer
exporters on 3.14), so there is no memoryview-over-capsule PATH to land;
what exists is the error-dialect requirement, which is covered by the
type-name arms (the rejection message names 'PyCapsule' correctly). A
capsule EXPORTING a buffer (Py_buffer over capsule memory) would be the
S3 torch/numpy-tier member and rides with PyCapsule_Import's namespace
work.

## 3. Gates (all first-hand, one cargo lane)

- Capsule differential (tests/ce-s1/capsule.c + capsule_driver.py +
  expected/capsule_cpython314_stdout.txt): the same-source dual-compile
  pattern (antipythony build-ext vs real Python.h). 22-line stdout
  BYTE-EXACT vs CPython 3.14.7 (11 C-API probes + the 11-line lifecycle
  battery: repr prefix/str-eq/identity-eq/hash/subclass-rejection/
  weakref-rejection/attr-miss-dialect/destructor-fired-on-GC P10=1),
  both arms rc=0. Expected re-captured from a fresh CPython run
  in-session; antipythony arm verified byte-identical after each fix
  round.
- `cargo test -p ap-ce -p ap-run`: 26 suites ok / 297 passed / 0 failed
  EXCEPT tier_seam_differential (3 tests), which fails ONLY on its
  memory-pressure PREFLIGHT (tier_seam_differential.rs:78 — machine
  under sustained external cargo load from sibling sessions; the suite
  refuses to start, it does not fail an assertion). tier_seam ran 3/3
  GREEN first-hand earlier this session when a genuine free-memory
  window opened (documented NEXT-S2-BUFFER posture: bounded wait +
  gate-opening retry; ~6 further window attempts recorded, the host
  never re-opened the 2.15GB window before session end).
- `cargo test -p ap-gc --test capsule_seam`: 1/1 (the seam unit gate).
- rustfmt --check on every touched file: clean (the repo-wide fmt check
  shows ONE pre-existing diff in ap-codegen-wasm/tests/bughunt_wasmfix.rs
  — not touched by this leaf, present on the committed main tree).
- unsafe gate: zero `unsafe` on diff '+' lines of TRACKED files; the two
  new files' unsafe blocks are enumerated in the commit messages.

## 4. Record — what this closes

- C-API symbols landed this slice: 8/8 of the S2-capsule bucket +
  SetName/CheckExact/Type-token = 11 members. Torch demand: covered
  moves 146 -> 154 (delta 174 -> 166).
- S2-core floor 15 -> 7 (capsule family gone). Remaining: weakref (3),
  dict-watchers (3), misc 1 — the slice-3 set, all priced mechanical
  under the same Opaque-payload model except dict-watchers (needs the
  MutableMapping hook seam, the same registered-fn shape as BufferOp).
- PyCapsule_Import stays the S3 loud-fail stub (capsule namespaces =
  numpy tier; the object tier is now complete).

## Honest-stop notes

- The 2-attempt budget was used IN FULL for destructor-at-dealloc and
  both attempts landed (seam + seeding skip) — no honest-stop.
- Known recorded divergence: none found — every probed surface matched
  byte-exact on the first differential that reached the gate.
- Known host limitation (NOT a code issue): the tier_seam preflight
  needs >2.15GB "Pages free"; macOS keeps Pages free low by design and
  two sibling agent sessions kept the machine loaded. The suite's own
  3/3 green run earlier this session is the first-hand evidence; the
  recorded final state is honest about the gate state at session end.
