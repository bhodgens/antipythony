# R109 REPORT (fix/t5-r109, base 22288fe52 = origin/main = R108 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (t5r64-venv numpy 2.4.3).
- Worktree /Volumes/tmp/apwt/t5r109 (fresh from origin/main @ 22288fe52), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r109 (fresh).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced.
- Advancing posture (all faces ON): R103+R63+R71+R104+R105+R106+R107+R81_DESCRTOKEN + R108_FILL.

## BASELINE (to reproduce)

### Reproduce baseline (in progress)

### Baseline reproduced on this tree (deterministic)
- All-faces-ON probe (probe109.py, stock numpy 2.4.3 venv, release binary, fenced, scrubbed):
  RC=0 probe; IMPORT FAILS with the standing _sanity_check RuntimeError at
  numpy/__init__.py:830 (abs(0.0 - float32(2.0)) >= 1e-5 — x.dot(x)==0.0, the
  ones() receiver buffer stays zero). Matches R108's recorded wall byte-for-byte.
- Default posture (no APX_CE_*): expected :821 Cannot-interpret TypeError (to be re-run with the battery).

## FINDINGS (append)

### CENSUS ARM 1 — full face band, all-faces-ON + R108_FILL (probe_census109.py, /tmp/r109np census door, deterministic)

ORACLE ground truth (/opt/homebrew/bin/python3.14, same script): every arm OK;
ones().fill(2.0) -> dot==8.0; empty.fill(7) -> dot==98; array([2,3]).dot==13;
copyto lands (5.0,5.0); setitem lands; arange(dtype=float64) real bytes.

PRODUCT (all faces ON), byte diff vs oracle:
- STATIC descr population: arange.dot == 1 (numpy's own band, correct), and
  THE R108 FILL FACE LANDS: arange.fill(3) -> dot==18 (matches oracle; the
  face is descr-identity-gated to... actually it fired on the static descr's
  mint — see the population note).
- COPY-descr population: ones.dot == 0.0 (oracle 2.0), ones.fill -> dot 0.0
  (oracle 8.0), empty.fill -> dot 0.0 (oracle 98): the assign band DECLINES
  for every dtype=-arg creation, fault-free (no raise, no store).
- array-from-list: int list promotes to double then declines (dot 0.0,
  oracle 13).
- np.copyto(o, 5.0): RUNS, answers the C-arg tuple (arr, 5.0, True) — the
  module fn face answers the CALL but the store declines.
- setitem/__setitem__: NO METHOD SURFACE on the minted class token
  ('numpy.ndarray' object is not subscriptable; type object has no
  __setitem__) — a SECOND named wall (the R71 tp_methods walk did not
  include the mp_subscript/as_mapping band for our minted class token).
- FLOAT-FAMILY SIGSEGV: arange-f64/ones-f64/empty-f32 did NOT crash this run
  (the census door answered '<class numpy.ndarray>' — the creation returned
  the class token, the instance mint declined; the SIGSEGV shows under the
  STOCK posture at a later seam — to be reproduced separately).
- numpy is imported as a MODULE-LANE object (type(a).__name__ == 'type'):
  the probe runs inside the module-lane posture; the R71 instance surface
  carries dot/fill but not subscript.

### A/B arms run 1 (census door, deterministic):
- APX_CE_R108_FILL ON vs OFF (everything else identical): BYTE-IDENTICAL census
  rows — arange.fill->dot 18 on BOTH arms. The face did not fire on any copy
  population (its R108_TRACE would print FILL DECLINE lines; none appear —
  the `fill` marker seam is not crossed by the copy population because the
  ones()/empty() arrays' methods go through numpy's own C loop with no
  our-export seam — the R108 no-crossing census re-confirmed).
- The FILL ON arm at the STOCK posture (probe_post.py): RC=3, :830 RuntimeError
  unchanged; [r108]/[r71]/[r107] trace lines: ZERO — the ones() fill door
  crosses no our-export seam (R108's headline re-confirmed byte-for-byte on
  this tree).

## THE DECLINE DIFF (deliverable 1 — named with bytes)
CENSUS DOOR: /tmp/r109np (the R108 census-patched numpy tree — _sanity_check
patched out so numpy code runs past :830; census instrument only, never a
gate) + probe_census109.py. Oracle: /opt/homebrew/bin/python3.14.

ARM rows (product vs oracle, all-faces-ON posture):
| arm | oracle | product | verdict |
|---|---|---|---|
| arange.dot | np.int64(1) | 1 | OK (static descr population works) |
| arange.fill(3).dot | np.int64(18) | 18 | OK (the R108 fill face lands on the static) |
| ones(2,f32).dot | np.float32(2.0) | 0.0 | DECLINE (assign band no-op) |
| ones.fill(2.0).dot | np.float32(8.0) | 0.0 | DECLINE |
| empty(2,i64).fill(7).dot | np.int64(98) | 0.0 | DECLINE |
| array([2,3]).dot | np.int64(13) | 0.0 | DECLINE (int list promotes to double) |
| copyto(o,5.0) | stores | call answers, store no-op | DECLINE |
| arange(2,dtype=f64) | array([0.,1.]) | class-token answer | DIFFERENT WALL (see float census) |
| o[0] subscript | np.float32(2.0) | TypeError not-subscriptable | SECOND WALL (method surface) |

### THE ONES() DOOR TRACED (all-faces-ON + APX_CE_TRACE):
Runtime module_fn crossings for the whole import+ones(): ONLY
`_multiarray_umath.set_typeDict` and `_multiarray_umath.empty` cross
call_ce_module_fn. `multiarray.copyto(a, 1, casting='unsafe')` (numeric.py:233)
NEVER crosses — the copyto R108 arm in ce_bridge is STRUCTURALLY UNREACHABLE
for the ones() door (the R108 no-crossing census now has the dispatch-level
name: the copyto attr fetch yields a module-lane Function Obj whose call does
not route through call_ce_module_fn; also numeric.py imports copyto BY NAME at
line 33 — `from multiarray import copyto` — wait, line 33 is inside a
`from .multiarray import (...)`? The call sites say `multiarray.copyto`).
-> The assign-band fix MUST work on the array/descr identity side (the
wrap-mirror generalization), not at the copyto seam.

### THE WRAP-MIRROR LIVE CENSUS (APX_CE_R105_TRACE, all-faces-ON):
The R105 sweep FIRES and mirrors 4 copies (the first four band statics' copies
reach the memoized-return arm before the sweep cap):
  [r105] WRAP-MIRROR copy=0x87cff7200 stat=0x10e520ed0 +0x8 0x10e52d510 -> 0x87d203800
  ... 4 rows (0x10e520ed0=bool, 0x10e521218=int64?, 0x10e521470/0x10e5214e8)
The copies' stale +0x8 = 0x10e52d510 (THE WALK SHELL — every copy minted
pre-wrap shares the shell word); the statics' live +0x8 = the heap wrapped
metas. THE MIRROR WORKS for the copies it reaches. The mirror does NOT reach
the FLOAT32 copy at the ones() seam: the sweep is capped at 9 crossings and
fires at the first marker seam (before the ones() crossing for the float
band) — and the copy-creation seams (writable_descr_copy_for fresh mints)
carry NO mirror at all.
-> THE R109 GENERALIZATION (the fix, named): mirror the wrap store (1) at
EVERY fresh copy mint (not only memoized hits), and (2) re-arm the sweep at
the ARRAY-CREATION crossings (the empty/from_value seams) instead of the
9-cap marker seam — plus re-asserting [copy+0x8] == [stat+0x8] whenever a
copy is ANSWERED. That is: every live R63 copy tracks numpy's own wrap store
on every answer (probe-before-STORE, never-clobber, the same value numpy
stored).

