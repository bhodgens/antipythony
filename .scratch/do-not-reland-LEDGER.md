# DO-NOT-RELAND — consolidated ledger (T5 rounds R50–R91)

Consolidated 2026-12-28 by the parallel audit front C. Every entry was
verified first-hand against the cited report section during this audit
(the citations below were read line-by-line; no entry is transcribed from
a summary or transcript recap). No live probes were run — this is a
read-only consolidation.

**Sources swept**: all 38 `.scratch/t5r*/REPORT.md` files (t5r50, 53,
55–60, 62–90, 91 — note r51/r52/r61 have no REPORT.md; r61's findings
live inside `t5r60/REPORT.md` as an appended section) plus
`.scratch/landed-r72-revert.md`.

**How to use**: before touching any face in the `crates/ap-ce/src`
CE band, grep this ledger for the word/offset/seam you plan to wire.
Section 1 entries are proven HARMFUL live (do not re-land at all).
Section 2 entries are proven INSUFFICIENT or INERT (they do not crash,
but do not re-price them as the lever for the named wall). Section 3
entries are DISPROVED hypotheses/attributions (do not build new rounds
on this reasoning). Section 4 is dead/retracted code shapes.

**Chain state at consolidation time**: R91 (watchpoint round,
fix/t5-r91) is live on the numeric_cast registration TypeError wall.
Default posture stays the clean named wall rc=1, byte-identical stock.

---

## Section 1 — DO-NOT-RELAND: proven harmful live (A/B, real crashes)

### DNR-01 — Answering TRUE for the runtime metaclass face at the IsSubtype descr seam
- **Approach**: the "descr/class unification posture" — `PyType_IsSubtype(a=our metaclass face, b=&PyArrayDescr_TypeFull)` answered TRUE so the minted token is returned as the descr.
- **Disproof**: `_convert_from_any` returns the minted token as the descr → `PyArray_Empty` faults on `[+0x3c8]` → SEGV 3/3. UNLANDED.
- **Evidence**: t5r58/REPORT.md:61-65 (hazard H1); respected again in t5r59/REPORT.md:82-83.

### DNR-02 — Treating the R58 static-descr fallback (APX_CE_R58_STATICFB) as a fix
- **Approach**: answer the family's STATIC descr (word0-tag-gated) for unwired singleton tails.
- **Disproof**: still SEGVs `PyArray_Empty` downstream — the wrap is half-applied on our image (live `[FLOAT_Descr+8]` = a heap word, not `&PyArrayDescr_TypeFull`; numpy's own wrap rewrote the static's ob_type). The face is landed default-OFF **as a diagnostic only**; do not flip it or re-land the posture as a fix.
- **Evidence**: t5r58/REPORT.md:66-70 (hazard H2); t5r59/REPORT.md:84-88 (re-proved live through the rewire shape: the wall fell, the run faulted downstream, gated OFF rather than landed half-stable).

### DNR-03 — Wiring the walk shell into the whole static band's +0x3c8 tails
- **Approach**: bulk wire `[static+0x3c8]` across the band statics.
- **Disproof**: SIGBUSes the run 3/3 (the R14 lesson is LONG-only — band-wide tail wiring is not a general shape).
- **Evidence**: t5r58/REPORT.md:71-72 (hazard H3); t5r59/REPORT.md:89-92 (no `+0x3c8` store on ANY band static anywhere in the landed code; the only legal +0x3c8 writes are HEAP block seeds, probe-gated on live 0).

### DNR-04 — Calling `value_of(a)` without the minted-handle probe
- **Approach**: deref the foreign arg without first gating on `apx_foreign_cpython_object`.
- **Disproof**: SEGV at startup 1/1. Every face gates on the minted-handle probe BEFORE `value_of` (the R52 rule).
- **Evidence**: t5r58/REPORT.md:73-75 (hazard H4); t5r59/REPORT.md:93-96.

### DNR-05 — Byte-patching dtf (`&PyArrayDescr_TypeFull +0x3c0 := 9`)
- **Approach**: set the legacy flag directly on the type-full descr.
- **Disproof**: NET-HARMFUL — import dies EARLIER at `_type_aliases` (`AttributeError: type object ')' has no attribute 'type'`); bit1 of that byte is load-bearing on this image. R83 later proved byte-patching dtf harmful BOTH ways.
- **Evidence**: t5r82/REPORT.md:59 (lever 1); carried t5r91/REPORT.md:16-17 ("byte-patching dtf").

