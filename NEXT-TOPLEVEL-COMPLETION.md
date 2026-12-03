# TOPLEVEL-COMPLETION — campaign tracker (2026-11-22)

Goal: close every remaining named item across Plans 00-05 + 10 so the
top-level plan can be declared COMPLETE. Byte-exact vs CPython 3.14.7
remains the bar everywhere that lowers. Orchestrator: this session.

## In flight (wave 1 + wave 2, all isolated worktrees)

| leaf | delegation | scope | owned files |
|---|---|---|---|
| leaf-1005a | deleg_adfef016 | PyDict/PyList/PyTuple residual (~80-100 members) | ap-ce/src/exports_containers.rs (NEW) | MERGED d8938e5 (ap-ce 19/0, stdlib 48/48 on trunk; 30/30 driver runs byte-exact; framework-linkage SEGV gotcha → wave-2 build-ext lint row) |
| leaf-1005b | deleg_adfef016 | PyObject attr/compare/iter protocol (~60) | ap-ce/src/exports_objproto.rs (NEW) | MERGED afc5abd+cb9506c (ap-ce 27/0, stdlib 48/48, build_ext 4/4 on trunk; 73-pin driver diff empty; PyLong_FromSsize_t duplicate deduped at merge) |
| leaf-1005c | deleg_adfef016 | PyErr plumbing + PyFrame/PyCode projection (~30) | ap-ce/src/exports_errtb.rs (NEW) | MERGED de51151+f249e03 (ap-ce 27/0, stdlib 48/48 on trunk; intermittent abort ROOT-CAUSED = PyErr_Fetch per-call tb value racing the GC, tb slot now None, 20/20 deterministic; both drivers byte-exact vs CPython modulo the 4 recorded divergences; PyObject_GetAttrString + PyLong_FromSsize_t deduped per hazard map; compat-header PyExc macro leak fixed) |
| leaf-harden2 | deleg_adfef016 | HARDEN gap 3: scan-gate gen-condition yield + handler bind-yield | ap-codegen-wasm |
| leaf-02resid-a | deleg_ebe43d03 | V016 parser + t1_007 round + c018 vars() + c032 metaclass | ap-run/{interp,builtins,classes,methods}.rs, ap-parse, corpus pins | MERGED 2db9410 (gates verified first-hand; V016 was already closed on trunk — verification-only; sibling mbc WIP parked at /tmp/sibling-mbc-wip-20261122.patch) |
| leaf-02resid-b | deleg_ebe43d03 | s023 ast.unparse (gate) + Counter repr + CacheInfo + enum mangle + warnings | ap-run/builtins_modules.rs, vendored_stdlib | MERGED f6fb797 (s023 premise stale — already 48/48; leaf landed 5 real fixes: sorted-reverse ties, truthiness, enum marker binding, lru_cache type, warnings exec attribution; gates verified first-hand) |
| leaf-04gaps | deleg_d30ff2d7 | Plan 04 honest gaps: emit-wasm diagnostic, `--` seam, --impl-wasm, hybrid CRT packaging | ap-aot-crt*, ap-conform, ap-cli flag arm, docs | MERGED ced547a (gates verified first-hand) |
| leaf-harden2 | deleg_adfef016 | HARDEN gap 3: scan-gate gen-condition yield + handler bind-yield | ap-codegen-wasm | MERGED 1190808 (gates verified first-hand; GE006 wasm-leg laziness gap filed → 03.04d/e genexp emitter slice) |

Merge order when they land: harden2 first, then 02resid-a/b (ap-run),
then the three ce leaves. Verify-before-merge: re-run each leaf's
headline gates FIRST-HAND in its worktree, then merge, then re-run on
trunk. Gate counts cited by leaves are claims; re-runs are evidence.

## Queued after wave 1+2 merge

0. **build-ext linkage lint row** (small, gates the SEGV gotcha): the
   antipythony-built .so must have ZERO Python.framework load commands
   (otool -L check). The 10.04-era callback.so/payload.so in
   leaf-1004's worktree still carry framework linkage (regenerate via
   build-ext when that lane next runs). Fold this check into
   build_ext_gate.rs as a row, or a scripts/ lint.

