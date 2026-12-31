# T5 R65 (gh #600) — the IsSubtype type-pointer question ANSWERED: no mint leak; the query identities named; two faces landed env-gated

STATUS: NAMED-LEAK + NAMED-NEXT-WALL PROGRESS STOP. The R64 "mint product
leaking into IsSubtype type-pointer positions" hypothesis is **DISPROVEN**
with byte ground truth; the real queries are named below; two
CPython-faithful faces + one read-tail fix landed env-gated and the
all-faces-ON crash MOVED DEEPER (int8 band → _array_converter band →
float32 scalar band) but **0 clean end-to-end probes remain — GATE NOT
FLIPPED (HONESTY RULE); NUMPY-OK NOT REACHED.**

Branch: fix/t5-r65 @ **2b682daa** (parent: origin/main e99282e0, verified;
nothing pushed to main).
Worktree: /Volumes/tmp/apwt/t5r65; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r65.
Oracle: /opt/homebrew/bin/python3.14 (3.14.7).
Probe venv: REUSED R64's /Volumes/tmp/t5r64-venv (numpy 2.4.3) — .so
sha256[:8] re-verified STOCK **700142ac** before, during, and after probing.
Binary provenance: built on the committed tip; binary mtime 10:01 > newest
source edit 09:57.

## THE LEAK QUESTION, ANSWERED (first-hand live traces leak_a..leak_g)

The R64 failing runs' last pre-SEGV query decodes byte-exact as:

    IsSubtype(a = numpy's OWN live wrapped scalar META,
              b = OUR OWN PyType_Type LAYOUT CELL)

- `a` = a real numpy block: tp_name "numpy.dtypes.Int8DType" (the .so
  0x29b4dc cstr verbatim), tp_basicsize 0x78, ob_type = the PADTMeta
  static — `origin_a=None`, `minted_a=false` (the registries are exact).
- `b` = the TypeLayoutCell suite block in the binary image, word-matched
  against exports_typelayout::populate(): word0 = 0x00000000_ffffffff =
  the **u32::MAX immortal refcnt** (OFF_OB_REFCNT), +0x8 = the cell
  itself (OFF_OB_TYPE = type_cell_ptr — CPython-faithful metatype
  self-reference), tp_name = leaked cstr "type", tp_basicsize = 416 (the
  PyType_Type table entry), +0x38 = -1 (OFF_TP_VECTORCALL_OFFSET).
  `b_is_pytype_cell=true` live-confirmed against the cell table.
- **The R64 report's "w0=0xffffffff immortal-class mint product" reading
  was WRONG.** That word is the layout-cell immortal refcnt encoding and
  the +0x8 self word is the metatype ob_type face. NO mint product
  reaches a type-pointer position at this site. The registries say so
  (`origin_b=None`, `minted_b=false`, `strblk_b=false`), and every word
  matches a static initializer, not a mint shape.
- MECHANISM: numpy's dlopen rebinds ITS `PyType_Type` to the host
  executable's export — so b = this cell means numpy is issuing
  **metaclass queries** (`IsSubtype(scalar_meta, type)`), whose real
  CPython answer for a DTypeMeta instance is TRUE (PADTMeta → type →
  object). We answered 0; numpy's scalar-conversion band then walked
  garbage → the SEGV. The instability (ASLR/registry-order dependence)
  comes from which query shape happens to be last when the walk dies.

## FACES LANDED (env-gated APX_CE_R65_METACLASS_TYPE; probe-before-deref)

In `PyType_IsSubtype` (exports_pydantic.rs), when b == the PyType_Type
layout cell:
(a) a == the PADTMeta static → 1 (the metaclass is a subclass of type);
(b) a's [+0x8] == PADTMeta (a DTypeMeta instance — every wrapped numpy
    scalar META) → 1;
(c) a is one of OUR layout cells (is_cell_word) → **0** — CPython: no
    builtin type is a metaclass. WITHOUT this arm the generic foreign
    tp_base walk answered 1 **WRONGLY** for every cell (populate() wires
    every cell's tp_base to the PyType_Type cell by construction, so the
    chain walk int→object→type fired). The live trace NAMED this: the
    pre-fix wrong-TRUE query was IsSubtype(object-cell, type-cell)
    (tp_name "object", basicsize 16), CPython answer 0.
(d) else decline (generic foreign arms apply only to genuinely foreign
    blocks).