### DNR-06 — `static+0x3c8 := walk_slots` rewire with the +0x18-liveness gate
- **Approach**: R82 lever 2 (dtf bit0-set + static tail rewire).
- **Disproof**: import OK but numpy's OWN `set_typeinfo` wrap faults at **wrap+0x15c** on the shell-as-descr (X21: w0=discover, rest 0) — the R79/R80 wrong-class band re-opened by the rewire. Reverted from the round's WIP; NOT in the landed commit.
- **Evidence**: t5r82/REPORT.md:60,64-66.

### DNR-07 — walk_slots+0x18 written with the as-captured word (R83 twin shape v1)
- **Approach**: twin `+0x18` := the captured walk_slots fn word.
- **Disproof**: SIGSEGV pc=0 at `PromoteTypes+0x4c`'s CommonDType blr — x19 = THE TWIN, lr=CommonDType+0x34: the +0x18 fn word was the wrong-layout word.
- **Evidence**: t5r83/REPORT.md:78.

### DNR-08 — Self-referential dt_slots shape (`twin +0x3c8 := self`, R83 v2)
- **Approach**: make the twin's dt_slots point at itself.
- **Disproof**: SIGSEGV pc=0 same site — the self-referential dt_slots shape is NOT what CommonDType reads. Named, abandoned.
- **Evidence**: t5r83/REPORT.md:79.

### DNR-09 — `walk_slots +0x3a8 := static` (R83 v3)
- **Approach**: wire the singleton word on walk_slots.
- **Disproof**: SIGSEGV pc=0 at PromoteTypes' default_descr blr @e7b3c — `float_default_descriptor -> DescrFromType(12)` returned the CELL-BAND word, not a descr (DescrFromType's table = base+0x2f58a8+w*8+0x168 = the CELL band, cell_lo=0x2f5a10, NOT the descr band).
- **Evidence**: t5r83/REPORT.md:80.

### DNR-10 — Minted BARE empty dict at walk_slots+0x68 (R83 v7 shape)
- **Approach**: mint an empty dict and wire it into `walk_slots+0x68` without the full R84 face stack.
- **Disproof**: SEGV pc=garbage (0x8bf5...) in `_get_cast_safety_from_castingimpl` blr `[impl+0x38]` (lr=+0x44) — the AddLegacyWrapping product leaves +0x38 unwired. DO NOT RELAND without first wiring the wrap product's +0x38. REVERTED.
- **Evidence**: t5r83/REPORT.md:104,152-156; carried t5r86/REPORT.md:90-91; t5r87/REPORT.md:147-148 ("walk_slots+0x68 STAYS UNWIRED").
- **DISTINCTION (do not confuse)**: the R84 `APX_CE_R84_CASTDICT` face (layout-true dict + GetItemRef routing + ERRMASK) is the LANDED, A/B-proven form (t5r84/REPORT.md:78-91,117) — the hazard is the bare R83-v7 shape, not the landed face.

### DNR-11 — The twin cancast bytes (`+0x1a := '|'`, `+0x38 := 0`) (R84 v12)
- **Approach**: add cancast-shaped bytes to the twin.
- **Disproof**: import completes past numeric_cast but dies at `_sanity_check :821` — `TypeError: Cannot interpret '<foreign>' as a data type` inside `empty(shape, dtype=float32)`: the bytes break the descr conversion the ones()->empty() band reads.
- **Evidence**: t5r84/REPORT.md:68-72,116 (v12 row: DO-NOT-RELAND). Resolution: v13 retracted the bytes (twin keeps the R83 landed shape VERBATIM) and the R83 cast TypeError cleared.

### DNR-12 — Shell `+0x3b0 := 0x21` wire (R84 v9)
- **Approach**: wire the shell's type_num to 0x21 so GetCastingImpl's legacy-legacy check fires.
- **Disproof**: import dies EARLIER inside `from . import _multiarray_umath`: `TypeError: Must provide unaligned strided inner loop when using NPY_METH_SUPPORTS_UNALIGNED flag (in method: numeric_cast)` — deterministic 4/4. Mechanism: shell word 0x21 > 0x17 makes ALL FOUR GetStridedNumericCastFn calls decline NULL → slot5/6/7/8 of the flags-4 numeric_cast spec are NULL → the FromSpec validation @d7920 fires DURING PyInit. The wire also served nothing: GetCastingImpl's -1 polarity never reached the type_num band.
- **Evidence**: t5r84/REPORT.md:57-67,115 (v9 row: DO-NOT-RELAND the shell wire).

