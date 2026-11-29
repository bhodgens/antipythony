# NEXT-T5-R1 — stdlib-gap sweep for the torch chain (timeit first)

Date: 2026-11-29. Worktree: `~/.git/worktrees/leaf-t5-r1` (branch
`fix-t5-r1`, off main `4a37ba9`). Target dir: `target` (fresh, CARGO_BUILD_JOBS=4,
one cargo lane). Binary mtime verified before every measurement.

## Modules landed (2)

| module | upstream | sha256 (pristine) | provenance |
|---|---|---|---|
| `timeit.py` | CPython 3.14.7 Lib/timeit.py | `9e7f2be4...` | DEVIATIONS.toml pristine entry |
| `getopt.py` | CPython 3.14.7 Lib/getopt.py | `f42eecb0...` | DEVIATIONS.toml pristine entry |

No importer registration needed: the file finder serves vendored_stdlib/ flat
files by name (disk wins); the embedded_stdlib store was regenerated
(xtask/gen_embedded_stdlib.py → 473 faces) for the standalone-binary case.
`cargo run -p xtask -- stdlib-provenance --check` OK (508 files, 156 deviated).

## Method + findings

Reproduced the torch chain first-hand on a fresh binary with the staged
comfyui + site-packages probe (tests/t5-probe/torch_stage_probes.py shape):
Stage 1 comfy.options OK, Stage 2 folder_paths OK, Stage 3 import torch.

1. **The timeit gap** — `torch/_strobelight/cli_function_profiler.py:11`
   `from timeit import default_timer as timer` (pulled via
   torch/__init__ → _utils_internal → _strobelight.compile_time_profiler
   → cli_function_profiler). First failure under our runtime:
   `ModuleNotFoundError: No module named 'timeit'`. Vendoring timeit alone
   advanced the chain 83 → 94 loaded modules.
2. **timeit.main gap** — `timeit.main([...])` needs `getopt`
   (ModuleNotFoundError at timeit.py:262). Vendored second.
3. **Engine surface A (exec dual-namespace defaults)** —
   `timeit.timeit(<callable>)` compiles a template
   `def inner(_it, _timer, _stmt=_stmt): ...` exec'd with
   `(global_ns, local_ns)`; `_stmt` lives in local_ns. Our exec-registered
   defining frame only carried globals → `NameError: '_stmt'`. FIXED in
   builtin_exec: the defining frame seeds its locals map from the locals
   dict. Minimal repro: `exec("def f(a=y):\n    return a\n", {"x":5},
   {"y":7})` (NameError before, `7` after — byte-exact vs CPython).
4. **Engine surface B (%-format `.*` precision star)** — timeit.format_time's
   `"%.*g %s"` raised `ValueError: unsupported format character '*'`. FIXED in
   ap-obj/str_repr.rs: parse `.` + `*` consuming the next arg (or keyed
   value); negative star → precision 0 per CPython (`'%.*f' % (-1, 1.23456)`
   == `'1'`).

After 1–4 the chain advances deterministically to:

## NEW CHAIN STOP POINT (R2's scope — named precisely)

```
torch/__init__.py:380  _load_global_deps():
    ctypes.CDLL(global_deps_lib_path, mode=ctypes.RTLD_GLOBAL)
→ AttributeError: 'module' object has no attribute 'RTLD_GLOBAL' (module 'ctypes')
```

The vendored ctypes/__init__.py is the inert deviation shim (v0 scrapy
probing shim); `ctypes.RTLD_GLOBAL` is provided by the NATIVE `_ctypes`
C module on CPython, which is unlanded. This is exactly R2 (native
`_ctypes`/dlopen module). NOT implemented here — the chain stops one
AttributeError before torch's `from torch._C import *` dlopen surface.

## Gates (all first-hand, fresh binary mtime-verified)

- RED-first pins from live CPython 3.14.7 output
  (`/opt/homebrew/bin/python3.14`, 3.14.7): 4 new differential tests in
  crates/ap-cli/tests/stdlib_modules_differential.rs —
  `timeit_core_surfaces_differential` (Timer/timeit/repeat/autorange call
  shapes, default_timer identity, exception propagation, __all__),
  `timeit_main_cli_shape_differential` (timeit.main getopt CLI grammar),
  `timeit_pct_star_precision_differential`, and
  `timeit_exec_default_dual_namespace_differential`. Each demonstrated RED
  live before its fix (missing module / NameError / ValueError / NameError).
- `cargo test -p ap-run`: **25 suites, 260 passed, 0 failed** (final run on
  the committed tree; earlier `b4_open_encoding_and_close` +
  `tier_seam_differential` failures reproduced as host memory-pressure
  interference — LM Studio (18GB) + speech.cpp serve (10GB) resident; the
  tier_seam preflight refuses under <2GB free by design; green on re-run
  when pressure subsided).
- `cargo test -p ap-cli --test stdlib_modules_differential`: 51 passed /
  1 failed — the 1 is `a3_oserror_str_format_differential`, PROVEN
  PRE-EXISTING on baseline main@4a37ba9 (git stash → baseline binary fails
  the probe identically). Root cause: module-level `except ... as e` leaves
  an unbound locals tombstone that shadows the later module-level
  `e = OSError(...)` rebind (frame.lookup hits Slot(None) → UnboundLocalError
  before globals). FILED for the parent — engine bug, out of R1 scope,
  2-attempt honest-stop respected.
- `timeit` GT probe (15 structural pins incl. callable stmt, globals kw,
  custom timer, repeat vector, autorange shape, number=0): byte-identical
  PASS on ours vs CPython 3.14.7.
- stdlib-provenance --check: OK. Zero `unsafe` added (+0 lines).
- torch chain stop point re-verified 3/3 runs post-commit.

## Files

- vendored_stdlib/timeit.py, vendored_stdlib/getopt.py (new, pristine)
- vendored_stdlib/DEVIATIONS.toml (2 pristine entries)
- crates/ap-run/src/embedded_stdlib/data.rs (regen, 473 faces)
- crates/ap-run/src/builtins.rs (exec defining-frame locals seeding)
- crates/ap-obj/src/str_repr.rs (%.* precision star)
- crates/ap-cli/tests/stdlib_modules_differential.rs (4 pins)

Commits: 0d3f52f (vendored+provenance+store), 953e000 (engine fixes+pins).

## Honest gaps / filed for later

- a3_oserror except-unbind tombstone bug (pre-existing, baseline-proven).
- The chain was NOT probed past the RTLD_GLOBAL point (that requires R2's
  native _ctypes; the dlopen symbol wall behind it stays R8's capture).
- timeit autorange/repeat timing VALUES are nondeterministic — pins are
  structural (types/lengths/booleans), matching the corpus convention.
- NOTE: `cargo fmt -p ap-run` reformatted pre-existing unformatted code in
  interp.rs/builtins_modules.rs/join_fastpath_differential.rs — REVERTED
  (not this leaf's concern). FUZZ_SEEDS.txt rows appended by the sre fuzz
  suite during test runs were also reverted (test-generated, not authored).
