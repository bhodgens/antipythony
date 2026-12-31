# 674num REPORT — NUMFIX lane (gh #674)

Worktree: /Volumes/tmp/apwt/674num, branch fix/674-numfmt from origin/main @ dec1c4937.
Target dir: /Volumes/tmp/aptarget/674num. Oracle: /opt/homebrew/bin/python3.14 (3.14.7).

## Findings vs the issue-body cause sites (first-hand, corrected)

1. **ns-update reach / re._constants stub (builtins_modules.rs:2119-2147 arm)**
   The probe's first-hand repro (`exec(src, g)` where a fn defined INSIDE the
   exec'd code calls globals().update) does NOT repro at module-body import
   time: run_loaded sets CURRENT_MODULE_GLOBALS = frame.globals = ns (same
   Gc), so the vendored `_makecodes` globals().update DOES reach the module
   ns. REAL mechanism (traced AP_IMPORT_TRACE + APX_SUBIMPORT_DEBUG): during
   build_re, the subface imports `import_module("re.X")` walk on parent
   `re` in sys.modules — the freshly finished re face had NO `__path__`
   (attach_native_vendored_path only runs AFTER get_or_make returns), so the
   dotted walk fell to find_on_path("X") → ModuleNotFoundError → the
   MAGIC-only stub arm minted+inserted. The vendored _constants exec never
   ran. FIX: build_re sets `__path__ = [vendored/re]` on the ns BEFORE
   finish() snapshots it (vendored_stdlib_dir(), else build-time label).
   Result: _constants/_parser exec the vendored bodies (LITERAL,
   SRE_FLAG_VERBOSE, OP_IGNORE all live); _compiler imports over them.
2. **RegexFlag/flag __or__**: with _constants alive, the vendored re
   machinery is importable, but the re face's named flags were gh#671 Opaque
   markers with no __or__ → decimal/fractions still died on
   `re.VERBOSE | re.IGNORECASE`. FIX: build_re now execs the vendored
   RegexFlag definition (enum.global_enum + _simple_enum(IntFlag,
   boundary=KEEP) over re._compiler.SRE_FLAG_*) into the re ns with
   __name__='re'; global_enum gives byte-exact 're.IGNORECASE' reprs and the
   vendored IntFlag provides |, &, +, ==, hash, bool. Short aliases (A/I/L/
   M/S/U/X) rebind to the canonical members (oracle: re.I IS re.IGNORECASE).
   The vendored re/__init__.py fork comment ("IntFlag machinery needs
   metaclass __prepare__/EnumDict") is stale — _simple_enum IntFlag works on
   this runtime (probed); the fork fallback never ran here because the
   vendored re/__init__ never execs (native face pre-empts).
3. **complex numeric protocol** (pn19): type face (object.rs type_name
   complex arm + builtins.rs builtin_type interned-complex), abs()
   (builtins.rs arm via new interp::complex_parts_pub), componentwise ==
   (ap-obj dict.rs: complex-vs-complex + vs int/float/bool scalar arms,
   `complex(3,0) == 3`), hash (ap-obj hash.rs: hash_f64(re) + 1000003*im
   mod 2^61-1), conjugate() (methods.rs arm), __format__
   (format.rs complex arm: default=repr face, eEfFgGn presentation per part,
   '='/'0'/other-type rejections CPython-exact).
4. **'_' thousands-sep** (pn08): format.rs (gsep,gsize) `Some('_')` non-radix
   arm now ('_',3); `Some('_')` type arm groups with '_'; zero-pad sep_ch
   passes '_' through.
5. **format-spec =/sign order** (st08): str arm now sign BEFORE '='
   (oracle truth table probed 3.14.7).

## Diagnostics left in tree
- build_re Err arm APX_SUBIMPORT_DEBUG=1 eprintln (env-gated, silent by
  default) — kept as the lane's diagnostic (used to name the stub-mint
  cause); removed before commit if owner prefers.

## Status: COMMITTED
- Branch fix/674-numfmt @ commit on /Volumes/tmp/apwt/674num (dec1c4937 base; 55fbd9dff gh#662/#668 re-IntFlag lane landed on origin/main mid-lane, NOT merged here - conflict risk flagged for the merge lane).
- Commit: 10 files, 904 insertions. fmt clean; zero unsafe additions.
- PINS: crates/ap-cli/tests/gh674_numfmt_differential.rs 24/24 on the built binary (CARGO_TARGET_DIR=/Volumes/tmp/aptarget/674num, mtime-verified).
- Gates: strdtype 11/11, gh650 15/0, gh655 20/0, GATE_EXIT=0; zero signal exits on the probe battery.

## Residuals (named, not silently dropped)
1. Combined-flag str() face: str(re.VERBOSE|re.IGNORECASE) renders the int payload (66) where oracle renders re.IGNORECASE|re.VERBOSE - the vendored enum __str__/member face, enum-lane band. repr() IS oracle-exact (pinned).
2. re.RegexFlag(2) ctor call face NameErrors (the gh#243 marker was overwritten by the real class via the ns copy, but the copied name resolves the class object; calling it routes to a name lookup). Single-member re.RegexFlag.IGNORECASE-style attr reads are fine.
3. -4j LITERAL: real part loses the -0.0 sign at parse-fold (oracle: str(-4j) == (-0-4j)); the -(3+4j) OPERATION face is fixed and pinned green. Literal-face nuance in ap-parse.
4. APX_SUBIMPORT_DEBUG diagnostic eprintln left in build_re's Err arm (env-gated, silent by default).

