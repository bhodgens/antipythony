# t5-prewalls verdict (gh #442) — leaf sl-t5pre, 2026-12-17

MEASUREMENT leaf. Binaries used (no cargo run — lane busy, per brief):
- `/Volumes/tmp/aptarget/sl-wave1/release/antipythony` (sha256 `cb242eeb4222c4be…`, built 01:55, trunk ce85c1ef lineage)
- `/Volumes/tmp/aptarget/docsperf/release/antipythony` (sha256 `88cc240cc110e929…`, ce85c1ef)
- A/B control: `/Volumes/tmp/aptarget/fx-t5r51/release/antipythony` (fix-189-stack-tip lineage)
Oracle: `/opt/homebrew/bin/python3.14` (CPython 3.14.7). Raw captures:
worktree `.scratch/t5pre/` (`ap_*` = ours, `cp_*` = oracle, `ips_*` = crash decodes).

Ancestry grounding (main tip ce85c1ef): R47 `e808cfdc` ON main, R48B `25884fa2` ON
main, T5-stack merge `52193da2` ON main; R48 `b7e22cf1` (slot-wrapper `__ge__` face)
is NOT on main (fix-189 tip only). Both tested binaries post-date the stack merge.

## Wall 1 — typing `ContextManager` hang: **GONE**

`tests/t5-probe/t4_typing_contextmanager_hang.py` under BOTH trunk binaries:
- rc=0 (<2 s; 120 s cap never approached), stdout
  `PRE / has ContextManager: True / pre-import / post-import / DONE`, stderr empty
  (`.scratch/t5pre/ap_t4_typing_contextmanager_hang.out`).
- Oracle arm byte-identical stdout (`.scratch/t5pre/cp_t4.out`).
- Timing margin: `typing.ContextManager` resolves in 0.032 s (`.scratch/t5pre/ap_f3.out`).
The NEXT-T5.md:26 hang (rc=124, zero output past PRE) does not reproduce on trunk.
Cleared by the interp.rs module-`__getattr__`/`make_union` re-lock fix
(NEXT-T5.md:43-44 already noted "documented fixed at interp.rs:23285-23301");
vendored `vendored_stdlib/typing.py:3904` alias route now terminates.

## Wall 2 — importlib machinery degradation: **GONE (F1, F2, F3 all dead)**

F1 `str.splitlines(keepends=True)` + `bytes.splitlines` (NEXT-T5.md:60-72):
- `splitlines_keepends_repro.py` rc=0: `['import abc\n', 'import builtins\n']`,
  join round-trip exact, `b"a\nb\n".splitlines(keepends=True)` = `[b'a\n', b'b\n']`
  (`.scratch/t5pre/ap_splitlines_keepends_repro.out`).
- Full differential `splitlines_diff_probe.py` (every terminator class incl. `\r\n`,
  `\v`, `\x85`, `\u2028`, `\u2029`, CJK, kwargs, empty/boundary cases, bytes family):
  ours vs CPython 3.14.7 stdout **byte-identical** (`diff` clean;
  `ap_splitlines_diff_probe.out` vs `cp_splitlines_diff_probe.out`, both rc=0).

F2 importlib.native stubs (NEXT-T5.md:73-81):
- `importlib_machinery_stub_repro.py` rc=0: `SourceFileLoader.__module__ ==
  _frozen_importlib_external` (was `__main__`), ctor returns a real loader object,
  `spec_from_file_location(...).loader.exec_module` resolves — **exec_module OK**
  (`.scratch/t5pre/ap_importlib_machinery_stub_repro.out`).
- Residual non-blocking API drift: `SourceFileLoader.__dict__` keys differ from
  CPython (ours lists the loader method family; CPython's frozen class dict shows
  `__firstlineno__`/`_cache_bytecode`/`set_data` etc.). Surface-shape drift only;
  no behavior claim of the wall survives. Not part of #442's blocking scope.

F3 `find_spec("torch")` → None (NEXT-T5.md:82-88):
- Trunk binary: `find_spec("torch")` returns a real
  `ModuleSpec(... origin='.../torch/__init__.py', submodule_search_locations=[...])`
  (`.scratch/t5pre/ap_f3.out`). `find_spec` is side-effect-free (fake-package probe
  confirms target not executed, matching CPython). GONE.
- (The 01:56 rc=139 capture in `ap_findspec.out` was the FULL `exec_module(torch)`
  arm of that same probe hitting the live numpy crash band below — not F3.)

## Live torch-chain head wall (task 2) — NOT the #444 PyInit stop

