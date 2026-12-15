//! gh #220 differential — the `_signal` module face vs the CPython 3.14
//! oracle (tests/common seam).
//!
//! Main tip's `_signal` was a 4-fn no-op stub (signal/getsignal/
//! setDefaultIntHandler/default_int_handler) + 9 SIG constants. The gh #220
//! delta lands in builtins_modules/signal_mod.rs: alarm/setitimer/getitimer/
//! pthread_sigmask/strsignal/valid_signals/pause/raise_signal/sigpending/
//! sigwait/pthread_kill/set_wakeup_fd/siginterrupt, the full darwin SIG
//! band, SIG_BLOCK/UNBLOCK/SETMASK, ITIMER_*, NSIG, the ItimerError class
//! (⊂ OSError, __module__ "signal"), and the setDefaultIntHandler extra
//! DELETED (never a CPython _signal name).
//!
//! Gate: dir(_signal) byte-exact, the 41-constant value band darwin-exact,
//! setitimer→handler-delivery round trip, alarm cancel semantics,
//! pthread_sigmask block/raise/pending/sigwait, strsignal text, valid_signals
//! membership, ItimerError taxonomy. Cites gh #220. Dup: none recorded (the
//! stdlib-surface-sweep 2026-12-06 cluster 8 never had a fix wave).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_gh220_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

// ------------------------------------------------------------ dir(_signal) --

#[cfg(target_os = "macos")]
#[test]
fn signal_dir_byte_exact() {
    common::interpreter_gate();
    // Full public dir(_signal) — the gh #220 delta must land WITHOUT extras
    // (setDefaultIntHandler deleted) and without missing any oracle name.
    // darwin-content (2026-12-15 CI 49551919430): the impl carries the darwin
    // SIG band (SIGEMT/SIGINFO present, SIGRTMIN/RTMAX/SIGPWR/SIGSTKFLT
    // absent) while the linux reference diverges by construction — same
    // platform-content class as the gh212 gate (655e2b09).
    assert_differential(
        r#"
import _signal
print("\n".join(sorted(n for n in dir(_signal) if not n.startswith("__"))))
"#,
    );
}

// --------------------------------------------------------- constants band --

#[cfg(target_os = "macos")]
#[test]
fn signal_constants_values() {
    common::interpreter_gate();
    // All SIG* + mode/mask/itimer constants printed raw (the values gate:
    // darwin libc numbers, not Linux). 41 names. darwin-content — see the
    // signal_dir_byte_exact gate note (linux libc renumbers the whole band:
    // SIG_BLOCK 1 vs darwin 0, NSIG 32 vs 65).
    assert_differential(
        r#"
import _signal as s
names = [n for n in dir(s) if n.startswith(("SIG", "ITIMER")) or n == "NSIG"]
for n in sorted(names):
    print(n, getattr(s, n))
"#,
    );
}

// ------------------------------------------------------------- strsignal --

#[test]
fn strsignal_text() {
    common::interpreter_gate();
    // darwin strsignal text for a spread of signals (the "N" suffix is the
    // darwin libc format — CPython passes the value through strsignal(3)).
    assert_differential(
        r#"
import _signal as s
for sig in (1, 2, 6, 13, 14, 15, 20, 30, 31):
    print(sig, repr(s.strsignal(sig)))
"#,
    );
}

// --------------------------------------------------------- valid_signals --

#[cfg(target_os = "macos")]
#[test]
fn valid_signals_membership() {
    common::interpreter_gate();
    // darwin: 1..=31, no 0, no 32 (NSIG is the count, not a signal).
    // darwin-content — see the signal_dir_byte_exact gate note (linux
    // valid_signals() is 1..=64: NSIG 65 there, set of 62).
    assert_differential(
        r#"
import _signal as s
vs = s.valid_signals()
print(type(vs).__name__, len(vs))
print(min(vs), max(vs))
print(0 in vs, s.NSIG in vs)
print(sorted(vs) == list(range(1, s.NSIG)))
"#,
    );
}

// ----------------------------------------------- setitimer → handler flow --

#[test]
fn setitimer_signal_delivery_round_trip() {
    common::interpreter_gate();
    // Register a SIGALRM handler, arm a 50ms real itimer, wait, observe the
    // handler ran exactly once and the timer reads (0.0, 0.0) after fire.
    // getitimer-while-running + setitimer old-value return pinned too.
    assert_differential(
        r#"
import _signal as s
import time

fired = []
def handler(signum, frame):
    fired.append(signum)

old = s.signal(s.SIGALRM, handler)
print("old is default:", old == s.SIG_DFL)

s.setitimer(s.ITIMER_REAL, 0.05)
t0 = time.time()
while not fired and time.time() - t0 < 2:
    time.sleep(0.01)
print("fired:", fired)
print("after fire getitimer:", s.getitimer(s.ITIMER_REAL))

# getitimer while a timer runs: (remaining>0, interval==0)
fired.clear()
s.signal(s.SIGALRM, handler)
s.setitimer(s.ITIMER_REAL, 5.0)
v = s.getitimer(s.ITIMER_REAL)
print("running shape:", type(v).__name__, v[1] == 0.0, 0.0 < v[0] <= 5.0)
s.alarm(0)

# setitimer returns the PREVIOUS (value, interval)
s.setitimer(s.ITIMER_REAL, 9.0)
prev = s.setitimer(s.ITIMER_REAL, 0)
print("prev tuple shape:", type(prev).__name__, prev[1] == 0.0, 0.0 < prev[0] <= 9.0)
print("after cancel:", s.getitimer(s.ITIMER_REAL))
"#,
    );
}

