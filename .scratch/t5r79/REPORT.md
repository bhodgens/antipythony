# T5 R79 report — the mint site enumerated; mint-products face landed; the FULL-posture fault descr re-attributed (gh #600)

- Round: R79. Worktree `/Volumes/tmp/apwt/t5r79`, branch `fix/t5-r79`
  (base `fd997f57` = origin/main, fetch-verified). `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r79`.
- **Commit: `1021fa57`** on `fix/t5-r79` (2 files, +282; ALLOW_UNSAFE_COMMIT +
  `[unsafe-ok:]` tag; nothing pushed to main).
- Binary: `/Volumes/tmp/aptarget/t5r79/release/antipythony` (fresh, mtime
  verified 17:27 > newest source edit).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv
  `/Users/caimlas/.venv` numpy 2.4.3, `.so` sha256[:8] **`700142ac` STOCK**
  re-verified after all probing (READ-ONLY all round: otool/nm/xxd +
  fence-run only).
- All probe runs via `fence-run.sh` (absolute paths); `APX_CE*` scrubbed
  per run; every face set named below.

## 1. THE MINT SITE — fully enumerated (otool disasm of the stock .so, first-hand)

`_dtypemeta_wrap_legacy_descriptor` @ so+0x108608 has **EXACTLY 25
callers** (all `bl` sites enumerated from LC_SYMTAB + disasm):

- **24 in `_set_typeinfo`** (one per legacy family, in order Bool→TimeDelta):
  - descr arg `x0` = the in-image band static via `cells[k]` (the cell
    table `0x2f5a10+k*8`; cell[k] = `*_Descr` static, nm-verified: cell0 =
    `_BOOL_Descr` @0x2f4ed0 …). All 24 statics carry **word0 = the
    static-immortal tag**, `+0x8` = `_PyArrayDescr_TypeFull` @0x301510,
    and **`+0x10` = the family's REAL typeobj IN-FILE** (Bool
    0x2f7e10=`_PyBoolArrType_Type`, int8 0x2f9348=`_PyByteArrType_Type`,
    float32 0x2fa528… half/float/double family table dumped word-by-word).
  - base arg `x2` = an in-image abstract static (Bool: TypeFull itself;
    int8: `_PyArray_IntAbstractDType` @0x2fe608; float16:
    `_PyArray_FloatAbstractDType` @0x2fe9f0; …).
  - template arg `x1` = a per-family zero-file `__DATA` block at 0x178
    stride (0x2f5ad0, 0x2f5c48, …) — the 0x3e8-byte meta memcpy source is
    `prototype+0x80` (@0x302080), whose word0 the R14 repair set to the
    discover fn.
- **1 in `_PyArray_RegisterDataType`** (0x15d704): descr arg = `[proto
  descr +0x50]` — a numpy-minted HEAP descr copy built in-register from
  the user's DescrProto (0x15d5b8..0x15d6e8).