`torch_r8_stage_import.py` (homebrew site-packages, torch 2.13.0 + numpy 2.4.6)
under sl-wave1: **SIGSEGV rc=139, deterministic 3/3** (+ docsperf + fx-t5r51 binaries
same fault). .ips decode (`.scratch/t5pre/ips_latest.txt`):
```
KERN_INVALID_ADDRESS at 0x00050000c0000038 (PAC failure)
  antipythony seed_cast_info_loop_slot   <- FAULTING FRAME IS OURS
  antipythony runtime_pycall
  PyObject_CallFunctionObjArgs
  _multiarray_umath +0x1c56c4 get_initial_from_ufunc
  _multiarray_umath +0x1c5488 PyArray_NewLegacyWrappingArrayMethod
  ... InitOperators / initumath / _multiarray_umath_exec
```
i.e. the chain now STOPS INSIDE numpy's `_multiarray_umath` exec — the legacy-wrap
ufunc identity-pack band — long before `torch._C` is ever dlopen'd. The #444
`PyInit/multi-phase init` stop (measured 2026-11-29 against a leaf-t5-sinit binary,
`tests/t5-probe/torch_r14_after_typelayout_r2.json`: graceful ImportError rc=0)
is currently **masked**: on trunk binaries the numpy band crashes first, so the
graceful torch._C stop is not reachable. #444 remains open but is NOT the head.

Per-image stops on trunk binary (both crash classes, 3/3 / 2/2):
- numpy 2.4.6 (homebrew, sha256 `e664840d…`): SIGSEGV in
  `seed_cast_info_loop_slot` (call seam `crates/ap-run/src/ce_bridge.rs:1805`,
  fn `:233`, via `runtime_pycall` `:2218`) under `get_initial_from_ufunc` —
  the blr target is the immortal-tag value `0x50000c0000038` read as a code ptr.
- numpy 2.4.3 (venv, sha256 `700142ac…` stock — same image R49 gated):
  SIGBUS `EXC_ARM_DA_ALIGN at np+0xd106f discover_descriptor_from_pylong`
  under `get_initial_from_ufunc` (rc=138, `.scratch/t5pre/ips_bus.txt`) — the
  R13-era +0x78-stride legacy-wrap posture hole; fx-t5r51 binary IDENTICAL.
- Pure-Python numpy 2.4.3 stop BEFORE the C band (`np_venv.py`, rc=1,
  `.scratch/t5pre/ap_npvenv.out`): `numpy/_utils/_inspect.py:76 getargs` →
  `TypeError: arg is not a code object` from `overrides.py:148
  array_function_dispatch` — our function objects lack the legacy `__code__`
  getargs shape (`KeyError: b'APX_SFCDBG'` trace noise en route). A distinct,
  earlier LIVE degradation — not one of the #442 walls; worth its own issue.

Signal-exit rule applies (ledger): these are crashes, not clean named stops —
the chain head wall is classified as "numpy legacy-wrap descr/ufunc band crash
(numpy-version-dependent), pre-#444". The R48 `__ge__` face + R49/R51 descr-band
repair stack lives on fix-189 and is only PARTIALLY on main (R48B yes, R48 no);
full-stack binaries still SIGBUS on the venv image — the band crash is live on
both tested lineages.

## Classification summary
| wall | claim | status | evidence |
|---|---|---|---|
| 1 | typing ContextManager HANG | **GONE** | rc=0 3× binaries, byte-match oracle |
| 2 F1 | splitlines keepends drop + bytes missing | **GONE** | full differential byte-identical vs 3.14.7 |
| 2 F2 | importlib stubs / opaque loader | **GONE** | real loader, exec_module OK |
| 2 F3 | find_spec(torch)=None | **GONE** | real ModuleSpec, no side-effect |
| head | torch chain current stop | LIVE crash band (numpy legacy-wrap), masks #444 PyInit | .ips 3/3 SIGSEGV / SIGBUS, both numpy images |

## Follow-up recommendations (no fixes made — measurement leaf)
1. Close/retarget #442 as STALE-GONE with the byte evidence above (both pre-walls
   cleared by the landed T5 stack + interp.rs typing fix; the R48-era ledger agrees).
2. The real head is the numpy legacy-wrap ufunc band crash on CURRENT binaries
   (faulting frame `seed_cast_info_loop_slot`, ce_bridge.rs:233/:1805) — distinct
   from #444; price as the next R-round (R52-class), re-deriving word offsets live.
3. File the pure-Python `inspect.getargs`/`__code__` gap surfaced by
   numpy 2.4.3 `overrides.py` (early stop, cheap oracle repro).