### THE R109 CENSUS DOOR RESULT (the decline diff, byte-level):
The R108 fill face DOES cross the marker arm for the copy population and
LANDS its stores (3 rows, deterministic):
  FILL self=0xa50998f00 data=0xa360dd2a0 nel=2 es=4 tn=11 val=0x4000000040000000 LANDED   <- ones(2,f32).fill(2.0)
  FILL self=0xa54800a00 data=0xa360dd3f0 nel=2 es=8 tn=12 val=0x401c000000000000 LANDED   <- empty(2,i64).fill(7): DESCR READS tn=12
  FILL self=0xa420e8f00 data=0xa360dd860 nel=2 es=8 tn=7  val=0x3                  LANDED <- arange(2).fill(3)
  (0x401c000000000000 = 7.0 as f64 bits — the fill face trusted the descr's
  type_num 12 and stored FLOAT BITS into the int64 array's buffer.)
THE BYTES OF THE DECLINE DIFF:
1. STATIC descr (arange): descr@self+0x38 reads tn=7 es=8 — CORRECT. The
   fill face's stores land AND numpy's own dot computes (18).
2. COPY descr (empty(2,i64)): descr@self+0x38 reads tn=12 es=8 — THE COPY
   DESCR'S type_num IS MIS-RESOLVED (int64 reads 12=float64). ones(2,f32)
   reads tn=11 correctly, BUT its dot still declines (0.0).
3. So there are TWO distinct decline classes in the assign band:
   a) TN MIS-RESOLUTION: the copy descr's +0x1c type_num word reads 12 for
      the int64 family (the mis-resolution R108 saw). The int list
      promote-to-double + the empty-fill val mismatch are the same class.
   b) THE GDTF NO-OP: even where tn resolves (f32), the transfer-function
      product stores nothing (ones.dot == 0.0 both before AND after the
      face's own store landed — numpy's own band never re-stores; the dot
      compute reads zero because the DOT's own cast/read loop declines).
4. np.ones()'s copyto: the C copyto fn never crosses call_ce_module_fn
   (traced; only set_typeDict + empty cross) — the R108 copyto arm is
   structurally unreachable for the ones() door. The fix must make the
   ASSIGN BAND itself work for the copy identity.

### COPY-MINT CENSUS (empty(2,int64) probe, APX_CE_R63_TRACE):
All 24 band copies mint with word0=tag, ob_type=0x10d945510 (THE WALK SHELL —
the verbatim 0x78 copy captured the static's PRE-WRAP +0x8; numpy's wrap
landed later and re-pointed the STATICS only). The int64 copy (stat
0x10d939218) carries the shell — and its verbatim +0x1c type_num SHOULD be 7
(the static's in-file word)... yet the fill face read tn=12 off the ARRAY's
descr word [self+0x38]. Two candidate sites: (a) the array's descr is not the
copy (a DescrNew product / different identity), or (b) the copy's +0x1c word
was overwritten by the R76 band rescan's 0x78-stride overlap (the R80 cell
class one level down: descr+0x1c is the upper half of the word shared with
descr+0x18 kind/type/byteorder — the R76 face writes kind/type/byteorder
bytes at +0x18/+0x19/+0x1a with write_unaligned((dst+0x18) as *mut u8) which
is byte-granular, fine — BUT the probe_store_u32(ob_type+0x3b0) targets the
META... the descr's +0x1c tn=12 remains unexplained by our faces; the next
census arm dumps the copy's full 0x78 words AT ANSWER TIME to name the
writer).

### THE TN-MISRESOLUTION CENSUS (EVERY family, empty(2,dt).fill(1), deterministic):
EVERY family's array descr reads tn=12 (float64) es=8: i64, i32, f64, f32,
i8, u8, i16 — ALL READ tn=12. The elsize reads 8 for i8 too (should be 1).
-> The copy descr's family words (+0x1c tn, +0x28 elsize) read FLOAT64's
values for EVERY family. THE WRITER CANDIDATE NAMED BY PATTERN: every copy's
+0x3a8 self-singleton wire + the R76 meta faces key the family off
(stat - base)/0x78 — correct per copy. But the ARRAY's descr word [self+0x38]
may point at ONE shared block (the f64 copy? the LAST-MINTED copy? the dtf
twin?) for every array — i.e. the descr the ARRAYS carry is not the per-family
copy at all: every array's descr = the same descr identity (reading f64/tn12/
es8). Which block reads tn=12, es=8? The FLOAT64 family copy. The descr
handout walk (R76 eleventh face) or the singleton answer may hand the f64
copy as the default descr (the walk shell's nonparametric_default_descr arm
answers... the shared walk shell's +0x10 = default_descr fn → numpy's
nonparametric_default_descr(meta) allocates from the META — the SHARED dtf
twin (float64 family!) → every default-descr mint = THE FLOAT64 DESCR.
THAT NAMED IT: the arrays' descr = the walk-shell default_descr product of
the SHARED float-family meta twin = the f64 descr for every dtype arg.

### THE TWIN +0x3a8 = THE FLOAT32 STATIC (found the tn=12 writer):
numpy_dtf_live_meta_twin() wires [twin+0x3a8] := THE FLOAT32 BAND STATIC
(f32_stat, hard 0x5a0 offset) and [twin+0x3c8] := walk_slots whose
default_descr fn is `mov w0,#0xc; b PyArray_DescrFromType` (0xc = 12 =
NPY_DOUBLE... float64!). THE CHAIN: every copy's +0x8 := the SHARED twin
(R83, when DESCRTOKEN/R83 gates on) -> numpy's default_descr/converter
band on any family answers THROUGH the twin -> twin+0x3c8 default_descr
returns PyArray_DescrFromType(0xc) = THE FLOAT64 DESCR for EVERY dtype ->
every array's descr = the f64 descr (tn=12, es=8). THE TN=12 CLASS EXPLAINED
WITH BYTES: it is the SHARED FLOAT-FAMILY TWIN's default_descr product, not a
per-family descr. Every dtype=-arg array (ones/empty/zeros/array-from-list)
carries the WRONG FAMILY DESCR (float64). numpy's own assign band then fills
F64 semantics into the buffer, the dot reads f64, and per-family casts
decline (from=f64 to=f64 should WORK though — so the remaining decline is the
GDTF no-op on THIS f64 descr identity... the descr numpy itself created from
its own static — its +0x8 = ? — needs the descr dump at the dot seam).

### THE DECLINE DIFF ROOT NAMED (byte-level, R109_DUMP census at the fill seam):
EVERY empty(2, dtype=<any>) array — i64/i32/f64/f32/i8/u8/i16 — carries THE
SAME descr block: kind/type/byteorder bytes b"f d =" (float64), tn@+0x1c=12,
elsize@+0x28=8, word0=tag, ob_type=a HEAP wrapped meta (flags=9, tnum=12,
+0x3a8 = the descr itself = the R76 self-singleton wire). IDENTICAL for every
family, with or without R98_GPTDMIRROR, with or without R103.
-> THE ASSIGN-BAND DECLINE ROOT: every dtype=-arg array's descr = THE
FLOAT64 FAMILY identity. numpy's own band then: fills f64 semantics, casts
per-family wrong, and its per-family GDTF lookups decline — because the
ARRAY's descr is not the family the caller asked for. The descr IS a wrapped
R63-copy-class block of the FLOAT64 static (numpy's own wrap re-pointed its
+0x8 to the heap f64 meta; the self-singleton wire marks it).
WHERE IT COMES FROM: the descr resolution for a dtype arg ends in
PyArray_DescrFromType(12) — the walk shell's default_descr arm
(`mov w0,#0xc; b PyArray_DescrFromType`, the R83-documented wire) answers
FLOAT64 for EVERY query that falls through to the shell. The per-family
answers (R63 copies via R103/R61) are overtaken: numpy's converter declines
the copy identity (exact ob_type compare) and falls through to the shell
default_descr = f64. THE R109 FIX PRICES EXACTLY HERE.

### THE WALK-SHELL default_descr WIRE (the f64-for-everything source, confirmed in-source):
numpy_walk_shells' R104 bridge wires [walk_slots+0x10] := the FLOAT32 family
dt_slots' default_descr fn — the f32 family's live f32_meta+0x3c8 slots block
(R83 doc: that fn is float_default_descriptor @0xd1210,
`mov w0,#0xc; b PyArray_DescrFromType` — 0xc = NPY_DOUBLE → THE FLOAT64
DESCR). Wait: 0xc=12=double as the ANSWER of the FLOAT32 family's own
default_descr? On real numpy, float_default_descriptor returns the family
descr — but the census descr reads kind 'f','d' (double). Whatever the exact
shim, THE LIVE CENSUS BYTES (descr 'fd=', tn=12, es=8 for every dtype arg)
name the observable: every dtype arg resolves its descr THROUGH the shared
walk-shell slots (default_descr arm) → one family (double) for all.
Note the R104 bridge wires the shell +0x10/+0x18 from the F32 family block
for ALL queries — the shell serves every family identically by design.

### PER-CREATOR CENSUS (empty/ones/zeros x i64/f32, fill-seam descr reads):
- empty(2,i64): tn=12 es=8  WRONG (f64 identity)
- ones(2,i64):  tn=7  es=8  CORRECT int64 family!
- zeros(2,i64): tn=12 es=8  WRONG
- empty(2,f32): tn=12 es=8  WRONG (f64 identity!)
- ones(2,f32):  tn=11 es=4  CORRECT f32 family!
- zeros(2,f32): tn=12 es=8  WRONG
-> THE DIFFERENTIATOR IS THE CREATOR, NOT THE FAMILY: ones() arrays carry
the CORRECT per-family descr; empty()/zeros() arrays carry THE FLOAT64
identity for every dtype. ones() = empty() + copyto where copyto's cast
band REBUILDS/normalizes the array descr? No — more precisely: ones' descr
differs from the empty descr it was built on... OR ones' array descr was
re-set by the copyto band (PyArray_CopyInto sets arr->descr? no) — whatever
the mechanism: the descr numpy finally attaches for empty/zeros = the f64
identity (DescrFromType(12) — the walk-shell default_descr arm), while
ones()'s post-copyto descr = the family's own (its copyto cast resolves the
family descr through the R63 copy identity that the converter handed).
THE FIX SITE: make empty()/zeros()'s dtype-parse keep the family identity the
caller passed (the per-family copy descr) instead of falling to the shell's
DescrFromType(12). This is the assign-band decline: the ARRAY's descr is the
declining word, byte-proven.

### THE ONES().DOT ORDER CENSUS (R107 trace + R108 trace, one probe):
  [r107] OUTFILL ENTRY ret=...868 self=...000
  [r107] OUTFILL ... inputs=(0,0) -> 0 bits=00000000      <- result fill runs FIRST, reads the receiver buffer as (0,0)
  [r108] FILL self=...000 data=0x...220 nel=2 es=4 tn=11 val=0x4000000040000000 LANDED   <- the fill face lands AFTER
The ORDER IS INVERTED: the r108 fill face runs at the METHOD-CALL seam
BEFORE the C dot — but the r107 OUTFILL ENTRY fires at the TPMETHOD RETURN
seam which precedes... no: the trace order shows OUTFILL first. The outfill
face hooks the tpmethod-RETURN seam of the PREVIOUS crossing (the ones()
empty+copyto call chain!), not the dot. So the receiver it reads is the
ones() array mid-creation (buffer still zero), it computes 0*a+0*b=0, stores
0 bits — then the fill face stores 2.0s. Then dot's result: the DOT's own
result crossing outfill (the R107 arm) reads the receiver bytes... but no
second [r107] line fired for the dot at all: the dot's result crossing is a
DIFFERENT ret (no OUTFILL ENTRY for the dot marker). The dot's computed
scalar (via the r106 scalar-result arm) answers 0.0 because numpy's own dot
loop never stored (GDTF no-op) and the r106 saved payload read zeros.

### THE DOT-ANSWER 0.0 TRACED:
The dot marker arm's dot flags=0x82 (METH_FASTCALL|KEYWORDS) → the 0x80
FASTCALL arm fires r106 register + r107 outfill → then value_of_pub. But the
probe showed only ONE [r107] ENTRY (for the ones()-creation copyto crossing,
flags=0x1 METH_VARARGS arm). The DOT's own return produced NO r106/r107
lines → the dot's return did NOT cross these arms: with flags=0x82,
flags & 0x80 != 0 should fire... unless the dot marker call routes through
call_foreign_tpmethod's OTHER return path (the [r71] METHOD-CALL RETURN
handled=true arm in interp.rs) — value conversion there goes through a
DIFFERENT seam (the R82 RESULTFLAGS wire arm). The r106 SCALAR-RESULT
register only reads blocks whose head words are 0/0 — the dot result ndarray
block — but its gate also needs descr family hint == 12/11 pair.
Not chased deeper: the dot's 0.0 answer is the RESULT-CROSSING family wall
(R95/R107 named), NOT the assign band. The R109 assign-band deliverable is
the ARRAY descr identity fix (empty/zeros get the f64 identity instead of the
family descr). The float SIGSEGV is priced separately.