**Consequence**: a static-band wrap can only fault when the LIVE words are
zeroed/unplausible — the file carries real base/typeobj. The wrap's OWN
products (metas memcpy'd from proto+0x80) carry `word0 = discover,
+0x8 = 0, +0x10 = 0` by construction.

## 2. THE FACE — wire_numpy_mint_products (env-gated APX_CE_R79_MINTWIRE)

state.rs (probe-before-STORE, the R77 fault-free posture): for every
**proven descr-shaped block** — the 24 band statics (word0 == the tag) and
the R63 writable descr copies (mint-origin tag `r63_writable_descr`) — when
the live `[+0x10] typeobj == 0`, wire it to `base+pylong_arrtype`
(shape-gated: word0 tag + tp_name cstr-plausible); when a static's live
`[+0x8] ob_type == 0`, wire it to TypeFull. Invoked at the early anchor
(pre-PyInit), post-exec, and at the identity-pack seam. Never clobbers a
wired word; every store through `probe_store_u64`.

### LESSON LANDED IN-SOURCE (this round, live, 2/2 deterministic)

The first draft walked **every pinned mint address** with a
`word0 <= 0x1000` clause; minted **CeObject headers** matched (their +0x0
word is a small counter, not a refcnt), and `probe_store_u64` wrote the
pylong pointer INTO a CeObject payload-lock word — the next `borrow_mut`
decoded the stored pointer as std's WRITE-LOCKED futex state →
single-thread semaphore deadlock (sample: `PyDict_SetItemString+2660 →
PayloadSlot::borrow_mut → RwLock::lock_contended → semaphore_wait_trap`,
0 CPU, 8+ min; the R68 raw-word-as-lock-state class verbatim). Repaired in
the same commit; the rule is in the source: **a descr wire may only touch
blocks with a PROVEN descr identity — never a minted-handle word scan.**

## 3. THE EARLY FAULT CATCHER — APX_CE_R79_FAULTPC (new, signal-exact)

The R29/R30 catcher installs post-exec; a wrap-band SIGSEGV inside
set_typeinfo died with zero diagnostics. This round adds the same-shaped
handler (R30-pinned mcontext offsets) at the last seam BEFORE PyInit:
prints `pc/far/esr/x21/x8/x0/x1/lr` + a fault-free 8-word dump at x21 via
`apx_read_words`, restores SIG_DFL, re-raises (rc unchanged).

## 4. THE A/B — the wrap+0x15c fault RE-ATTRIBUTED with live bytes

| posture (scrubbed env, fenced, binary mtime-verified) | RC | outcome |
|---|---|---|
| default (no faces) | 1 | clean named wall `Cannot interpret 'numpy.float32'` — byte-identical to landed main |
| A+D (= R59+R62+R63+R76+R77), no R79 | 139 | the FULL crash (empty stdout — before the first add_newdoc warning) |
| A+D + R79_MINTWIRE | 139 | same crash |
| A+D + R79 + FAULTPC | 139 | **named live**: `pc=wrap+0x15c far=0x0 esr=0x92000006 x21=0x78dbc2e00` — x21 words: `[0]=0x10ac91038 (=base+0xd1038 THE DISCOVER FN) +0x8=0 +0x10=0` |
| A (= R59+R62+R63) + R79 | 1 | the `_sanity_check` line-822 `x.dot(x)` wall — `AttributeError: type object 'heaptype' has no attribute 'dot'` (3/3 reproducible; empty(float32)+float32(2.0) execute first — the R78 A-posture wall, unchanged by R79) |
| R63 only | 1 | default-like float32 TypeError |
| R59 only | 139 | deep `_add_newdocs` band crash (the rewire is a live crash author in this posture — priced R80 alongside) |

**THE RE-ATTRIBUTION**: the FULL-posture faulting descr is a **WRONG-CLASS
heap block — a wrap-meta product** (word0 = the proto-repaired discover fn
`base+0xd1038`, `+0x8 = 0`, `+0x10 = 0`), NOT a band static (statics carry
real file typeobj) and NOT one of our registry products (word0 = discover
excludes walk_meta/walk_slots, both of which carry wired +0x8). numpy's
own code is being **handed a wrap meta as a descr argument** — the
upstream descr/cell handout confusion. The R79 wire cannot pre-wire
numpy's own mid-exec mint products (they are minted and consumed inside
one numpy call; no seam exists between). **The wrap+0x15c fault therefore
does NOT clear with mint-product wiring — the correct fix is upstream:
name the writer that hands metas to the wrap's descr arg (priced R80,
first probe: extend the FAULTPC handler with an fp-chain walk to name the
caller, then watch the descr cell/handout path).**

The 2026-12-27-144120 `.ips` (`set_typeinfo+1008 → wrap+0x15c`,
x21 = heap descr with ob_type AND typeobj 0) is from a SIBLING session's
binary (14:41 predates this round's 15:09 build) — the same fault class,
different instance.

## 5. Band gates (committed tip 1021fa57, release, SERIALIZED)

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

**108 passed / 0 failed** (one batched npband flake re-run clean in
isolation — the serialized-battery rule). `cargo fmt --all --check` clean.
Default posture: clean named wall RC=1, zero signal. `.so` stock
`700142ac` re-verified post-battery.

## 6. HONESTY RULE (final)

- **NUMPY-OK: NO.** Gate flips: **NONE** (0 clean all-faces-ON probes; all
  new faces env-gated default-OFF; default posture byte-identical to
  landed main, re-verified live).
- dtypes band 17==17: NOT RUN under faces-ON (import does not complete).
- Named-progress stop (valid deliverable): the mint site enumerated
  end-to-end (25 callers, per-arg identity), the mint-products face landed
  with the live-proven scan-scope lesson, the early fault catcher landed,
  and the FULL-posture wrap+0x15c descr re-attributed to a WRONG-CLASS
  block with exact bytes (`x21 word0=discover, +0x8=0, +0x10=0`).

## 7. R80 PRICED (in order)

1. Extend the R79 FAULTPC handler with an fp-chain walk (fp@0xF8, bounded
   8 frames) — name the CALLER of the wrap instance that receives the
   meta-as-descr (set_typeinfo vs a late InitOperators wrap vs
   RegisterDataType).
2. Name the writer that puts a wrap-meta-class block into a descr argument
   slot: candidates (a) the R15 walk-band tail wire's `[static+0x8] :=
   walk_meta` interacting with the wrap's family-match guard (the guard
   compares `[descr+0x8]` against `Py_TYPE(DescrFromType(t))` — after the
   first wrap, statics carry heap metas there and the scan semantics
   change), (b) the R59 rewire's `[block+0x3A8] = stat` stores reaching
   descr-typed consumers, (c) numpy's own late wrap re-entry.
3. Then the A-posture dot wall (heaptype method surface, R71 extension) —
   A+D currently dies BEFORE the dot; A alone reaches it.
4. Only after a clean all-faces-ON posture: the >=10-probe gate protocol.

## 8. FILES

- `crates/ap-ce/src/state.rs` — wire_numpy_mint_products (+ the in-source
  scan-scope lesson), seam calls in wire_numpy_static_descr_tails.
- `crates/ap-ce/src/exports_dlopen.rs` — early anchor + post-exec seam
  calls, the APX_CE_R79_FAULTPC early catcher.
- Probe artifacts (worktree `.scratch/t5r79/`): probe_r79.py, run_r79.sh,
  lldb batch scripts; run logs under /tmp/r79_*.{out,err}.
