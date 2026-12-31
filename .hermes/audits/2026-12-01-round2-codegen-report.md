# Codegen bug audit — last two weeks (native, wasm, bytecode, IR, parse)

READ-ONLY bughunt. Re-run of the scope whose first agent died on provider billing
before writing a report (see `.hermes/audits/2026-12-01-bughunt-consolidated-failed-agents.md`,
Part D "codegen agent").

- End revision (HEAD): `1ed079e011ececaebe07c5d1e928438beb1c7e98` (detached, clean).
- Base revision: `7a6d1365a9008c5d4cb027ab022a93175d7c7cc2`.
- Window start: 2026-11-17.
- Scope crates: `ap-codegen-native`, `ap-codegen-wasm`, `ap-bytecode`, `ap-ir`,
  `ap-parse` (+ the `ap-run/src/bytecode_interp.rs` seam the bytecode path needs).
- Method: source-only reading of HEAD and the per-commit diffs. **No cargo, build,
  test, or interpreter was run (host load policy). Every finding below is unprobed
  unless the entry explicitly says otherwise; each carries the note
  "no live probe was run".** Where I (the parent) re-read the exact HEAD lines to
  confirm a claim, the entry says "PARENT-VERIFIED"; where I only have the
  sub-agent's trace, it says "agent-traced".
- Dedupe: checked against all 70 entries in `/tmp/open-issues.json`. None of the
  findings below duplicates a known-open issue; the nearest neighbours are called
  out per finding. Prior reports (`2026-12-01-failed-agent-{ce,gates}-report.md`,
  `2026-12-01-stdlib-agent-report.md`) cover different crates.

## Provenance index (commits cited)

`0215f3aa` L08 i128 fast path in the ap-ir folder · `1c54a871`/`dcc53ba9` WTF-8
surrogate carriers (ap-parse) · `be3a9321` bare re-raise / lower_try rewrite ·
`7105bebd` helper failures reach the region dispatch · `839befd2`/`36a20fa8`
Stmt::For + OSR header work · `44dbf285` wasm 6.1 exception-emission surfaces ·
`714ef0fc` wasm float builtin driver · `0332535e` D10/D2 checked-int gate ·
`e245ed7f` wasm int builtin driver · `093b9495` wasm genexp lazy protocol ·
`8d98a7b8` wasm bigint print · `aa28888e` bytecode fp-exceptions sync ·
`9da531e2`/`01cc40e5` bytecode lowerer.

---

# HIGH severity

## H1. ap-ir: i128-overflow fallback in the constant folder recurses forever → compiler stack overflow

- **File:line @HEAD:** `crates/ap-ir/src/verify.rs:2980-2986` (big_add; the
  fallback call is at `:2984`). Sibling fallbacks by the same pattern:
  `:3058-3062` (big_sub), `:3072-3076` (big_mul), `:3130-3133` (big_floordiv),
  `:3173-3176` (big_mod).
- **Minimal input:** `x = 170141183460469231731687303715884105727 + 1`
  (i128::MAX + 1). CPython yields a finite bigint; the folder recurses without
  bound. Also `170141183460469231731687303715884105727 * 2`.
