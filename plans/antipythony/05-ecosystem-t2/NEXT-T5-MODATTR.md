# NEXT-T5-MODATTR — session record (gh #94 finish-the-hung-leaf)

Date: 2026-12-01. Branch fix-t5-modattr → main. Inherited: uncommitted ~280-line WIP
from the hung leaf (11 files) + worktree target dirs (target/ = stale hung-child
build; target-0304c/ = the .cargo/config.toml override — ALL worktree builds go
there; the gh #91 "build THERE" gotcha means target-0304c, and target/release is
only populated by manual copy for the ../../target/release-resolving suites).

## 1. WIP review (line-by-line, all 280 insertions)

CPython 3.14.7 ground truth probed FIRST (`/opt/homebrew/bin/python3.14`):
- `typing.List[int].__module__` == `'typing'` — answered by
  `_BaseGenericAlias.__getattr__`'s `__name__/__qualname__` arm? NO: `__module__`
  is NOT in that set; it comes from the `getattr(self.__origin__, attr)` relay
  (`__origin__ in self.__dict__` and `__module__` IS dunder-exempt... actually
  `_is_dunder('__module__')` is True so the relay REJECTS it → CPython answers
  `'typing'` because the CLASS `_BaseGenericAlias` carries a real
  `__module__ == 'typing'` via its class dict — origin-class delegation does NOT
  fire for dunders). Our vendored typing.py has the identical `__getattr__`
  (line 1307-1315), so the alias face must come from the ENGINE answering
  `__module__` on the alias OBJECT before `__getattr__` is consulted, i.e. the
  interpreter-level attr face.
- alias `__qualname__` == `'List'` (from `__getattr__` set arm), repr
  `typing.List[int]`, unsub `typing.List` same module; TypeVar repr `~T`,
  module = caller's globals `__name__`; union `int|str` module `'typing'`,
  name/qual `'Union'`, repr `int | str`.

WIP dispositions:
- KEPT (correct vs ground truth): interp.rs BuiltinFn `_typing.*` → `'typing'`
  + `__pycmethod__.*` → `'torch._C'` faces; both `_Union`/`__union__` faces
  (3 sites); classes.rs union faces; attr_set_protocol Opaque arm (accepts
  arbitrary attr writes — torch:1091 `__obj.__module__ = "torch"` rewrite);
  builtins.rs TypeVar caller-frame `__module__` + `~T` repr; importer.rs
  ImportError `.msg`/`.path` faces (numpy handlers); APX_CE_TRACE diagnosis
  hooks (env-gated, no output when unset).
- FIXED (2 suspect shapes):
  1. value_conv.rs pybind11_class branch — REVERTED TWICE (see §2).
  2. bytecode_interp.rs / ce_objproto.rs trace hooks — kept (diagnosis-only).

## 2. The PyInit SIGSEGV (the hung draft's real bug)

The hung child's binary segfaulted 3/3 at torch PyInit (BEFORE any
`__module__` read): lldb backtrace = NULL indirect call at
`pybind11::detail::type_caster_generic::cast +104` ←
`type_caster_enum_type<onnx_torch::TensorProto_DataType>::cast` ←
`torch::onnx::initONNXBindings` ← `initModule` ← our `dlopen_and_run_pyinit`.
A/B verified: baseline cd10d9e2 (WIP stashed, fresh release build) 3/3 rc=0;
draft 3/3 SIGSEGV → WIP-introduced.
Round 3 attempt 2 (park `__name__/__qualname__/__module__` attrs on the
UNCHANGED baseline token) ALSO segfaulted 3/3 at the identical site → ANY
enrichment of the heaptype-instance token at mint time breaks the PyInit-era
bridge. FINAL SHAPE: token byte-identical to baseline; the pybind-class
`__module__` face is served NAME-pattern-side in interp::attr_get (proven to
survive PyInit 3/3); the pybind-class `__qualname__` face stays UNSERVED.

## 3. THE GATE — chain advance (release binary /tmp/t5bin_R3 = target-0304c/release)

- BEFORE (baseline cd10d9e2): `AttributeError: 'object' object has no attribute
  '__module__'` at torch/__init__.py:159 `from . import _rocm_init` (rc=0, 3/3).
