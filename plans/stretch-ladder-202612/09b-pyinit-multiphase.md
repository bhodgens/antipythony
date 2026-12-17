# Leaf 09b - PyInit multi-phase init registration (gh #444)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#444
**Scope**: CORRECTED by the 2026-12-17 design-enum (.hermes/audits/2026-12-17-stretch-ladder/gh444-enumeration.md): the multiphase slot walk ALREADY EXISTS (run_slots_cpython_layout, exports_dlopen.rs:211) - numpy REACHES Py_mod_exec and fails INSIDE it. Actual gaps, ranked: (a) exec slots transmuted as 2-arg + handed our minted handle where numpy derefs real PyModuleObject layout (exec called with ONE arg per CPython 3.14; slot ids create=1/exec=2/multi-interp=3/gil=4); (b) torch/_C is SINGLE-PHASE calling an undefined host-libpython symbol - needs a third 'graft as-is' arm to advance past importer.rs:2452; (c) missing CPython validations (unknown slot >4, duplicate create/gil, m_size<0 with m_slots -> SystemError; m_size is the negative field, m_init is a fn pointer - issue-body wording corrected). Plus PyModuleDef_Init interning (refcnt/type/m_index) and md_state reload-skip.
**Dependencies**: sl-t5pre verdict (confirms the head wall live) + 444-survey
**Estimated Context**: 100K
**Budget:** 60m | 180 | full (wall | tool calls | thinking tier)

**Files to Touch**: crates/ap-run/src/ce_bridge.rs (init-surface registration), crates/ap-ce/src/ (PyModuleDef slot walk), tests/t5-probe/ pins, include/apx_python.h append if slots need decls

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

`import numpy` (staged real wheel) executes past the Py_mod_exec stop under the built binary, byte-comparable on the pinned probe subset vs the CPython arm; torch._C's stop advances strictly past #444's ImportError.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY). Anchors: ce_bridge.rs:3482-3513 (ensure_loaded -> dlsym PyInit_<name> only today), importer.rs:517-520/567 (Found::Extension routes), NEXT-T5-NUMPY189.md (numpy stop text), torch_r14 json (torch stop text).

## Tasks

1. Survey face first: nm/otool the staged numpy `_multiarray_umath` .so + torch/_C .so for PyInit_* vs slot-only exports; record which spell the multiphase form (report section, feeds design).
2. RED pins: probe extending tests/t5-probe shape: (a) a committed MINIMAL C extension built via build-ext using Py_mod_exec multiphase init (positive case), (b) numpy import leg with the wheel staged (skip-guarded when the wheel is absent, mirroring the site_packages() derivation rule).
3. Implement: in the exec arm for Found::Extension, when PyInit_<name> dlsym misses OR returns a module whose def has m_init < 0, walk PyModuleDef_GetAttr slots: Py_mod_exec queue, run init fn, register the module; honor single-phase-vs-multi-phase dispatch exactly (CPython semantics, probe messages byte-exact).
4. Gates: cargo test -p ap-run + ap-cli stdlib + t5 ctypes/probe suites; numpy leg recorded (activation proof: named counter or output-differ, never a silent skip counted as PASS).

## Self-Verification Checklist

- [ ] GATE-SUITES counts exact, zero new failures.
- [ ] Positive-case minimal multiphase extension byte-exact vs oracle.
- [ ] Numpy leg: either advanced-past stop (with bytes) or honest-blocked-at-next-wall recorded.
- [ ] No weakened tests; pins RED-first or GREEN-with-repro.
- [ ] unsafe delta zero or tagged.

## Review Checklist (for orchestrator)

- [ ] Diff-purity vs base; ce_bridge additive-only per NEXT-1004 pattern.
- [ ] Verified the numpy leg actually ran (vacuity rule: zero-diff green from a skipped arm is suspect).
- [ ] Slots dispatch matches CPython m_init<0 semantics.
