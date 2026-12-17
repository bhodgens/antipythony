# T5 SCALAR ROUND 48 — SESSION RECORD

Date: 2026-12-16 (MST). Worktree: **fix-t5-r48** branched at e808cfdc
(the R47 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned
(/Volumes/tmp/aptarget/fx-t5r48), CARGO_BUILD_JOBS=4. numpy 2.4.3 stock
(_multiarray_umath.cpython-314-darwin.so sha d9c3921b — unchanged from
R46/R47; site-packages untouched).

VERDICT: **THE __ge__ STOP IS DEAD — the probe advanced through the whole
dtype slot-wrapper doc band and past the dtypes class doc-attach band
(TWO new named stops), ending at a NEW non-signal stop:**

    AttributeError 'numpy.dtype' object has no attribute 'char'

(the dtype INSTANCE-attr band, _dtype.py reading .char on a dtype
instance token). Release 3/3 AND debug 3/3 rc=0 clean at that stop;
NUMPY-PAST-CAPSULE True throughout; zero signal exits in the final gate.
The dtypes registration band A/B'd BYTE-IDENTICAL against the freshly
built parent-tip binary (DTYPES-REGISTERED 17 == 17, both release).

## THE FACE (what landed — the slot-wrapper rich-comparison band)

**THE SLOT-WRAPPER RICH-COMPARISON FACE** (ap-run/classes.rs
class_attr_get, after the R47 image face, before the final
AttributeError): the dunder family (__ge__/__le__/__gt__/__lt__/__ne__/
__eq__/__hash__/__repr__/__str__ — CPython wrapper_descriptors, in NO
tp_getset/tp_members table by construction) answers a
`numpy.slotwrapper.<name>` BuiltinFn marker (the R46 segv lesson kind)
ONLY when the receiver class Value carries an R47 foreign_tp_getsets
REGISTRY ENTRY (identity-gated on block address — the same posture R47
proved band-safe; the scalar DTypeMeta classes carry no entry and keep
the parent-exact AttributeError). Env kill-switch: APX_CE_R48_SLOTWRAP_OFF.

FILE-BYTES GROUND TRUTH (the twice-validated rule, this round's
pre-implementation): the .so FILE words — dtype tp_richcompare@0xc8 =
0x10282c (non-NULL), ndarray 0xd3148, flatiter 0x123c6c, flagsobj
0x116dc0; the SCALAR/abstract classes (number/generic/int64/ufunc/
_DTypeMeta) all read tp_richcompare = 0x0. The registry-entry-existence
gate discriminates in the on-disk image itself.

## THE EN-ROUTE CRASH ARC (three distinct SIGBUS/SIGSEGV families, all
live-A/B'd, all dead before the gate)

1. **THE set_typeinfo PARK CRASH** (PyDict_SetItemString face): numpy's
   set_typeinfo parks typeDict[name] = descr — the _BYTE_Descr STATIC
   band (0xf0-stride, overlapping tails, the R10-R16 ground truth). A
   descr's +0xf0 word IS THE NEXT DESCR's ob_refcnt (the immortal tag
   0x0005_0000_C000_0000 ON FILE — read the file bytes before trusting
   any tag found in foreign memory); the old >= 0x1000 gate treated it
   as a tp_members table pointer and walked it. FIX: the park-time
   table walk now runs ONLY after apx_foreign_type_probe(vh) (the
   vm_read_overwrite-backed TYPE-shape probe — a descr has no tp_name
   C-string face and never passes).
2. **THE number.__class_getitem__ DOC-ATTACH CRASH** (.ips decode:
   arr_add_docstring+404, `ldr x8,[x0,#0x8]` with x0=[recv+0x108]):
   numpy's add_newdoc('numpy._core.numerictypes','number',
   ('__class_getitem__',…)) marker fetch round-trips through
   mint_pycfunc_block_for (a 56-byte PyCFunctionObject mint whose
   co-allocated CeObject ends far below +0x108) and numpy's C
   add_docstring read [recv+0x108] PAST THE MINT. The mint receiver is
   what _needs_add_docstring (numpy function_base.py:456) routes to the
   C: our __flags__ answer was 0 (non-heaptype) → C attach. FIX: the
   class_attr_get __flags__ arm now answers 1<<9 (Py_TPFLAGS_HEAPTYPE)
   — CPython's "docstring attachable from python" posture; the C call
   is skipped for every marker receiver (the 26+ earlier docstring
   attaches are the live A/B proof nothing else regressed).