- **Caller chain:** `ap_ir::verify::fold` (re-exported at `ap-ir/src/lib.rs:48`)
  → `fold_node` → `fold_binop` → `fold_add`/`fold_sub`/`fold_mul`/`fold_floor_div`/`fold_mod`
  → `big_add`/`big_sub`/`big_mul`/`big_floordiv`/`big_mod` → (overflow) → `big_add` again.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  if let (Some(x), Some(y)) = (a.as_i128(), b.as_i128()) {
      return x.checked_add(y).map(IntVal::Small).or_else(|| {
          let (da, db) = (a.to_string_val(), b.to_string_val());
          big_add(&IntVal::from_str_lit(&da), &IntVal::from_str_lit(&db))   // :2984
      });
  }
  ```
  `IntVal::from_str_lit` (`verify.rs:2314-2345`) parses any value that fits i128
  back into `IntVal::Small`. Both operands are within i128 individually
  (i128::MAX and 1), so both re-parse as Small, the fast path is re-taken, the
  same `checked_add` overflows again, and the recursion never terminates.
- **Provenance:** `0215f3aa` (L08 i128 fast path). The pre-L08 struct carried
  `digits` for every value, so this fallback did not exist.
- **Fix direction:** in the overflow arm, force the operands onto the Big path
  instead of round-tripping through `from_str_lit` (e.g. construct `IntVal::Big`
  directly from the magnitude strings, or add a `from_magnitude_string` that never
  returns Small). Add a `i128::MAX + 1` fold pin.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`
  (distinct from #31, which is wasm bigint).

## H2. ap-ir: `int_parts()` reports every Small operand as `"0"` → any mixed Small/Big fold silently drops the Small term

- **File:line @HEAD:** `crates/ap-ir/src/verify.rs:3023-3036` (the Small arm
  returns `(false, "0")` at `:3031`). Callers: `big_add:2990-2991`,
  `big_mul:3081/3110`, `big_floordiv:3145-3146`, `big_mod:3190-3191`.
- **Minimal input:** `x = 170141183460469231731687303715884105728 + 1`
  (2^127 is Big because it exceeds i128::MAX; `1` is Small). Folds to 2^127,
  dropping the `+1`. Multiplicative analogue `x = 2 * 170141183460469231731687303715884105728`
  folds to `0`; subtractive `170141183460469231731687303715884105728 - 1` folds to 2^127.
- **Caller chain:** `fold → fold_node → fold_binop → big_add/big_mul/big_floordiv/big_mod → int_parts`.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  fn int_parts(i: &IntVal) -> (bool, &str) {
      match i {
          IntVal::Small(v) => { match v { _ => (false, "0") } }   // :3030-3032
          IntVal::Big { neg, digits } => (*neg, digits.as_str()),
      }
  }
  ```
  The comment at `:3019-3022` says callers reach here "only when at least one
  operand is Big" — but "at least one operand is Big" is exactly the mixed pair
  where the *other* operand is a nonzero Small, which is then fed to the
  magnitude routines as the digit string `"0"`.
- **Provenance:** `0215f3aa` (the enum split introduced the Small/Big
  distinction; pre-L08 every value carried `digits`, so mixed operands were correct).
- **Fix direction:** render the true decimal magnitude for the Small arm, or
  promote a mixed pair to Big-with-true-digits before calling `int_parts`.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`.

## H3. ap-parse: non-decimal big-literal transcoding folds through a `u128` accumulator that wraps

- **File:line @HEAD:** `crates/ap-parse/src/lowering.rs:1420-1427` (`acc: u128`
  at `:1421`, `acc = acc * radix + d` at `:1424`).
- **Minimal input:** `x = 0x100000000000000000000000000000000` (2^128, 33 hex
  digits) → `u64::from_str_radix` fails, the `u128` fold wraps to 0, the literal
  becomes `0`. Any non-decimal literal with magnitude > `u128::MAX` is wrong
  (wraps in release; panics under debug overflow-checks).
- **Caller chain:** `ap_parse` lower → `Lowerer::lower_number:1431` →
  `self.b.int_big_lit(Self::bigint_decimal_digits(i))` → `Expr::LitBigInt`.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  Err(_) => {
      let mut acc: u128 = 0;
      for c in cleaned.chars() {
          let d = c.to_digit(radix).unwrap_or(0) as u128;
          acc = acc * (radix as u128) + d;      // :1424
      }
      acc.to_string()
  }
  ```
  The doc comment claims the result is "exact for arbitrarily wide literals";
  `acc` is `u128`, so it is not.
- **Provenance:** `dcc53ba9` (parked WIP from the sibling bench session; in the
  audit window). Scope is non-decimal radices only (decimal literals keep the
  ruff token verbatim).
- **Fix direction:** transcode via a digit-string multiply/add (or cap and detect
  overflow) so the decimal string is exact for any width.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`
  (related in spirit to #31 but a different code path — ap-parse literal lowering).

## H4. ap-codegen-native: `try/finally` exception path never pops its exception record → spurious SystemError inside an enclosing handler

- **File:line @HEAD:** `crates/ap-codegen-native/src/cfg.rs:905-917` (the
  `t.handlers.is_empty()` unwind path) + `crates/ap-codegen-native/src/runtime.rs:552-570`
  (`h_pop_exc`).
- **Minimal input:**
  ```python
  def f():
      try:
          try:
              1 / 0
          finally:
              pass
      except:
          return 'caught'
  f()
  ```
  Expected `'caught'`; by the code trace the enclosing handler's `PopExcInfo`
  pops the inner region's record and mismatches → `SystemError: PopExcInfo
  region mismatch`.
- **Caller chain:** `lower_try` (try/finally) → helper failure in the protected
  body routes to the region's `dispatch` → `StageExc` → finally body → at
  `cfg.rs:916` `raise_to_enclosing(exc_slot)` → the ENCLOSING region's dispatch →
  handler entry `PopExcInfo(enclosing)` at `cfg.rs:940` → `h_pop_exc` pops the
  still-live INNER region record → mismatch.
- **Code evidence (PARENT-VERIFIED):**
  - `cfg.rs:849` emits `PushExcInfo(region)` for EVERY try, try/finally included.
  - `cfg.rs:905-917` (handlers empty): the dispatch runs the finally then
    `self.raise_to_enclosing(exc_slot);` — **no `PopExcInfo(region)` on this
    path**. The only pop of `region` is the normal-exit edge at `cfg.rs:888`.
  - `verify_pop_exc_coverage` (`cfg.rs:1418-1425`) exempts Raise terminators
    (`_ => false`) and skips the dispatch block (`:1411`), so the verifier cannot
    catch the leak — by construction it never inspects this edge.
  - `runtime.rs:555-569` `h_pop_exc`: `match ctx.exc_stack.pop() { Some(r) if r == region => 0, other => { ... SystemError ... } }` — single pop, equality test.
- **Provenance:** the try/finally unwind path was introduced by `be3a9321`
  (lower_try rewrite); `7105bebd` then routed helper failures onto it, making it
  reachable for `1/0`-style raises. The unmatched-handler comment at
  `cfg.rs:990-992` ("no handler claims the record, so it rides the unwind to the
  enclosing region (which pops it)") encodes the same incorrect model.
- **Fix direction:** emit `Inst::PopExcInfo(region)` before `raise_to_enclosing`
  on the try/finally unwind path (and on the unmatched-handler path at `:1000-1002`),
  or change `h_pop_exc` to pop *down to* the region. Add a verifier rule and a
  nested try/finally-raises-into-enclosing-handler pin.
- **Coverage:** no live probe was run. PARENT-VERIFIED source trace (all four
  cited regions re-read at HEAD). Dedupe: NEW — not #69/#74/#45 (those are the
  helper-failure dispatch, the return-of-call PopExcInfo, and the bare re-raise).

---

# MEDIUM severity

## M1. ap-codegen-native: `while`-loop OSR poll is off the back-edge → `while` loops resolve no OSR header (contradicts an in-tree test)

- **File:line @HEAD:** `crates/ap-codegen-native/src/cfg.rs:537-547` (poll pushed
  into `cond_b`) and `:556-560` (back-edge branches to `body_b`) vs
  `crates/ap-codegen-native/src/osr.rs:331-336` (`on_cycle` gate).
- **Minimal input:** `def f(n):\n    i = 0\n    while i < n:\n        i = i + 1`
  → `osr::loop_headers(&cfg)` returns `[]`.
- **Caller chain:** `lower_stmts(Stmt::While)` → `Inst::OsrPoll` appended to
  `cond_b` (only predecessor: the pre-while block) → back-edge `Branch(c2, body_b, …)`
  makes the cycle `body_b → … → body_b`. `osr::loop_headers` requires the poll
  block to be reachable from one of its own predecessors.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  self.push_inst(Inst::OsrPoll);      // cfg.rs:547 — in cond_b
  ...
  self.set_term(Terminator::Branch(c2, body_b, else_entry));   // cfg.rs:560 — back-edge to body_b
  ```
  `osr.rs:331-336`: `let on_cycle = preds.iter().any(|&p| reaches(func, pi, p) && p != pi);`
  For `cond_b`, `reaches(cond_b, pre_while_block)` is false → `on_cycle` false → no header.
  Corroboration: the in-tree test
  `crates/ap-codegen-native/tests/osr_entry_tests.rs:100-104`
  (`osr_entry_compiles_for_while_header`) asserts `!headers.is_empty()` for a plain
  while loop — it should now be RED.
- **Provenance:** `36a20fa8` placed the while poll on the back-edge block;
  `839befd2` moved it to `cond_b` (the commit message claims both loop desugars
  put the poll "at the top of the head block") without changing the while
  back-edge target.
- **Fix direction:** make the while back-edge target `cond_b`, or keep the poll on
  the back-edge block as in `36a20fa8`. Add a `loop_headers` pin for the while shape.
- **Coverage:** no live probe was run. Impact is OSR-eligibility (a silent perf
  loss; tier-0 fallback stays correct). Dedupe: adjacent to #19 (Tier-1 OSR
  follow-ups) but a distinct, concrete defect; not filed.

## M2. ap-codegen-wasm: `try/except/else/finally` routes the `else` body into the handler-guarded region → `else` exceptions are caught by the `except` clauses

- **File:line @HEAD:** `crates/ap-codegen-wasm/src/lower.rs:6771-6778`
  (`with_else` merge) → `emit_try_finally` → `emit_try_handlers` over the merged body.
- **Minimal input:**
  ```python
  try:
      x = 1
  except ValueError:
      print('caught')
  else:
      raise ValueError('from else')
  finally:
      print('fin')
  ```
  CPython prints `fin` then propagates the ValueError; the merged body makes the
  `except ValueError` catch the else-raise instead.
- **Caller chain:** `emit_stmt(Stmt::Try)` → `emit_try` →
  `with_else.body.extend(ts.orelse)` → `emit_try_finally(f, &with_else, ctx)`
  (which still carries `ts.handlers`, so the handler try_table guards body+else).
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  let mut with_else = ts.clone();
  with_else.body.extend(ts.orelse.iter().cloned());   // :6776
  with_else.orelse = Vec::new();
  emit_try_finally(f, &with_else, ctx);               // :6778
  ```
  The no-finally path at `lower.rs:6750-6757` emits the handler chain over the
  body and then the `orelse` *outside* it — the correct shape; the finally path
  diverges.
- **Provenance:** `44dbf285` (2026-11-27, in window). Base `7a6d1365` did not
  merge orelse into the body.
- **Fix direction:** keep the `else` out of the handler-guarded span — emit the
  handler chain over the body only, then emit the `orelse` in a region protected
  by the finally's try_table only. Model it on the `:6750-6757` path.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`.

## M3. ap-codegen-wasm: a `return` inside a `try/finally` evaluates the return value AFTER the pending finalbodies (side-effect order inverted)

- **File:line @HEAD:** `crates/ap-codegen-wasm/src/lower.rs:5943-5955`
  (`Stmt::Return(Some(e))`; same pattern in the `Return(None)` arm at `:5957+`).
- **Minimal input:**
  ```python
  def side():
      print('A'); return 1
  def f():
      try:
          return side()
      finally:
          print('B')
  f()
  ```
  CPython prints `A` then `B`; this code emits the pending finalbodies first,
  so `B` then `A`.
- **Caller chain:** `emit_stmt(Stmt::Return(Some(e)))` → drain `ctx.fin_bodies`
  (arm flag, emit each finalbody) → `emit_expr(e)` → `Return`.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  let saved_fin = std::mem::take(&mut ctx.fin_bodies);
  for (_, flag, fin) in saved_fin.iter().rev() {
      f.instruction(&Instruction::I32Const(1));
      f.instruction(&Instruction::LocalSet(*flag));
      for s in fin { emit_stmt(f, s, ctx); }
  }
  emit_expr(f, e, ctx);      // :5951 — evaluated after the finalbodies
  ...
  f.instruction(&Instruction::Return);
  ```
  The exception count stays correct (the per-region flag + rethrow prevents a
  double-run); this is an ordering-only divergence, but it changes observable
  output and call order.
- **Provenance:** `44dbf285` introduced the fin-body inlining in the Return arms.
- **Fix direction:** evaluate `e` first into a dedicated `$pyobj` local (not the
  TEMP_LOCAL_A/B slots, which the finalbodies clobber), then run the pending
  finalbodies, then `LocalGet` the stashed value and `Return`.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`.

## M4. ap-codegen-wasm: `float_parse` — a fraction digit dropped past the 18-digit budget still decrements the decimal exponent (wrong value, off by decades)

- **File:line @HEAD:** `crates/ap-codegen-wasm/src/prelude.rs:7544-7588`
  (`take_digit`): the frac `e -= 1` at `:7547-7552` is unconditional; the
  past-budget `Else` at `:7577-7584` compensates `e += 1` only for the INTEGER case.
- **Minimal input:** `float("123456789012345678.9")` → ~1.2345678901234568e16
  (CPython 1.2345678901234568e17). Worse: `float("0.10000000000000000001")` →
  1e-3 (CPython 0.1) — 100× too small.
- **Caller chain:** `float(x)` builtin → `lower.rs:8280` (top level) / `:5051`
  (gen body) → `Call(FN_FLOAT_PARSE=97)` → `float_parse` (`prelude.rs:7373`) → `take_digit`.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  if frac {                                  // :7547
      f.instruction(&Instruction::LocalGet(L_E));
      f.instruction(&Instruction::I32Const(1));
      f.instruction(&Instruction::I32Sub);
      f.instruction(&Instruction::LocalSet(L_E));
  }
  ...
  f.instruction(&Instruction::Else);         // :7577 past the budget
  if !frac {                                 // :7579 integer-only compensation
      ... e += 1 ...
  }
  ```
  `value = m * 10^e`. A fraction digit dropped from `m` (ndig == 18) must not
  change `e`; the code already decremented it and does not restore it, so each
  dropped fraction digit shifts the result down one decade.
- **Provenance:** `714ef0fc` (float builtin driver); untouched by the renumber
  merges `d00e4a38`/`c857dc01`.
- **Fix direction:** move the frac `e -= 1` inside the leading-zero and
  within-budget branches; leave the past-budget `Else` with no `e` change for frac.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`
  (#61 is closed; distinct from #31/#43/#73).

## M5. ap-codegen-wasm: `<<` (LSHIFT) is not covered by the checked-int overflow gate — `smi << smi` silently wraps

- **File:line @HEAD:** `crates/ap-codegen-wasm/src/prelude.rs:4887-4893`
  (`I64Shl` with no promote) vs the overflow predicate at `:4758-4856`, which sets
  the promote flag (local 12) only for `OPS::ADD/SUB/MUL/POW`.
- **Minimal input:** `x = 1; n = 100; print(x << n)` → wasm 68719476736;
  CPython 1267650600228229401496703205376. (`1 << 64` prints `1`.)
- **Caller chain:** `Expr::BinOp(LShift)` → `FN_BINOP` int/int arm → smi dispatch
  → `I64Shl`; the overflow continuation (`lower.rs:4640-4720`) fires only when an
  operand is already Big, never on a smi-operand result overflow.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  f.instruction(&Instruction::I32Const(OPS::LSHIFT));   // :4888
  f.instruction(&Instruction::I32Eq);
  f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
  f.instruction(&Instruction::LocalGet(7));
  f.instruction(&Instruction::LocalGet(8));
  f.instruction(&Instruction::I64Shl);                  // :4893
  ```
  wasm `i64.shl` masks the count mod 64, so the value is silently wrong and then
  boxed as a normal int.
- **Provenance:** the gate is `0332535e` (D10/D2); the LSHIFT arm predates it.
- **Fix direction:** add LSHIFT to the overflow predicate: promote when
  `vb >= 64 || (va != 0 && (va >> (63 - vb)) != 0)`, routing to the bigint path;
  or fail closed.
- **Coverage:** no live probe was run. Dedupe: NEW — distinct from #31 (which
  names ADD/MUL/POW/literals) and #73.

## M6. ap-codegen-wasm: `gen.throw` into a not-started generator raises but never marks it dead → a later `next()` re-runs the body

- **File:line @HEAD:** `crates/ap-codegen-wasm/src/prelude_gen.rs:993-1000`
  (`state <= 0` arm calls `FN_EXC_RAISE` and returns without setting `F_GEN_STATE`).
  Asymmetry: `gen_close` sets `GS_CLOSED` on the same path at `:1087-1089`.
- **Minimal input:**
  ```python
  def g():
      print('started'); yield 1
  gen = g()
  try:
      gen.throw(ValueError)
  except ValueError:
      pass
  print(next(gen))   # CPython: StopIteration ; wasm: prints 'started' and yields 1
  ```
- **Caller chain:** `.throw` attribute arm → `FN_GEN_THROW` → `gen_throw`
  (`prelude_gen.rs:985`).
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  f.instruction(&Instruction::I32LeS);          // state <= 0
  f.instruction(&Instruction::If(BlockType::Empty));
  f.instruction(&Instruction::LocalGet(1));
  f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
  f.instruction(&Instruction::Drop);            // :1000 — no F_GEN_STATE write
  ```
  The `state < 0` (dead) case needs no write, but `state == 0` (not started)
  leaves `$state == GS_START`, so the next resume runs the body from the top.
- **Provenance:** `093b9495` fixed the step-fn close chain only; this arm is unchanged.
- **Fix direction:** in the `state == 0` arm, set `F_GEN_STATE = GS_CLOSED`
  before `FN_EXC_RAISE`, mirroring `gen_close`.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`.

## M7. ap-bytecode: `try/except/else` guards the `else` clause in the handler range → `else` exceptions are caught by the `except` clauses

- **File:line @HEAD:** `crates/ap-bytecode/src/lower.rs:835-843`
  (`lower_try_handlers`; `body_end` captured after `orelse`) and `:936-943`
  (`lower_try_handlers_with_finally`).
- **Minimal input:**
  ```python
  def f():
      try:
          pass
      except Exception:
          print('caught')
      else:
          raise Exception('from else')
  ```
  CPython prints nothing and propagates; here `body_end` is taken after the else
  is emitted, so `find_handler` matches the else-raise.
- **Caller chain:** `lower_fn → lower_stmt(Stmt::Try) → lower_try →
  lower_try_handlers`; `ExcEntry{start: body_start, end: body_end}` with
  `body_end` captured at `:843` after `self.lower_stmts(&t.orelse)` at `:841`.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  self.lower_stmts(&t.body)?;
  self.lower_stmts(&t.orelse)?;      // :841
  self.try_depth -= 1;
  let body_end = self.instrs.len() as u32;   // :843
  ```
  `find_handler` (`exctable.rs:88-97`) matches any pc in `[start, end)`.
- **Provenance:** `aa28888e` (fp-exceptions sync).
- **Fix direction:** capture `body_end` immediately after lowering `t.body`
  (before `t.orelse`); lower the else unguarded. Mirror in the with-finally path.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`
  (distinct from #99, which is the tier-0 tree-walker raise-in-finally).

## M8. ap-bytecode: `try/except/finally` outer exception range over-covers the normal finally copy → the finally body can run twice

- **File:line @HEAD:** `crates/ap-bytecode/src/lower.rs:1000-1008` (outer `ExcEntry`
  push; `end = outer_handler`).
- **Minimal input:**
  ```python
  def f():
      try:
          pass
      except Exception:
          pass
      finally:
          print('fin')
          1 / 0
  ```
  CPython prints `fin` once then raises ZeroDivisionError; the guarded span
  `[outer_start, outer_handler)` includes copy 1 of the finally (the normal
  epilogue at `normal_target = :994`), so an exception in copy 1 re-enters the
  epilogue (copy 2) → `fin` printed twice.
- **Caller chain:** `lower_try → lower_try_handlers_with_finally`; the outer entry
  is pushed at `:1002-1008` with `start = outer_start` and `end = outer_handler`.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  let normal_target = self.instrs.len() as u32;   // :994  copy 1 of finalbody
  ...
  let outer_handler = self.instrs.len() as u32;   // :1001
  self.excs.push(crate::exctable::ExcEntry {
      start: outer_start, end: outer_handler, handler: outer_handler, ... });  // :1002
  ```
- **Provenance:** `aa28888e`.
- **Fix direction:** set the outer entry `end` to `normal_target` (the start of
  the normal epilogue) instead of `outer_handler`.
- **Coverage:** no live probe was run. Dedupe: not in `/tmp/open-issues.json`.

## M9. ap-codegen-native: `h_clear_exc` unconditionally wipes `pending_exc`, destroying an outer helper-represented in-flight exception

- **File:line @HEAD:** `crates/ap-codegen-native/src/runtime.rs:606-611`
  (`h_clear_exc`) + `crates/ap-codegen-native/src/cfg.rs:975` (`Inst::ClearExc`
  on handler completion).
- **Minimal input:**
  ```python
  def f():
      try:
          1 / 0
      except:
          try:
              raise KeyError
          except:
              pass
          raise
  f()
  ```
  By the trace the bare `raise` re-raises `None` → `CallOutcome::Malformed` →
  `SystemError: JIT helper failed without parking an exception`, instead of
  re-raising the ZeroDivisionError.
- **Caller chain:** outer helper failure → `pending_exc = ZeroDivisionError`;
  outer dispatch `StageExc` stages `None` (because `pending_exc.is_some()`), so
  the outer exception lives only in `pending_exc`; inner try/except completes →
  `Inst::ClearExc` → `h_clear_exc` sets `pending_exc = None`; the following bare
  `raise` finds no in-flight exception.
- **Code evidence (PARENT-VERIFIED):**
  ```rust
  pub extern "C" fn h_clear_exc(ctx: &mut ExecCtx) -> HelperStatus {
      ctx.pending_exc = None;      // :607
      ctx.ret = Value::None;
      ctx.matched_exc = None;
      0
  }
  ```
  `h_stage_exc` (`:591-595`) confirms the helper-represented exception is carried
  ONLY by `pending_exc`; `ClearExc` has no save/restore of the enclosing handled
  exception.
- **Provenance:** `be3a9321` (introduced `Inst::ClearExc`/`h_clear_exc`).
- **Fix direction:** make `ClearExc` save/restore exception state (CPython's
  POP_EXCEPT restores the previous exception), or have the bare-raise path fall
  back to `pending_exc`; do not clobber an outer in-flight exception.
- **Coverage:** no live probe was run. Agent-traced at HEAD; the nested scenario
  is intricate, so confirm with a probe before fixing. Dedupe: adjacent to #45
  (bare re-raise) but a distinct defect.

---

# LOW severity

Compact entries. All "no live probe was run"; none duplicates a known-open issue.

- **L1 — ap-codegen-native `osr.rs:121-131` (`live_in_at`).** The new
  `true_reads_writes` drops operand reads for `Inst::Truthy`, `Inst::UnaryOp`, and
  `Inst::Subscript` (the middle/first temp is not recorded as a use), so an
  OSR-live-in temp read only through one of those could be omitted from a
  transfer. Provenance `36a20fa8`. Fix: add `Truthy(a,d)=>([a],[d])`,
  `UnaryOp(_,a,d)=>([a],[d])`, `Subscript(o,k,d)=>([o,k],[d])`.
- **L2 — ap-codegen-native `aot.rs:138-156` (`temp_of_inst`).** The catch-all
  returns `TempId(0)` for `IterNew`/`IterNext`/`ClearExc`, so AOT `num_slots`
  (`:106-119`) can undercount a maximal iterator dst temp → out-of-range
  `ctx.slots` access. Currently masked by temp ordering; latent. Provenance
  `36a20fa8`. Fix: handle them explicitly (or debug-assert the catch-all).
- **L3 — ap-codegen-wasm `prelude.rs:7183-7256` (`FN_BIG_DECSTR`).** Limbs are
  written into the 4096-byte `LIMB_SCRATCH` region unbounded (`print(2**40000)`
  ≈ 5000 bytes), and the digit cursor descends below `DIGIT_SCRATCH` with no
  floor (`print(2**200000)`); CPython's 4300-digit int→str ValueError is not
  enforced. Provenance `8d98a7b8`. Fix: bound the limb count / enforce the limit.
- **L4 — ap-bytecode `lower.rs:735,750` (`lower_for`).** `operand_depth` is
  decremented AFTER lowering `orelse`, so a `try` in a for-`else` records an
  `ExcEntry.stack_depth` one too high; on unwind `stack.truncate(entry.stack_depth)`
  truncates to the wrong depth. Provenance `01cc40e5`/`aa28888e`. Fix: decrement
  before lowering `orelse`.
- **L5 — ap-bytecode `lower.rs:855,956`.** The exception-matcher prologue sets
  `self.cur_line = body_start.max(1)` where `body_start` is an instruction index,
  not a source line, so the `except … as e` StoreFast/PopExc carry a bogus line
  in the LineTable (traceback attribution). Provenance `aa28888e`. Fix: use the
  try/first-handler real source line.
- **L6 — ap-bytecode `code.rs:66` (`validate`).** The unpatched-jump sentinel
  check only tests `Jump(u32::MAX)`/`ForNext(u32::MAX)`; `JumpIfFalse`/`JumpIfTrue`/
  `JumpIfFalseOrPop`/`JumpIfTrueOrPop`/`CheckExcept` sentinels are not checked.
  Fix: use `ins.jump_target() == Some(u32::MAX)`.
- **L7 — ap-bytecode `lower.rs:139,694,740`.** `LoopFrame.opdepth` is written but
  never read (dead field). Fix: remove or wire it.
- **L8 — ap-parse `surrogates.rs:106-131` (`code_points`).** The multi-byte
  branches read `b[i+1..i+3]` before the `i + n > b.len()` guard at `:126`
  (latent OOB panic on a truncated slice). Not currently reachable — all callers
  pass well-formed output. Provenance `1c54a871`. Fix: bounds-check before reading.
- **L9 — ap-parse `surrogates.rs:529-541,677` (f-string literal chunks).** The
  top-level `Expr::FString` literal arm calls `patch_string_literal` →
  `decode_content(content, false, false)` with `fmiddle=false`, while the
  `TString`/nested-f-string paths pass `true`. For a chunk carrying BOTH a
  `\u`/`\U` escape and a doubled brace, `{{`/`}}` are not collapsed (wrong
  rendered string). Provenance `1c54a871`. Fix: route through
  `patch_fstring_elements` / `decode_content(..., fmiddle=true)`.
- **L10 — ap-codegen-wasm `prelude.rs:8313-8572, 8731-8778` (`int_parse`).**
  ASCII-only whitespace/digit set (`int("\u0663")`, `int("3\xa0")` diverge from
  CPython) and the ValueError message embeds raw bytes without repr escaping.
  Both are documented slice divergences in the driver doc (`:8224-8239`).
  Provenance `e245ed7f`. Fix: pre-pass decimal/space→ASCII and add repr escaping,
  or pin the divergences.
- **L11 — ap-bytecode `lower.rs:1075-1081` + `:486-495` (AugAssign Subscript).**
  `d[k] += 1` re-evaluates the `obj`/`key` expressions (once in
  `lower_load_target`, once in `lower_store_target`), so `f()[g()] += 1` calls
  `f`/`g` twice. CPython's `DUP_TOP_TWO` evaluates them once. **Note:** the
  sub-agent's stronger claim (a 2-slot operand-stack LEAK) is REFUTED —
  `Instr::Subscript` pops 2 and pushes 1 (`bytecode_interp.rs:1674-1680`) and
  `StoreSubscript` pops 3 (`:1682-1690`), so the AugAssign sequence is
  stack-balanced. Only the double-evaluation divergence remains. Fix: evaluate
  obj/key once into hidden slots (as the dict-comp k/v path does).

## Adjacent (ap-codegen-wasm `lower.rs` — inside scope, reported by the prelude sub-agent)

- **A1 — MED/HIGH, `lower.rs:3778-3782, 4245-4252, 4282-4288`.** The generator
  step close-chain uses only the FIRST wrapper (`wrap_of.iter().flatten().next()`)
  and dispatches every park-yield handler to the FIRST handler's prefix segment,
  ignoring the matched handler's own `h.prefix_seg`. A second sequential
  `try/except` in the same generator may mis-dispatch. Provenance around
  `093b9495`, gated by `f217f8a0`/`0d8022bf`. Agent-traced; no live probe.
- **A2 — MED, `lower.rs:604` vs `:3647`.** A `class` statement inside a generator
  is scan-accepted (no `scan_in_generator` gate on `Stmt::LocalClass`) but hits
  the planner catch-all `fail_closed_gen` and panics — a LOWER-PANIC contract
  violation. Provenance `f217f8a0`/`0d8022bf`. Fix: gen-gate the `LocalClass` scan arm.

---

# Known-open (NOT re-reported)

Checked against all 70 entries in `/tmp/open-issues.json`. None of the findings
above duplicates: #31 (wasm ADD/MUL/POW/literal overflow), #43/#44/#61/#72/#73
(closed wasm fixes), #45/#53/#69/#74 (JIT bare re-raise / helper dispatch /
return-of-call PopExcInfo — H4/M9 are distinct), #79 (deep-recursion stack
overflow), #81 (registry-insert perf), #99 (tier-0 raise-in-finally), #133
(SuperStackGuard), #124/#125/#130/#86 (codec/UTF decoders), #33/#40 (bytecode
default-flip decisions), #19 (Tier-1 OSR follow-ups — M1 is a concrete new defect).

