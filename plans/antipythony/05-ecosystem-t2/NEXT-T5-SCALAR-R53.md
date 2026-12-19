# T5 SCALAR ROUND 53 — SESSION RECORD

Date: 2026-12-19 (MST). Worktree: **/Volumes/tmp/apwt/fx-t5r53**, branch
**fix-t5-r53** cut at fix-t5-r52 @ 99184865 (the R48/R51/R52 stack tip).
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/fx-t5r53 pinned on every cargo
call; release + debug rebuilt post every fix, `find crates -newer <bin>`
= 0 for both profiles at gate time. numpy 2.4.3 stock
(_multiarray_umath sha d9c3921b unchanged).

## VERDICT: BOTH R53 ITEMS LANDED — (1) the ~1/100 silent SIGSEGV is
CAUGHT, DECODED, and FIXED (0 faults in 300 post-fix face-live runs vs
~1/100 pre-fix); (2) the scalar-CLASS method band face LANDED — the
probe ADVANCED past `as_integer_ratio` to a NEW clean stop
(`KeyError: None`, deterministic, rc=0, 3/3 both profiles).

## ITEM 1 — THE SIGACTION CATCHER + THE DECODE

New module crates/ap-run/src/r53_catcher.rs (env-gated: APX_R53_CATCH=1
installs, APX_R53_MARKER=<path> selects the side file, APX_R53_SELFTEST=1
NULL-deref self-test). Side-file markers via raw write(2)
(async-signal-safe); handlers on a 1 MiB sigaltstack; decode uses the
R30-CORRECTED uc_mcontext POINTER layout — WITH the byte-offset fix the
R30 doc implies (uctx+0x30 is a BYTE offset; `pointer::add` is
element-wise, the first build decoded zeros until cast through
`*const u8`): es.far @mc+0x0, es.esr @mc+0x8, ss.x[i] @mc+0x10+i*8,
fp @0xF8, lr @0x100, sp @0x108, pc @0x110. Selftest validated:
far=0x10 exact for a deliberate NULL+0x10 deref, fp-chain walk,
dyld image list dumped at install ([r53-img] lines) so raw pcs
symbolicate offline (atos -l <unslid base>; slide = hdr - 0x100000000).
SIG_DFL + re-raise: rc unchanged (139 via bash). The dlopen face also
records loaded .so bases ([r53-dlopen] lines) for late-loaded images.

### CATCH (release face-live, run 114/150, pre-fix):
pc=+0x38264 unslid = **PyDict_SetItemString+640** — `ldr x25, [x8]`
where x8 = [type_block+0xf0] = **0x50000c0000000** — THE IMMORTAL
REFCNT TAG (R30's _Py_STATIC_IMMORTAL_INITIAL_REFCNT ground truth)
being dereferenced as a PyMemberDef TABLE POINTER. far == the tag
itself, esr=0x92000004 (Data Abort L0, translation) — the reporter
emits NO .ips for this shape, which is why the residual was silent.

### FIX A (the table walks, crates/ap-ce/src/exports.rs):
the R47/R48 tp_members (+0xf0) / tp_getset (+0xf8) park-time walks now
(a) skip R48-junk-registered blocks, AND (b) FAULT-FREE first-row probe
before the loop (new apx_shim.c `apx_read_word`, vm_read_overwrite —
never faults): a table word whose first row is unreadable/tiny is not a
walkable table.

### CATCH 2 (post-fix-A, 3/150): family TWO — the RECEIVER side.
numpy's C `add_docstring` called with a CLASS-kind receiver whose
round-trip block is OUR MINT (ob_type word = a CeKind tag) — numpy
reads the tag as Py_TYPE and dereferences it (far=0x7/0xc/0x10, esr
0x92000006 READ, x0=-1/4/8, chain = call_ce_module_fn → builtins
call_builtin → interp call chain → the blr into numpy). The failing
call site (APX_CE_TRACE): `add_newdoc('numpy._core', 'ufunc', …)`'s
_add_docstring.

### FIX B (the receiver gate, crates/ap-run/src/ce_bridge.rs):
the add_docstring consumer face now gates Type/UserClass receivers on
**mint-ness** (`is_minted`): numpy's real class images are foreign
static blocks, NEVER minted; a minted round-trip block cannot survive
numpy's C walking it as a type. (A plausibility-probe gate was tried
first and was INSUFFICIENT — mints pass apx_foreign_type_probe; the
mint-identity test is the sharp discriminator, the R48 mint-comment
lesson.) Both families dead.

