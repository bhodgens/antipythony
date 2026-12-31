# Bughunt 2026-12-01 - finding to issue index

All remaining findings from the two-week bughunt are filed as GitHub issues.
Each was re-verified at HEAD 0df50997 before filing (source reads; no builds).
Filed 2026-12-01.

## Filed this session

C-extension bridge (from .hermes/audits/2026-12-01-failed-agent-ce-report.md):

| Finding | Issue | Title |
|---|---|---|
| CE-01 | #102 | string mint writes a CeObject at an unaligned address |
| CE-04 | #103 | heaptype tp_new slot reuses allocator pun (args tuple read as item count) |
| CE-05 | #104 | native allocator paths ignore tp_itemsize and requested instance size |
| CE-06 | #105 | PyType_GenericAlloc borrows CeObject payload before heaptype-block guard |
| CE-07 | #106 | minted PyCMethod drops m_self; same-named methods dispatch to first row |
| CE-08 | #107 | multiphase module init runs Py_mod_exec without allocating module state |
| CE-09 | #108 | layout-string round trips truncate at an embedded NUL byte |
| CE-10 | #109 | every non-ASCII string advertises an ASCII compact representation |
| CE-11 | #110 | binary loader bypasses checked PyInit; leaves failed modules registered |

Verification / build / packaging (from .hermes/audits/2026-12-01-failed-agent-gates-report.md):

| Finding | Issue | Title |
|---|---|---|
| G02 | #111 | package-release.sh CRT lookup ignores $BIN_DIR; aborts under pipefail |
| G04 | #112 | fresh-machine-smoke.sh relative DIST breaks after chdir |
| G05 | #113 | install.sh never installs include/apx_python.h |
| G06 | #114 | host option arms double-advance, dropping the next positional |
| G09 | #115 | t5 descfunc/heaptype/entries silent pass when python3.14-config missing |
| G10 | #116 | t5 heaptype/entries hardcode Darwin -undefined dynamic_lookup |
| G11 | #117 | t5_release_chain_smoke skips in CI; can pass without the chain |
| G12 | #118 | pins --check matches any group file; stderr/exit drift passes; unwired |
| G13 | #119 | ap-conform build subprocess has no timeout |
| G14 | #120 | cli_corpus_gate.py reports 0 passed / 0 failed as green on empty dump |
| G15 | #121 | ap-cli tests/common fenced_output fills pipes before draining |
| G16 | #122 | ap-conform run_with_timeout: descendants holding pipes hang the join |

Standard library (from .hermes/audits/2026-12-01-stdlib-agent-report.md):

| Finding | Issue | Title |
|---|---|---|
| STDLIB-1 | #123 | lxml findtext self-deadlocks on the document mutex |
| STDLIB-2 | #124 | UTF-8 decode rejects valid U+D000-U+D7FF |
| STDLIB-3 | #125 | codec decode handlers replace/accept errors CPython rejects |
| STDLIB-4 | #126 | SourceFileLoader.exec_module discards the supplied module namespace |
| STDLIB-5 | #127 | ModuleSpec polarity reversed pre-exec; attach early-return |
| STDLIB-6 | #128 | ImportError.msg is thread-global, not exception-owned |
| STDLIB-7 | #129 | print(file=StringIO) rejects surrogate sep/end unconditionally |
| STDLIB-8 | #130 | UTF-16 BOM decode: .object truncated while start/end absolute |
| Obs-A | #131 | embedded import: looks_like_package_init returns constant true |
| Obs-B | #132 | SourceFileLoader get_code/source_to_code/path_stats return None |
| Obs-C | #133 | SuperStackGuard truncate-only cannot restore an under-popped caller |

Other:

| Item | Issue | Title |
|---|---|---|
| coverage debt | #134 | runtime, objects, codegen scopes never audited (agents died on billing) |
| release-only test failure | #101 | ce_t5efh_units::exports_have_stable_addresses folds under release |

## Already fixed this session (commit 776d47f8)

CE-02, CE-03 (bridge ABI), G01, G03, G07 (gates). Verified and landed; not filed.

## Deduplicated (not filed)

G08 resolves to the existing issue #71 (relative-resolved probe binaries).

## Coverage note

Every filed issue is a source read at HEAD 0df50997. None was runtime-reproduced
by the verifiers, and the source reports state no live probe was run. The three
unaudited scopes are tracked by #134.
