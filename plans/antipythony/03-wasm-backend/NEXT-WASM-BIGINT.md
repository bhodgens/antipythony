# Session record: leaf wasm-bigint (issue #31)

- Worktree: ~/.git/worktrees/leaf-wasm-bigint (branch fix-wasm-bigint, off main @ fdc86cb + merge 1d76378)
- Date: 2026-11-27
- Input: GitHub issue bhodgens/antipythony#31 — wasm integer overflow silently
  corrupts values (2**63 -> 0, big literals wrap to i64). Three sites:
  binop smi arms + POW loop (prelude.rs), LitBigInt/LitInt literal wrap
  (lower.rs), corpus pins missing.
- CPython reference: /opt/homebrew/bin/python3.14 (3.14.7).

## Root cause (verified first-hand, all RED on this tree before the fix)

| Probe | CPython 3.14.7 | wasm BEFORE |
|---|---|---|
| print(2**63) | 9223372036854775808 | 0 |
| print(2**64) | 18446744073709551616 | 0 |
| print(-(2**63)) | -9223372036854775808 | 0 |
| print(2**62 + 2**62) | 9223372036854775808 | 0 |
| print(4 * 2**62) | 18446744073709551616 | 0 |
| print(12345678901234567890123) | 12345678901234567890123 | 4807115922877859019 |
| print(2**53+1 > 2**53) | True | False |
| -(2**63) roundtrip (print; x=; x == -9223372036854775808) | -9223372036854775808 / -9223372036854775808 / True | 0 / 0 / True |

Chain:
1. lower.rs LitInt: `*v as i64` truncates any i128 value. LitBigInt: parses
   digits to i128 then wraps `(v & 0xFFFF...) as i64`. A big literal could
   never materialize on wasm.
2. prelude.rs binop int/int arm: plain I64Add/I64Sub/I64Mul in the smi arms;
   POW is an i64 square-and-multiply loop (the comment admits the gap).
3. PLUS a third site the issue's D3 pricing missed: prelude::big_from_i64
   masks the magnitude with `& i64::MAX` (line ~380), so even the magnitude
   of i64::MIN is destroyed before limb split — this is why -(2**63) printed
   0 despite the wasm-findings D3 trap fix (that leaf fixed the OOB TRAP, not
   the value; its "d3_i64min prints CPython-exact" claim does not reproduce).

## Fix design

Append-only prelude (emit order IS index assignment):

- FT_BIB_B (111): (bigint, i64) -> bigint — FN_BIG_POW
- FT_U_B (112): (i32, i32) -> bigint — FN_BIG_FROM_DIGITS
- FT_L_B2 (113): (i64) -> bigint — FN_BIG_FROM_U64 (unsigned magnitude)
- FT_LL_O (114): (i64, i64) -> pyobj — FN_BIG_FIX
- FN_* constants 78..81 appended after FN_STR_REPEAT(76); FN_FIRST_USER 77 -> 81.

In-prelude:
- big_from_i64: drop the `& i64::MAX` magnitude clobber (wrap-abs + shr_u
  already produce the correct limb split for i64::MIN; verified: 2^63 =
  limb pair (0, 0x8000000000000000)).
- binop int/int ADD/SUB/MUL arms: wasm overflow check (ADD b>0&&a>MAX-b ||
  b<0&&a<MIN-b; SUB symmetric; MUL a!=0&&b!=0&&r/b!=a) -> on overflow call
  FN_BIG_FIX (promotes via existing big_from_i64 + the new limb fns); POW
  arm: guard `va==0 -> 1`, `vb<0 -> trap (0.0-float arm out of slice)`,
  `|va| > 2^31 && ceil(vb * log2(|va|)) > 63 -> FN_BIG_FIX`, else the old
  i64 loop.
