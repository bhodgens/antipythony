# T5 SCALAR ROUND 52 — PRICING (the dtype instance-attr band)

Date: 2026-12-17 (MST). Priced by the continuation lane (read-only; no face
work). Base for ALL premises: **origin/fix-189 @ b7e22cf1** (the R48/R51
tip = the stack tip; R49 a8dcbd61 and R48B 25884fa2 are ancestors). Round
records read: NEXT-T5-SCALAR-R48.md (on fix-t5-r51 = the R48 landing),
NEXT-T5-SCALAR-R48B.md, NEXT-T5-SCALAR-R49.md (on fix-t5-r49),
NEXT-T5-SCALAR-R46/R47.md (band-safe registry posture).

## WHERE THE WALL STANDS (facts, all record-backed)

- R32 gate MET (mint lifetime pin, fix-t5-r32 record). R33 named the
  holder (foreign x30-save stack slots — the confused-deputy ABI-shape
  class; the whole R30-R39 signal-crash band later CLOSED at R39/aba0fef0
  with the identity-pack faces; probe went non-signal and never went
  back). R49 NAMED the post-miss wrap divergence (numpy/dtypes.py
  _add_dtype_helper setattr-as-registration-key; APX_CE_R49_DOTTEDNAME
  A/B 17 -> 8 deterministic 3/3 both binaries). R48/R51 REFUTED the
  __ge__ slot-wrapper face as a WALL (the face landed; the probe advanced
  through the whole slot-wrapper doc band + the 25-wrap class doc-attach
  band and died at a NEW named stop 3/3 rel+dbg rc=0 clean).
- CURRENT stop (both docs agree): `AttributeError: 'numpy.dtype' object
  has no attribute 'char'` — the dtype INSTANCE-attr band. _dtype.py
  reads .char on a dtype instance token. Zero signal exits in the R48
  final gate; suites at baseline (numpyexec 11/0, strdtype 11/0, addtype
  10/0); dtypes band A/B 17==17.

## WHICH FACE R52 ATTEMPTS

**THE DTYPE INSTANCE-ATTR FACE (NOT-STOPPED-WITH-EVIDENCE does NOT apply:
every priced face from R48/R49 is either DEAD or LANDED).** Disposition
of the R48-doc R49 pricing items:

1. dtype instance-attr gap ('char' missing from the R43 descr-token face)
   — STILL OPEN, this is R52's face. Verified against the fix-189 tip
   source this pricing pass: the R43/R44 C-field face
   (crates/ap-run/src/interp.rs, the descr-instance/UserInstance
   "numpy.dtype" arm) serves EXACTLY fields/subdtype/names/type/kind/
   byteorder/itemsize/alignment/isnative/isbuiltin/shape/ndim — 'char'
   is NOT in the match arm (the only "char" hit on the tip is the R46
   ufunc-CLASS getset family in classes.rs, a different receiver). The
   wall name is precise and the gap is real.
2. junk-tp_dict registry consumer — instrument-only, no open face.
3. R48B __name__ short-tail arm — LANDED (25884fa2, ancestor of the tip)
   and its residual NAMED+CLOSED by R49 (consumer = _add_dtype_helper;
   short-tail is the correct contract; the dotted temptation is
   permanently gated by APX_CE_R49_DOTTEDNAME evidence).

### The face shape (priced)

Ground truth (live 3.14.7, first-hand this pass):
`np.dtype(np.float64).char == 'd'` (a 1-char kind code — NOT the
byteorder char; for native float64 kind 'f' but char 'd': char is the
legacy single-char TYPE code from PyArray_Descr's type_num -> typechar
table). The full oracle instance surface is 54 names (sorted dir() below
in APPENDIX); the R43 face serves 12. The face gap is therefore
FAMILY-shaped, not one row — R48's own doc says probe by FAMILY.