### DNR-13 — Pre-exec mint + pointer replace of the broken block
- **Approach**: R90 shape 1 — replace numpy's pointer word BEFORE exec.
- **Disproof**: HARMFUL — replaced numpy's PRE-WRAP word; the failure MOVED EARLIER (the numeric_cast TypeError fired on the FIRST multiarray import).
- **Evidence**: t5r90/REPORT.md:72 (shape table, DO-NOT-RELAND); carried t5r90/REPORT.md:85-86 and t5r91/REPORT.md:15 ("pre-exec pointer-replace (harmful)").

### DNR-14 — A CONSTANT tnum seed anywhere
- **Approach**: seed `[meta+0x3b0]` with a fixed constant.
- **Disproof**: Class-X divergence by construction; the per-family value must come from `descr+0x1c` (the same source the wrap's legacy branch reads). R89's live face using descr+0x1c correctly seeded 0 (words already in-range).
- **Evidence**: t5r90/REPORT.md:85-87 ("a constant tnum seed anywhere (the per-family value must come from descr+0x1c)"); carried t5r91/REPORT.md:16 ("constant tnum seed (Class-X)"); supporting inert-by-proof face t5r89/REPORT.md:124-131.

### DNR-15 — Wiring `[meta+0x3a8]` (the f-table) to a dt_slots-shaped singleton
- **Approach**: the R86-priced lever — make `[singleton+0x28]` a fn pointer for InitializeCasts' f-table load.
- **Disproof**: the R87 live census proved `[meta+0x3a8]` = the descr static itself and `[descr+0x28]` = the ELSIZE word on BOTH our image and the oracle; the inequality path @0xe9914 is the NORMAL path. Wiring a fn pointer there would present a shape the oracle NEVER presents to this instruction — i.e. the R86-priced fix would have been another do-not-reland. Corollary: never wire `[meta+0x3a8]` when the chain already reads plausible — the half-applied wrap's own stores are numpy's. The R87 face (APX_CE_R87_FTABLE) stays default-OFF with 0 live wires.
- **Evidence**: t5r87/REPORT.md:99-140 (census + corollary),143-150 (risk log).

### DNR-16 — proto+0x430 source repair (R66-style wrap-copy source repair for +0x3b0)
- **Approach**: repair the wrap memcpy's source word at `proto+0x80+0x3b0 = proto+0x430` so the copy lands a good value.
- **Disproof**: `proto+0x430` reads 0x0 in-file/pre-exec — the pointer-class value in `[meta+0x3b0]` is WRITTEN BY NUMPY after the memcpy, so a source repair cannot reach it (R88 v14/v15, census-verified).
- **Evidence**: t5r88/REPORT.md:194-199 (v14/v15); t5r89/REPORT.md:73-75; carried t5r91/REPORT.md:16 ("proto+0x430 source repair").

### DNR-17 — `[meta+0x68]` dict lazy-mint (R88 v5-v8 arm)
- **Approach**: mint the dedupe/casting dict keyed directly on `[meta+0x68]`.
- **Disproof**: never fired — the dict word numpy actually reads is `[meta+0x3c8]->+0x68` (disasm: `x9 = method->dtypes[0] = THE META; ldr [x9,#0x3c8]; ldr [x8,#0x68]`), and that chain lands on walk_slots whose +0x68 is the R84 CASTDICT dict — dict_of succeeds on every mid-exec dict op. The dict state was NEVER the wall.
- **Evidence**: t5r88/REPORT.md:184-189 (v5-v8); carried t5r91/REPORT.md:16 ("[meta+0x68] dict lazy-mint").

### DNR-18 — The ORIGINAL R72 %s render face shape
- **Approach**: PyErr_Format %s shim that renders into a fixed 1024-byte stack buffer with `n += (size_t)snprintf(...)` accumulation and `buf[n] = 0`, no width/precision handling.
- **Disproof**: REVERTED from main (6bfd315c) after a 10-run A/B proved the face INTRODUCED the intermittent default-posture SIGBUS (pre-face 0/10, post-face 3/10, clamp-hotfixed 3/10). Defect class: (1) on truncation n overshoots and `buf[n]=0` writes up to ~1KB past the stack frame; (2) `%.200s` sites fall into the unknown-convention arm, consume NO va_arg, shifting every subsequent arg. Do NOT re-land this shape — the R73 CPython-exact two-pass redesign (measure pass, heap buffer sized exactly, width/precision parity) IS the landed form (400e9bf7).
- **Evidence**: .scratch/landed-r72-revert.md:1-40; t5r73/REPORT.md:12-22 (defect class),97 (the reverted face and its clamp were red herrings for the errtb stop); re-land criteria in gh #645 (>=20 clean default-posture probes).

### DNR-19 — Broad to_value-level `!is_minted` early-return face
- **Approach**: make to_value early-return on minted blocks, globally.
- **Disproof**: TRIED AND REVERTED in R72 — it returned Str tokens where numpy PyInit's `set_typeinfo` dict stores depend on the None/garbage-payload path → startup crash at `PyDict_SetItemString <- set_typeinfo` (0x00050000c0000000 = the immortal refcnt constant deref'd). The fix belongs in the shim, not in to_value.
- **Evidence**: t5r72/REPORT.md:124-128.