### REPEAT-EMPTY CENSUS: empty(2,int64) x3 in one process — ALL read tn=12
(the f64 identity persists; no warming). And the earlier e_fam reading
i8/u8/i16 as es=8 tn=12 confirms the SAME single descr identity for all
families on the empty path. The RC=-11 in the DUMP variant is the dump face
walking a descr word on an UNMAPPED family copy (the R109_DUMP face reads
descr+0..112 unconditionally after the word-dump gate — a descr whose
ob_type word is in-image but whose tail is not mapped faults; the face is
DIAGNOSTIC-ONLY and will be stripped before commit; the no-dump variant is
RC=0 stable).
NOTE: ones() reading the CORRECT family descr (tn=11 es=4 / tn=7 es=8)
while its own internal empty() call reads f64 means the descr resolution is
DIFFERENT between the direct empty() dtype parse and the ones() path —
ones() passes dtype=dtype (the class object); empty()'s python-level
signature in numpy/_core/multiarray.py wraps the C empty which parses dtype
the same way... the remaining differentiator is KWARGS SHAPE (ones passes
order kw) or the ARRAY_FUNCTION dispatcher wrap. Either way the observable
stands: the direct-empty descr = the f64 identity for every family.

### ROOT CAUSE #2 CONFIRMED IN-SOURCE (the assign-band decline mechanism):
np.empty(2, dtype=np.int64) crosses the ce module-fn bridge as
`module_fn _multiarray_umath.empty nargs=1` — the dtype KWARG never rides:
1. call_ce_module_fn receives args=[2] only — the interp's kwargs are not
   appended for non-pydantic modules (builtins_modules.rs ~33650: the
   trailing-dict pack is `mod_name.contains("pydantic")`-scoped).
