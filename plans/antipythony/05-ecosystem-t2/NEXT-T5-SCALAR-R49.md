# T5 SCALAR ROUND 49 — SESSION RECORD (the post-miss wrap divergence, NAMED)

Date: 2026-12-16 (MST). Worktree: **fix-t5-r49** branched at 25884fa2
(the fix-189 stack tip = the R48B tip). CARGO_TARGET_DIR
/Volumes/tmp/aptarget/fx-t5r49, CARGO_BUILD_JOBS=4. numpy 2.4.3 stock
(.so sha 700142ac on disk this round — note: differs from the R46/R47/R48B
doc's d9c3921b; the venv image was upgraded between rounds, untouched by
this round, all A/B ran the same current .so both sides).

VERDICT: **THE POST-MISS WRAP DIVERGENCE MECHANISM IS NAMED AND A/B-PROVEN
(the R48B-priced residual is CLOSED).** The probe stays 3/3 release + 3/3
debug rc=0 clean at the R47/R48 stop:

    AttributeError 'type' object has no attribute '__ge__'

Suites at baseline (numpyexec 11/0, strdtype 11/0, addtype 10/0, x2 each).
Band A/B: DTYPES-REGISTERED 17 == 17 gate-off AND short-arm-live on BOTH
binaries; the dotted recreate reproduces the derailment 17 -> 8
deterministic 3/3 on BOTH binaries. Zero signal exits in the final gate.

COORDINATION: fix-t5-r48 (the __ge__ slot-wrapper face owner) was checked
FIRST per the brief — their transcript (deleg_4aa8b113/task-0.log) showed
an ACTIVE sleep-300 CrashReports polling loop through 09:46 this morning
(wedged-watch posture, not stalled), and their worktree diff carries the
unlanded slot-wrapper face plus two named SIGBUS hazards (set_typeinfo
deref; short-block tp_dict@0x108 read). Per coordination this round did
NOT touch the __ge__ face and took the OTHER R48B-priced angle instead.

## THE POST-MISS WRAP DIVERGENCE, NAMED

R48B proved the contract (dotted __name__ answer derails the dtypes band
17 -> 8; short tail preserves it) but not the consumer. Named this round,
two independent ways:

1. **THE CONSUMER IS numpy/dtypes.py:_add_dtype_helper (lines 30-41).**
   The C band calls it once per legacy dtype wrap; the helper does
   `setattr(dtypes, DType.__name__, DType)` + `__all__.append(
   DType.__name__)` — THE FETCHED STRING IS THE REGISTRATION KEY. The
   2 fetches per token in the R48B trace are exactly these two reads.

2. **FILE-BYTES GROUND TRUTH (the .so image):**
   - 33 literal `numpy.dtypes.<X>DType` strings at __cstring
     0x29b4c5.. (BoolDType, Int8DType, ByteDType, ..., TimeDelta64DType),
     consumed by `_set_typeinfo` (25 `dtypemeta_wrap_legacy_descriptor`
     callsites; x1=dotted-name, x3=dotted-name, x4=alias pairing
     disassembled at 0x92a4..0x92b8).
   - exactly 2 xrefs to the literal `"__name__"` string (0x2a2362) in the
     whole image, both `PyObject_GetAttrString` calls — the C image does
     NOT do the wrap-name fetch; it reaches Python land through the
     helper (a Python function).
   - the short alias table ('Bool','Byte','Short','Long','LongLong',
     'Datetime','Timedelta','UByte',...,'Object') at __cstring 0x10856..
     is the helper's `alias` argument.

3. **THE 8-vs-KILLED SPLIT IS THE ALIAS ARM (A/B-proven, not inferred).**
   New env gate APX_CE_R49_DOTTEDNAME flips the landed R48B short-tail
   __name__ arm to answer the DOTTED o.name (the recreation posture,
   zero persistent state, trace APX_CE_R49_TRACE). Running dtfull.py
   (a probe that dumps the full sorted module dict + type-valued check):

   - gate-off: DT-MODULE-PUB 35, all 33 classes type-valued under their
     SHORT keys, DTYPES-REGISTERED 17.
   - dotted: DT-MODULE-PUB 35 (SAME count — no entries lost), but the
     classes land under DOTTED keys ('numpy.dtypes.BoolDType' appears
     as a module entry), and DTYPES-REGISTERED 8. THE SURVIVORS ARE
     EXACTLY Byte, UByte, Short, UShort, Int, UInt, Long, ULong — the
     probe names that are ALIASES: the helper's second setattr under the
     short alias key lands for them, so their short key exists even
     though the canonical __name__-keyed setattr missed. BoolDType and
     wraps 10..25 have NO surviving alias setattr on darwin
     (their alias setattr is gated off the same name-shape compare or
     their alias equals a name already consumed), so only their dotted
     key exists and the probe's short-name hasattr misses.
   - Deterministic 3/3 on BOTH binaries (17 -> 8 every run; live oracle
     registers 17).

   So the mechanism is: `setattr` with the fetched string as key + a
   rescue setattr under the alias key; the kill set is the complement of
   the alias-rescued set. This permanently gates any future "answer
   __name__ dotted" temptation: a dotted answer does not merely change a
   name, it REKEYS numpy's own registration writes.

## THE WALL (unchanged, sibling-owned)

The slot-wrapper rich-comparison band (tp_richcompare@0xc8, in NO
method/getset/member table by construction) stays the probe stop. The
R48 sibling's unlanded face (read from their worktree diff, NOT copied
into this branch) carries the right discriminators — tp_richcompare
file-words: dtype 0x10282c non-NULL vs the scalar/abstract classes 0x0 —
and their design constraint (the doc-attach SIGBUS hazard: BuiltinFn-kind
markers pass, Descriptor-kind markers crash in add_docstring's Py_TYPE
dispatch) is recorded for the round that lands it. No face work happened
on this branch; zero overlap with their diff.

## R50 PRICED

- The slot-wrapper face lands ONLY after the R48 sibling's posture
  resolves (their face + the two SIGBUS hazards). The identity gate
  should be: foreign-token class Value + an R47-registry entry for its
  own block (their `foreign_class_has_registry_entry` shape), names
  restricted to the oracle-slot-backed family (__ge__/__le__/__gt__/
  __lt__/__ne__/__eq__/__hash__/__repr__/__str__), BuiltinFn-kind marker
  named numpy.slotwrapper.<name>.
- The alias-rescue asymmetry (why Bool + wraps 10..25 get no alias
  setattr while Byte..UInt64 do) is readable straight off the
  set_typeinfo call table if ever needed; it does not block anything.
- The debug-binary transient-TypeRef SIGSEGV landmine (R48B finding)
  remains: any future face must not synthesize TypeRefs on foreign
  tokens mid-band.

## GATE (this round's final numbers)

- probe release 3/3 rc=0 clean at the __ge__ stop (fresh mtime-verified
  binary 10:06); probe debug 3/3 rc=0 clean (binary 10:07)
- probe release 3/3 CLASSPROTO-live: identical stop, rc=0
- numpyexec 11 passed / 0 failed x2; strdtype 11/0 x2; addtype 10/0 x2
  (fresh test binaries newer than all inputs)
- dtypes band A/B: 17 == 17 gate-off AND short-arm-live, release AND
  debug; dotted recreate 17 -> 8 deterministic 3/3 on BOTH binaries
- numpy .so sha 700142ac before AND after (stock)
- signal-exit rule: zero SIGSEGV/SIGBUS in the final gate
- fmt: my file rustfmt-clean; the state.rs:804 fmt drift is PRE-EXISTING
  at the tip (verified by stash-A/B) and untouched
