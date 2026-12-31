# sl-s2verify — t3chat S2 via pure-py shim + dataclasses field-loss reduction (2026-12-17)

Leaf: sl-s2verify (plans/stretch-ladder-202612). Binary:
`/Volumes/tmp/aptarget/docsperf/release/antipythony` (trunk `ce85c1ef`).
Worktree: `/Volumes/tmp/apwt/sl-buftier`, all artifacts under
`.scratch/s2verify/`. No cargo build/test run, no git writes.

## Q-A — S2 via the PURE-PY pydantic_core shim path: **GREEN through instantiation** (with one shim-shape caveat)

**deps_py reconstruction.** The 2026-11-26 `t3chat/deps_py/` shim was
uncommitted and its worktree is gone (searched `/Volumes/tmp`,
`~/.git/worktrees` — nothing). Rebuilt per the NEXT-T3-S25.md staging
record as a staged PACKAGE:
`.scratch/s2verify/cache/site-packages/pydantic_core/{__init__.py,core_schema.py,_pydantic_core.py}`
— real types (SchemaValidator/SchemaSerializer classes, ValidationError,
MISSING/PydanticUndefined sentinels, `__version__` pinned to the
version gate), core_schema members as real classes (pydantic builds
runtime `|`-unions over them in `_core_utils.py`), Handler/Info members
as Protocol subclasses (`functional_validators.py:527` subclasses
`ValidatorFunctionWrapHandler`), `_schema_gather` shimmed honestly
(empty collections). Validated against BOTH staged pydantic faces:
2.14.1 (gh443-era pin, core gate 2.50.1) and 2.14.4 (current PyPI, core
gate 2.50.5) — the 2.14.1 set was re-staged from the surviving gh443
cache. The reconstruction is small (3 files, ~20 KB) and does NOT balloon.

**CPython oracle** (`/opt/homebrew/bin/python3.14`, `PYTHONPATH=cache/site-packages`):
`probe_s2py.py` (S0 shim → S1 import pydantic → S1b import
`pydantic._internal._model_construction` = the S2.5 wall → S2 `from
pydantic import BaseModel` → S2-instantiate `ChatMessage(role,content,turn)`)
— all stages GREEN, both 2.14.1 and 2.14.4.

**antipythony trunk** (`ANTIPTYHONY_CACHE=$PWD/cache antipythony run --no-cache probe_s2py.py`), **no APX_EXT_DIR** (pure-py; the probe `.so` is not in play):

| Stage | Result |
|-------|--------|
| S0 `import pydantic_core` (pure-py shim) | GREEN — `S0 OK type 2.50.1` |
| S1 `import pydantic` | GREEN — `S1 OK 2.14.1` |
| S1b import `_model_construction` (the 11-26 wall d) | GREEN — `S1b OK ModelMetaclass` |
| S2 `from pydantic import BaseModel` | **GREEN** — `S2 OK BaseModel` |
| S2-instantiate `ChatMessage(role=..., content=..., turn=1)` + field read-back | GREEN with the setattr-shaped shim (`ap_fix.out` sha `4c570a50`, **stderr 0 bytes**); dies with AttributeError `'ChatMessage' object has no attribute 'role'` if the shim's `validate_python` writes fields via `object.__setattr__(self,"__dict__",...)` — see Q-B (that is the newly-reduced wall, not a pydantic wall) |

The 2026-11-26 S2.5 record (ALL FOUR GREEN, `D OK user hi`) therefore
**reproduces on trunk `ce85c1ef`** via the reconstructed pure-py shim —
the full PEP-562 re-entrant lazy-import chain (`pydantic.__getattr__` →
`import_module('.main')` → typing/collections.abc walks) completes.

**Differential vs the probe `.so` path:** with `APX_EXT_DIR=t3chat/deps`
and the SAME staged site-packages, the real driver
`t3chat/t3chat.py` still stops at S2 with byte-identical stdout to the
gh443 record (sha256 `453c3649…` == run1.out) and the terminal
`ImportError: cannot import name 'BaseModel' from 'pydantic'`
(`driver_so.out`/`.err`). The `.so` exposes the probe markers
(SchemaValidator as str per NEXT-T3-S2 item a) →
`_mock_val_ser.py:17` `TypeError: unsupported operand type(s) for |`
inside pydantic.main's body → exec drops main → ImportError secondary.

## Q-B — dataclasses field-loss reduction: **the repro is NOT a dataclass bug — instance `__dict__` rebind**

Stdlib-only shapes tried (each on CPython 3.14 oracle + antipythony):

1. `probe_qb_dc.py` — `@dataclass(slots=True)` + defaults + `field`-tuple +
   decorated method walking `functools.wraps` + `default_factory`-ish
   tuple defaults: **GREEN on both** (9/9 fields survive; no field loss).
2. `probe_qb_dc2.py` — ConsoleOptions-shaped non-slots dataclass
   (NamedTuple field, Optional defaults, `@property`, `copy()` via
   `__new__` + `self.__dict__.copy()` mutation): construct/update matrix
   **GREEN on both**.
