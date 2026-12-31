# T5 R75 — gh #600: the residual ~15% post-_add_newdocs tail SIGSEGV

STATUS: IN PROGRESS (early report; appended as findings firm up).

## Posture
- Main @ 7f1b14a5 (R74 tip). Checked `git log origin/main --grep='residual|tail crash|R75' -i`: NO sibling landed the residual fix — the wall stands.
- Worktree: /Volumes/tmp/apwt/t5r75 (fresh from origin/main), branch fix/t5-r75.
- CARGO_TARGET_DIR: /Volumes/tmp/aptarget/t5r75 (fresh, 61G free).
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). venv: /Volumes/tmp/t5r64-venv (numpy 2.4.3, .so stock 700142ac — re-verify before gates).
- Every engine run fenced (skill fence-run.sh); APX_CE scrub before every run.
- Mission: (1) capture + name the residual tail SIGSEGV via lldb headless with the binary on LOCAL /tmp disk (the /Volumes/tmp debugserver stall lesson); (2) fix it (or extend the R52 junk-tp_dict skip to Type-kind receivers if it is the strcmp family); (3) all-faces-ON >=10 consecutive clean; (4) gate flip + full #600 chain on proof. HONESTY RULE: no gate flip without proof; named-progress stop is valid.

## RESIDUAL CRASH NAMED (23:55 .ips, run 5 of the 20-run A/B, binary 9e44ba16 /tmp/t5r75/antipythony)
- **NOT the strcmp family** — the residual tail SIGSEGV is OUR OWN PyDict_SetItemString export:
  `antipythony+0xA2278 PyDict_SetItemString+1548 <- _multiarray_umath set_typeinfo+13136 (pc=0xc26c, the "int8" store) <- _multiarray_umath_exec`
- Fault: `0x00050000c0000000 -> 0xc0000000` — the [dict+0xf0] WORD'S HIGH BYTE is 0x05 (NOT our heap: our heap words here are 0x000000000000000X / image pointers). [dict+0xf0] reads as a partial/garbage word then `ldr x25,[x8]` at 0x1000a2278 derefs it.
- DISASM GROUND TRUTH (otool on the crash binary): PyDict_SetItemString's foreign-type band — `is_minted(v)` false AND `apx_foreign_type_probe(v)` true -> RAW `ldr x8,[x26+0xf0]` / `ldr x8,[x26+0xf8]` reads then `ldr x25,[x8]` refcnt derefs INSIDE the tp_members/tp_getset table-walk arms (exports.rs PyDict_SetItemString; the +0xf0/+0xf8 word gates are `>= 0x1000` ONLY). The Rust code never faults (no such deref in the source); 0xA2278 is the INLINED apx_foreign_type_probe's C body — the shim's vm_read path is fault-free, but the INLINED code after it is not the shim.
- Rate on this tip: 1/20 default-posture probes segfaulted (run 5, PEAK_RSS 14MB, empty stdout+stderr); 19/20 TypeError float32 (expected pre-R59 posture). The OTHER two crash classes today (23:45 arr_add_docstring strcmp .ips x2 = the R74-fixed class, 23:48 PyArray_NewFromDescr_int NULL+0x50 = the descr slot) were from OTHER binaries (Users/USER + /Volumes paths — sibling sessions), not this tip.
- NOTE: the .ips DOES produce for these events on this tip — the 'reporter silent' premise from R74's round did not reproduce; the reports were there, unread.
- lldb headless from /tmp binary: NO WEDGE (the R73 /Volumes/tmp debugserver lesson holds) — capture loop running (N=120) for live regs on the +0xf0 reader.
- lldb N=30: 0 caught (crash did not reproduce under lldb in 30 runs). N=60: 0 caught.

