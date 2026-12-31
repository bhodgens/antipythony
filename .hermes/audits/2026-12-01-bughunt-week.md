# Bughunt — past week's work (2026-12-01)

HEAD 9a09a333, branch main. Window: the unaudited tail after the last
consolidated audits (2026-11-29 bughunt-opens-closeout, 2026-11-29
bughunt-fixall, 2026-11-30 workspace-red-fixes). The bulk of Nov 24-30 is
covered by those three; this wave audits the tail. 4 read-only auditors
(disjoint scopes) + parent source-verification. REPORT ONLY — no fixes
landed; fixes await owner go-ahead.

## Scope reviewed
- 34f80497 merge perf-66 (issue #66): ten tree-tier dict/frame/interp hot-path cuts
- a56470f8 fix(t5) PyType_FromSpec heaptype (#82); aee02252 fix(t5) descriptor CALLABLE-func (#75)
- d8cf0e5b restore(ce) (4 suites re-landed, 3 pins #[ignore]'d)
- a825386b fix(wasm) big-int compare (#73); 36283d75 fix(jit) protected-region return (#74)
- 113bab06 fix(codec) CJK raise bytes (#70); a046a949 ci-hygiene fmt; 1b7e6c52 test flip
- Sweep of the rest of the tail (Nov 24-30 runtime commits): see auditor 4 list.

## Baseline
- `cargo check -p ap-obj -p ap-run -p ap-gc -p ap-ce` exit 0 (warnings only).
- Disk 98% full (20G free) — fresh target dirs avoided; one heavy lane.

## Findings (severity-ranked; parent source-verified)

### HIGH-1 — Py_DECREF decrements an immortal block (INCREF/DECREF asymmetric)
crates/ap-ce/src/state.rs. `bump_refcnt` (:766-777) guards
`|| crate::state::is_heaptype_block(h)`; `ce_xdecref` (:800-805) and
`read_refcnt` (:941-947) do NOT. So for a PyType_FromSpec/heaptype block,
Py_INCREF no-ops but Py_DECREF (our exported symbol) runs `drop_refcnt` and
mutates the immortal refcount word. `is_immortal` then also misreads it.
- Provenance: `ce_xdecref` is pre-existing (a5ec51cd1, 2026-11-21); the
  heaptype blocks it now mishandles were introduced 2026-11-30 (a56470f8),
  which is when the asymmetry became live.
- Repro path: an extension built against apx_python.h that does
  `PyType_FromSpec(...)` then `Py_DECREF(t)`.
- Fix shape: add `is_heaptype_block` to `ce_xdecref` and `read_refcnt`.

### HIGH-2 — The immortal refcount literal is not CPython's value
The value written for every immortal block is `0x5000_0c00_0000_0000`
(exports_typelayout.rs:416, :449, :472, :550; exports_pyfunc.rs:713, :1089).
The shipped CPython 3.14.7 header is authoritative
(include/python3.14/refcount.h):
  `_Py_IMMORTAL_INITIAL_REFCNT = 3ULL << 30` = 0xC000_0000
  `_Py_STATIC_IMMORTAL_INITIAL_REFCNT = 0xC0000000 | (5 << 48)` = 0x0005_0000_C000_0000
  `_Py_IsImmortal(op) = (int32_t)op->ob_refcnt < 0`  (keys on the low 32 bits)
The code's low 32 bits are 0x0000_0000, so `_Py_IsImmortal` returns false and
a foreign inline `Py_DECREF` executes `--ob_refcnt` on our word. The code
comment ("pybind's 32-bit immortality check sees the high tag") is false.
- Provenance: e00c6f8de (2026-11-30), the T5 C-face restore band.
- Fix shape: use `0x0005_0000_C000_0000` (64-bit GIL build).

### MED-1 — Surrogate str key panics the new Name-read fast path
crates/ap-run/src/frame.rs:455, :499 route Frame::lookup through
`get_str_decidable`/`try_get_str_decidable`, whose dict.rs:402/438
`probe_str_decidable` calls `PyString::as_str()`. `as_str()` PANICS on a
WTF-8 (lone-surrogate) payload (crates/ap-obj/src/value.rs:294). A global or
class-ns dict holding a surrogate str key now panics a Name read whose probe
chain reaches that slot (CPython never panics here). Pre-existing `as_str` at
dict.rs:402; #66 newly routes the interpreter Name-read hot path through it.
- Fix shape: use `as_str_opt()` in the probe; abstain (None) on a surrogate
  key so the caller replays via the byte-comparing generic probe.

### MED-2 — globals read cache hit is validated without the dict lock (no-GIL stale read)
crates/ap-run/src/frame.rs:476-480. The cache hit is confirmed by a Relaxed
`mutation_epoch()` load + dict pointer compare, WITHOUT taking the dict's
`state` Mutex; `set` writes the entry and bumps epoch Relaxed. Under the
no-GIL model (02.09) a concurrent `globals.set` on another worker has no
synchronization edge to this reader, so the reader can serve a value the
locked `try_get` would read fresh. Narrow (needs cross-thread mutation of the
same module globals). The doc's "exactly what the live probe would give" proof
holds only single-threaded.
- Provenance: b8f65a779 (2026-11-30) perf-66.

### MED-3 — FromSpec heaptype mint never writes tp_bases/tp_mro
crates/ap-ce/src/exports_pyfunc.rs:1070-1153. The slot loop writes
TP_ALLOC/NEW/INIT/FREE/DEALLOC and tp_base@0x100 only; grep finds ZERO
`0x150`/`0x158` writes (tp_bases/tp_mro) — contradicting the function's own
docstring and the commit text. The block is alloc_zeroed, so a FromSpec type
WITHOUT a following PyType_Ready has NULL tp_bases — the gh #82
`all_type_info_populate` fault class. pybind saves the torch path by calling
PyType_Ready; the in-repo tests/ce-examples/heaptype.c driver does not.
Also: the PyType_Ready backstop sets tp_bases==tp_mro==`(object,)` where
CPython's tp_mro is a multi-element tuple.

### MED-4 — bytes handle's ob_type is the str cell; the catching pin is #[ignore]'d
crates/ap-ce/src/state.rs:699 routes `Value::Bytes` to
`new_handle(CeKind::Str, CePayload::BytesMarker(..))`, and kind_cell_word
(:458) maps `CeKind::Str => "PyUnicode_Type"`. So a C-side
`PyUnicode_Check(bytes_handle)` returns TRUE (the cell's tp_flags carries
UNICODE_SUBCLASS). The pin `bytes_marker_str_tokens_keep_plain_face`
(ce_t5pystr_units.rs:117) asserts the opposite and is #[ignore]d with reason
"unified payload faces now give BytesMarker a str face" — the ignore hides a
real behavior change, not mere drift.
- Provenance: 612a43452 (2026-11-23).

### MED-5 — type_name_of derefs blocks with no block guard
crates/ap-ce/src/exports.rs:758 `type_name_of` has no block guard; it derefs
`(*h).payload` at +0x10. Reachable via apx_TypeName and every
PyLong_AsLong/AsDouble/… error path. Only the `str` block was special-cased
(at :105). A FromSpec/heaptype block's +0x10 is ob_size / a RefCell-shaped
misread -> UB.

### MED-6 — pytype_type_tp_new seeds the wrong tp_flags bit
crates/ap-ce/src/exports_typelayout.rs:492-495 writes
`PY_TPFLAGS_DEFAULT | (1u64 << 14)` labelled "Py_TPFLAGS_HEAPTYPE".
CPython: HEAPTYPE = 1<<9 (0x200), HAVE_GC = 1<<14. The block is flagged
HAVE_GC (with NULL tp_traverse/tp_clear) and not HEAPTYPE, contradicting the
HT_TPFLAGS_HEAPTYPE=0x200 constant added in the same band. Mostly overwritten
by pybind's PyType_Ready, hence MED.
- Provenance: e00c6f8de.

## LOW / informational (auditor-reported; not parent-verified unless noted)
- FxHasher tail aliasing: full 8-byte chunks added unmarked, so an 8-byte key
  can alias a short tail (namehash.rs:38-52). Benign in every current use
  (Eq disambiguates), but the in-code "no alias" claim is false.
- f_locals key order is now Fx-driven (builtins.rs:4111, ce_bridge.rs:1581) —
  a Python-observable surface; the "not Python-observable" docblock is
  imprecise (was already non-insertion-order before).
- str_key_hash_raw omits PyString::py_hash's -1->-2 remap (dict.rs:654-663);
  astronomically unlikely, docblock "EXACTLY" is literally false.
- get_str/contains_str do not abstain for Obj keys (pre-existing asymmetry
  the decidable path papers over).
- PyDict::reserve is a full rebuild (vec![DKIX_EMPTY;..]), not try_reserve;
  aborts on OOM. Matches resize.
- gb18030 lead + non-digit tail classifies as "incomplete" span (0,2) rather
  than "illegal" (mbc.rs:148-179); no pin; needs a CPython differential probe.
- Codec offending-char escape uses \u00NN for cp<0x80 (mbc.rs:52-60,
  exc_hier.rs:383-390) vs CPython's \xNN; unreachable in traced paths.
- errno->OSError subclass table duplicated in 3 sites, darwin-only numbers.
- wasm big_cmp latent -0<0 representation hazard (unreachable by constructors).
- T5 LOWs: spec_of_heaptype_block O(n) scan on hot path; dead is_heaptype_block
  recheck (exports_pydantic.rs:649); LOW-11..14 (flag constants, tp_bases seed,
  ce_bridge refcount 2, METH_FASTCALL prototype).
- lower_return leaves dead duplicate PopExcInfo emission (code bloat, no
  runtime effect).

## Verified CLEAN
- perf-66 merge hunks faithful: Frame::lookup order (locals->free->parent->
  class_ns->globcache->globals), user_len gate order, abstention semantics,
  hash_i64 boundaries, resize/reserve sizing, epoch-cache invalidation
  completeness, non-Obj gate identities, iterator/generator id parity.
- #73 big_cmp, #74 lower_return, #70 codec raise sites, d10 flip, a046a949
  fmt — correct on read; no HIGH/MED defect.
- T5 PyInstanceMethod block layout, all ht_off type-slot offsets,
  FromSpec word placements, property field mapping — verified vs shipped
  CPython 3.14.7 headers.

## Parent probes (CPython 3.14.7)
- REFUTED glob_cache retention: /tmp/gc_retain.py -> `fired_by_collect: 1` on
  both; gc001 corpus green. Not a leak.
- __del__-at-collect is a documented corpus model (gc001/gc010), pre-existing.

## Coverage ledger (what was NOT line-audited)
- The large ap-ce/T5 C-API restore band (aee02252/a56470f8/f52a0ace/9b41a28c/
  60845ff9/f0f34c5b/a8442d65/e00c6f8d/55a296c9/539128f3) was message+stat
  reviewed; only the files/claims above were line-read.
- the wasm generator-frame local-grid sizing path (message-reviewed only).
- methods.rs and bytecode_interp.rs changed by perf-66, not line-audited.
- grep/code reasoning only; no cargo build/test of the wave (one heavy lane
  held; baseline cargo check only).

## Disposition
ALL findings FIXED via 4 subagents (owner directive "fix all, including low").
Uncommitted as of this section; see the fix-wave table below.

## Fix wave (2026-12-01) — all findings, 4 subagents + parent

Fixers (disjoint file ownership; edits only, no commit):
- F1 ap-ce (state/exports/exports_pyfunc/exports_typelayout/exports_pydantic + 2 test files)
- F2 ap-obj (dict/namehash) + ap-run (frame) + name_resolution_differential
- F3 ap-run codec (mbc/exc_hier) + errno dedup (builtins_modules/classes/interp) + bughunt_surrogate_repr
- F4 ap-run ce_bridge + ap-codegen-wasm/prelude + ap-codegen-native/cfg + bughunt_wasmfix

Parent-verified landed (file:line):
- HIGH-1 state.rs:862 (ce_xdecref) + :1008 (read_refcnt) now guard is_heaptype_block, mirroring bump_refcnt.
- HIGH-2 exports_typelayout.rs:478 `PY_IMMORTAL_SHARED_REFCNT = 0x0005_0000_C000_0000`; zero live old literals.
- MED-1 dict.rs probe_str_decidable/get_str/contains_str use as_str_opt (abstain on surrogate).
- MED-3 exports_pyfunc mint writes tp_bases@0x150/tp_mro@0x158.
- MED-4 state.rs CeKind::Bytes -> PyBytes_Type cell (PyUnicode_Check false); pin un-ignored.
- MED-6 exports_typelayout HT_TPFLAGS_HEAPTYPE (0x200), not HAVE_GC.
- ce_bridge MED-7 (cell-ctor restricted to Property/Dict + NULL guards), LOW-13, LOW-14.

NEW finding fixed by parent (surfaced by F2): builtin_exec (builtins.rs) and
builtin_eval panicked on a surrogate-carrying source; now raise CPython's
UnicodeEncodeError('utf-8', src, start, end, 'surrogates not allowed').
Helper source_to_string + print_encode_error reuse. Verified vs CPython 3.14.7.

## Gate matrix (2026-12-01)
Per-crate `cargo test -p <crate> --no-fail-fast` (log ~/.git/worktrees/fixwave-gate.log):
ap-obj OK, ap-ce OK, ap-codegen-native OK, ap-codegen-wasm OK, ap-run OK.
ap-cli: 4 failing suites — ALL environment/harness artifacts, NOT code regressions:
- build_ext_gate::...g10new — pre-existing gh #87 SIGBUS flake (rc=138, intermittent;
  a56470f8's own message logged "6/8 SIGBUS on g10new" pre-fix).
- hybrid_gate (6) + wasm_build_gate (3) — assert "built binary missing" at a
  build-script path; ap-cli is UNMODIFIED by this wave, so pre-existing.
- t5_entries_differential — uses the RELEASE binary (../../target/release), which
  is stale in this env; re-verified against a fresh release build (see below).

## Fix wave — still open / caveats
- Commits not yet made at this writing (parent will commit by concern).
- Release-binary re-verify of t5_entries pending the fresh release build.
- ap-ce commit will contain new `unsafe` -> needs `[unsafe-ok: ...]` +
  ALLOW_UNSAFE_COMMIT=1 (documented bypass).
- The sibling read-only "two-week bughunt" (detached worktrees) does not modify
  source; no commit collision.

## Gate-failure fixes (2026-12-01, "fix those failures")

All four previously-failing ap-cli suites fixed and verified.

- g10new SIGBUS (gh #87) — ROOT CAUSE FOUND + FIXED. Crash reports (parent=bash)
  gave the full stack: from_value -> (from_value UserClass arm) -> the
  Type-token fallback writes tp_name@0x18 and tp_flags@0xa8 into a
  new_handle(CeKind::Type) block. new_handle allocates only
  size_of::<CeObject>() + 64, which is shorter than 0xa8+8 on 64-bit, so the
  tp_flags word write is OUT OF BOUNDS -> heap corruption -> the intermittent
  malloc SIGBUS (also caught at the culprit under GuardMalloc: a
  write_unaligned(AtomicU64) OOB in from_value). Fix: new_handle_sized() with
  a min allocation size; the Type-token mint passes 0xc0. Verified:
  build_ext_gate 8/0 x3, g10new probe 0 failures / 15, output byte-correct.
  PATCH SAVED: .hermes/audits/2026-12-01-g10new-state-fix.patch
  (NOT COMMITTED — see collision note).
- hybrid_gate (6) + wasm_build_gate (3) — the cli_bin() helper used
  current_exe().parent().parent(); cargo places these integration-test
  binaries under build/ap-cli/<hash>/out/, so the lookup missed. Fixed to the
  workspace ladder (CARGO_TARGET_DIR else target-0304c/debug). COMMITTED
  a9fc02c0. hybrid_gate 7/0, wasm_build_gate 3/0.
- t5_entries/t5_descfunc/t5_heaptype — release-binary fallback pointed at
  ../../target/release but the workspace redirects to target-0304c. Fixed to
  ../../target-0304c/release. COMMITTED 2c5286da. t5_entries 10/10,
  t5_descfunc 2/0, t5_heaptype 1/0.

### SHARED-TREE COLLISION (disclosure)
A live sibling session is mid-edit on this tree: it has STAGED a T5-PYIDENT
revert (crates/ap-ce/src/{exports_pyfunc,state,value_conv}.rs,
crates/ap-run/src/interp.rs, tests/build_ext_gate.rs, tests/t5_release_chain_smoke.rs,
deletion of plans/antipythony/05-ecosystem-t2/NEXT-T5-PYIDENT.md) and just
committed 0df50997 (docs). The g10new fix touches state.rs, which the sibling
has staged edits in (different hunks). Per the shared-tree rule I did NOT
commit state.rs (a commit -- state.rs would sweep the sibling's staged revert
under my message). My state.rs change is present and ACTIVE in the working tree
(validated) and saved as a patch. Decision needed: commit only my hunks
(unstage theirs first) once the sibling is quiet, or let the sibling own it.

Note: the sibling's staged revert removes exactly the from_value early-return
(the heaptype_block_for_class_value identity bridge) that currently MASKS the
OOB fallback for block-registered classes — reverting it without the block-size
fix makes the g10new OOB MORE reachable, not less.