3. `probe_qb_rich.py` — **real** rich 15.0.0 `ConsoleOptions`:
   `dataclasses.fields()` complete, `con.options.max_width == 40`
   **GREEN on both** — so the fields are NOT lost at class-creation or at
   `Console.options` time, as gh #445 hypothesised.
4. `probe_qb_min.py` — rich's exact `copy()` pattern
   (`options.__dict__ = self.__dict__.copy()` after `__new__`):
   CPython `COPY 40`; antipythony **`COPY FAIL AttributeError 'Opts'
   object has no attribute 'max_width'`** ← reproduces the S5 terminal
   exception verbatim.
5. `probe_qb_min2.py` — **plain (non-dataclass) class with the same
   copy()**: `PLAIN-COPY FAIL` while `DC-COPY OK` (dataclass instances
   ride a different dict path); proves dataclasses are innocent.
6. Minimal reduction (`probe_qb_min4.py`, stdlib-only, no imports beyond builtins):
   ```python
   class A:
       pass
   a = A()
   a.__dict__ = {"x": 1}      # CPython: rebinds the instance dict
   getattr(a, "x")            # CPython -> 1 ; antipythony -> AttributeError
   vars(a)                    # CPython {'x': 1} ; antipythony {'__dict__': {'x': 1}}
   ```
   and the inverse case (`probe_qb_min3.py`): rebinding over an existing
   populated instance dict keeps serving the OLD values
   (`read x: 9` on CPython vs `read x: 1`, `read y: MISSING` on
   antipythony).

**Mechanism:** on the interp, `instance.__dict__ = d` is handled as an
ordinary attribute store — the dict lands **under the key
`'__dict__'` inside the live instance dict** instead of replacing the
instance dict. So every "copy-by-rebind" idiom (rich `ConsoleOptions.copy`,
`Panel`'s cached `_title`, pydantic's store-dict validator shim) loses
exactly the attributes assigned post-`__new__` while `__init__`-assigned
attributes that were read through a surviving path look fine. The
`dataclasses.py:532 _FuncBuilder.add_fns_to_class` terminal frame in the
S2/S5 traces is **frame-attribution noise (F-INTERP-2 scrambled stack)**,
not the causal site: none of the passing repros (dc/dc2/rich-fields)
implicate `_FuncBuilder`, and the failing repro (min2/min4) never
touches `dataclasses` at all. The vendored-dataclasses
`method_annotations[name]` lookup is entered during the failing call's
scrambled-stack unwind (decorator machinery of `functools.wraps`-walked
`_set_name`-style helpers), absorbed via `_collections_abc Mapping.get`,
and misprinted as the innermost frame.

## Q-C — re-entry guard / #437 re-scope verdict

- Survey Q2's "no import re-entry guard" claim checked against trunk:
  `crates/ap-run/src/importer.rs` carries CPython's
  partial-module-in-sys.modules contract (gh #222 pre-insert, W117
  pre-insert comments at lines ~1344/~1370) — i.e. the guard is the
  pre-insertion into `sys.modules`, plus 3b85af76's F-STRUCT-1 chain
  fixes (`import_module` seam ordering; ancestor of ce85c1ef). There is
  no separate blocking/re-entrant-import table à la CPython
  `_blocking`, and none is needed for this shape.
- **The #437 mechanism (re-entrant lazy import through PEP-562
  `__getattr__` of a partially-initialized package) does not reproduce
  on trunk via the pure-py path** (Q-A S2 GREEN end-to-end). The live
  S2 wall in `t3chat/deps` is **only the probe `.so` str-marker
  extension surface** (NEXT-T3-S2 item a — gh #438 / Plan 10.04 family).
  #437 can be re-scoped: its `ImportError: cannot import name
  'BaseModel'` bytes remain reproducible but are a SECONDARY effect of
  the extension gap; the interp-side F-STRUCT-1 premise is closed by
  3b85af76 + ff138ad/37495a5d/4a270b5.
- The instantiation-level S2 failure and the S5 `ConsoleOptions` failure
  share ONE root fix: **instance `__dict__` assignment must rebind the
  instance dict** (setattr path). That supersedes gh #445's
  dataclasses framing.

## Artifacts (`.scratch/s2verify/`)

- `probe_s2py.py` + `ap_fix.{out,err}` (trunk S2 pure-py GREEN, stderr 0 B),
  `ap_s2py.{out,err}` (store-dict shim variant), `oracle.{out,err}`
- `driver_so.{out,err}` (probe-path differential vs gh443, stdout sha match)
- `probe_qb_dc.py`, `probe_qb_dc2.py`, `probe_qb_rich.py`,
  `probe_qb_dc4.py`, `probe_qb_dc5.py`, `probe_qb_min{,2,3,4,5}.py`
  (+ `.out/.err`) — the field-loss reduction ladder
- `probe_s5_gh443.py` + `s5.{out,err}` — original S5 wall re-confirmed
  under this staging
- `cache/` — reconstructed deps_py staging (pydantic 2.14.1 active,
  2.14.4 parked as `pydantic-2144/`)
- Comment drafts: `437-comment.md`, `445-comment.md`
