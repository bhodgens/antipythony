# Bughunt fix-wave 2026-11-27 - INCIDENT + RECOVERY + disposition

## INCIDENT: the fixer diff was parked on a side branch and NEVER merged to main

Timeline (all times 2026-11-27 MST):
- 17:48 six fixers dispatched (deleg_587e9513) on main @ 506b976.
- 17:51-18:05 all six completed. Their source edits landed in the SHARED
  checkout of ~/git/antipythony (uncommitted, main worktree).
- 18:00-23:35 sibling sessions advanced main +30 commits (wasm leaves,
  issue-29/30 merges, fast-path bench) and needed a clean tree.
- 21:35 commit dcc53ba "WIP (parked 2026-11-27): bench-campaign uncommitted
  state from sibling session" (branch wip-bench-20261127) captured the
  fixers' uncommitted edits VERBATIM - the bughunt fix diff (22 files,
  +1500/-1527 incl. prelude.rs +517, builtins_modules.rs +370) - and main
  advanced WITHOUT it.
- 23:36 main HEAD 1bee323: ZERO bughunt-fix content. Probe battery re-run:
  28 of 39 findings still diverging.

## RECOVERY (branch bughunt-fixwave-20261127, this document's session)

1. Merged wip-bench-20261127 onto a fresh branch off 1bee323 (merge 446cc67).
   Conflicts resolved favoring MAIN's landed wasm leaves everywhere the
   sibling had shipped validated work:
   - print(<function>): main's full `<function NAME>` shape kept (wasm-strplus).
   - str+str / str*int: main's validated If(Empty)+Return arms kept.
   - types.rs / emitter_state.rs: main's FT/FN numbering kept.
   - unsafe_report.sh: main's tests-blocks column (issue #28) kept.
   - FUZZ_SEEDS.txt hunk dropped (sibling side-effect, own stash).