# Files actually reviewed

Parent re-read (PARENT-VERIFIED) at HEAD:
- `crates/ap-ir/src/verify.rs` (big_* family, int_parts, from_str_lit, int_neg)
- `crates/ap-parse/src/lowering.rs` (bigint_decimal_digits)
- `crates/ap-codegen-native/src/cfg.rs` (lower_try, Stmt::While, raise_to_enclosing,
  block_has_pred, verify_pop_exc_coverage)
- `crates/ap-codegen-native/src/runtime.rs` (h_pop_exc, h_stage_exc, h_clear_exc)
- `crates/ap-codegen-native/src/osr.rs` (loop_headers)
- `crates/ap-codegen-native/src/clif.rs` (raise_target, PopExcInfo emit)
- `crates/ap-codegen-native/tests/osr_entry_tests.rs`
- `crates/ap-codegen-wasm/src/lower.rs` (emit_try, emit_try_finally, Stmt::Return)
- `crates/ap-codegen-wasm/src/prelude.rs` (take_digit/float_parse, LSHIFT arm)
- `crates/ap-codegen-wasm/src/prelude_gen.rs` (gen_throw)
- `crates/ap-bytecode/src/lower.rs` (AugAssign, lower_load/store_target,
  lower_try_handlers, lower_try_handlers_with_finally)