1. **Plan 10 wave 2** — DISPATCHED 2026-11-22 late (deleg_6f619bb0):
   (a) leaf-1006 hard members — MERGED 9e36c70 (ap-ce 36/0, stdlib
   48/48 on trunk; longgc+methodmem byte-exact vs committed CPython
   pins; GC conservation 10k/10k; honest gaps: traverse registry needs
   gcmod drain wiring = S2 follow-up; PyMutex global-lock scalability
   note; ~55 members);
   (b) leaf-ge006 genexp-laziness wasm fix — MERGED cf74464 (the
   "eager genexp" framing was a MISDIAGNOSIS; real bugs: plain-fn frames
   never inited the print-buffer local (first print of every user fn
   dropped) + throw-escape left gen state live; 53/53 debug+release,
   42 suites 46/0 on trunk, ap-codegen-wasm-only diff; NEXT-GE006.md
   corrects the 03.04d/e records);
   (c) leaf-linecache AOT source embedding — MERGED 4d8a1d3 (465-file
   include_bytes store, dead-strips when unreachable [hello 0-byte
   delta], disk wins when present; binary-mode slice 46/48 with the 2
   fails = documented interpreter-mode gaps; standalone enum+warnings
   import face verified first-hand via ANTIPTYHONY_STDLIB redirect;
   T-09 30/30, ws 663/0; rebased onto 971399b, additive diff).
   WAVE 2 COMPLETE — all 3 merged.
   After wave 2: pydantic-core probe -> Plan 05 T3-T5 verdicts.
2. **pydantic-core probe** — MERGED e6d249a (2026-11-23). VERDICT:
   **GREEN — kill-criterion #3 does NOT fire.** 110-symbol residual
   demand landed as wrapper members (exports_pydantic.rs, ~1400 lines);
   import pydantic_core + FromSpec Model + one-field validation through
   the built binary RC=0 deterministic (orchestrator re-ran 3/3).
   Honest scope: rebuild-SIMULATED pydantic_core (cp314 binary wheel
   dlopen stays locked-out policy); CPython-arm byte diff of the new
   members = named follow-up. Gate-found fixes: Bytes/Set/Frozen
   from_value arms, module-fn self contract, FromSpec tp_new args
   position. T3/T4 pydantic reachability on S1 STANDS.
   Plan 05 T3-T5 unblock ONLY on a green probe.
