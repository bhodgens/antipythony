//! Issue #179 (runtime audit #134): two frame.rs differential pins.
//!
//! (A) `delete_name` mis-route: a function-scope `del` of a DECLARED-GLOBAL
//!     or NONLOCAL (free-cell) name fell through to the NameError early
//!     return without consulting `declared_globals` / `free_cells` (the
//!     read-side `lookup()` consults BOTH — the asymmetry was the bug).
//! (B) `enter_call` task path: `task_d > limit.max(hard_cap)` made a
//!     LOWERED sys.setrecursionlimit inert under a scheduler-mounted task
//!     (RecursionError fired at the ~5242 release hard_cap, not at e.g. 50);
//!     the non-task path ORs the two checks (hard_cap is a ceiling, not a
//!     floor).
//!
//! RED-first: every probe is run under CPython 3.14 (reference), under the
//! tree tier (APX_TIER=0) and under the bytecode tier (APX_TIER=bytecode —
//! del/global/nonlocal lowering is Unsupported there, so the transparent
//! tree-walk fallback must stay byte-identical to the reference, the
//! tier_mode discipline), and stdout + exit code must match byte-exactly.
//! Exception cases run their `del` inside a try/except and print
//! `type(e).__name__ + ': ' + str(e)` so the pin is stdout-only (CPython
//! 3.14's fine-grained `~~~^^^` traceback anchors are a project-wide
//! pre-existing divergence — see gh41_errno_subclass_differential.rs — so
//! full-traceback stderr byte gates are deliberately NOT used here).
//!
//! CPython 3.14 anchors recorded (probes, all rc=0):
//!   global-del:        "NameError: name 'x' is not defined" (post-del read)
//!   global-del-absent: "NameError: name 'zz' is not defined"
//!   nonlocal-del:      outer's read post-del ->
//!                      "UnboundLocalError: cannot access local variable
//!                       'x' where it is not associated with a value"
//!   nonlocal-rebind:   7
//!   F9 plain local:    del'd local read -> UnboundLocalError, module x
//!                      survives (byte-diff); pure-unbound del is a
//!                      SELF-PIN: our frontend does not pre-seed unbound
//!                      fast locals so we raise NameError where CPython
//!                      raises UnboundLocalError (pre-existing
//!                      classification divergence, not #179)
//!   sibling reader:    SELF-PIN (raised-vs-leaked; CPython free-var text
//!                      "cannot access free variable 'x' where it is not
//!                      associated with a value in enclosing scope" is a
//!                      pre-existing read-side divergence, not #179)
//!   except-as post-del: "NameError: name 'e' is not defined"
//!   recursion lowered:  main thread + threading.Thread both raise
//!                      RecursionError("maximum recursion depth exceeded")
//!                      with the call count inside [40, 200] (limit 50)
//!   recursion default:  thread call count inside [900, 1200] (default
//!                      limit 1000 < hard_cap; unchanged behavior)
//!
//! Skips when python3.14 is unavailable; the interpreter side runs under the
//! common:: OOM/deadline fence + interpreter gate.

mod common;

/// Unique scratch dir for ONE probe invocation: `aprun-issue179*-*-<pid>-
/// <nanos ^ seq>`. The nanos ^ per-process-sequence stamp is the repo
/// convention (fix_pass_differential's CASE_SEQ) for the parallel-thread
/// temp-file race: macOS clock granularity can hand two concurrent test
/// threads the SAME raw nanos, so pid+nanos alone still collides and one
/// thread's cleanup deletes the other's probe mid-run (gh #192).
fn unique_probe_dir(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    static DIR_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("issue179: clock")
        .as_nanos() as u64;
    let stamp = nanos ^ DIR_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("{tag}-{}-{}", std::process::id(), stamp));
    std::fs::create_dir_all(&dir).expect("create probe dir");
    let path = dir.join("probe.py");
    (dir, path)
}

