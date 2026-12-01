# bughunt-opens-20261128 — campaign close-out (2026-11-29)

Plan tree: plans/bughunt-opens-20261128/. Integration tip: branch
plan/bughunt-opens-final (merge of four stacks onto main@a64e995f).

## Status: all 15 leaves landed (Dnew3 by owner ruling: option 1)

| Leaf | Finding | State | Commit |
|---|---|---|---|
| 01/01 | C1 weakref liveness after address reuse | LANDED | 099930b |
| 01/02 | I5 dotted submodule of a native module | LANDED | d115003 |
| 01/03 | A2 huge str/bytes pad raises MemoryError | LANDED | c8425cf |
| 01/04 | A11 slice.indices default stop for negative step | LANDED | c8425cf |
| 02/01 | B2/F1 surrogate representation design | LANDED (doc) | b3ebffd |
| 02/02 | B2/F1 surrogate land, leaf A (byte carriers) | LANDED | 1c54a871 |
| 02/02 | B2/F1 surrogate land, leaf B (consumers) | LANDED | fdf6b75f |
| 03/01 | E1 JIT bare except SystemError | LANDED | 2a77d53 |
| 04/01 | D9 wasm float repr | LANDED PARTIAL | 71bd376 |
| 04/02 | D11 wasm finally on the unhandled path | LANDED | 71bd376 |
| 04/03 | D10/D2 big-int coordination | CLOSED by verification (D2 fixed; D10 and the 3-limb print gap stay with fix-wasm-bigint) | docs commit |
| 04/04 | Dnew3 wasm function repr | LANDED (owner ruling: option 1, masked pins) | 4d512483 |
| 05/01 | C-API survey G1-G12 | LANDED (survey) | — |
| 05/02 | G2, G5, G7 | LANDED | 63b72c5f |
| 05/03 | G1, G3, G9, G11 | LANDED | 17ed8ef |
| 05/04 | G4, G6, G8, G10, G12 | LANDED | 4e4e43ea |

## What the fixes change, in one line each

- C1: a weakref entry dies when the registry holds the only strong clone, and a
  taken death is latched on the token, so a recycled address cannot resurrect it.
- I5: `import json.decoder` resolves native package children as parent-module
  attributes; `__import__` returns the top package unless fromlist is non-empty.
- A2: str/bytes pad widths are bounded before allocation and raise MemoryError.
- A11: `slice.indices` is an exact `PySlice_Unpack`/`PySlice_AdjustIndices`
  translation (24-row CPython truth table pinned).
- B2/F1: lone surrogates live in a WTF-8 byte carrier, never in a Rust `str`;
  no `from_utf8_unchecked` call site remains. json, format, f-strings, print,
  str.encode, iteration, slicing and the chars()-based methods are CPython-exact.
- E1: the vestigial MatchExc region comparison is gone (the helper ABI also had
  one parameter too few, which wrote `ctx.slots[0xFFFFFFFF]`).
