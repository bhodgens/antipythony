# 02-importer-dotted — leaf (I5)

## DISPATCH INSTRUCTION

Any agent: implement in the isolation worktree
`.hermes/worktrees/bughunt-opens`. Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md
Write code, run tests, report results. SOURCE-ONLY: no cargo commands
(another leaf owns the lane). The orchestrator builds and runs your pins.

Parent: plans/bughunt-opens-20261128/01-interp-core/orchestrator.md
Finding: I5 — `import json.decoder` raises ModuleNotFoundError; json is a
native module (builtins_modules.rs build_json) with no vendored submodule,
and importer.rs has no fallback resolving dotted segments as attributes of
the parent module.
Files you own: crates/ap-run/src/importer.rs,
crates/ap-run/tests/bughunt_builtinsfix.rs (flip the ignored i5 pin).

## Goal

Fix finding I5 — `import json.decoder` raises ModuleNotFoundError; json is a

## Tasks

1. In importer.rs, after a native top-level import succeeds, handle
   remaining dotted segments: walk parent chain, resolve each segment as
   an attribute (attrs.get) on the parent module object; insert each level
   into sys.modules; set the parent's attribute. If a segment does not
   resolve, raise ModuleNotFoundError with CPython's exact message
   ("No module named 'json.decoder'; 'json' is not a package" if parent
   lacks __path__ semantics — probe CPython 3.14.7 for the exact text).
2. `__import__('json.decoder')` must return the TOP package (json), per
   CPython default relative-level 0 behavior.
3. Flip the ignored i5 pin in bughunt_builtinsfix.rs to a real assert:
   `import json; m = __import__('json.decoder'); print(m is json)` -> True;
   plus `import json.decoder` statement form works and
   `json.decoder.JSONDecoder` is accessible.
4. Prove RED/GREEN by revert (source revert only — orchestrator runs the
   build).
5. Regression probes: `import json` alone still works; `import os.path`
   (a REAL vendored dotted module) still works; `importlib.import_module`
   dotted path works. Report any new failures — do not fix outside your
   file ownership; report as discovered issues.

## Self-Verification Checklist

- [ ] Pin flipped to real assert with expected stdout captured
- [ ] Regressions probed (json, os.path, importlib dotted)
- [ ] No changes outside importer.rs + the pin file
- [ ] Report: change site, pin name, discovered issues

## Review checklist (orchestrator)

- [ ] sys.modules entries inserted for every level
- [ ] CPython-exact error text for missing segments
- [ ] __import__ returns top package (I5 contract)
- [ ] Real vendored dotted imports (os.path) unregressed