/// Unique-per-call temp dir suffix (see assert_all_tiers' harness-race note).
static ISSUE179_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Run `src` under the reference and under both tiers; assert stdout bytes
/// and exit code match the reference exactly for every repo run.
///
/// gh #192: every invocation gets a UNIQUE probe dir
/// (`aprun-issue179-<pid>-<nanos ^ seq>`). Two tests in this suite can run
/// concurrently on cargo's parallel test threads (the cross-process gates
/// serialize only the heavy interpreter spawns, not the CPython reference
/// spawn or the dir create/cleanup around it), so pid+raw-nanos was not
/// enough: macOS's clock granularity handed two threads the same nanos and
/// one thread's `remove_dir_all` deleted the other's `probe.py` mid-run.
/// The nanos ^ per-process-sequence stamp is the same discipline
/// fix_pass_differential uses for exactly this race.
fn assert_all_tiers(name: &str, src: &str) {
    common::interpreter_gate();
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!(
        "aprun-issue179-{}-{}",
        std::process::id(),
        // Harness race (found while gating gh #200): the nanos timestamp
        // COLLIDED across parallel test threads on this host's coarse
        // clock (macOS SystemTime resolution), two assert_all_tiers calls
        // got the SAME dir, each wrote its own probe.py into it, and a
        // CPython reference run executed the OTHER probe's content —
        // flaky cross-probe left/right mismatches (reproduced at base
        // 70cf218b: 3 of 4 runs red). A process-global counter is unique
        // per call by construction.
        ISSUE179_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create probe dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("write probe.py");

    let expected = common::diagnostic_env::clean_command(py)
        .arg(&path)
        .env("PYTHONPYCACHEPREFIX", dir.join("pycache-ref"))
        .output()
        .expect("spawn python3.14");

    for tier in ["0", "bytecode"] {
        let (ap_out, _ap_err, ap_exit) =
            common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
        assert_eq!(
            String::from_utf8_lossy(&ap_out),
            String::from_utf8_lossy(&expected.stdout),
            "{name} [tier {tier}]: stdout diverges from CPython 3.14\n--- source ---\n{src}"
        );
        assert_eq!(
            ap_exit,
            expected.status.code().unwrap_or(-1),
            "{name} [tier {tier}]: exit code diverges\n--- source ---\n{src}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ===========================================================================
// (A) del routing: declared globals
// ===========================================================================

/// Issue #179 core: `global x; del x` must delete the MODULE binding.
/// Before the fix the function-scope early-return raised
/// NameError('x') while x stayed alive; CPython prints the NameError only
/// for the post-delete READ (the delete itself succeeds).
#[test]
fn del_declared_global_removes_module_binding() {
    assert_all_tiers(
        "global-del",
        "x = 1\n\
         def f():\n\
         \x20   global x\n\
         \x20   del x\n\
         f()\n\
         try:\n\
         \x20   print(x)\n\
         except NameError as e:\n\
         \x20   print('NameError:', str(e))\n",
    );
}

/// Declared-global `del` of a name ABSENT from the module dict: CPython
/// raises NameError "name 'zz' is not defined" (probe anchor). Our false
/// return from delete_name renders exactly that via the Stmt::Del arm.
#[test]
fn del_declared_global_absent_raises_nameerror() {
    assert_all_tiers(
        "global-del-absent",
        "def f():\n\
         \x20   global zz\n\
         \x20   del zz\n\
         try:\n\
         \x20   f()\n\
         except BaseException as e:\n\
         \x20   print(type(e).__name__ + ': ' + str(e))\n",
    );
}

/// Rebind after a declared-global delete (CPython: 9) — the delete must
/// leave the scope's global-write routing intact.
#[test]
fn del_declared_global_then_rebind() {
    assert_all_tiers(
        "global-del-rebind",
        "x = 1\n\
         def f():\n\
         \x20   global x\n\
         \x20   del x\n\
         \x20   x = 9\n\
         f()\n\
         print(x)\n",
    );
}

// ===========================================================================
// (A) del routing: nonlocal free cells
// ===========================================================================

/// Issue #179 core: `nonlocal x; del x` clears the SHARED cell; the
/// enclosing function's later read raises UnboundLocalError (CPython
/// anchor — the cell is classified local in outer). Before the fix inner's
/// del itself raised NameError and outer still read 1.
#[test]
fn del_nonlocal_clears_cell_outer_reads_unbound() {
    assert_all_tiers(
        "nonlocal-del-outer-read",
        "def outer():\n\
         \x20   x = 1\n\
         \x20   def inner():\n\
         \x20   \x20   nonlocal x\n\
         \x20   \x20   del x\n\
         \x20   inner()\n\
         \x20   try:\n\
         \x20   \x20   return x\n\
         \x20   except BaseException as e:\n\
         \x20   \x20   return type(e).__name__ + ': ' + str(e)\n\
         print(outer())\n",
    );
}

/// The cleared cell is SHARED: a sibling closure reading it post-del must
/// SEE the cell as empty (raise), not the old value. Self-pin (not a
/// CPython byte-diff): CPython's text for an empty FREE-var read is
/// "NameError: cannot access free variable 'x' where it is not associated
/// with a value in enclosing scope" while our Lookup::UnboundLocal raise
/// emits the local-variable phrasing with class UnboundLocalError — a
/// PRE-EXISTING read-side divergence outside #179's scope (the DEL routing
/// fix only guarantees the sibling observes an empty cell).
#[test]
fn del_nonlocal_sibling_reader_sees_empty_cell() {
    common::interpreter_gate();
    let (out, _err, rc) = common::run_aprun_eval(
        "def outer():\n\
         \x20   x = 1\n\
         \x20   def deleter():\n\
         \x20   \x20   nonlocal x\n\
         \x20   \x20   del x\n\
         \x20   def reader():\n\
         \x20   \x20   nonlocal x\n\
         \x20   \x20   try:\n\
         \x20   \x20   \x20   return 'leaked:' + str(x)\n\
         \x20   \x20   except NameError as e:\n\
         \x20   \x20   \x20   return 'raised:' + type(e).__name__\n\
         \x20   deleter()\n\
         \x20   return reader()\n\
         print(outer())\n",
    );
    // UnboundLocalError IS a NameError subclass here (exc_hier), so the
    // catch fires iff the cell is empty; the pin is the RAISED-vs-LEAKED
    // decision, not the message text.
    assert_eq!(rc, 0, "issue179 sibling reader: rc");
    assert_eq!(
        String::from_utf8_lossy(&out),
        "raised:UnboundLocalError\n",
        "issue179: sibling reader must observe the emptied cell"
    );
}

/// Rebind in the SAME inner scope after its own del (CPython: 7) — the
/// cleared cell must remain writable through the nonlocal route.
#[test]
fn del_nonlocal_then_rebind() {
    assert_all_tiers(
        "nonlocal-del-rebind",
        "def outer():\n\
         \x20   x = 1\n\
         \x20   def inner():\n\
         \x20   \x20   nonlocal x\n\
         \x20   \x20   del x\n\
         \x20   \x20   x = 7\n\
         \x20   inner()\n\
         \x20   return x\n\
         print(outer())\n",
    );
}

// ===========================================================================
// (A) regression pins: the F9 rules must stay intact
// ===========================================================================

/// F9 regression: a local shadow del'd inside a function stays an EMPTY
/// local slot (read -> UnboundLocalError) and the module global SURVIVES.
/// The #179 routing must not turn this into a global delete — the locals
/// arm still wins (x IS in locals as a slot).
#[test]
fn f9_plain_local_del_stays_local() {
    assert_all_tiers(
        "f9-local-shadow",
        "x = 1\n\
         def f():\n\
         \x20   x = 2\n\
         \x20   del x\n\
         \x20   try:\n\
         \x20   \x20   print(x)\n\
         \x20   except BaseException as e:\n\
         \x20   \x20   print(type(e).__name__ + ': ' + str(e))\n\
         f()\n\
         print(x)\n",
    );
}

/// `del q` with NO binding anywhere in the function scope: CPython compiles
/// q as a fast local and DELETE_FAST on the empty slot raises
/// UnboundLocalError; our frontend does not pre-seed unbound fast locals
/// into the locals map, so the F9 early-return yields
/// NameError "name 'q' is not defined" — a PRE-EXISTING classification
/// divergence outside #179's scope (the issue's "keep the F9 plain-local
/// rule untouched" mandate). Self-pin records the behavior so a future
/// frontend fix flips exactly this test.
#[test]
fn f9_pure_unbound_del_nameerror_selfpin() {
    common::interpreter_gate();
    let (out, _err, rc) = common::run_aprun_eval(
        "def f():\n\
         \x20   del q\n\
         try:\n\
         \x20   f()\n\
         except NameError as e:\n\
         \x20   print(type(e).__name__ + ': ' + str(e))\n",
    );
    assert_eq!(rc, 0, "issue179 unbound-del: rc");
    assert_eq!(
        String::from_utf8_lossy(&out),
        "NameError: name 'q' is not defined\n",
        "issue179: undeclared/unbound function-scope del keeps the F9 \
         early-return (must NOT leak into the new declared-global/free-cell \
         arms); pre-existing UnboundLocalError-vs-NameError classification \
         divergence pinned here"
    );
}

/// Module-scope del of an absent name -> NameError (unchanged fallthrough
/// route; pin against the old behavior).
#[test]
fn module_del_absent_nameerror() {
    assert_all_tiers(
        "module-del-absent",
        "try:\n\
         \x20   del never_bound_anywhere\n\
         except BaseException as e:\n\
         \x20   print(type(e).__name__ + ': ' + str(e))\n",
    );
}

/// except-as unbind (the #134 sibling family — aadc0ae): after the handler,
/// `e` is deleted; reading it raises NameError. delete_name is called with
/// the handler's frame; the fix must not accidentally route it through the
/// new declared-global/free-cell arms.
#[test]
fn except_as_post_handler_unbind() {
    assert_all_tiers(
        "except-as-unbind",
        "try:\n\
         \x20   1 / 0\n\
         except ZeroDivisionError as e:\n\
         \x20   pass\n\
         try:\n\
         \x20   print(e)\n\
         except NameError as ex:\n\
         \x20   print('NameError:', str(ex))\n",
    );
}

// ===========================================================================
// (B) lowered setrecursionlimit on the scheduler task path
// ===========================================================================

/// Main-thread pin (unchanged path): limit 50 -> RecursionError with the
/// call count in [40, 200]. Guards the non-task arm against regression.
#[test]
fn recursion_lowered_limit_main_thread() {
    assert_all_tiers(
        "recursion-main-50",
        "import sys\n\
         sys.setrecursionlimit(50)\n\
         calls = [0]\n\
         def r():\n\
         \x20   calls[0] += 1\n\
         \x20   return r()\n\
         try:\n\
         \x20   r()\n\
         except RecursionError as e:\n\
         \x20   print('caught:', str(e))\n\
         print(40 <= calls[0] <= 200)\n",
    );
}

/// Issue #179 core (B): threading.Thread runs its target INSIDE a
/// scheduler task fiber (02.10 2b — Thread.start -> submit_task), so
/// enter_call takes the TASK path. CPython threads honor
/// sys.setrecursionlimit; before the fix the task predicate
/// `> limit.max(hard_cap)` ignored the lowered 50 and fired only near
/// the release hard_cap (~5242).
/// AP_GEN_STACK_MB=64 raises the task FIBER's native stack above the
/// debug-build frame budget for 50 deep tree-walk frames (256 KiB each
/// per native_frame_cap; 8 MiB default fiber would SIGBUS), so the
/// PINNED SEMANTIC LIMIT fires first — the fiber capacity is a native
/// concern orthogonal to the #179 predicate (the AP side only; the
/// CPython reference run is untouched).
#[test]
fn recursion_lowered_limit_in_thread_task() {
    common::interpreter_gate();
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let src = "import sys, threading\n\
         sys.setrecursionlimit(50)\n\
         calls = [0]\n\
         def r():\n\
         \x20   calls[0] += 1\n\
         \x20   return r()\n\
         def t():\n\
         \x20   try:\n\
         \x20   \x20   r()\n\
         \x20   except RecursionError as e:\n\
         \x20   \x20   print('caught:', str(e))\n\
         \x20   print(40 <= calls[0] <= 200)\n\
         th = threading.Thread(target=t)\n\
         th.start()\n\
         th.join()\n\
         print('done')\n";
    let (dir, path) = unique_probe_dir("aprun-issue179-r2");
    std::fs::write(&path, src).expect("write probe.py");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&path)
        .env("PYTHONPYCACHEPREFIX", dir.join("pycache-ref"))
        .output()
        .expect("spawn python3.14");
    for tier in ["0", "bytecode"] {
        let (ap_out, _ap_err, ap_exit) =
            common::run_aprun_eval_with_env(src, &[("APX_TIER", tier), ("AP_GEN_STACK_MB", "64")]);
        assert_eq!(
            String::from_utf8_lossy(&ap_out),
            String::from_utf8_lossy(&expected.stdout),
            "recursion-task-50 [tier {tier}]: stdout diverges from CPython 3.14"
        );
        assert_eq!(
            ap_exit,
            expected.status.code().unwrap_or(-1),
            "recursion-task-50 [tier {tier}]: exit code diverges"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Default-limit task case (unchanged): limit 1000 < hard_cap under both
/// builds — the OR predicate fires at 1000 exactly like CPython; the fix
/// must NOT lower the effective default ceiling (that would trip the
/// debug hard_cap shape differently). AP_GEN_STACK_MB=512: the 256 MiB
/// guess in the original comment under-counted (CI run 50632386789 and
/// local repro: debug 256 MB SIGBUSes the fiber — exit 138, empty stdout;
/// debug 512 MB prints True/done). The probe pins the SEMANTIC limit
/// (1000-deep RecursionError with calls in 900..1200), so the fiber size
/// is budget, not behavior: 512 MB for both tiers, both builds.
#[test]
fn recursion_default_limit_in_thread_task() {
    common::interpreter_gate();
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let src = "import threading\n\
         calls = [0]\n\
         def r():\n\
         \x20   calls[0] += 1\n\
         \x20   return r()\n\
         def t():\n\
         \x20   try:\n\
         \x20   \x20   r()\n\
         \x20   except RecursionError:\n\
         \x20   \x20   pass\n\
         \x20   print(900 <= calls[0] <= 1200)\n\
         th = threading.Thread(target=t)\n\
         th.start()\n\
         th.join()\n\
         print('done')\n";
    let (dir, path) = unique_probe_dir("aprun-issue179-r3");
    std::fs::write(&path, src).expect("write probe.py");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&path)
        .env("PYTHONPYCACHEPREFIX", dir.join("pycache-ref"))
        .output()
        .expect("spawn python3.14");
    for tier in ["0", "bytecode"] {
        let (ap_out, _ap_err, ap_exit) =
            common::run_aprun_eval_with_env(src, &[("APX_TIER", tier), ("AP_GEN_STACK_MB", "512")]);
        assert_eq!(
            String::from_utf8_lossy(&ap_out),
            String::from_utf8_lossy(&expected.stdout),
            "recursion-task-default [tier {tier}]: stdout diverges from CPython 3.14"
        );
        assert_eq!(
            ap_exit,
            expected.status.code().unwrap_or(-1),
            "recursion-task-default [tier {tier}]: exit code diverges"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