3. **Plan 04 honest-gap leaf** — MERGED ced547a (2026-11-22).
4. **Plan 05 T3-T5** — DISPATCHED 2026-11-23 (deleg_28a919e0), probe
   GREEN unblocked them: (a) leaf-t3 hermes-agent chat-turn path
   (pydantic + httpx-construction + rich render; wrapper-class fixes
   in ap-ce allowed) — MERGED b232974. VERDICT: REACH — pydantic_core
   import S0 GREEN, `import pydantic` S1 GREEN after 4 general
   wrapper-class fixes (module __getattr__ self-deadlock [THE
   typing-hang root cause — deadlock not spin; fixed],
   __spec__-pre-exec, import_module 2-arg + relative names,
   virtual-marker isinstance/__code__ shape); S2 pydantic BaseModel
   chain blocked on re-entrant lazy import (structural, F-STRUCT-1);
   S3 httpx blocked on vendored urllib parse_http_list gap; S5 rich
   blocked on colorsys + stdout fileno; 6 findings recorded (F-STAGE
   purity-refusal blocks pydantic add, F-VENDORED-1/2, F-INTERP-1/2,
   F-STRUCT-1); ap-ce 36/0 stdlib 48/48 verified, typing.ContextManager
   resolves live on merged trunk;
   (b) leaf-t4 fastapi hello-world + offline route — MERGED de9ffe7.
   STAGE MAP: typing_extensions FULL import GREEN, pydantic_core
   dlopen-import GREEN; chain blocks at pydantic/version.py __version__
   attr (W6 = the probe .so namespace is probe-only — 10.04 next work
   queue, not an engine wall). Engine walls fixed: W1 type.mro()
   returns list, W2 PEP 634 class patterns (anyio `case ast.If():`),
   W3 str isX unbound reads (annotated_types Predicate), W4
   module-__getattr__ re-entry (independent confirmation of T3's
   deadlock, restructured guard-drop). W5 OPEN finding: GC
   auto-collect re-entrancy during import (anyio.abc._streams;
   edges_of blocks on PyList items mutex; APX_GC_THRESHOLD workaround;
   needs ap-gc owner leaf). 7 regression pins tests/t04_fastapi_reach.
   Rebase conflict resolution: T3's richer Pattern::Class + deadlock
   fix kept, T4's three lost hunks restored (verified 7/7 pins +
   live trunk probes after rebuild).
   (c) leaf-t5 comfyui/torch reach-verdict — MERGED b670520. VERDICT:
   **BLOCKED at three walls, none of them the C-API wall**: (1)
   `from typing import ContextManager` HANGS — vendored typing
   __getattr__ alias resolution spins (pure-py, OWN LEAF, T4-relevant —
   repro tests/t5-probe/t4_typing_contextmanager_hang.py); (2)
   importlib machinery degradation — str.splitlines(keepends=True)
   DROPS terminators + bytes.splitlines missing + machinery stubs can't
   exec_module + find_spec fails for dir-packages (3 findings, repro
   bytes in NEXT-T5.md); (3) torch C-API demand 320 vs S1 233 → delta
   186 = 139 S1-class wrappers/tokens (mechanical) + 47 S2/S4
   structural (buffer protocol first). T5 = priced, honest BLOCKED.
   NEW FINDINGS ROUTED: strfix + importlib + vendored (colorsys +
   parse_http_list) + fileno/GC-W5 — FINAL WAVE DISPATCHED 2026-11-23
   (deleg_9d8a4bd2, 4 leaves, disjoint ownership; disk pre-cleaned to
   67G). MERGED SO FAR: strfix (69ddb8c — byte-exact incl. Unicode
   terminators, verified live) + vendored (52911b0 — colorsys
   diff-empty vs framework copy, parse_http_list byte-exact, verified
   live on trunk). Note: the typing-hang wall was FIXED by T3's
 deadlock fix — T5's Wall-1 leaf is no longer needed. After this
 wave: importlib MERGED e7e5021 (find_spec directory packages
 byte-matches CPython incl. torch; SourceFileLoader exec_module
 end-to-end — typing_extensions.py executes; machinery ctors fixed;
 ap-run 18/208/0 + slice 48/48 verified first-hand; structural
 leftovers recorded not hacked), fileno/GC-W5 leaf — MERGED a57291a. F-INTERP-1 FIXED (stdout
 fileno OSError-catchable + os.get_terminal_size ioctl — rich
 terminal-measure unblocks, next wall recorded); W5 VERIFIED
 green WITHOUT APX_GC_THRESHOLD across 100+ runs — the shipped W117
 pre-insert already covers the anyio shape (leaf provides the pin +
 session record, no code change needed); classes.rs descriptor
 reorder A/B'd against base and REVERTED (regressed
 classes_differential 2 probes — honest revert); fail-set identical
 to main independently verified. FINAL WAVE COMPLETE — all 4 merged.
 REMAINING TO CLOSURE: F-STRUCT-1 (re-entrant lazy import,
 structural, own leaf), build-ext linkage lint row, CPython-arm byte
 diff of the 110 pydantic members, final trunk sweep + AGENTS.md
 update, completion declaration.
 FINISHER SWEEP RESULT (2026-11-24): the sweep's fresh rebuild
 surfaced a REAL regression of the stale-binary-masked class —
 six.py:987 WRITES __spec__.submodule_search_locations and the
 pre-exec seed didn't carry the name (add_six_import_use_byte_exact
 failed on a fresh debug ap-run-eval). FIXED on trunk 8ae9d62: the
 importer pre-exec seed, machinery make_module_spec, and the interp
 wrap_spec mint all seed submodule_search_locations; Namespace-kind
 objects accept attribute writes in attr_set_protocol. Verified:
 packaging_differential 7/7, hybrid_gate 7/7 (after building
 ap-host + CRTs — the other filed failure), ap-run 208/0, stdlib
 48/48. Full-workspace suite running as the final number.
 SWEEP CORPUS HYGIENE (3004fb7 + a241d60): the sweep's pytest pass
 surfaced missing/malformed corpus metadata — V048's expected triple
 was never committed with its pins (now generated live from CPython
 3.14.7 + verified byte-exact against antipythony), V065/V066 +
 e016-e020 headers lacked clause citations, classes_wasm used
 unpadded clause ids, t1_017 lacked Cites/Stresses headers +
 probe-table row + provenance sha, and the four wasm families lacked
 provenance metas (33 committed). All fixed; t05/t06/t08 +
 traceability 1185 passed.
 FINISHER WAVE DISPATCHED 2026-11-23 (deleg_47cd2b60, 3 leaves):
 (a) leaf-struct1 = F-STRUCT-1 (from-import resolution order;
 pydantic BaseModel chain green is the gate) — MERGED 465cf34.
 Core fix GREEN: minimal repro byte-identical vs CPython,
 aliases-first resolution live. The FULL staged-pydantic chain
 advanced past 4 walls (TypedDict/ConfigDict Protocol-arg,
 inspect.signature builtin, WeakValueDictionary[K,V] callable,
 missing fractions/zoneinfo — zoneinfo vendored by this leaf) but
 stops at a NEW downstream wall: pydantic.main ModelMetaclass
 __signature__ walk TypeError (recorded with debug aids in
 NEXT-STRUCT1.md — the next leaf, not F-STRUCT-1's brief). Gates
 verified first-hand: ap-run 18/208/0, stdlib 48/48, t04 pins 7/7
 on the struct1 tree; aliases-first probe live on trunk.
 (b) leaf-lint = build-ext linkage lint row + docs warning — MERGED
 (chain 8058bdc/a6c6b87 via tier1-lint; build_ext_gate 5/5 verified
 on trunk). BONUS: filed TWO pre-existing fresh-build failures
 (stale-binary-masked class, band owners must re-verify after the
 next full trunk rebuild): six suite failures + hybrid_gate
 plain-binary emit-wasm row; plus the APX_EXT_DIR env gotcha (a
 leftover sibling export silently reroutes build-ext output; the
 new row pins env_remove).
 (c) leaf-pydiff = CPython-arm byte differential of the 110
 pydantic members — MERGED 234862a. ~106 lines BYTE-EXACT;
 15 divergences recorded with exact bytes, biggest family = token
 representation (identity-only Str handles answer 'object' for
 PyType_GetName/Callable_Check/GenericAlloc — measures the S1
 identity-posture for the first time) + AsEncodedString
 str-vs-bytes + GenericGetDict shape + complex error contract +
 import-via-C seam + X-series rc convention + Mapping_Items miss +
 WriteUnraisable stderr posture; set repr hash-order instability
 pinned as separate ap-obj finding; crates untouched (ap-ce 36/0
 verified on rebased tree).

## Explicitly NOT in scope (locked)

- 02.10 stage 2d — explicitly optional, skipped.
- s016 warning frame LINE (parser-lineno precision family) — documented
  residual, staged-source degradation envelope.
- qualname tb-frame shape — 02.03 envelope, documented residual.
- T121 — CLOSED (T121-fix lock-free bookkeeping + 02E scheduler 2b/2c
  landed; RELEASE-pinned gate >=1.0x green).

## Completion definition for the top-level plan

- Plans 00, 01: COMPLETE (existing).
- Plan 02: 02.08 stdlib slice 48/48 + audit gap list dispositioned
  (leaf-02resid-b) + post-gate native divergences closed (leaf-02resid-a).
- Plan 03: exit gate PASSED (03.07) + HARDEN gap 3 closed (leaf-harden2)
  + extended-corpus trio closed (leaf-02resid-a).
- Plan 04: leaves landed + honest-gap leaf merged.
- Plan 05: T1/T2 complete; T3-T5 verdicts recorded (green or documented
  reach-blocker per tier).
- Plan 10: S1 wrapper band landed + pydantic-core probe verdict recorded.
- Final: workspace gate re-run on trunk (ONE heavy lane, -j4), pytest
  suite green, notices --check, AGENTS.md status block updated, push.

## Arc addendum 2026-12-02 (bughunt closure + T121 baseline + T5 push)

- Bughunt fix-wave (60 findings, 14 lanes) merged to main via 2c147437;
  per-finding closures posted on #101-#171 with fix shas + gates.
- T121 owner baseline: >=1.33x release sized-leg as a REGRESSION FENCE
  (82b92d21 gate pin; ruling on #19). The fence fired day one: HEAD
  measured 1.12-1.18x vs anchor 1.29-1.39x — regression filed as #190
  (bisect + contention sweep dispatched).
- Stale-issue sweep: #41 #64 #77 #78 #79 #80 #87 #89 #90 #96 closed with
  first-hand verification; #97 #99 #91 re-probed live and updated.
- gh #89 fixed (apx_shim mach band Apple-guarded, e080a636, merged).
- Owner-decision set consolidated as #191 (memchr, OpenSSL sha256,
  bytecode flip, transpile scope, musl, sibling staged revert).
- In flight: #190 bisect + contention sweep, perf-queue items 1-3,
  T5 chain #188 + #189 band leaves.
