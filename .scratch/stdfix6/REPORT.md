# stdfix6 REPORT — gh #668 (str is* unicode digit classes) + gh #669 (posixpath expandvars/defpath VENDORED_WINS)

Branch: `fix/stdfix6-str-ospath` (base = origin/main @ e5204b799)
Worktree: /Volumes/tmp/apwt/stdfix6 (CARGO_TARGET_DIR=/Volumes/tmp/aptarget/stdfix6)
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). All runs fenced (fence-run.sh),
APX_CE_* scrubbed before every probe/gate run.

## Verdict: 5 REDs addressed — 2 flipped GREEN (gh #668 st15 + gh #669 op06), 3 remaining priced (gh #669 op01/op03/op05, outside this leaf's named fix scope)

## Fixes applied

### gh #669 (op06_expanduser_misc: expandvars identity + defpath ':') — GREEN
Three faces, all needed (a fix cascade discovered by live probing):

1. **`crates/ap-run/src/importer.rs` — VENDORED_WINS posixpath band**: added
   `expandvars` + `defpath` to the name-gated override list. The vendored
   pristine posixpath.py (DEVIATIONS row, sha-pinned) defines both correctly
   (`defpath = '/bin:/usr/bin'` at line 21, `expandvars` at line 291); the
   name-gated copy previously kept the native identity-fn marker and the
   `':'` const. Scope: these two names ONLY — the rest of the posixpath face
   keeps the native callables that already pass the differential battery.
   (Only posixpath/ntpath define these names top-level among augmented
   modules; ntpath is not augmented, so the band is effectively
   posixpath-scoped.)
2. **`vendored_stdlib/os.py` — `_Environ.__getitem__` live-env fallback**
   (DEVIATED file, row refreshed): the engine holds MULTIPLE os module faces
   (the vendored os.py augment exec's `import os as _os_mod` resolves through
   a context whose sys.modules lacks the user's insert — probed:
   `sys_modules_get("os")` MISSES inside `augment_with_vendored`), each
   snapshotting the env at its own build time. The os face captured by the
   vendored posixpath's `expandvars` globals carried a STALE environ
   snapshot, so `$HOME` expanded (process-start var) but `$PXV` (set at
   runtime via `os.environ[...] = ...`) did not. Fallback: on snapshot miss,
   consult `os.getenv(key)` (the native arm reads `std::env::var`, which the
   `_Environ.__setitem__` putenv path keeps live) before raising KeyError.
   Byte-exact for all probed shapes incl. unknown-var leave-unchanged and
   bare-`$` no-op.
3. **`crates/ap-run/src/builtins_modules.rs` — putenv/unsetenv environ sync
   widened** (`os_environ_faces()`): the sync after `std::env::set_var` /
   `remove_var` now covers BOTH os faces (module-cache face via
   `os_environ()` + sys.modules face, deduped by `addr_of_value`) and BOTH
   environ shapes (plain Dict face and the vendored `_Environ` Obj whose
   `_data` dict is bytes-keyed). Previously the sync hit only the plain-Dict
   shape of the cached face, leaving every `_Environ` snapshot stale.

A/B (pre-fix main-tree binary): `$PXV`/`${PXV}` unexpanded, defpath `:`;
post-fix: oracle-exact.

### gh #668 (st15_is_methods: isdigit/isdecimal reject non-ASCII Nd digits) — GREEN
**`crates/ap-run/src/builtins_modules.rs`**:
- New `py_str_digitlike(cp, table)` predicate over the gh214 UCD tables
  (the SAME `DIGIT`/`DECIMAL` tables the unicodedata faces binary-search).
  Oracle-exact over the FULL code-point space (verified by generated-table
  census vs live `unicodedata.digit`/`unicodedata.decimal`:
  788 digit / 660 decimal code points; the tables carry exactly 100 extra
  entries in NINE Cn ranges assigned in newer Unicode —
  10D40-10D49, 116D0-116E3, 11BF0-11BF9, 11F50-11F59, 16130-16139,
  16D70-16D79, 1CCF0-1CCF9, 1E4F0-1E4F9, 1E5F1-1E5FA — which CPython answers
  False for; excluded explicitly). Lone surrogates (no char form) are
  neither.
- `str.isdigit` arm (pystr band): was `0x30..=0x39` ASCII-only → now
  `py_str_digitlike(cp, DIGIT)` (Nd + ² ³ ¹ + circled/subscript digit faces).
- `str.isdecimal` arm: was `is_numeric() && is_alphanumeric() &&
  is_ascii_digit()` → now `py_str_digitlike(cp, DECIMAL)` (Nd exactly).
  Strictness preserved: `²`.isdecimal() False, `①`.isdecimal() False.