3. **THE DTMETA DOC-ATTACH CRASH FAMILY** (two .ips: 2026-12-16-201514
   KERN_PROTECTION at arr_add_docstring+404 with x0 = OUR __TEXT code
   pointer 0x10003d476b read from [wrap-copy block+0x108]; plus a
   self-inflicted KERN_PROTECTION when the first fix tried an in-place
   zeroing of [block+0x108] and hit the READ-ONLY static descr band,
   .ips 2026-12-16-202648 — a WRITE to a descr-band page). numpy's
   arr_add_docstring TYPE arm reads [recv+0x108] as tp_dict then
   [tp_dict+8]; the DTypeMeta wrap-copy blocks and the static descr
   band carry implausible words there (our own __TEXT pointers /
   immortal tags). FINAL FIX (ce_bridge.rs call_ce_module_fn): the
   add_docstring face answers CPython-plausibly WITHOUT the C call when
   the receiver is a DTypeMeta class (numpy.dtypes.<X>DType) or a
   descr-instance token — numpy's function_base._add_docstring wraps
   the call in try/except, so a skipped attach is parent-exact.
   En-route: to_value's foreign-type face also registers
   junk-tp_dict blocks (fault-free gated: the plausibility probe runs
   BEFORE any raw [w+0x8] deref — the second gate-ordering lesson of
   the day, .ips 2026-12-16-203151) for the R49 consumer.

## WALL LEDGER THIS ROUND

AttributeError 'type' object has no attribute '__ge__' (R47 stop)
  -> slotwrapper face answers dtype __ge__/__le__/__gt__/__lt__
  -> (en-route crash arc 1/2/3 above, each dead 3/3)
  -> AttributeError 'numpy.dtype' object has no attribute 'char'
     (CURRENT stop — the dtype INSTANCE-attr band; _dtype.py's
     dtype().char on the instance token. Priced to R49: the R43
     descr-token attr face answers kind/itemsize/type/byteorder/
     fields/isnative but NOT char — a one-row face gap.)

## R49 PRICED (the new wall)

- The dtype instance-attr face gap: add 'char' to the R43
  descr-token attr face's served names (ground truth: live
  3.14.7 dtype(np.float64).char == 'f'; the full instance surface
  dir()-diff against the oracle before landing — probe by FAMILY).
- The junk-tp_dict registry (state::junk_tp_dict_blocks) is populated
  but its only consumer is the add_docstring face; price a
  tp_dict-plausibility consumer for any future face that reads
  [foreign block+0x108].
- The R48B sibling leaf (fix-t5-r48b, 25884fa2) NAMED the R46 residual:
  the dtypes-band derailment consumer is the __name__ fetch on the meta
  tokens, and answering it DOTTED derails the band while the SHORT tail
  preserves it (APX_CE_R48B_CLASSPROTO-gated arm on that branch). The
  short-tail arm is NOT in this leaf (sibling-owned WIP); land it via
  its own gate or re-verify on merge.

## GATE

- probe release **3/3 rc=0 clean** (NUMPY-FAIL AttributeError 'numpy.dtype'
  object has no attribute 'char'; NUMPY-PAST-CAPSULE True; fresh release
  binary mtime 20:45)
- probe debug **3/3 rc=0 clean** (same stop, same text; fresh debug
  binary — the R44-paid debug debt stays paid)
- numpyexec **11 passed / 0 failed** (baseline)
- strdtype **11 passed / 0 failed** (baseline)
- addtype **10 passed / 0 failed** (baseline)
- dtypes registration band A/B: DTYPES-REGISTERED **17 == 17** against
  the freshly-built parent-tip binary (fx-t5r47 target, both release)
- numpy .so sha d9c3921b stock before AND after (site-packages untouched)
- no zombie probes on the host during gates (swept: 0)
- signal-exit rule: zero SIGSEGV/SIGBUS in the final gate (the en-route
  crash arc is dead; no new .ips after the final build — verified by
  mtime sweep of DiagnosticReports)
- ap-run-probe helper present DEBUG+RELEASE before the suite runs (the
  fence-suite contract)