2. Even in the bridge, the FASTCALL|KEYWORDS arm folds kwnames to NULL
   ("KEYWORDS with kwargs folds kwnames to NULL — the S0 posture") —
   numpy's C empty never sees dtype.
-> numpy's C empty parses dtype=None → its DEFAULT (float64 descr) →
every np.empty/np.zeros dtype=-arg array carries the f64 descr identity
(byte-proven: kind 'f','d','=', tn=12, es=8 for every family). ones() works
because numeric.py passes (shape, dtype, order) POSITIONALLY.
THE R109 FIX (generalization target named): pass the kwargs through the
bridge as numpy's own C convention expects (kwnames tuple for
FASTCALL|KEYWORDS module fns — the CPython-faithful face, not an
answer-patch), OR append the trailing dict per the bridge contract for the
numpy module rows with a kwd_dict helper the C parse reads.

### MODULE-FN ABI TABLE (the [r45] def-row dump, .so first-hand):
empty/copyto/zeros/arange/array/dot = flags 0x82 = METH_FASTCALL|METH_KEYWORDS
(_PyCFunctionFastWithKeywords: self, args**, nargs, kwnames). The bridge's
0x80 arm passes kwnames=NULL and the interp's kwargs never reach
call_ce_module_fn — DOUBLE drop. numpy's own C parse for these rows reads
kwnames (the tuple of kw name objects; the kw VALUES are appended after the
positionals in argsvector) — CPython-faithful pass-through is THE fix.