- D9: a float repr driver at the true prelude tail; PARTIAL because it prints a
  fixed decimal, not the shortest round-trip (issue #43).
- D11: the finalbody now runs on the normal and handled paths, which had been
  skipping it entirely (the filed report had the polarity inverted).
- Dnew3: the wasm repr now carries the class qualifier and a minted hex
  identity, from an i64 field appended last on the function object plus a
  module-global counter; pins are masked to 0xADDR and a distinctness pin
  proves two live functions do not collapse.
- C-API: vectorcall argument marshalling, contended PyMutex, shared-handle
  payloads (RwLock + atomic refcount), error-state discipline at the call and
  import-init boundaries, length validation, catchable dynamic exceptions,
  tp_new return values, uninitialised frame-row writes, and instance payload
  plus value_map retention.

## Verification actually performed on the merged tree (main@a64e995f + 4 stacks)

- `cargo test --workspace`: 27 suites, 26 ok on the first pass; the 27th
  (`ast_getattr_fence`) was a build-profile artifact — it ran the debug probe
  with the release probe's 600 s deadline and passed at 3600 s (1594 s actual).
  See issue #50.
- ap-conform values slice: 53/53.
- recheck2: 14 rows, 0 diff. recheck1: 26 rows, 1 diff (I5), and that row prints
  a module, so it measures module `__repr__` (issue #49), not the import.
- C-API: 12/12 probes green (g1/g3/g5/g6/g7/g7_init/g10 byte-identical to their
  CPython arms; g2/g4/g8/g9/g11 match their antipythony pins).
- wasm: `print(1.5)`, `print(2.0)`, `print(-3.25)` and the normal-finally shape
  byte-identical; the unhandled-finally shape matches on stdout+rc.

## Deliberate divergences recorded (not defects to re-fix)

- CPython crashes on NULL/misaligned C-API arguments; we raise SystemError
  (tests/ce-s1/ce03-conversion-probes.md).
- G2 has no CPython oracle: under the GIL CPython deadlocks on the contended
  probe shape. The pin is termination plus deterministic rows.
- D9 prints exact-expansion decimals, so non-dyadic values can differ in the
  digits (issue #43).
- Tracebacks omit CPython's source-line echo and caret, and stdout is flushed
  before stderr on the abort path; both are pre-existing renderer divergences.
- AST for a literal whose source had `\ud800` shows U+FFFD (the AST must stay
  ruff-valid); the runtime value is exact.

## Follow-ups landed after the close-out (same day)

- Issue #43 CLOSED by 4cd73e95: the fixed-decimal float arm became a Dragon4
  shortest-mode driver in exact integer arithmetic (bignum primitives appended
  as FN_BN_SET64..COPY = 89..94, FN_FIRST_USER 89 -> 95, FTs 118..123). 46-row
  table plus an 1856-value sweep byte-exact; the orchestrator's independent
  18-line table is byte-exact, including e-notation, subnormals, signed zero
  and infinity.
- Issue #48 CLOSED by f17d3b63: the remaining surrogate consumers (percent
  formatting, io.StringIO, generic str_arg, json scanner, unicodedata,
  str-subclass payloads) plus str.format_map and utf-7. A 74-shape catalog
  moved from 8 SAME / 18 DIFF / 48 PANIC to 61 SAME / 13 DIFF / 0 PANIC; the
  orchestrator's 10-line table and the values corpus (53/53) agree.
- Both merged into this line as e3b9baf5 and 7da4d1d7 and re-gated: workspace
  check clean, wasm lib 7/0, bughunt_wasmfix and corpus_wasm_sweep green, all
  six ap-run bug-fix suites green, ap-ce 18 suites ok.
- New follow-ups from that work: #59 sre is still Vec<char> (a surrogate raises
  NotImplementedError), #60 UnicodeEncodeError args shape plus ascii() astral
  escape plus str_arg in pure-text consumers, #61 wasm float(str) traps.

## Open follow-ups filed during the campaign

#43 (CLOSED 4cd73e95), #44 wasm finally with break/continue,
#45 JIT bare re-raise, #46 C1 address-only weakref residual in interp.rs,
#47 Vectorcall/VectorcallDict nargsf masking, #48 (CLOSED f17d3b63) seven surrogate consumer
families still hitting the fence, #49 module `__repr__`, #50 ast fence
debug-deadline fallback.

## Landing procedure (main was NOT advanced)

Main stays at 9bb3989d on purpose (it moved from a64e995f when the other session
committed its T5 work; that commit is merged into this landing line as
7f3d160c). The root checkout still holds 261 files staged by that session, and
that index predates this merge, so a commit from that checkout would revert the
merged files. Land with:

    git worktree add /tmp/bh-land plan/bughunt-opens-final
    cd /tmp/bh-land && CARGO_TARGET_DIR=/tmp/bh-land-target cargo test --workspace
    git -C /Users/caimlas/git/antipythony merge --ff-only plan/bughunt-opens-final

Run the merge only after the root checkout is clean (the other session commits
or parks its WIP), or merge into a clean clone/worktree and push.

## Dnew3: owner ruling and residuals

The owner ruled option 1: match CPython and mask the pins. Landed as 4d512483.
The `$function` object gained an i64 identity field appended LAST (index 7, so
no existing index moved), minted from a module-global counter at all four
`struct.new $function` sites; the qualifier comes from the existing owner
field, so the code object was not changed. New prelude driver at the true tail
(`FN_FN_REPR=88`, `FN_FIRST_USER 88->89`, `FT_FN_REPR=117`).

Pins are masked to `0xADDR` because a minted counter can never equal a CPython
pointer, and a distinctness pin asserts on RAW reprs that two live functions do
not collapse (proven RED by forcing the mint to a constant).

Residuals, filed as issue #55: nested-function qualnames
(`outer.<locals>.inner`), bound-method repr (a different object type that never
reaches this arm), and the native tier-0 repr also printing `<function m at ...>`
without the class qualifier. An enabler bug was fixed on the way:
`prelude_gen::emit_str_snapshot` clobbered the source-string local, so
`for c in "ab"` trapped on the second iteration.

## Follow-up wave (issues #43, #44, #45, #46, #47, #48, #49, #50, #53, #55, #59, #60, #61)

Thirteen follow-ups were dispatched as leaves, one per issue (two combined where
they shared a dispatch surface). All are landed on main and closed:

| issue | fix | commit |
|---|---|---|
| #43 | Dragon4 shortest-mode float repr (wasm) | 4cd73e95 |
| #44 | break/continue out of wasm try/finally run the finalbody once | da21da5b |
| #45 | JIT bare re-raise propagates; bare except matches (also carries the E1 fix and supersedes #53) | be3a9321 |
| #46 | proxy attribute path uses token-aware weakref liveness | ab52b169 |
| #47 | Vectorcall/VectorcallDict mask PY_VECTORCALL_ARGUMENTS_OFFSET | 5725adb6 |
| #48 | remaining surrogate consumers (json, format, print, encode, methods) | f17d3b63 |
| #49 | module `__repr__` (file / built-in / namespace forms) | 8c88e936 |
| #50 | fence suite scales the debug-probe deadline, setup error otherwise | 8c0aaef4 |
| #53 | closed as superseded by #45 (E1 duplicated) | — |
| #55 | native function qualname + bound-method repr | 8c88e936 |
| #59 | sre engine is code-point addressed (surrogates match) | ffc890ce |
| #60 | UnicodeError five-field args, ascii() astral escapes, text consumers | 005d9990 |
| #61 | wasm `float` builtin as a prelude driver | 714ef0fc |

Final gate on the merged tree (main c857dc01): workspace check clean; ap-run
suites 28/10/16/8/5/42/12/34; ap-ce 18 suites plus build_ext_gate 8; ap-obj 37;
wasm lib 8 plus all five wasm gates; JIT pins 10; fence fast half 6; values
corpus 53/53; 13 of 13 C-API probes (the new nargsf-offset probe byte-identical
to CPython).

Two merge defects the gate caught and this record preserves as lessons: a
"keep both sides" resolution is only safe for hunks that are not
self-terminated. Two of them (a `const` block and a test `CASES` array) broke
the build until the duplicate constant and the spliced row were repaired
(c857dc01).

Still open after this wave, all characterised with repros: #44's nested-`for`
`TEMP_LOCAL_IT` reuse, a finalbody that raises during a non-local exit running
twice, `int(str)` trapping on wasm, #69 helper-raised exceptions bypassing the
JIT dispatch, #70 mbc/CJK `.object` payloads, #71 the test-helper resolution
class, and the D10/3-limb bigint gap owned by fix-wasm-bigint.

## Wave 3 (issues #69, #70, #72, #73, #74)

| issue | fix | commit |
|---|---|---|
| #72 p1 | nested `for` takes an iterator slot per loop depth; local grid sized by a static walk | b15b6ab5 |
| #72 p2 | a raising finalbody arms a per-region flag so inline and unwind copies cannot both run | b15b6ab5 |
| #72 p3 | wasm `int` builtin as `FN_INT_PARSE=98` with an emit-order guard test | e245ed7f |
| #69 | blocks record the semantic region's dispatch (`Block::raise_dispatch`), so helper failures reach handlers | 7105bebd |
| #73 | `FN_BIG_CMP`'s inverted equal-limb branch made every equal-length pair compare equal (`-9 + 1` was 0) | a825386b |
| #74 | `return` of a call inside a protected region unwinds `PopExcInfo`/finalies instead of leaking and falling to tier-0 | 36283d75 |
| #70 | all 14 CJK codec raise sites carry the offending bytes; big5/gb18030/ISO-2022 spans and the HZ high-byte error corrected | 113bab06 |

D10 consequence: the equality row was #73's big-int compare bug, not an f64
promotion, so `d10_int_precision` is now a real assertion (bughunt_wasmfix 84 of
86; the two remaining skips are the D2 literal/mul rows). Recorded on #31.

Wave-3 lessons worth keeping: two leaves disproved their issue's stated
mechanism by measuring first, which is what kept both fixes one-liners. A merged
tree can also leave a binary built in the same minute as the merge (cargo
fingerprint granularity), so a probe that suddenly regresses right after a merge
should be re-run after `touch`ing the source — the "CJK: DIFF" in this session
was exactly that, not a code regression.