// ----------------------------------------------------------- alarm fires --

#[test]
fn alarm_fires_and_cancels() {
    common::interpreter_gate();
    // alarm(1) delivered within a bounded wait (handler appends the sig);
    // alarm(0) cancels and reports 0 remaining.
    assert_differential(
        r#"
import _signal as s
import time

fired = []
s.signal(s.SIGALRM, lambda sn, fr: fired.append(sn))
s.alarm(1)
t0 = time.time()
while not fired and time.time() - t0 < 3:
    time.sleep(0.01)
print("alarm fired:", fired)
left = s.alarm(0)
print("cancel leftover:", left)
fired.clear()
s.setitimer(s.ITIMER_REAL, 0)
print("quiet:", s.getitimer(s.ITIMER_REAL) == (0.0, 0.0))
"#,
    );
}

// ------------------------------------------------- pthread_sigmask round trip --

#[cfg(target_os = "macos")]
#[test]
fn pthread_sigmask_block_raise_pending_sigwait() {
    common::interpreter_gate();
    // Block SIGUSR1, raise it (stays pending), read sigpending, consume via
    // sigwait, restore the mask. Every step's observable value vs the oracle.
    // darwin-content — see the signal_dir_byte_exact gate note: with linux
    // libc values the impl's SIG_BLOCK(1)=UNBLOCK, so the raised SIGUSR1 is
    // DELIVERED and kills the impl process (exit-code mismatch, CI
    // 49551919430).
    assert_differential(
        r#"
import _signal as s
import time

prev = s.pthread_sigmask(s.SIG_BLOCK, {s.SIGUSR1})
print("prev mask has usr1:", s.SIGUSR1 in prev)

s.raise_signal(s.SIGUSR1)
time.sleep(0.05)
pend = s.sigpending()
print("pending has usr1:", s.SIGUSR1 in pend)

got = s.sigwait({s.SIGUSR1})
print("sigwait got:", got)
time.sleep(0.05)
print("pending cleared:", s.SIGUSR1 not in s.sigpending())

cur = s.pthread_sigmask(s.SIG_SETMASK, prev)
print("setmask return has usr1:", s.SIGUSR1 in cur)
print("mask restored:", s.SIGUSR1 not in s.pthread_sigmask(s.SIG_BLOCK, set()))
"#,
    );
}

// ----------------------------------------------------------- ItimerError --

#[test]
fn itimer_error_taxonomy() {
    common::interpreter_gate();
    // setitimer(99, ...) → ItimerError(22, 'Invalid argument'); the class is
    // an OSError subclass with __module__ "signal"; the bare name is caught
    // by `except OSError` AND `except Exception` (the gh #203 posture).
    assert_differential(
        r#"
import _signal as s

print(s.ItimerError.__module__)
print(issubclass(s.ItimerError, OSError))

caught_os = 0
caught_exc = 0
caught_named = 0
for _ in range(3):
    try:
        s.setitimer(99, 1.0)
    except OSError as e:
        caught_os += 1
        print("args:", e.args)
for _ in range(3):
    try:
        s.setitimer(99, 1.0)
    except Exception:
        caught_exc += 1
for _ in range(3):
    try:
        s.setitimer(99, 1.0)
    except s.ItimerError:
        caught_named += 1
print(caught_os, caught_exc, caught_named)
"#,
    );
}

// ------------------------------------------------- signal()/getsignal() --

#[test]
fn signal_getsignal_handler_registry() {
    common::interpreter_gate();
    // The registry contract: SIG_DFL/SIG_IGN ints round-trip, a callable
    // comes back identity-equal, a second signal() returns the first
    // handler, SIGKILL constants exist for the pins.
    assert_differential(
        r#"
import _signal as s

def h1(sn, fr):
    pass
def h2(sn, fr):
    pass

s.signal(s.SIGUSR1, h1)
got = s.getsignal(s.SIGUSR1)
print("registry round trip:", got is h1)

old = s.signal(s.SIGUSR1, h2)
print("second returns first:", old is h1)

s.signal(s.SIGUSR1, s.SIG_DFL)
print("dfl round trip:", s.getsignal(s.SIGUSR1) == s.SIG_DFL)

s.signal(s.SIGUSR2, s.SIG_IGN)
print("ign round trip:", s.getsignal(s.SIGUSR2) == s.SIG_IGN)
s.signal(s.SIGUSR2, s.SIG_DFL)
"#,
    );
}

// -------------------------------------------------- misc face behaviors --

#[test]
fn misc_face_behaviors() {
    common::interpreter_gate();
    // A value-band sweep of the small pure functions: raise_signal rc,
    // set_wakeup_fd(-1), siginterrupt rc, alarm int return shape, pause
    // interrupted by a handler delivery, pthread_kill presence.
    assert_differential(
        r#"
import _signal as s
import threading
import time

print("raise rc:", s.raise_signal(s.SIGUSR2) is None)
print("set_wakeup_fd(-1):", s.set_wakeup_fd(-1) is None)
print("siginterrupt rc:", s.siginterrupt(14, False) is None)

# pause() interrupted by an itimer delivery through the handler.
done = []
s.signal(s.SIGALRM, lambda sn, fr: done.append(sn))
s.setitimer(s.ITIMER_REAL, 0.05)
s.pause()
print("pause interrupted:", done)
s.setitimer(s.ITIMER_REAL, 0)

print("pthread_kill callable:", callable(s.pthread_kill))
print("sigpending type:", type(s.sigpending()).__name__)
"#,
    );
}