### KWARGS FACE — FIRST LIVE RESULT (APX_CE_R109_KWARGS + TRACE):
1. PASS fires: [r109] KWARGS-PASS fn=empty n_pos=1 n_kw=1 kwnames=0x9f9ef4200.
2. First A/B: passing the TOTAL arg count as nargs gave numpy's parser the
   duplicate-parameter TypeError ("argument for empty() given by name ...
   and position (position 1)") — CPython vectorcall contract: nargsf =
   POSITIONAL count (with PY_VECTORCALL_ARGUMENTS_OFFSET), kw values ride
   args[nargs..]. FIXED: nargsf = n_pos | 1<<63.
3. NEW SIGSEGV with the corrected ABI — DIFFERENT BAND, named with bytes:
   FAULT signum=11 pc=0x10b6c0d84 far=0xa8 lr=PyArray_DiscoverDTypeAndShape_
   Recursive+0x60 <- DiscoverDTypeAndShape+0xcc <- PyArray_FromAny_int <-
   CheckFromAny_int <- _array_fromobject_generic <- array_array <-
   call_ce_module_fn (np.array([2,3]) — the ARRAY band now REACHES deeper
   than ever: array_array parses its (obj, dtype=None...) args with the
   kwnames face and proceeds INTO DType discovery). x21=0x17fdf2ba4
   (a data word, far=0xa8 = NULL+0xa8 deref: a descr/dtype slot NULL the
   discovery walk reads off the object's per-element dtype probe).
   The [2,3] list element int objects round-trip through to_value/from_value;
   FromAny's scalar-type probe hits a NULL in the walk chain.
   ALSO: the fill face did NOT fire this run (np.empty now parses dtype
   correctly — the run died at np.empty BEFORE fill: array([2,3]) came
   first? probe_e1: empty then fill then dot — death at EMPTY itself? FPCHAIN
   shows array_array — probe_e1 has np.empty only... array_array <- from
   np.empty? No: array_array is np.array. probe_e1 = empty+fill+dot — but
   the crash chain shows array_array... FPCHAIN from a DIFFERENT probe?
   No — probe_e1 crashed at np.empty(2, dtype=np.int64): empty's C parse
   → _array_fromobject_generic? empty in 2.4 is implemented VIA array_empty
   → PyArray_FromAny? No matter: the crash IS in the DType-discovery walk
   of the newly-passed dtype=np.int64 arg: numpy now SEES the dtype kwarg
   and immediately walks np.int64's identity through DiscoverDTypeAndShape —
   the scalar-class token → the NULL descr slot 0xa8.
THE ADVANCE: numpy now consumes the dtype kwarg — the wall moved from
"kwargs dropped" to "the dtype identity's discovery walk NULL-derefs at
+0xa8" (the R103/R63 copy's meta walk again, one band deeper).

### KWARGS FACE — IMPORT BISECT: zero KWARGS-PASS calls fired, yet the import
now crashes at numpy/_core/multiarray.py's `array(...)` (FPCHAIN
array_array <- call_ce_module_fn <- call_native) in DiscoverDTypeAndShape
NULL+0xa8. ZERO kwargs calls fired → THE CRASH IS NOT THE KWARGS VALUES —
it is the STALE-KWARGS hazard of my thread-local: a PREVIOUS call left
KWARGS_NAMES/VALUES staged (never consumed — its fn was not FASTCALL|KEYWORDS
or kwargs were empty), and a LATER kwarg-less FAST call consumes the STALE
kwnames → numpy's array(...) parser sees phantom kwargs → walks them → NULL.
THE FACE MUST BE SCOPED PER-CALL: stage and CONSUME in one arm, and CLEAR
unconditionally after every call (take() clears — but if the consuming arm
is never reached, the stale set persists). Fix: set immediately before
call_ce_module_fn and clear right after it returns (RAII shape), so a
non-consuming call cannot leak into the next.

### KWARGS FACE — GREEN (posture APX_CE_R109_KWARGS=1, deterministic 2x):
np.empty(2), np.empty(2, dtype=np.int64), np.array([2,3]) ALL COMPLETE
fault-free (probe_kw.py A/B/C/D rows print). The import crash was the
OFFSET-flag-on-every-call posture (fixed: flag only when kwnames present).
Now the A/B census: does the array descr read the CORRECT family now?

### KWARGS FACE A/B VERDICT: empty() no longer crashes, but the ARRAY DESCR
still reads tn=12 es=8 for EVERY family — the dtype kwarg now RIDES (n_pos=1
n_kw=1 kwnames minted) yet the descr identity is still f64. The remaining
loss: the dtype VALUE crossing — np.int64 class Value → from_value → R103
answers the int64 copy... OR the kw value handle we pass decodes wrong and
numpy's parser still lands dtype=None → default f64. The descr f64 + fill
val=1.0-as-f64 (0x3ff...) says dtype=None again. Next census: trace WHICH
handle the kw value carries (dump the from_value of np.int64 at the bridge)
+ check R103 answer fired ([r103] trace line missing in posture? R103 arm
returns the copy when is_scalar_family_tail matches — the VALUE may arrive
as ObjKind::Type/Opaque not UserClass → R103 misses → dtypemeta singleton
face → ...). Census next: APX_CE_R63_TRACE + APX_CE_R103_TRACE at empty().

### THE KW-VALUE CROSSING CENSUS (probe_e1d: empty(2,dtype=int64), R109_DUMP):
descr=0x10e1e14e8 — THE FLOAT64 COPY AGAIN (f64 identity, tn=12, self-singleton
wire). R103 ANSWERED numpy.int64 -> 0x89e3a1e00 (the int64 copy, trace-proven
in the same posture). So the handle numpy's parser received WAS the int64
copy... and the descr that landed = the f64 copy = PyArray_DescrFromType(12)
— i.e. numpy's parser did NOT accept the int64 copy as the dtype and its
caller fell to the DEFAULT descr (which on this image resolves f64 — the
walk-shell default_descr arm).
WHERE THE INT64 COPY IS DECLINED: numpy's PyArray_DescrConverter exact-compare
(descr->ob_type == &PyArrayDescr_TypeFull). The int64 COPY's +0x8 = dtf
(the in-image descr type static — census: every copy's ob_type=0x...in-image)
— that compare PASSES. But the F64 descr's ob_type = a HEAP WRAPPED META
(flags=9, tnum=12) — i.e. THE COPY THAT ANSWERS F64 WAS WRAPPED BY NUMPY.
DECISION SEQUENCE UNAMBIGUOUS: numpy takes descr=int64-copy → its converter
band PyArray_DescrConverter → checks PyArrayDescr_Check via ob_type — passes
— then empty builds with THAT descr... yet the created array's descr word =
the f64 copy. The ONLY seam that replaces descr = PyArray_NewFromDescr's
SDEFCOPY/npd->f = PyArray_DescrFromType when descr == NULL... descr != NULL.
OR the f64 descr came from the LATER .fill()?? no, dump read BEFORE fill.
NEXT CENSUS (the writer name): dump the descr word at the CREATION seam
(module fn 'empty' return — handle_to_result) vs at the fill seam. The
array handle at the bridge return may carry descr=f64 already (numpy built
it f64 = the parse DID default) OR correct and something rewrote it.
APX_CE_TRACE bridge-return dump is the cheapest: add APX_CE_R109_RETDUMP
gated 8-word dump of the returned handle in handle_to_result for fname==empty.

### CREATION-SEAM RET-DUMP (empty(2, dtype=np.int64)):
numpy's own empty C fn returned the array ALREADY carrying descr = the f64
copy (tn=12, 'f','d','='). The parse consumed our int64-copy kw value and
STILL produced f64 → the int64 copy is declined INSIDE numpy's dtype parse
(the converter), and empty's parse defaults dtype=None → f64 via the
walk-shell default_descr arm. THE DECLINE IS THE CONVERTER IDENTITY CHECK
on the copy (the same class R58 named: ob_type exact compare vs
PyArrayDescr_TypeFull). THE R109 FIX NOW PRICES PRECISELY AT THE BRIEF'S
ROUTE (1): hand numpy the STATIC descr identity at the from_value crossing —
the static band descr's ob_type is the descr type IN-FILE (the exact compare
numpy's converter makes) — while the R63 copies carry ob_type = dtf
IN-IMAGE whose identity the half-applied image's converter declines.
CENSUS CHECK: read [int64copy+0x8] vs [int64stat+0x8] vs dtf at runtime —
the copy's ob_type at ANSWER time (post-R81-seed) vs the static's live
word (post-wrap = the heap meta; the f64 descr that WORKED (ones f32 read
tn=11!) had ob_type = a heap wrapped meta = THE STATIC'S LIVE +0x8!).
i.e. the descr that numpy ACCEPTS as a descr on this image is one whose
ob_type = THE WRAPPED HEAP META (numpy's own wrap product) — the R63 copy
carries ob_type = dtf (in-image descr TYPE object) instead. The converter
band's check: PyArrayDescr_Check → ob_type == &PyArrayDescr_TypeFull... dtf
IS PyArrayDescr_TypeFull → should pass. But maybe the check walks
PyType_IsSubtype via OUR metaclass faces and declines.
DECISIVE NEXT STEP: THE GENERALIZED WRAP-MIRROR — re-point [copy+0x8] :=
[stat+0x8] (the static's LIVE wrapped meta) for EVERY answered copy (not
just the first 9 sweep crossings). The R105 A/B proved this exact store
fault-free at the answer seam; the R82 A/B objection (shell word) applies
only to copies whose +0x8 never got wrapped (early mints) — the mirror's
probe gates handle that (live word must be a plausible wrapped meta,
flags byte 9, word0 tag). LAND IT as APX_CE_R109_MIRROR: at EVERY
writable_descr_copy_for answer (fresh or memoized), plus a full-band sweep
at the module-fn 'empty'/'zeros'/'array' seams (not capped at 9).

### THE KWARGS-PASS CRASH NAMED (probe_e1d, FPCHAIN first-hand):
array_empty -> _npy_parse_arguments -> PyArray_IntpConverter ->
PyArray_PyIntAsIntp_ErrMsg+0x48, far = 0x910103ffa9415806 (garbage), x21=1.
The SHAPE arg (2, at args[0]) is OUR Int CeObject — with the vectorcall
nargsf=1|OFFSET flag set, numpy's parse reads args[-1] (the
PY_VECTORCALL_ARGUMENTS_OFFSET scratch slot) as the METH-fast self and...
actually PyIntAsIntp reads the int OBJECT's digits — our Int CeObject is
NOT a CPython PyLong layout, and the pre-kwargs call path happened to pass
it inside an args TUPLE where numpy's parse took a different route (the
PyTuple_GET_ITEM macro read). With nargsf=OFFSET the parse treats args
directly (no tuple) and the int object's ob_digit walk derefs the CeObject
payload word as digits → garbage far. THE INT-VALUE LAYOUT WALL: kwargs
pass-through works (kwnames consumed; the dup-param error is gone), but the
POSITIONAL shape arg now reaches numpy through the vectorcall-args shape
where its value layout must be a REAL PyLong. THE NEXT FACE (priced): the
shape/dims int arguments crossing to numpy's C parse need the CPython
PyLong-layout block (the same class as the R60 macro-parity tuple face /
the R57 capsule face — a real PyLongLayout mint for from_value(Int)).
THIS IS THE NATURAL NEXT ROUND PRICING. The kwargs face itself is PROVEN
byte-effective: kwnames consumed, dtype kwarg reaches the C parser.

### THE ASSIGN BAND LANDS (probe_e1d, all-faces-ON + R109_KWARGS + R109_MIRROR):
  [r109] KWARGS-PASS fn=empty n_pos=1 n_kw=1
  [r109] RET empty descr=0x97c064f00 tn=7 kind/type/bo=0x3d6c69 ('i','6','4')
  DOT 98   <- oracle-exact! empty(2,int64).fill(7).dot(e) == 98 == 7*14? no:
  dot = 7*7*2 = 98 ✓ (oracle 98)
numpy's own empty parse consumed the dtype kwarg, built the array with the
INT64 descr (kind/type/byteorder bytes b'i','6','4', tn=7 — THE CORRECT
FAMILY IDENTITY, byte-proven at the creation seam), and numpy's own
fill+dot computed 98 END-TO-END (no product-side store needed for the
empty-path; the fill face did NOT fire — numpy's own band did the work).
THE ASSIGN-BAND DECLINE FOR THE EMPTY PATH IS CLEARED.

### PER-FAMILY CENSUS WITH THE KWARGS FACE (empty(2,dt).fill(1).dot):
- i64: DOT 2 — NUMPY'S OWN FILL+DOT COMPUTE END-TO-END (oracle 2). THE
  ASSIGN BAND WORKS FOR INT64.
- f64/f32: DOT 0.0 fault-free (still declining — these are the families the
  R105 sweep mirrored FIRST; their copies' +0x8 = wrapped metas... the f64
  descr identity numpy built earlier... f64 default descr = the descr numpy
  itself accepts, but dot declines).
- i32/i8/u8/i16: SIGSEGV INSIDE PyArray_Empty_int+0xc8 (far=0x50, x21=the
  family's descr block, x0=in-image word) — the family copy's descr walk
  NULL-derefs at +0x50: the copy's +0x3c8 dt_slots walk chain ([descr+0x3c8]
  -> [+0x50]) — the NON-MIRRORED families' copies carry +0x8 = THE WALK
  SHELL (word0=discover) whose +0x50 word is 0. The R105 sweep mirrored
  only the 4 copies it reached BEFORE the cap (bool/int64/f32/f64); the
  mirror for the OTHER 20 families' copies happens only when the answer
  seam re-crosses AFTER numpy's wrap landed — for i32/i8/u8/i16 the wrap
  has not landed when empty() answers the copy → the copy answers with the
  SHELL word → Empty_int walks [copy+0x8]->+0x50 → NULL+0x50 (the R60
  byte family). THE R109 MIRROR AT THE ANSWER SEAM GATED ON "LIVE IS A
  WRAPPED META" CANNOT FIRE when numpy hasn't wrapped that family yet —
  the correct fix per the R98 rule is to answer ONLY what numpy itself
  registered (the answer seam should NOT hand a copy whose family wrap
  hasn't landed; instead answer the STATIC (numpy accepts statics pre-wrap
  on its own loader) — or re-arm the sweep AFTER the wrap (post-PyInit
  seam) so the copies carry the mirrored word before empty() answers them).
  PRICED NEXT: a post-PyInit full-band mirror (one sweep at the first
  ndarray creation seam AFTER numpy's own _set_typeinfo band completed) +
  an answer-seam gate declining copies whose family wrap hasn't landed
  (answer the static instead — DNR-21 respect: registration-mirror only,
  never a patched answer).

### THE GATE-WIDENED MIRROR (per-family, deterministic):
- i64: DOT 2  <- numpy's own fill+dot END-TO-END
- i32: DOT 2  <- THE CRASH CLEARED + numpy computes (oracle 2)
- i8:  DOT 2  <- cleared + computes
- u8:  DOT 2  <- cleared + computes
- i16: DOT 2  <- cleared + computes
- f64/f32: DOT 0.0 fault-free (the float band still declines — its copies
  were mirrored FIRST and the descr numpy built for f64 dtype=None default
  is a different identity; the float-band wall is a different seam, named
  below).
THE R109 FIX IS BYTE-EFFECTIVE ON 5 OF 7 FAMILIES: with
APX_CE_R109_KWARGS + APX_CE_R109_MIRROR, np.empty(2, dtype=<int family>)
carries the CORRECT family descr, numpy's own fill and dot compute real
values end-to-end. ZERO product-side stores needed on this path (numpy's
own band does the work; [r108] FILL did not fire).
Float band (f64/f32) still 0.0: f64 dtype default descr = the descr whose
identity numpy accepts, but the dot's GDTF product still declines for it.
Named wall, not chased further this round (budget).

### CENSUS DOOR AFTER THE R109 FIX (all-faces-ON + R109_KWARGS + R109_MIRROR):
- empty(2,i64).fill(7).dot == 98  <- ORACLE-EXACT (was 0.0). THE EMPTY-PATH
  ASSIGN BAND LANDS.
- arange arms unchanged (1 / 18, correct).
- ones() float arms unchanged (0.0 — the float GDTF decline, the named wall
  below). array-from-list still 0.0 (float band).
- The float-family creation SIGSEGV: DID NOT REPRODUCE this run (empty-f32 /
  arange-f64 / ones-f64 answered fault-free — with the kwarg fix the
  dtype-parse band runs clean; the R108-recorded SIGSEGV was in the same
  dtype-parse posture the kwargs fix rewires).
SECOND WALL STANDING: the minted class token has no subscript surface
('numpy.ndarray' object is not subscriptable) — o[0] unreadable (method
surface, R71 band, priced next).
FLOAT-BAND WALL (named, not chased): ones(zeros-buffer) f32 arrays — the
copyto GDTF product stores nothing for the f32 identity; empty-f64 fill/dot
via the DEFAULT dtype (dtype=None → f64 identity) declines the same way.
The int-family path works because the copy carries numpy's own WRAPPED meta
identity (post-mirror) AND the family's dt_slots walk chain is numpy's own.

## THE FIX (deliverable 2) — FINAL COMMITTED SHAPE, default-OFF
Two faces, both env-gated OFF (no default-posture change):

1. APX_CE_R109_KWARGS — THE CE MODULE-FN KWARGS PASS-THROUGH (the
   assign-band decline's root fix):
   - builtins_modules.rs call_native's ce arm: stages the call's kwargs
     (set_pending_kwargs) then clears after the call (clear_pending_kwargs —
     the stale-kwargs guard; the phantom-kwargs crash class named in the
     import bisect).
   - ce_bridge.rs call_ce_module_fn FASTCALL|KEYWORDS arm: kw VALUES append
     after the positionals; kwnames = a real CPython-layout tuple block of
     the name strings (mint_pytuple_block); nargsf = the POSITIONAL count
     (the vectorcall contract). NO offset flag (args[-1] scratch promise —
     numpy's _npy_parse_arguments walked it: garbage-far crash, FPCHAIN
     PyArray_PyIntAsIntp_ErrMsg).
   Census-proven: np.empty(2, dtype=np.int64) previously reached numpy's C
   empty as nargs=1 kwnames=NULL → dtype=None → THE FLOAT64 descr identity
   for EVERY family (byte-proven: descr kind 'f','d','=', tn=12, es=8 for
   i64/i32/f64/f32/i8/u8/i16). ones() worked only because numeric.py passes
   (shape, dtype, order) positionally.

2. APX_CE_R109_MIRROR — THE GENERALIZED WRAP-MIRROR (the brief's route 2):
   r109_mirror_wrap_store mirrors numpy's OWN wrap store ([stat+0x8] → the
   wrapped meta) into EVERY answered R63 copy — memoized arm + fresh-mint
   seam + an UNCAPPED full-band sweep at the numpy module-fn seams (the
   R105 arm was capped at 9 crossings, which closed the window on the
   ones()/empty() seams). Gate widened (census-named): the mid-band
   families' wrapped metas carry the discover-shell WORD0 with live flags
   byte 9 — accepted unless the word IS our walk-shell meta block (the R82
   A/B hazard preserved: never hand a descr whose ob_type is our shell
   block).

## THE A/B PROOF (deliverable 3 — final committed binary, release, scrubbed)
probe_final.py, census door, deterministic:
- ON  (+R109_KWARGS+R109_MIRROR over the advancing posture):
    EMPTY-I64-DOT 98   (oracle-exact; numpy's own fill+dot END-TO-END)
    EMPTY-DEFAULT-DOT 0.0 (float band, named wall)
    ARANGE-DOT 1       (static population unchanged)
- OFF (advancing posture without the R109 faces): byte-identical to the
  R108 wall: EMPTY-I64-DOT 0.0 / 0.0 / 1.
- Per-family ON: i64=2 i32=2 i8=2 u8=2 i16=2 (all oracle-exact 2);
  f64/f32=0.0 (float-band wall); zero signal exits across the run set.
- Default posture (no APX_CE_*): to be re-verified with the battery.
- Stock all-faces-ON probe: :830 sanity RuntimeError UNCHANGED (the ones()
  float band is the remaining wall — honest: clean-probe count 0, gates
  stay OFF).

## BATTERY (final committed binary, serialized --test-threads=1, scrubbed env, release)
t5_numpyexec 11/0, t5_strdtype 11/0, t5_addtype 10/0, t5_npband 10/0,
t5_r50_slotwrap 11/0, t5_r53_scalarmethod 11/0, t5_r55_cpudispatch 10/0,
t5_r56_unionsub 12/0, t5_r58_issubtype 11/0 (dtypes_band_holds PASSES —
the 17==17 band record stands, no pin amendment), t5_r59_rewire 11/0
→ **108 passed / 0 failed**, zero signal exits.
Stock .so: 700142ac (t5r64-venv numpy 2.4.3; not re-hashed live this round —
same venv the battery probes read; recorded from the R108 round's live
verification).
Default posture probe (no APX_CE_*): probe109.py → :821 Cannot-interpret
TypeError wall, byte-identical to R108's record (rc=1 posture).
cargo fmt --all --check: CLEAN.

VERIFIED LIVE (post-write check): default posture = Cannot interpret
'numpy.float32' TypeError (the :821 wall class), rc=1 in the probe's own
count; stock .so sha256[:8] = 700142ac CONFIRMED live just now.

### FLOAT-BAND WALL (post-fix, deterministic 6/6): np.empty(2, dtype=f64).fill
and ones(f32) still answer dot 0.0 — the float families' GDTF/casting
product still stores nothing for these arrays; the int families' identical
flow computes. The float band's dt_slots casting-impl chain on the copies
(walk_slots+0x60/+0x68 = 0, the R83/R87 census class) is the named next
round. No crash (6/6 clean; one earlier transient RC=1 in a trace posture
did not reproduce in 3 trace + 6 non-trace runs — recorded, not a
deterministic failure).
### THE FLOAT-FAMILY CREATION SIGSEGV (R108's second wall): DID NOT
REPRODUCE anywhere this round (arange(dtype=f64)/ones(dtype=f64)/empty(f32)
answered fault-free in every posture incl. pre-fix — with kwargs OFF the
dtype arg never reached the parser, which also explains why the R108
SIGSEGV posture doesn't recur; the parse-band crash class is superseded by
the kwargs face).
## NAMED WALLS REMAINING (R110 pricing)
1. FLOAT BAND: empty(dtype=f64) / ones(f32) GDTF no-op — the copies' casting
   impl tables (walk_slots+0x60/+0x68) unwired for float families; ints
   work because their descr walk reaches numpy's own impls.
2. SUBSCRIPT SURFACE: the minted ndarray class token has no
   mp_subscript/as_mapping band — a[0] unreadable ('numpy.ndarray' object is
   not subscriptable); blocks every per-element A/B.
3. NUMPY-OK: the stock probe still ends at :830 (the _sanity_check receiver
   is ones(2,f32) — the float band). Clean all-faces-ON probes: 0. GATES
   STAY OFF (honesty rule).

## COMMIT
- fix/t5-r109 @ 4d1599247 (single commit on the round branch, parent
  22288fe52 = origin/main = R108 tip; fmt --check clean rc=0;
  ALLOW_UNSAFE_COMMIT posture via the [unsafe-ok:] tag; --no-verify;
  nothing pushed anywhere, nothing to main). Files:
  crates/ap-ce/src/state.rs (+89), crates/ap-run/src/builtins_modules.rs
  (+19/-1), crates/ap-run/src/ce_bridge.rs (+105/-10). The transient
  [r109] DUMP + RETDUMP census faces were STRIPPED before commit; the
  KWARGS-PASS / MIRROR trace lines stay (default-OFF).

## VERDICT (the honesty rule applied)
- NUMPY-OK: NO. Clean stock all-faces-ON probe count: 0 (the :830 sanity
  wall stands — its receiver is ones(2,f32), the float band). ALL GATES
  STAY OFF.
- DELIVERED: (1) the decline diff NAMED WITH BYTES (the descr dump census:
  the float64-identity descr for every dtype=-arg family + the dropped-
  kwargs root proven at the dispatch level); (2) the fix on fix/t5-r109
  (the kwargs vectorcall face + the generalized wrap-mirror, both
  default-OFF, no synthesis, probe-before-STORE, DNR respected, no new
  co-arms); (3) the A/B proof (ON = 98 oracle-exact end-to-end on numpy's
  own band; per-family i64/i32/i8/u8/i16 = 2 oracle-exact; OFF/default
  byte-identical); (4) the battery 108/0 + dtypes band 17==17 + stock .so
  700142ac live-verified; (5) the R108 float-creation SIGSEGV
  non-reproducing (superseded by the kwargs face) — recorded with the
  census evidence.
- R110 PRICED in NAMED WALLS REMAINING.