- `isnumeric` untouched (Rust `is_numeric()` face already oracle-exact).

Census (probe REDs, both sides, from `.scratch/stdfix6/`):
```
                              oracle              pre-fix apx
'²'.isdigit()                 True                False
'①'.isdigit()                 True                False
'٣'.isdigit()                 True                False
'٣'.isdecimal()               True                False
'٣'.isnumeric()               True                True (already green)
'½'.isdigit()                 False               False
```

## Probe tables (fresh binary /Volumes/tmp/aptarget/stdfix6/release/antipythony, fenced, APX_CE-scrubbed)

### probe-strmethods.py — 20 cases: **GREEN 20, RED 0** (was 19/1)
| case | verdict |
|---|---|
| st01..st14, st16..st20 | GREEN |
| **st15_is_methods** | **GREEN (was RED)** |

Raw: `.scratch/stdfix6/probe-strmethods.out`

### probe-ospath.py — 12 cases: **GREEN 9, RED 3** (was 8/4)
| case | verdict | note |
|---|---|---|
| op01_join_split | RED (pre-existing) | zero-arg `p.join()` returns `b''` instead of TypeError + rc=1 — priced, NOT in this leaf's named fix scope (gh #669 names op06) |
| op02_splitext_base_dir | GREEN | |
| op03_normpath_abspath | RED (pre-existing) | module-attr AttributeError caret band (tb_caret `attr_error_name` module-form arm) — priced per findings doc |
| op04_relpath_commonprefix | GREEN | |
| op05_exists_isfile | RED (pre-existing) | same caret-band class as op03 — priced |
| **op06_expanduser_misc** | **GREEN (was RED)** | expandvars + defpath flip |
| op07..op12 (pathlib) | GREEN | pathlib stays fully green |

Raw: `.scratch/stdfix6/probe-ospath.out`

## Pin tests
`crates/ap-cli/tests/gh668_gh669_str_ospath_differential.rs` — 16 tests, all
GREEN on the fixed build (byte-exact vs the reference; RED-verified against
the pre-fix main-tree binary: isdigit/isdecimal/expandvars/defpath rows all
fail pre-fix). Includes guard pins: isnumeric face unchanged, sibling is*
faces unchanged, rest-of-posixpath-face unchanged (native callables kept),
posixpath-is-os.path identity.

## Gates (serialized, APX_CE-scrubbed, fresh binaries)
| gate | result |
|---|---|
| gh650_enum_differential | 15 passed, 0 failed |
| gh655_dataclasses_differential | 20 passed, 0 failed |
| t5_npband_differential | 10 passed, 0 failed |
| t5_strdtype_differential | 11 passed, 0 failed |
| gh668_gh669_str_ospath_differential (new) | 16 passed, 0 failed |

`cargo fmt --check` clean. `xtask stdlib-provenance --check`: OK (606 files,
165 deviated declared — os.py deviated_sha256 refreshed for the gh #669 edit,
note updated).

## Honest-pricing notes
- The three remaining ospath REDs (op01/op03/op05) were probed BOTH before
  and after my fixes: identical divergence pre/post — my changes neither fix
  nor regress them. Each is priced in `.scratch/stdlib-ospath-findings.md`
  with a named fix shape (op01: native join() zero-arg TypeError arm;
  op03/op05: teach `tb_caret.rs attr_error_name` the
  `module '<name>' has no attribute '<attr>'` form). Each would be its own
  leaf (tb_caret caret geometry is a shared-file risk).
- The multi-os-face duplication root cause (the augment exec's `import os`
  resolving in a context whose sys.modules lacks the user's insert) remains
  open — the live-env fallback papers the OBSERVABLE divergence only. A
  root-cause fix would be an importer-seam leaf (shared importer.rs).
- `posixpath.expandvars` of BYTES paths (`$` in bytes arg) rides the vendored
  body's `_varsubb` arm — not probed this leaf (probe is str-only).

## Files changed
- `crates/ap-run/src/importer.rs` (VENDORED_WINS band +2 names)
- `crates/ap-run/src/builtins_modules.rs` (py_str_digitlike + isdigit/isdecimal arms + os_environ_faces sync)
- `vendored_stdlib/os.py` (deviated helper face: _Environ.__getitem__ fallback)
- `vendored_stdlib/DEVIATIONS.toml` (os.py deviated_sha256 refresh + note)
- `crates/ap-cli/tests/gh668_gh669_str_ospath_differential.rs` (new, 16 pins)
- `.scratch/stdfix6/` (probes, findings copies, raw transcripts, this report)
