# Merge ruling: fix-stdlib-sweep2 @ 62c4f4d8 vs origin/main @ ff1942e8

Date: 2026-12-12. Read-only triage; no merge performed, main untouched.
Method: 4 net-new commits on the branch (2c9b796e gh#314, 5953933f +
4d1285ef gh#327, 62c4f4d8 gh#330) diffed against fresh origin/main; live
probes on a debug binary BUILT FROM origin/main (worktree
/Volumes/tmp/apwt/audit-sweep2, target-s2) vs the CPython 3.14.7 oracle
(/opt/homebrew/bin/python3.14).

## Ruling per piece

### 1. gh #314 statistics vendor + wiring (2c9b796e) — LANDED-ALREADY
- main carries vendored_stdlib/statistics.py (f4406b37 salvage + e847d7bd
  gh#327 class3a landing, NormalDist __slots__ tuple deviation documented
  in DEVIATIONS.toml, deviated_sha256 c4a7dfc9...).
- Branch's wholesale-augment arm is NOT on main, but main serves
  statistics via the source-load path and the face is byte-equal:
  LIVE PROBE dir(statistics) non-dunder names — impl 79 == oracle 79,
  missing-vs-oracle = [] (probe2, main-tip binary).
- Branch's classes.rs __slots__-Dict arm was the gh#314 enabler; main
  instead rewrote the vendored source (tarfile got the same treatment in
  f5a25806). The machinery gap itself is ruled on below (piece 5).

### 2. gh #327 root sites: face-kind + module-dunder (5953933f) — LANDED-ALREADY / SUPERSEDED
- Class-1 root split (BuiltinFn -> builtin_function_or_method): main's
  object.rs type_name carries the split (gh#327 Class-1 kind taxonomy) +
  gh#348 annotate-marker carve-outs. SUPERSEDED by main's kind_override
  mechanism (C_ACCEL_FACES re-kind, VENDORED_WINS, name-match arms in
  builtins.rs type()/isinstance).
- fn1_typector (itemgetter/methodcaller/count/groupby/repeat -> type):
  main answers type via explicit name-match arms (builtins.rs ~3443) —
  LIVE PROBE type(operator.itemgetter).__name__ = type, count = type
  (match oracle). LANDED-ALREADY (equivalent mechanism).
- fn1_pyface (capwords/hashlib.new/file_digest/namedtuple keep
  `function`): hashlib.new = function on main (gh#288 kind_override=2),
  namedtuple = function (kind_override=2, builtins_modules ~9824).
  LIVE PROBE matches oracle. Residual: type(string.capwords) = 
  builtin_function_or_method on main vs oracle `function` — capwords is
  fn1 marker on the native build_string face; low-value single row,
  tracked as residual, not merge-blocking.
- Class-2 root seeding in load_into_target (__builtins__/__loader__/
  __cached__/__doc__): main's finalize_module_face() (LoaderPick truth
  table, setdefault, docstring from body) covers every site incl. new_module
  and the stub minters. SUPERSEDED by e847d7bd's finalize_module_face.
- Augment dunder placeholder-copy-over: covered by main's
  is_stub_internal_name deny-filter + attrs-marker posture (gh#327 3b).

### 3. gh #327 native-stub dunder tables + json dropped names (4d1285ef) — PARTIALLY LANDED; residuals STILL-NEEDED
- json.__version__/_default_decoder/_default_encoder bindings:
  LANDED-ALREADY (main builtins_modules ~10798-10854, gh#295 posture).
- type(_default_decoder/encoder).__name__ = JSONDecoder/JSONEncoder:
  STILL-NEEDED. LIVE PROBE on main binary: dec=object, enc=object; oracle
  JSONDecoder/JSONEncoder. Main lacks the branch's object.rs Opaque
  name-route arm. Probe: `import json; print(type(json._default_decoder).__name__)`.
- native_module_doc table: main carries its own (50 rows vs branch 55;
  the 8 extra rows — importlib*, collections.abc, os.path, stat — are
  mostly source-served on main so module_docstring() supplies the real
  docstring; LIVE PROBE residual: importlib.__doc__ and
  importlib.util.__doc__ answer None on main, oracle has strings.
  STILL-NEEDED (small): add the importlib-family rows or route importlib
  to source.
- native_module_loader + native_module_has_builtins tables: STILL-NEEDED.
  LIVE PROBE on main binary vs oracle:
    _io/errno/time/atexit/gc/marshal/_weakref/sys/__loader__ -> main
    ExtensionFileLoader, oracle `type` (BuiltinImporter class object);
    io.__builtins__ -> main str, oracle dict.
  Branch's 66-row loader table + builtins-dict table fix exactly these.
  Probe: `import _io; print(type(_io.__loader__).__name__)` (want `type`),
  `import io; print(type(io.__builtins__))` (want dict).

### 4. gh #330 PyModule_AddType mint-registry gate (62c4f4d8) — LANDED-ALREADY
- Cherry-picked verbatim onto main as 63538811 (gh #354), which names
  this exact commit. Plus main already carried the shim-level half
  (apx_cell_word_is_ours in apx_shim.c). Nothing left.

### 5. classes.rs __slots__ Dict arm (rides 2c9b796e) — STILL-NEEDED
- Main's exec_class_def slots validation has Str/List/Tuple/None arms
  only; `other => raise '__slots__ must be a non-empty iterable'`.
  LIVE PROBE on main binary: class A with __slots__ dict raises TypeError;
  oracle accepts dict (iterates keys, member descriptors work).
  Main dodged it by rewriting vendored sources (statistics/tarfile), but
  the gap is live for any USER class with dict __slots__.
  Probe: `class A:\n __slots__={'x':'doc'}` (want: OK).

## Verdict
- Merge NOT warranted as a branch (do not merge); contents decompose:
  - LANDED-ALREADY: gh#314 statistics face; gh#330 gate (via 63538811);
    class-1/2 root mechanisms (via e847d7bd + fleet gh#327 landings);
    json name bindings.
  - SUPERSEDED: branch's typector/pyface per-site stamps (main's
    kind_override + name-match arms); branch's load_into_target dunder
    seeding (finalize_module_face).
  - STILL-NEEDED (net-new, small, probe-proven live):
    1. Opaque JSONDecoder/JSONEncoder type-name route (object.rs arm).
    2. native loader face table for builtin faces (_io/errno/time/atexit/
       gc/marshal/_weakref/sys -> loader type(x).__name__ = `type`) +
       __builtins__ dict for source-loader native faces (io).
    3. importlib-family __doc__ rows (importlib, importlib.util).
    4. classes.rs __slots__ Dict arm (user-class reachability).
- Recommended: file these as a single follow-up leaf re-based on current
  main (the tables cherry-pick cleanly; the object.rs/classes.rs arms are
  tiny), then close fix-stdlib-sweep2 without merging.
- Open issues referenced: #368, #352, #351, #93, #20, #19 unaffected by
  this ruling.

## Probe artifacts
- Main-tip probe binary: /Volumes/tmp/apwt/audit-sweep2/target-s2/debug/ap-run-eval
  (built from origin/main ff1942e8, detached worktree — safe to delete).
- Oracle: /opt/homebrew/bin/python3.14 (-S).
- Cases: dict-__slots__ class, statistics dir() 79-name set-diff (empty),
  json decoder/encoder type names, native-module loader/builtins table
  (12 modules), importlib docstrings, capwords/hashlib.new/itemgetter/
  count taxonomy rows.