WRITABLE-DESCR READ-TAIL WIRING FIX (state.rs `writable_descr_copy_for`):
the R64 0x78-verbatim + zeroed-tail copy preserved the R64 write-extent
guarantee but dropped numpy's **READ** faces: [descr+0x3a8] (the
singleton descr — PyArray_InitializeCasts walks [x+0x3a8] then [x+0x28])
and [descr+0x3c8] (the dt_slots wire). The zeroed copy handed numpy NULL
at both. Both words are now wired from the live static verbatim
(probe-first, pointer-plausible gate); the write-extent guarantee is
unaffected (stores still land inside our 0x4d8 block).

TRACE HARDENING (diagnostics, all fault-free): the R64 decline-site dump
now reads 8 words + mint-origin tag + is_minted + str-block membership +
cell-table identity + tp_name (foreign_type_name) for BOTH a and b.

## Probe verdicts (fenced runs, this round's builds)

| posture | runs | result |
|---|---|---|
| all faces ON + traces, R65 face OFF | leak_a/b/c | SEGV at the int8 band (last query = IsSubtype(Int8-meta, PyType_Type-cell)) |
| R65 face (a/b) ON | leak_d/e | deeper: _array_converter band; wrong-TRUE object-cell/type-cell query named → face (c) cut |
| R65 face (a/b/c) ON | leak_f | deeper: float32 scalar band; SEGV right after IsSubtype(float32-meta, PADTMeta)=1 |
| + read-tail wiring | leak_g | same float32-band stop |
| default posture (no env) | 1 | clean `Cannot interpret …float32…` TypeError RC=1, no signal |

## THE NAMED NEXT WALL (priced continuation)

Post-fix runs die immediately after the r62 metaclass face answers TRUE
for `IsSubtype(float32-wrapped-meta, PADTMeta)`. In real numpy that TRUE
is correct and numpy then treats the class as a fully-wired DTypeMeta —
but on this image the wrapped meta's **tp_base [+0x100] and tp_mro
[+0x158] are ZERO** (the R60 half-applied-wrap finding, one band deeper
than R60's descr-slot stop). numpy's post-TRUE code walks those slots →
NULL deref. The continuation is the priced R60 slot-wiring continuation:
wire tp_base/tp_mro on the wrapped scalar metas (the R62 A/B hazard list
applies — wire per-meta, probe-first, never blind-band), THEN re-drive
the all-faces-ON probes toward the ≥10-clean bar.

SIDE FINDING (tooling, for future rounds): lldb/debugserver on this host
CANNOT run a binary from /Volumes/tmp — dyld's on-disk slice re-read
stalls forever at `getOnDiskBinarySliceOffset` (sample-verified, 2 runs;
a local-disk binary still stalls at the first external-volume file open
when the cwd is external). FAULTPC captures must use a fully local
(/tmp) binary + script + cwd, or an in-process sigaction handler.

## Band gates (committed tip 2b682daa, release, SERIALIZED — battery.log/battery3.log)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap_differential | 11/0 |
| t5_r53_scalarmethod_differential | 11/0 |
| t5_r55_cpudispatch_differential | 10/0 |
| t5_r56_unionsub_differential | 12/0 |
| t5_r58_issubtype_differential | 11/0 |
| t5_r59_rewire_differential | 11/0 |

**108 passed / 0 failed**, run strictly one cargo test at a time on the
committed tip. `cargo fmt --all --check` clean. Default posture: zero
signal exits (RC=1 clean TypeError). numpy .so stock **700142ac**
re-verified after the battery.

## Commit

fix/t5-r65 @ 2b682daa (exports_pydantic.rs: the R65 metaclass-is-type
face + hardened decline-site trace; exports_pyfunc.rs: is_str_block_addr;
exports_typelayout.rs: layout_cell_address pub shim; state.rs: the
writable-copy read-tail wiring). Nothing to main. Worktree kept (the
diagnostics and probe scripts are staged there: probe_leak.sh,
leak_*.out/.err, lldb_cmds.txt, battery logs).

## HONESTY RULE (final)

No gate flip: APX_CE_R59_REWIRE, APX_CE_R62_METACLASS,
APX_CE_R63_WRITABLE_DESCR, APX_CE_R65_METACLASS_TYPE all stay
default-OFF. 0 consecutive clean all-faces-ON end-to-end probes.
NUMPY-OK: not reached. dtypes band: unchanged posture (the band only
registers past the wall; the addtype pin's >=16 gate holds).