### DNR-20 — Registry/word-pattern "may I walk this handle" gates in the error band
- **Approach**: gate foreign-handle walks by registry membership or word patterns.
- **Disproof**: ANY such gate admits the minted token whose payload is not what the walker assumes — the R72 clamp failed for the same shape reason (clamping the render, not the walk). The only stable error-band posture: the TEXT comes from probes (pystr payload / tp_name), NEVER from to_value's payload clone.
- **Evidence**: t5r73/REPORT.md:160-165 ("WHY THE OLD CLASSIFICATION COULD NOT WORK").

---

## Section 2 — INSUFFICIENT / INERT (harmless, but do not re-price as the lever)

### INS-01 — Mid-exec pointer replace (stat) + cell alias of the broken block
- **Verdict**: INSUFFICIENT — the stat repair fired (1 pointer), the wall persisted; the cell never presented broken at the seam (its break happens later, in the wrap→GSCF gap).
- **Evidence**: t5r90/REPORT.md:73.

### INS-02 — Tail seed of the broken block (`+0x3b0 0x15→0xe`, `+0x3c0→9`, st==0 gate)
- **Verdict**: INSUFFICIENT — the seed fired and read back verified, but the census at the FAIL still reads tnum=0x15: numpy's own registration band RE-WRITES the word after the last our-export seam and before the failing GSCF call. The write-then-read gap has NO our-export crossing.
- **Evidence**: t5r90/REPORT.md:74,76-81 (final verdict: fix the WRITER, not the word — R91's watchpoint round).

### INS-03 — type_num-based fixes for the numeric_cast wall
- **Verdict**: PROVEN INERT 3 ways — the wall is byte-identical with our type_num words in-range or not (v1/v2/v3 vs v4 A/B). InitializeCasts never reads OUR metas — its legs are numpy's own static descrs' metas. Do not re-price a type_num lever for this wall.
- **Evidence**: t5r86/REPORT.md:60-73 (A/B table),88-95 (risk log); carried t5r87/REPORT.md:145.

### INS-04 — Walk-shell `+0x3b0` wire (R85, APX_CE_R85_SHELLTYNUM)
- **Verdict**: kept (harmless) but its consumer is UNKNOWN — proven NOT InitializeCasts. Do not attribute any InitializeCasts behavior to it.
- **Evidence**: t5r86/REPORT.md:91-92; t5r87/REPORT.md:146.

### INS-05 — The CASTDICT dict wire ALONE as the numeric_cast fix
- **Verdict**: the dict wire alone does NOT clear the wall — the dict state was A real input (the -1/None decline class is gone) but FromSpec_int still declines. The dict was never THE wall. (Related disproved corollary: "the R84 mint is not the consumer" of the +0x3b0 route — t5r88/REPORT.md:96-98.)
- **Evidence**: t5r88/REPORT.md:113-128.

### INS-06 — dt_slots seed via numpy_walk_shells (R88 v2)
- **Verdict**: 0 metas seeded — pre-exec every `descr->ob_type` IS the shared walk shell whose `+0x3c8` already == walk_slots (cur == walk_slots → never-clobber skip). Inert by construction in the pre-exec posture.
- **Evidence**: t5r88/REPORT.md:178-180.

### INS-07 — The three R90 fix shapes in general (pre-exec / mid-exec / tail-seed) for the 0x15 re-write
- **Verdict**: all A/B'd INSUFFICIENT live — the wall's writer is numpy's OWN settled cross-wiring (the R86 census documented 0x15-on-k=15 as numpy's own settled state; the control experiment verified the TypeError persists with 0x15 wired 4/4).
- **Evidence**: t5r90/REPORT.md:66-87; carried t5r91/REPORT.md:11 ("Three fix shapes A/B'd INSUFFICIENT").