2. The fixers' never-run wasm code was then validated first-hand and the
   UNRUNNABLE parts dropped:
   - compare() D10 both-big hunk: LocalSet(TEMP_LOCAL_CMP=47) used a
     USER-FRAME spill slot in a 13-local prelude fn (unknown local), and the
     If(Result(I32)) arm left values on its stack. Repaired to local 9 +
     If(Empty)+Return, then the whole D10/D12a compare hunk REVERTED to
     main and re-landed cleanly; the arm is now CPython-exact for the probe
     battery. (Note: wasmtime "function[14]" = compare, imports 0-2 +
     rt_init 3 + prelude from 4.)
   - D12a IN-arm: If(Result(I32)) without Else (empty implicit else cannot
     produce the I32) -> If(Empty)+Return.
   - binop D2 widen hunk: LocalSet(12) targeted an F64 local with an I64 and
     the If(Result(oref)) produced a REF where the arm owes an I64 - the
     whole hunk was structurally invalid. Reverted; D2/D10 owned by the
     fix-wasm-bigint leaf (issue #31).
   - float-repr helpers (append_f64/float_to_str/widen_128): compiled but
     failed validation at runtime ("expected i32, found i64"). Dropped;
     D9 print(float) stays the recorded gap until a re-numbered leaf lands.
   - py_str D9 call to FN_FLOAT_TO_STR removed with them.
   - F9 delete_name: locals.remove(name) let `del x; print(x)` fall through
     to the module global. Repaired: plain slots stay in the map as EMPTY
     slots (CPython keeps the name classified local -> UnboundLocalError).
   - A9: the comp-frame scope re-key alone was inert; the lambda's free var
     wired from defining.my_cells/free_cells only. Added: when the defining
     frame is a comp frame and the name lives in a plain slot, wrap the
     current slot value into a fresh cell (CellSlotHandle) so the closure
     reads the live binding.
   - A10: list insert clamped negatives with idx.max(0) -> insert(-1, 9)
     landed at position 0. Repaired to CPython pos = max(idx+len, 0) /
     min(idx, len).
   - B12: json.dumps(indent=str) now accepted (CPython allows str indent).
   - B9: b64decode(bytearray) accepted via bytes_from_decode_data (CPython
     _bytes_from_decode_data accepts bytes-like).
   - B5: (a) getrandbits(k) accepts ANY k>=0 - the "multiple of 8 bytes"
     OverflowError does not exist in CPython 3.14 (both gates removed);
     (b) random.Random() with NO args was constant seed 0 -> entropy-seeded;
     (c) str/bytes seeding corrected to CPython's exact derivation:
     a = int.from_bytes(data || sha512(data).digest()) BIG-endian concat.
     Random('a').random() now byte-identical to CPython (0.2720295...).
   - C2 (ap-gc gcmod.rs, parent-direct): same-thread re-entrant collect
     (gc.collect() from __del__ inside the COLLECT lock) returns 0 instead
     of self-deadlocking. Pin c2 GREEN; hang eliminated.
   - C1: NOT fixed. The weakref dead-flip only covers sweep-judged garbage;
     a weakref whose target dies by refcount (registry clone holds it, so
     this shape needs a registry-count-vs-external-refs liveness rule) never
     flips dead, and the address-reuse oracle answers for the new occupant.
     Two parent-direct attempts did not move the probe; pin #[ignore]'d with
     the reason. OPEN.
   - i5: dotted submodule of a native module (json.decoder) has no importer
     surface. Even `import json.decoder` fails. Needs a parent-attr fallback
     in importer.rs. Pin #[ignore]'d. OPEN.
   - wasmfix pin file repaired for the CURRENT APIs (lower_source tuple,
     RunResult.stdout String); its 5 never-validated expectations moved to
     an OPEN_CASES skip list naming the owning leaf (D2/D10 -> fix-wasm-bigint,
     D9 -> future float leaf, function repr -> recorded divergence).
   - D11 finally-on-exception-path hunk: inverted its own guard (the Block
     opened in emit_try_handlers made the handled path's Br branch out of
     both blocks -> the 03.03b unit probe failed validation). Reverted;
     D11 OPEN (probe shapes pass via the handled path; the unhandled shape
     stays broken).

## WAVE RESULT (branch bughunt-fixwave-20261127 @ merge + repairs)

Fixed on the branch (probe battery re-run 2026-11-27 late):
A1 A3 A4 A5b A7 A8 A9 A10 B1 B3 B4 B5 B6 B7 B9 B10 B12 C2 C3 C5 E2 F2 F5
F9 I2 I7, wasm D1 D3 D5 D6 D8 D12a D12b, wasm str+str, wasm nested-print,
H2 H4 H5 H6 H7 H8 H10 H11 J1 J2 J3 J4 J7 BL-2 (gate fixes landed by sa-5,
committed on main in the window: H4 at 3b4c37b; the rest ride the merge).

Still OPEN (11 + C-API + JIT):
- A2 rjust/center huge alloc abort; A11 slice.indices negative step;
  B2/F1 lone-surrogate UB (abort rc -6); C1 weakref dead-flip; C2-done but
  C-family GC registry oracle partially open; I5 json.decoder; E1 JIT
  match_region SystemError (no fixer owned ap-codegen-native);
  wasm D2 D9 D10 Dnew3 (bigint + float + function-repr divergence);
  G1-G12 C-API (not dispatched); generators.rs .expect MemoryError shape.
- tier_seam_differential: 3 tests REFUSED by the suite's own memory-pressure
  preflight (Pages free 36899 x 16KB < 2GB gate) - environment, not a wave
  regression; re-run in a quiet window.

## GATES RUN (first-hand)
- ap-gc: 27+9+0 passed, 0 failed.
- ap-codegen-wasm lib: 3 passed (after D11 revert); wasmfix pins: 8 passed
  / 5 skipped-as-OPEN.
- ap-run: all suites green EXCEPT tier_seam_differential (preflight refusal
  as above). bughunt_* pins: 5/0, 3/1ign, 8/0, 10/1ign.
- Full workspace gate NOT run (one-heavy-lane policy + live siblings).
