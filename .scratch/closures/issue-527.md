Three deterministic T4 walls survive on main's frame-scoped super-state implementation (verified first-hand 2026-12-19, main d97f3250+; the sl/t4-cross-thread-race lane's pin `cross_thread_super_differential` runs 10/4 against main):

1. **Instance `__call__` never stages the zero-arg-super context** - `class B: def __call__(self, x): sp = super()` then `B()(1)` raises `super(): no arguments`. The staged-ctx push happens for named-method calls but not the `__call__` slot dispatch.

2. **Missing `(Dict, 'copy')` call_method arm** - a dict-subclass instance calling `.copy()` dies `TypeError: 'NoneType' object is not callable` (opentelemetry Context.copy shape).

3. **Thread-SUBCLASS surface absent** - `class W(threading.Thread)` + `w.start()` hangs/fails: main lacks the synthesized Thread base that seeds `__ap_threading__` markers and the `thread_start` dispatch through the MRO `run()` override.

Reference implementation exists on branch `sl/t4-cross-thread-race` (commit cf079b4d, 12 files, its own Interpreter-level super-stack rework) - its pin passes 14/14 on the branch. Landing it on main requires porting the 3 walls onto main's frame-scoped super_stack (frame.rs) instead of its Interpreter-Mutex design; direct cherry-pick conflicts structurally. The pin file itself (388 rows) is the acceptance target: `crates/ap-run/tests/cross_thread_super_differential.rs` @ cf079b4d.