---

## Section 3 — DISPROVED hypotheses / corrected attributions (do not build on this reasoning)

### HYP-01 — R60's "descr=Py_None reaches NewFromDescr_int" attribution
- **Correction**: the descr dump read x1, which is not the walk register — the descr was the CORRECT static all along; the NULL is `[wrapped_meta+0x3c8]` (the half-applied wrap memcpy'd proto+0x3c8 = 0). The crash-report register choice, not the memory, was wrong.
- **Evidence**: t5r60/REPORT.md:247-258.

### HYP-02 — R64's "w0=0xffffffff immortal-class mint product" reading
- **Correction**: that word is the PyType_Type LAYOUT-CELL immortal refcnt encoding (u32::MAX, OFF_OB_REFCNT) and the +0x8 self word is the metatype ob_type face. NO mint product reaches a type-pointer position at this site; the registries (`origin_b=None`, `minted_b=false`) and every word match a static initializer. The real mechanism: numpy's dlopen rebinds ITS PyType_Type to our export → metaclass queries we answered 0.
- **Evidence**: t5r65/REPORT.md:20-49 (first-hand live traces leak_a..leak_g; correction at 37-42).

### HYP-03 — R71-era "result-array mint" attribution of the result-crossing SEGV
- **Correction**: crash-report ground truth — it was never the result mint; it is numpy's own `PyErr_Format('%s', char*)` error-text walk payload-borrowing the char* as a CeObject. The brief's priced fix (result-mint defining-park/data-plausibility) was built on a WRONG attribution; the correction is the deliverable.
- **Evidence**: t5r72/REPORT.md:25-54 (re-attribution),120-122 ("built on a WRONG attribution; the correction is the deliverable").

### HYP-04 — "Clamping the %s render fixes the SIGBUS"
- **Correction**: clamp-hotfixed binary still 3/10 crashes — clamping the snprintf size does not clamp the n accumulation / final store. The face itself was the author; it was reverted and redesigned (see DNR-18).
- **Evidence**: .scratch/landed-r72-revert.md:1-13; t5r73/REPORT.md:12-17.

### HYP-05 — R76 brief's pricing: "the converter must recognize the R63 writable descr copy as a descr"
- **Correction**: DISPROVED live — with APX_CE_R58_TRACE+R62+R63+R64+R65 on, NO `IsSubtype(ob_type, PyArrayDescr_TypeFull)` query fires at the dot crossing. The REAL wall (numpy 2.4.3 convert_datatype.c:1900-1918): `!NPY_DT_is_legacy(NPY_DTYPE(dtype))` — flags@meta+0x3c0, half-applied wrap leaves meta flags 0.
- **Evidence**: t5r76/REPORT.md:16-42.

### HYP-06 — R85 pricing: "our 0x21 word is the out-of-range WSR-8 input"
- **Correction**: DISPROVED as the wall's mechanism — the wall is byte-identical with our words in-range or not (v1-v4 A/B); InitializeCasts never reads our metas.
- **Evidence**: t5r86/REPORT.md:60-73.

### HYP-07 — R86 re-attribution: "the NULL comes from the csel fallback reached on GARBAGE f-table words"
- **Correction**: DISPROVED by the R87 live census — our f-table words carry the same elsize class as the oracle's (`[meta+0x3a8]`=descr self-singleton, `[descr+0x28]`=elsize on BOTH images); the inequality path @0xe9914 is the NORMAL per-pair casting-impl table path. The next lever is the 0x28b1f0 family-table walk inputs, NOT the +0x3a8/+0x28 words.
- **Evidence**: t5r87/REPORT.md:99-132.

### HYP-08 — R88's "+0x3b0 pointer-class garbage / unknown garbage writer" premise
- **Correction**: A CENSUS INDEX BUG, proven live in R89 — `foreign_block_word_dump(meta+0x3a8, 5)` mislabeled md[2] (=+0x3b8 scalar_type) as "tnum" and read md[5] OUT OF RANGE as "c8" pinned 0. Corrected labels: real `[meta+0x3b0]` words read IN-RANGE per-family (0x0..0x14) at the exec-fail seam; +0x3c8 carries REAL dt_slots pointers; there IS no pointer-class garbage author. The R88 "writer" was the census bug. (Rule: validate a diagnostic dump's index math against the live image before its verdict becomes the next round's premise.)
- **Evidence**: t5r89/REPORT.md:93-131 (A/B proof + census fix),55-70 (corrected census chain); consequence t5r89/REPORT.md:113-123 (writer named by elimination: numpy's own legacy-branch stores).

### HYP-09 — "Extend the R52 skip" (R74 brief) — the R52 registration half
- **Correction**: `note_junk_tp_dict_block` has ZERO callers — the R52 consumer arm can never fire; the registration half never existed. (Also relevant: the R75 side finding that this is DEAD CODE in landed main.)
- **Evidence**: t5r75/REPORT.md:32.

### HYP-10 — "The R84 CASTDICT mint is the consumer of the +0x3b0 route"
- **Correction**: the R84 walk_slots+0x68 mint wired a word numpy NEVER reads on the numeric_cast route (dedupe-dict word unwired 24/24 at both census seams; the real chain is [meta+0x3c8]->+0x68).
- **Evidence**: t5r88/REPORT.md:96-98.

### HYP-11 — Stale r88 census rows in general
- **Correction**: every R88 census row (tnum figures, "+0x3c8 = 0") is superseded by the R89 index correction — quote r89, never r88's original census labels.
- **Evidence**: t5r89/REPORT.md:60-70 (labels corrected in place),93-104.

---

## Section 4 — Dead / retracted code shapes (state-of-record)

### DEAD-01 — `note_junk_tp_dict_block` (R52) is dead code on landed main
- Zero callers; the consumer arm can never fire. Candidate for removal, but NOT while shared-tree commits are in flight without an owner ask.
- **Evidence**: t5r75/REPORT.md:32.

### DEAD-02 — R82 WIP levers 1-2 retracted (dtf byte writes; static+0x3c8 rewire)
- NOT in the landed commit f75b6a9d — only the A/B-verdict comment block remains. Do not resurrect them from the report tables.
- **Evidence**: t5r82/REPORT.md:64-66; hazards at 59-60 (see DNR-05/06).

### DEAD-03 — R81 `APX_CE_R81_METAWIRE` patch reverted from the branch
- The warm face (`warm_all_family_descr_copies` hook) produced NO trace output under the FULL posture — the call site was not reached in that posture; the patch was REVERTED (the branch carries only the A/B-proven fix set). The priced fix needed the right seam for the dot-result meta.
- **Evidence**: t5r81/REPORT.md:170-184.

### DEAD-04 — R90 transient census arms must be stripped at merge
- `r90_census_face.rs` is TRANSIENT; `r90_cfloat_face.rs` may stay gated default-OFF as the R91 diagnostic, or be stripped with it. Merge lane owns the landing.
- **Evidence**: t5r90/REPORT.md:120-122.

### DEAD-05 — R83 twin byte shapes v1/v2/v3 + the R84 v9 shell wire + v12 cancast bytes
- All retracted live during A/B (see DNR-07/08/09/11/12); the twin keeps the R83 landed shape VERBATIM (v13 resolution).
- **Evidence**: t5r83/REPORT.md:78-80; t5r84/REPORT.md:57-74,113-117.

---

## Dedupe record

Entries duplicated across reports and consolidated here:
- walk_slots+0x68 mint hazard: r83:104 + r86:90 + r87:147 → DNR-10.
- pre-exec pointer-replace: r90:72 + r90:85 + r91:15 → DNR-13.
- constant tnum seed: r90:86 + r91:16 → DNR-14.
- f-table wire: r87:134-140 + r91:16 → DNR-15.
- proto+0x430: r88:194 + r89:74 + r91:16 → DNR-16.
- [meta+0x68] lazy-mint: r88:184 + r91:16 → DNR-17.
- dtf byte-patching: r82:59 + r83 lesson + r91:17 → DNR-05.
- type_num inertness: r86:93 + r87:145 → INS-03.
- R58 A/B list: r58:61-75 + r59:80-96 → DNR-01..04.
- R91:3-17's carried list is fully decomposed into DNR-13/14/15/16/17 + DNR-05 — no orphan entries.

## Coverage statement

- Rounds with explicit do-not-reland content: r58, r59, r72, r73, r75, r76, r80, r81, r82, r83, r84, r86, r87, r88, r89, r90, r91 (17 of 38 reports).
- Rounds r50/r53/r55/r56/r57/r60/r62-r71/r78/r79/r85 contributed disproved-hypothesis or reverted-shape material only (Sections 3-4); no unlanded harmful face was found in them beyond the entries above.
- Rounds r51/r52/r61 have no REPORT.md (r61's content is appended inside t5r60/REPORT.md — its two hardening faces are landed, no DNR content).