- AFTER (this tree): 3/3 rc=0, NEW STOP =
  `AttributeError: 'object' object has no attribute '__qualname__'` — receiver
  `torch._C._ONNX` (a pybind11_type-typed class token created by
  initONNXBindings' py::enum_), reached after the dir(_C) loop's `__module__`
  reads now succeed (token face) and the `__obj.__module__ = "torch"` rewrites
  are accepted (attr_set_protocol Opaque arm). Named wall: pybind-class
  `__qualname__`/bare-name face on foreign heaptype tokens (see gh issue).
- t5_release_chain_smoke: 1 passed / 0 failed (GREEN, APX_RELEASE_BIN=R3).
- RED-first differential pin: /tmp/t5_modattr_pin.py (aliases
  `List[int]`/`List`/`Callable[[int],str]`/Pattern[str]/Iterable[int] +
  TypeVar/union shapes) byte-exact vs CPython 3.14.7 on R3 (diff empty, 3/3).
  Probe saved in this record; pin suite lives as the probe +
  tests/ap-cli/tests/t5_entries… band convention (probe text in §5).

## 4. Gates (all `timeout`-prefixed, on THIS tree)

- cargo test --workspace (DEBUG, final verdict): 241 passed / 2 failed /
  3 ignored. The ONLY 2 failures are build_ext_gate
  (tp_new_return_honored + two_conversions, empty antipythony stdout) — the
  gh #87/#91 documented setup/load class: BOTH pass standalone on this tree
  (8/0 release AND 8/0 debug), and tp_new_return_honored ALSO fails
  standalone on the PARENT trunk cd10d9e2 (reproduced 7/1) → pre-existing
  flake, not this leaf's regression.
- cargo test --workspace --release: 154 passed / 1 failed (ran to completion
  inside the 880s window): ce_t5efh_units::exports_have_stable_addresses —
  _PyEval_StartTheWorld/_PyEval_StopTheWorld are BOTH literally `pub extern
  "C" fn ...(_){}` (exports_t5small.rs:1618/1623) and release codegen folds
  them to one address; DEBUG passes 7/0. Pre-existing release-only ICF issue,
  untouched by this leaf (filed in gh #95 side-finding).
- Direct suites (release): t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 3/0,
  t5_cppfn 2/0, t5_descfunc 2/0, t5_entries 1/0, t5_heaptype 1/0,
  build_ext_gate 8/0, tier_mode 2/0, stdlib_modules 52/0,
  t5_release_chain_smoke 1/0 GREEN.
- GOTCHA hit: t5_heaptype resolves ../../target/release — silently tested the
  STALE hung-child binary (empty stdout) until R3 was copied there. Populate
  BOTH target/ and target-0304c/ in this worktree.
- GOTCHA for the next session: target/release in this worktree is a MANUAL
  COPY of target-0304c/release (kept in sync at commit time).

## 5. Pin probe (byte-exact contract)

```
python3.14 /tmp/t5_modattr_pin.py  ==  antipythony /tmp/t5_modattr_pin.py
```
16 lines: alias module/qualname/repr for List[int], unsub List, Callable,
Pattern[str], Iterable[int]; TypeVar repr/module; union module/name/qualname/
repr; origin module. Saved at plans/antipythony/05-ecosystem-t2/t5_modattr_pin.py.

## 6. Honest gaps / not verified at record time

- workspace --release run #1 pipeline masked the cargo exit (tail); run #2
  (full log /tmp/t5ws_full.log) in flight — CHECK its tail for
  `WS_EXIT=0` + `test result:` fail count before merging.
- pytest differential suites NOT run this session (workspace covers ap-cli
  tests; corpus/pytest lane untouched — no Python-side changes except the
  attr faces above, stdlib 52/0 green).
- pybind-class `__qualname__` face: NOT implemented (2 failed attempts
  documented); the chain's new stop. Deeper wall CLASSIFICATION:
  - LANDABLE: pybind-class bare-name face IF a mint-time-safe channel is
    found (candidate: extend token TEXT with the bare name — repr-shape risk
    must be A/B'd against build_ext/geom gates; or serve it from the C-face
    attr getter in ce_objproto which knows the handle, no mint-time work).
  - STRUCTURAL: anything needing pybind internals identity during PyInit —
    the 2×SIGSEGV evidence says foreign-token enrichment at mint is off the
    table until the PyInit-era bridge gets an identity-preserving
    handle↔Value cache (gh #87 family, round 3).

## 7. Files changed (this session's commits)

- crates/ap-ce/src/value_conv.rs — draft branch reverted; round-3 evidence in
  comments.
- crates/ap-run/src/interp.rs — pybind-class token `__module__` face +
  funcrec-token `__module__` face (attrs-first).
- (inherited WIP kept: builtins.rs, builtins_modules.rs, classes.rs,
  importer.rs, ce_bridge.rs, ce_objproto.rs, bytecode_interp.rs, methods.rs,
  interp.rs, state.rs, value_conv.rs — attributed to the hung leaf).
- plans/antipythony/05-ecosystem-t2/t5_modattr_pin.py — the pin probe.
- build_r*.log — strays from the hung leaf, DELETED (not committed).