Priced sub-faces, in landing order:
1. **char** — the blocker row. Contract: the legacy typechar for the
   descr's type_num (file-bytes ground truth: the typechar lives in
   numpy's static tables; derive from the descr's +0x58 type_num word
   through the SAME fault-free plausibility gate the face already runs —
   the kind byte at +0x18 is NOT sufficient; native float64 proves
   kind(f) != char(d)). Reuse the R43 descr-instance token arm and the
   R44 UserInstance __ap_descr_block__ arm unchanged as receivers.
2. **base / flags / hasobject / metadata / num / str / newbyteorder** —
   the remaining C-field/C-behavior rows the C-band and _dtype.py
   actually touch. dir()-diff the instance token vs the oracle BEFORE
   landing (the R48 discipline) and serve by FAMILY; rows numpy never
   reads on the instance stay unserved (band-safe by omission).
3. **name** — CPython answers the short dtype name ('float64'). DANGER
   carries the R49 lesson verbatim: match the consumer's USE of the
   string before choosing the answer shape; _dtype.py consumes .name for
   display and dict keys in different places — A/B both shapes with an
   env gate before landing anything.

Band-safety (inherited, non-negotiable):
- The face extends the EXISTING R43 arm (same plausibility gate: pointer
  shape BEFORE ob_type deref, descr_singleton_plausible after). No new
  registry, no TypeRef synthesis on foreign tokens mid-band (the R48B
  debug-only SIGSEGV landmine).
- Gate every answer-shape change behind a NEW env switch that flips the
  landed face (the APX_CE_R49_DOTTEDNAME pattern) and A/B the dtypes
  band (DTYPES-REGISTERED 17==17) on BOTH binaries before/after.
- BuiltinFn-kind markers only if any descriptor-shaped object must be
  minted (the R46 segv lesson).

## LEAF ESTIMATE

M-size (the R43 face extension + family dir()-diff + gates), one leaf,
one worktree + own CARGO_TARGET_DIR. Probe runs are minutes (the chain
probe is established); the dir()-diff sweep is mechanical. Debug AND
release 3/3 gates both required (the R44 debug-debt rule). No new
instruments needed beyond the existing env-gated traces.

## INSTRUMENTS (for any en-route signal exit)

- sigaction fault catcher (the R30/R32-corrected uc_mcontext layout:
  far@0x0 esr@0x8 ss.x@0x10+i*8 fp@0xF8 lr@0x100 sp@0x108 pc@0x110) —
  re-derive offsets per session; never reuse a prior round's numbers.
- CrashReports .ips decode PER-THREAD (join frames are thread-0; the
  faulting thread is the interpreter thread).
- GuardMalloc (DYLD_INSERT_LIBRARIES=/usr/lib/libgmalloc.dylib) only if a
  past-the-mint read shape reappears (the R48 +0x108 family).
- lldb BATCH CLI ONLY (batch mode works on this chain; Python scripting
  is broken on this host); env-gated in-runtime dumps preferred — write
  the evidence from OUR code.

## COORDINATION

Check sibling transcripts for ownership BEFORE dispatch (the
R48/R48B/R49 coordination pattern worked; keep it). The dtypes-band
A/B and the __name__-shape gate are shared machinery — do not fork a
second short-name face.

## APPENDIX — oracle instance surface (np.dtype(np.float64), 54 names)

__bool__ __class__ __class_getitem__ __delattr__ __dir__ __doc__ __eq__
__format__ __ge__ __getattribute__ __getitem__ __getstate__ __gt__
__hash__ __init__ __init_subclass__ __le__ __len__ __lt__ __mul__ __ne__
__new__ __reduce__ __reduce_ex__ __repr__ __rmul__ __setattr__
__setstate__ __sizeof__ __str__ __subclasshook__ alignment base
byteorder char descr fields flags hasobject isalignedstruct isbuiltin
isnative itemsize kind metadata name names ndim newbyteorder num shape
str subdtype type

Ground truth rows: char='d'; Float64DType.__name__ == 'Float64DType'
(short — the R48B contract); DTYPES-REGISTERED 17 live.