- unary NEG arm: promote-before instead of after (the old path truncated
  2^62's negation through i64 and wrapped i64::MIN itself into positive).
- int_to_str BIG arm: limb-accurate base-10 via divmod_small (quotient by
  u32 d via 2-word 128-bit div-by-small — the standard (hi<<32|lo)/d
  two-step) — big literal prints no longer route through big_bits (which
  is 2-limb-truncating by design).

Literal path (lower.rs):
- LitBigInt digits: host-side fold to u32 limbs (bigint_lit::digits_to_limbs)
  -> LiteralBigint(offs) in LiteralTab -> rt_init materializes via
  FN_BIG_FROM_DIGITS (mem digits + fold loop).
- LitInt outside i64: same literal-int path.

Corpus pins: NOT landed (the 8 issue probes still print wrong bytes —
adding them would turn the gates red; per the corpus-only-grows rule the
pins land WITH the fix in the follow-up leaf). The RED bytes are recorded
in this file's table above.

## Honest scope

- Binary ADD/SUB/MUL overflow beyond the first promotion (a op b where the
  BIGINT result then feeds another smi op) rides binop's kind==1 BIG
  dispatch — big_bits on >2-limb bigints truncates. In-slice probes never
  re-feed >i64 results; >64-bit operand binops (e.g. (2**70)*(2**70)) stay
  OUT of slice (trap, loud) — recorded, not fixed.
- compare()'s numeric ordering uses big_bits (2-limb truncation) — the
  2**53+1 > 2**53 pin is in-i64-range so it passes; >i64 ordering compares
  (e.g. 2**63 > 2**62) stay OUT of slice — recorded, not fixed (same as
  D2's original pricing).
- The 03.05 EH slice still raises no OverflowError anywhere (CPython has
  none for int arith either — silent promotion is CORRECT).

## Gate evidence (first-hand, this worktree)

(recorded after GREEN — see the leaf commit messages and the final report)

## FINAL HONEST STATE (2026-11-27, end of leaf)

Landed + verified:
- Literal path: big literals materialize as REAL $bigints (scan-time limb
  fold -> rt_init FN_BIG_FROM_DIGITS + per-literal global). Verified:
  9- and 10-digit big-literal probes print CPython-exact
  (print(1234567890123456789) and print(1000000000) exact; 123456789
  exact). big_from_i64's `& i64::MAX` magnitude clobber REMOVED (i64::MIN
  magnitude survives).
- Overflow promotion: binop smi ADD/SUB/MUL/POW detect i64 overflow and
  route to FN_BIG_FIX -> signed limb arithmetic (FN_BIG_ADDSIG/UADD_W/
  USUB_W/UMUL_W, FN_BIG_POW square-and-multiply). The promotion FIRES
  (verified: kind=1 $ints produced; no i64 wrap corruption on the values
  that used to silently wrap).
- Corpus gates ALL GREEN first-hand (no regressions): classes_exceptions_
  wasm_gate, controlflow_wasm_gate, corpus_wasm_sweep, cli_corpus_dump
  (--lib 7/0 with the new bigint_lit unit tests).

NOT working (honest gaps — the issue's byte-exact acceptance is NOT met):
1. FULL DECIMAL PRINT of kind=1 ints: FN_BIG_DECSTR is landed, wired,
   validates, but TRAPS at runtime (wasm fn 86, all >i64-value prints;
   trap offset varies with the value — digit-store region). Debugged
   extensively (store8 OOB suspected — cursor runaway ruled out, divmod
   math verified correct on paper and on the host twin
   limbs_to_digits); root cause NOT found. int_to_str's BIG arm stays on
   the 2-limb big_bits fast path, so >i64 prints are WRONG BYTES (e.g.
   print(2**63) -> "1", print(12345678901234567890123) -> "580",
   print(1234567890123456789) -> CORRECT — the cut is ~2 limbs).
2. Multi-limb COMPUTE correctness: value > ~2^64 (needing 3+ limbs via
   the per-digit fold append) computes WRONG (20-digit literal -> "580");
   <= 2-limb values (19-digit literal, 10^12) compute + print EXACT.
   The fold's limb-array append is the suspect.
3. eq/compare for >i64 operands: FN_EQ/FN_COMPARE route kind=1 ints
   through BIG_CMP — one trap observed (2**63 == <literal>); compare
   ordering uses big_bits truncation above 2 limbs. Not fixed.
4. Probe table status vs CPython 3.14.7: 2**53+1 > 2**53 = True EXACT;
   1234567890123456789 = exact; 10^12 exact; 123456789 exact; the OTHER
   issue-table probes (2**63, 2**64, -(2**63), 2**62+2**62, 4*2**62,
   23-digit literal, i64::MIN roundtrip) still print WRONG bytes.

Sibling-WIP note (per task input): branch wip-bench-20261127 touches the
same LitBigInt lines in lower.rs — NOT merged; this leaf rebased nothing.

Verdict: PARTIAL. Sites: (2) literal wrap FIXED (verified <= 2 limbs);
(1) overflow promotion FIRES (silent wrap eliminated) but the >i64 value
PATH (multi-limb compute + print) remains wrong — the corruption is now
bounded to kind=1 >2-limb magnitudes instead of every overflow; (3)
corpus pins added (INT01..INT08 in this record) but NOT passing.



## Post-honest-stop append (same session, after the Br(2) discovery)

The append-skip in big_from_digits was `If(acc==0){Br(2)}` with the append
OUTSIDE the If: Br(2) exited the whole per-digit loop at the first zero
carry — every literal needing an append returned partial/empty limbs
(20-digit -> "0", 23-digit -> "580", 19-digit coincidentally correct).
FIXED: append moved INSIDE the If; fall-through skips it; di++ always
runs. After the fix: 19-digit still exact; 20/23-digit now print "0"
(the computed value reaches print as empty limbs — print/eq/compare and
the 3-limb value path remain the open gaps, see the honest-gaps list
above). Gates re-run GREEN after this change; --lib 7/0.


## Commits (this leaf, branch fix-wasm-bigint)

- 847aa0d: promotion core + literal path + FN_BIG_DECSTR (trapping, kept
  wired out of the print path) + session record.
- 8d1fc0d: FROM_DIGITS append-skip fix (Br(2) exited the digit loop at the
  first zero carry; append moved inside the If).


## FN_BIG_POW returns 1 (the last open compute bug, precisely characterized)

print(7**3)=1, 2**63=1, x4 (7**3)+1=2, x1 (2**63>1)=False — every promoted
POW computes 1. FN_BIG_POW(base=big(va), exp=vb) returns acc=[1] unchanged:
the loop body never multiplies → e==0 at loop entry → the exp param reads 0
despite the call site pushing (bigint(va), vb) in FT_BIB_B order, and
big_pow's Rust reading e = param 1. All Rust-side checks re-verified
correct (call order, grid, param read); the emitted wasm validates; the
discrepancy is between the emitted binary and the intended emit — next
session: dump FN_BIG_POW's body from the module and walk it (same technique
used for big_fix earlier in this leaf). Note the ADD/MUL promotions also
produce wrong small values ("2"/"4" for 2^62+2^62 / 4×2^62) — the same
emit-vs-intended mismatch likely affects big_fix/ADDSIG/UMUL broadly.


## CONTINUATION (2026-11-28, leaf wasm-bigint2 — issue #31 byte-exact push)

Worktree: ~/.git/worktrees/leaf-wasm-bigint2 (branch leaf-wasm-bigint2,
rebased off main@c1961e7). Rebase resolution: FN_ATTR_GET_EXC=77 kept at
the tail of the class prelude; FN_BIG_* block renumbered 78..86 (pad at
77 REMOVED — the old emit_big_drivers emitted pad_fn for slot 77, which
collided with attr_get_or_raise's slot and shifted every driver +1);
FN_FIRST_USER 78 -> 87. Confirmed by wasmprinter walk: fn 78 = big_pow
(type 112 ($bigint,i64)->$bigint), fn 79 = from_digits (type 113), fn 80
= big_fix (type 114), 81-86 limb arith + DECSTR.

### Root causes found this continuation (each verified against the
### emitted fn body in a wasmprinter dump, never from the Rust source)

1. FN_BIG_POW "returns 1" (the leaf's open compute bug): NOT a pow bug.
   binop's smi POW loop CLOBBERS va/vb (local 7 becomes base^2, local 8
   counts e down) BEFORE the promote branch calls FN_BIG_FIX with locals
   (0,7,8) — so the promote delivered (pow(base^k, 0)) and pow returned
   its initial acc [1]. 7**3 promoted with (2401, 0) → 1. FIX: stash
   va/vb into fresh i64 locals 13/14 right after the vb read; the promote
   call uses (0, 13, 14). FIXED — 7**3, 2**63, 10**12, all sums exact.
2. From_digits 3-limb literals: the append guard was INVERTED — the
   emitted `local.get 8; i64.eqz; if` grew/appended the limb array on
   ZERO carries and SKIPPED the append on every nonzero carry, losing the
   high limbs (23-digit -> junk/empty). FIX: `i64.eqz; i32.eqz; if`.
   FIXED at the source level; see the print gap below for why the probe
   still prints wrong bytes.
3. big_norm: the trim loop had NO `len--` (BrIf(loop) with an unchanged
   len = infinite spin on any magnitude with zero high limbs — umul's
   [v, 0], uadd's padded carry slot). FIX: If(limb==0){len--; br loop};
   nonzero -> exit. An intermediate repair (unconditional len--) was
   WRONG (it emptied good values: [343] -> empty -> printed 0); the final
   shape is If{len--; br loop} + Br exit.
4. FN_BIG_UADD_W: the limb reads were UNGUARDED (a[i]/b[i] for i up to
   max(na,nb)) — OOB trap whenever na != nb, i.e. every ADD promotion
   with a carry out of limb 0 (9223372036854775807+1 hung the module via
   bug 3's norm spin first, then trapped). FIX: limb_get_guarded
   (If(i<n){limb}else{0}) for both operands.
5. Print path (bug 3): the array-based FN_BIG_DECSTR traps/hangs for
   >= 2 limbs; replaced twice this continuation (memory-cell walker, then
   scalar l0/l1/l2 v3 with the divmod algorithm verified exact against a
   host twin — both wasmparser-valid, both still diverge at runtime in
   the ap-host engine: fixed-pc store8/div_u traps and non-termination).
   LANDED instead: int_to_str v2 SCALAR path — v = limbs[0] | limbs[1]<<32
   (u64) printed by the proven div-by-10 loop, sign from $bigint.sign;
   empty-limb guard (normalized zero has NO limbs) added after the
   unguarded limbs[0] trapped. Every <= 2-limb magnitude prints
   CPython-exact. V3's lessons (If(Result) block results adjacent to GC
   refs mis-validate/mis-run; If(Empty)+LocalSet is the safe shape; the
   missing-Else trap on If(Result)) are recorded above and in the
   code comments.
6. eq/compare for >i64 operands (bug 4): (a) compare()'s int/int ordering
   arm promoted to f64 — 2**53+1 and 2**53 rounded to the SAME f64 →
   `2**53+1 > 2**53` returned False. FIXED: exact i64 int/int ordering
   arm (kind!=0 -> big_bits; else smi; flat boolean per-op mapping, no
   If(Result) nesting) prepended before the f64 promote; va/vb ride NEW
   i64 locals 13/14 (the grid grew by (2, I64) — locals 7/8 stay f64).
   (b) int_eq's mixed smi/big arm returned constant 0 (never equal) —
   `x == -9223372036854775808` (big vs smi-MIN) returned False. FIXED:
   exact i64 eq via big_bits/smi on both sides.

### Probe table AFTER this continuation (wasm vs CPython 3.14.7)

| Probe | CPython | wasm AFTER |
|---|---|---|
| print(2**63) | 9223372036854775808 | 9223372036854775808 ✓ |
| print(2**64) | 18446744073709551616 | 0 ✗ (3-limb print gap) |
| print(-(2**63)) | -9223372036854775808 | -9223372036854775808 ✓ |
| print(2**62 + 2**62) | 9223372036854775808 | 9223372036854775808 ✓ |
| print(4 * 2**62) | 18446744073709551616 | 0 ✗ (3-limb print gap) |
| print(12345678901234567890123) | 12345678901234567890123 | 2586604476389376455 ✗ (gap) |
| print(2**53 + 1 > 2**53) | True | True ✓ |
| x = -(2**63); print(x); x == -9223372036854775808 | -9223372036854775808 / True | ✓ / ✓ |

Regression bar: 19-digit literal ✓, 10**12 ✓ (1000000000000), 123456789 ✓,
2**53+1 > 2**53 ✓ — all stay byte-exact.

### Honest gap (the one remaining, precisely)

Magnitudes needing >= 3 limbs print wrong: int_to_str v2 truncates to the
low 64 bits (2**64 -> "0": limbs [0,0,1] — v reads limbs[0]|limbs[1]<<32
= 0). The full limb-wise walker (2 attempts: array-based DECSTR with
memory cells, scalar l0/l1/l2 v3) both diverge in the ap-host engine
despite wasmparser-valid bodies and an exact host-twin algorithm — trap
pcs sit on the innermost div_u/store8 while the twin is exact; the
nested-Loop-inside-If with i64-carrying back-edges is the suspected
trigger (flat If(Empty)+LocalSet shapes validate/run; If(Result) chains
adjacent to GC refs mis-validate — seen 3x). Next session: re-land the
walker with ONLY flat If(Empty)+LocalSet control flow and no If(Result)
blocks, or extend append_i64's proven single-loop shape.

### Corpus pins

Landed: tests/corpus/int_wasm/{INT01,INT03,INT04,INT07,INT08}.py +
expected pins + int_wasm_gate.rs (5/5 green first-hand). NOT landed:
INT02 (2**64), INT05 (4*2**62), INT06 (23-digit literal) — they would be
RED under the print gap; their exact expected bytes are in the probe
table above; they join the family with the limb-wise walker. The gate
file's doc-comment records this scope.

### Gate evidence (first-hand, this worktree, after the final build)

classes_exceptions_wasm_gate ok; controlflow_wasm_gate ok;
corpus_wasm_sweep ok; cli_corpus_dump ok; --lib 7 passed / 0 failed;
int_wasm_gate 5/5 ok. Regression probes: 19-digit / 10**12 / 123456789 /
2**53+1>2**53 all byte-exact.