- `crates/ap-run/src/bytecode_interp.rs` (Subscript, StoreSubscript, AugOp)

Sub-agent-only reads (agent-traced, unprobed): the remaining
`ap-codegen-native` (`aot.rs`, `infer.rs`, `link.rs`, `optimizing.rs`, `region.rs`),
`ap-codegen-wasm` (`emitter_state.rs`, `types.rs`, `bigint_lit.rs`,
`float_repr.rs`, `prelude_classes.rs`, `prelude_gen_drain.rs`), the full
`ap-bytecode` crate (`instr.rs`, `decode.rs`, `code.rs`, `linetable.rs`,
`sites.rs`, `pool.rs`, `caches.rs`, `stats.rs`, `exctable.rs`, `tests.rs`),
`ap-parse/src/surrogates.rs`, and the `ap-ir` mechanical files (`builder.rs`,
`expr.rs`, `walk.rs`, `dump.rs`, `lib.rs`).

# Coverage / disclosure

- Source-only. No cargo, build, test, or interpreter was run (host load policy);
  no finding carries an executed byte-diff.
- H1, H2, H3, H4, M1, M2, M3, M4, M5, M6, M7, M8 were re-read at HEAD by the
  parent and the cited lines confirmed. M9, L1-L11 and A1/A2 are sub-agent traces.
- L11's stronger form (operand-stack leak) was REFUTED by parent verification.
- No source file was changed; no fix, commit, or push was made.
