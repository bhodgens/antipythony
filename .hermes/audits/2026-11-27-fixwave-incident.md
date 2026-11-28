# bughunt fix-wave 2026-11-27 - INCIDENT + RECOVERY + disposition (FINAL)

## INCIDENT: the fixer diff was parked on a side branch and NEVER merged to main

Timeline (all times 2026-11-27/28 MST):
- 17:48 six fixers dispatched (deleg_587e9513) on main @ 506b976.
- 17:51-18:05 all six completed (one later interrupted at API retry 20/22 —
  its landed A10 fix survived via the parked branch; verified by blame).
- Sibling sessions advanced main +30 commits and needed a clean tree.
- 21:35 commit dcc53ba "WIP (parked 2026-11-27)" (branch
  wip-bench-20261127) captured the fixers' uncommitted edits VERBATIM
  (22 files, +1500/-1527) — main advanced WITHOUT the fix content.
- 23:36 re-run of the probe battery at 1bee323: 28 of 39 findings still
  diverging. Zero bughunt fixes on main.

## RECOVERY

1. Branch bughunt-fixwave-20261127; merge 446cc67 recovered the parked
   diff. Conflicts resolved toward MAIN's shipped wasm leaves (print
   function repr, str+str/str*int arms, FT/FN numbering, unsafe_report
   tests column). FUZZ_SEEDS hunk dropped (sibling side-effect).
2. Every recovered hunk validated first-hand (recovery merge alone left
   wasm broken: any module failed "_start type conversion"):
   - compare() D10/D12a: repaired to If(Empty)+Return shapes with the cmp
     spill on a real prelude local (the wip used user-frame spill index 47
     in a 13-local fn — unknown-local). Battery-verified.
   - binop D2 widen hunk: invalid (i64 into F64 local, If(Result(oref))
     owed an i64) — dropped. D2/D10 owned by fix-wasm-bigint.
   - float-repr helpers + py_str D9 call: failed runtime validation —
     dropped; float print returns to main's recorded truncation gap.
   - emit_try_handlers D11 finally-copy: inverted its own guard (handled
     path Br'd out of both blocks -> 03.03b probe failed validation) —
     reverted. D11 OPEN for a re-derived lowering.
3. Parent-direct repairs (each with a pin, RED->GREEN proven):
   - A9: comp-frame scope re-key alone was inert; nested-lambda frees now
     wire from the comp frame's plain slots via fresh cells (CellSlotHandle).
   - F9: delete_name kept removing plain local slots (read fell through to
     the global); slots now stay as EMPTY — UnboundLocalError, CPython-exact.
   - A10: both routes (method + dotted) clamp to [-len, len] before the
     negative shift; `list.insert(l2, -1, 7)` byte-exact.
   - B5: getrandbits any k >= 0 (the "multiple of 8" OverflowError does not
     exist in CPython 3.14); Random() no-arg entropy-seeded (was constant 0);
     str/bytes seed = int.from_bytes(data || sha512(data).digest()) —
     big-endian concat. Random('a').random() byte-identical to CPython.
   - B9 b64decode(bytearray) accepted; B12 dumps(indent=str) accepted
     (CPython behavior — the auditor's "must TypeError" claim was wrong).
   - C2 (ap-gc gcmod.rs): same-thread re-entrant collect returns 0 instead
     of self-deadlocking on COLLECT. Hang eliminated; pin GREEN.
4. Gate fixes (sa-5): H2/H5/H6/H7/H8/H10/H11/J1/J2/J3/J4/J7/BL-2 landed;
   H4 baseline regenerated at 302d6db (impl/trait column, 42 sites; blocks
   DROP 232->231).
5. Post-merge battery (merge ec9bff8 + repair 0046213): interpreter probes
   A11 A2 C1 I5 + B2 F1 + wasm D9/D10/Dnew3 remain; everything else green:
   33 fixed on the wave.

## POST-MERGE GATES (first-hand, quiet-ish window)
- wasm lib 7/0; wasmfix pins 8 pass / 5 open-skips; int_wasm_gate 1/0.
- ap-run: gcfix_slice 5/0, interpfix 8/0, builtinsfix 10/1ign, gcfix 3/1ign,
  gc_differential 2/0. tier_seam_differential REFUSED by its own
  memory-pressure preflight (Pages free ~31.5k x 16KB < 2GB) — environment,
  not a regression; re-run when free memory > 2GB.
- ap-gc 36/0. Full workspace gate NOT run (one-heavy-lane policy).

## OPEN LEDGER (what this wave did NOT fix)
1. A11 slice.indices negative step; A2 rjust/center huge alloc abort.
2. B2/F1 lone-surrogate UB (from_utf8_unchecked) — abort rc -6 in debug;
   release = silent wrong result. Same root in both.
3. C1 weakref dead-flip: sweep only marks sweep-judged garbage; a weakref
   whose target dies by refcount never flips dead and the address-reuse
   oracle answers for the successor. Two repair attempts did not move the
   probe; needs a registry-count-vs-external-refs liveness rule in ap-gc.
4. I5 json.decoder: dotted submodule of a native module has no importer
   surface (even `import json.decoder` fails); needs parent-attr fallback
   in importer.rs.
5. E1 JIT match_region SystemError (no fixer owned ap-codegen-native).
6. wasm D9 float print (needs a validated re-numbered repr leaf), D10/D2
   int precision/overflow (fix-wasm-bigint continuation), Dnew3 function
   repr = recorded designed divergence (NEXT-WASM-STRPLUS).
7. D11 finally-on-unhandled-exception path.
8. G1-G12 C-API findings — never dispatched this wave (needs build-ext C
   probes; probe dirs on disk at ~/.git/worktrees/bughunt-verify/ce/).
9. generators.rs .expect("generator fiber stack") MemoryError shape
   (carried from 2026-10-30; source-read only).
10. tier_seam refusal re-run pending quiet window.