## LLDB LIVE CAPTURES (headless, binary on /tmp — no wedge; two loops, 200 runs)
- Caught 7/60-ish under lldb. TWO classes at the tail:
  1. `PyDict_SetItemString+1548` (antipythony+0xA2278, `ldr x25,[x8]` after `ldr x8,[x26+0xf0]`), fault 0x50000c0000000 — captured 1/7.
  2. `_platform_strcmp+8`, fault x0=0x6 — captured 6/7 — at the _add_newdocs.py:5100 TAIL (the last warning prints, then the crash). This IS the strcmp family but the faulting STRING POINTER is 0x6 (a near-NULL word, not a garbage char*) — the receiver-side doc word is a SMALL INT, i.e. a half-minted method record whose ml_doc word holds a junk word (the R74 census's identity-cache path: ml_doc NULL-until-write; here the word reads 0x6).
- Both classes live in numpy's OWN .so walking OUR half-state: (1) is our export accepting a garbage +0xf0 table word (gate >=0x1000 only, no vm_read probe on the table word); (2) is arr_add_docstring's strcmp on a junk ml_doc word (the R74 fix skipped the attach for BuiltinFn-kind markers, but 0x6 says a record still reaches strcmp with a junk word).

## R75 CENSUS (APX_CE_R74_TRACE, 375 add_docstring receivers/import)
- 302 = BuiltinFn markers (R74 skip covers) / 72 = UserClass (numpy._ArrayFunctionDispatcher family) / 1 = Type(object).
- The 72 fall through ALL skips -> C call. from_value mints a FRESH PyTypeObject-shaped token block; NO mint writes tp_dict (+0x108) anywhere in exports_pyfunc.rs -> the word is ALLOCATOR GARBAGE (usually small/zero, sometimes a stale word like 0x6) -> arr_add_docstring's walk faults INTERMITTENTLY. Minted-block allocator garbage = the flake mechanism.
- Also dead code found: note_junk_tp_dict_block has ZERO callers — the R52 consumer arm can never fire (the brief's 'extend the R52 skip' premise was right, the registration half never existed).

## THE FIX (fix/t5-r75, in flight)
1. ce_bridge.rs add_docstring arm: for every fall-through (non-BuiltinFn) receiver, resolve the round-trip block and SKIP the C call when the fault-free word dump's +0x108 (tp_dict) word is < 0x1000 (trace: APX_CE_R75_TRACE). Parent-exact via numpy's _add_docstring try/except.
2. PENDING: exports.rs PyDict_SetItemString foreign band — the +0xf0/+0xf8 table-word reads and the row-name CStr walks need the same fault-free plausibility gates (the 235539 .ips: garbage [dict+0xf0] passed the >=0x1000 gate, the row-0 name read faulted at 0x50000c0000000).

## FINAL VERDICT (fix/t5-r75 @ 278772d1, binary 00:33 MST)
- RESIDUAL TAIL SIGSEGV: CAPTURED (lldb live, 7 catches + 2 fresh .ips), NAMED (two classes, both
  layout-word garbage: the +0xf0 table-word walk in OUR PyDict_SetItemString foreign band; the minted
  type-token block's UNWRITTEN tp_dict word +0x108 = allocator garbage reaching arr_add_docstring), FIXED
  (two read-only plausibility-gate faces), A/B 120/120 default-posture fenced probes clean
  (pre-fix: 1/20 + 6/60-under-lldb in the same window).
- Suites: 20 T5 differential suites, ALL GREEN (npband 10/0, numpyexec 11/0, numpy189 11/0, strdtype 11/0,
  detach 10/0, docstr 10/0, r53 11/0, r50 11/0, r59 11/0, addtype 10/0, r58 11/0 (the dtypes-band guard),
  r55 10/0, r56 12/0, mphase 10/0, genalloc 9/0, cppfn 10/0, ctypes 15/0, heaptype 9/0, forkexec 18/0,
  fs93 9/0, entries 9/0, openfd 10/0, smoke 9/0). numpy .so stock 700142ac re-verified.
- ALL-FACES-ON: deterministic Python-level stop at `x.dot(x)` — dtype round-trips <foreign> (the R72-priced
  result/dtype band). 0 segfaults in 5 probes; NOT a crash. The >=10-consecutive-clean-to-NUMPY-OK proof is
  NOT achievable this round: the dtype-decline wall stands BEFORE any NUMPY-OK banner. GATES STAY OFF
  (honesty rule) — no flip without the proof.
- NUMPY-OK: NOT reached (default posture stops at the float32 _sanity_check TypeError as before;
  all-faces-ON stops at the x.dot(x) dtype decline).
- Branch: fix/t5-r75 @ 278772d1 (worktree /Volumes/tmp/apwt/t5r75) — commit on MY branch only, nothing to main.
- Artifacts: /tmp/t5r75/ (antipythony binary sha 9e44ba16... pre-fix; capture scripts; lldblogs/ + lldb2/
  catches; dp1-20 + ab_1-120 A/B logs), .ips antipythony-2026-12-26-235539.ips (the named crash).
- NEXT (priced): (a) land a tp_dict WRITE at mint time (a real PyDict_New-mint parked at +0x108 of every
  type-token block — kills the skip for real doc-attach coverage instead of skipping); (b) the all-faces-ON
  x.dot(x) dtype round-trip (the R72 result-band work, pre-crash clean, deterministic TypeError) is the
  priced NUMPY-OK-adjacent wall; (c) the 234813 .ips (PyArray_NewFromDescr_int NULL+0x50, a /Volumes binary
  = a sibling session's faces-ON run) is the same R72 band's crash face.