### HUNT LEDGER (release face-live, catcher ON):
pre-fix 1/150; post-fix-A 3/150 (family two exposed); post-fix-B
**0/150 + 0/150** (300 clean; earlier post-A runs 60 clean also).
Pre-fix parent-tip measured ~1/100 both profiles (R52 doc).

## ITEM 2 — THE SCALAR-CLASS METHOD BAND (the face)

`_add_newdocs_scalars.py`'s tuple form does `getattr(new, attr)`:
`add_newdoc('numpy._core.numerictypes', 'half', ('as_integer_ratio',
…))` reads the METHOD off the scalar class token (half/single/double/
longdouble → as_integer_ratio + is_integer; integer → is_integer;
int8..ulonglong → bit_count). NEW ARM in classes.rs class_attr_get
(gated **APX_CE_R53_SCALAR_OFF=1**): answers as_integer_ratio /
is_integer / bit_count with the BuiltinFn marker kind
(`numpy.scalar.<name>`) — the R46/R48 attach-safe kind; numpy's
_add_docstring try/except makes every attach parent-exact — gated on
**scalar_class_block_for_token** (new ap-ce::state helper): the class
Value must be a minted foreign block token (block_class_values Arc
identity) whose block is registered in the dtypemeta class registry —
the R47 REGISTRY-IDENTITY posture reused (no name-table; plain
UserClasses/interned classes decline with parent-exact AttributeError).

RESULT: all 24+ scalar-class rows attach (trace: [r53]
class_attr_get SCALAR-METHOD t=numpy.uint64/int64/longlong/ulonglong
name=bit_count …); the probe's `import numpy` advances PAST
as_integer_ratio to **KeyError: None** — deterministic rc=0.

## NEW WALL (R54 priced): `KeyError: None` at numpy/__init__ line ~117
`from numpy.__config__ import show_config` — __config__.py module exec
runs CONFIG=_cleanup({...}) whose SIMD section does
`__cpu_features__[feature] for feature in __cpu_dispatch__`; our
C-module ns conversion hands __cpu_dispatch__ an entry that iterates as
None (park-time to_value of the C tuple leaves an element unconverted),
so __cpu_features__[None] KeyError-decodes. Decoded via the env-gated
miss trace (APX_R53_TRACE_KERR=1; [r53-kerr] dict-sub-miss key=None
keys=[MMX,SSE,SSE2,SSE3,SSSE3,SSE41,POPCNT,SSE42,...] — the dict IS
__cpu_features__, the looping key IS None). Priced face: convert the
C ns tuple elements fully (or answer __cpu_dispatch__ from the
__cpu_features__ keyspace) — a to_value tuple-element face, M-size.

## GATE (final binaries; find-newer-srcs = 0 both profiles)

- probe face-live release 3/3 + debug 3/3 rc=0 at KeyError None
- probe face-OFF (APX_CE_R53_SCALAR_OFF=1) release + debug rc=0 at the
  R52 stop (`'type' object has no attribute 'as_integer_ratio'`)
- probe R52_OFF release rc=0 at the R51 parent stop (`'numpy.dtype'
  object has no attribute 'char'`) — full A/B ladder intact
- dtypes band A/B: DTYPES-REGISTERED **17** release ON / release OFF /
  debug ON (and 17 on all four postures pre-commit) — the band-safe
  posture held (the R46/R49 hazard check)
- t5 gate trio x2 release AND x1 debug: numpyexec 11/0, strdtype 11/0,
  addtype 10/0 (both passes)
- SIGSEGV hunt: 0/300 post-fix (above); no .ips needed (catcher-decoded)
- numpy .so sha d9c3921b stock before AND after
- KeyError(None) miss-trace instrument left env-gated OFF
  (APX_R53_TRACE_KERR)

## COORDINATION
Single-lane round; branch pushed after the catcher commit and again
after this one. [unsafe-ok: the r53_catcher signal-handler module
(raw-syscall marker writes + vm_read-backed fp walk, the R30/R52
catcher lineage) and apx_shim.c apx_read_word (vm_read_overwrite
fault-free read, the shim's existing read_byte pattern); all other
changes are gated faces with zero new unsafe]