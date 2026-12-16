//! gh #223: select.kqueue face (kevent + kqueue + the missing KQ_*/POLL*/
//! PIPE_BUF constants) — byte-exact differential vs CPython 3.14.7 on this
//! host (darwin: kqueue(2) EXISTS here, so every control() round-trip is
//! probed LIVE on real pipe fds on BOTH interpreters).
//!
//! PLATFORM GATE (gh #338/gh #212 class): every test here is
//! #[cfg(target_os = "macos")] - kqueue(2) is BSD/darwin-only (linux has
//! epoll), the recorded PIPE_BUF/POLL* band is the darwin values, and the
//! linux reference serves its own band (PIPE_BUF 4096, POLLMSG/POLLRDHUP).
//! Run 49732564652 exposed the suite on the ubuntu runner.
//!
//! Gates:
//!   1. constant values — every KQ_*/POLL*/PIPE_BUF name present on
//!      CPython-darwin exists with the identical int value;
//!   2. kevent construction — positional, keyword, defaults, repr (hex
//!      unsigned rendering), attr mutation visibility, structural ==,
//!      unhashable, and the exact error texts for str ident / str filter /
//!      negative ident;
//!   3. control() round-trip — register on a pipe read end, write, wake,
//!      returned kevent fields (ident/filter/flags/fflags/data), EOF
//!      flags after writer close, KQ_EV_DELETE cycle, re-ADD idempotence,
//!      udata intptr round-trip, timeout=None/float/0, tuple changelist;
//!   4. error paths — closed ValueError (control + fileno), idempotent
//!      double close, negative max_events, huge max_events OverflowError,
//!      non-kevent changelist TypeError, non-number timeout TypeError;
//!   5. selectors.DefaultSelector is KqueueSelector and fires through the
//!      real kqueue face.
//!
//! Byte-exactness posture: outputs where both interpreters print the same
//! bytes are asserted byte-equal; kqueue object reprs embed a live ADDRESS
//! (`<select.kqueue object at 0x...>`) and are masked to the prefix (the
//! memoryview `<memory at 0x>` posture). Skips when python3.14 is
//! unavailable; the interpreter side runs under the OOM fence + the
//! suite-level single-tenancy gate (common::interpreter_gate).

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

mod common;

static CASE_SEQ: AtomicU64 = AtomicU64::new(0);

fn case_path(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("gh223:time")
        .as_nanos() as u64;
    std::env::temp_dir().join(format!(
        "ap_gh223_{}_{:x}.py",
        tag,
        nanos ^ (std::process::id() as u64) << 32 ^ CASE_SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

fn ap_run_eval() -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    common::helper_bin::target_root_from(
        std::env::var_os("CARGO_TARGET_DIR")
            .map(std::path::PathBuf::from)
            .as_deref(),
        &std::env::current_dir().unwrap_or_else(|_| root.clone()),
        &root,
    )
    .join("debug/ap-run-probe")
    .to_string_lossy()
    .into_owned()
}

/// Run `src` under BOTH interpreters (reference by absolute path, our side
/// under the fence); assert identical stdout + exit code 0.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let tmp = case_path("d");
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "ap-run failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert!(
        expected.status.success(),
        "reference failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "stdout mismatch"
    );
}

/// Assert stdout EQUAL after masking `at 0x<addr>` (address-bearing object
/// reprs — the same probe must otherwise be byte-identical on both sides).
fn assert_differential_mask_addr(src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let tmp = case_path("m");
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(actual.status.success(), "ap-run failed (masked case)");
    let mask = |b: &[u8]| -> String {
        let s = String::from_utf8_lossy(b).into_owned();
        // Mask " at 0x<hex>" in kqueue object reprs.
        let mut out = String::new();
        let mut rest = s.as_str();
        while let Some(i) = rest.find(" at 0x") {
            out.push_str(&rest[..i]);
            out.push_str(" at 0xADDR");
            rest = &rest[i + 6..];
            // consume the hex run
            let end = rest
                .find(|c: char| !c.is_ascii_hexdigit())
                .unwrap_or(rest.len());
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    };
    assert_eq!(
        mask(&actual.stdout),
        mask(&expected.stdout),
        "masked mismatch"
    );
}

// ---------------------------------------------------------------------------
// Gate 1: constants
// ---------------------------------------------------------------------------

#[test]
#[cfg(target_os = "macos")]
fn gh223_constants_byte_exact() {
    assert_differential(
        r#"
import select
names = sorted(n for n in dir(select)
               if n.startswith(("KQ_", "POLL")) or n == "PIPE_BUF")
for n in names:
    print(n, repr(getattr(select, n)))
"#,
    );
}

// ---------------------------------------------------------------------------
// Gate 2: kevent construction / repr / eq / unhashable / error texts
// ---------------------------------------------------------------------------

#[test]
#[cfg(target_os = "macos")]
fn gh223_kevent_construction() {
    assert_differential(
        r#"
import select
ev = select.kevent(1, select.KQ_FILTER_READ, select.KQ_EV_ADD)
print("pos:", repr(ev))
ev2 = select.kevent(ident=5, filter=select.KQ_FILTER_WRITE,
                    flags=select.KQ_EV_ADD | select.KQ_EV_ONESHOT,
                    fflags=7, data=9, udata=42)
print("kw:", repr(ev2))
print("attrs:", ev.ident, ev.filter, ev.flags, ev.fflags, ev.data, ev.udata)
ev3 = select.kevent(3, -1)
print("dflt:", repr(ev3), ev3.flags, ev3.fflags, ev3.data, ev3.udata)
evA = select.kevent(1, -1, 1)
evB = select.kevent(1, -1, 1)
print("eq:", evA == evB, evA != evB, evA == 42, evA != 42)
mut = select.kevent(1, -1, 1)
mut.ident = 2
print("mut:", repr(mut))
mut2 = select.kevent(1, -1, 1)
mut2.ident = 2
print("eq_mut:", mut == mut2)
print("big:", repr(select.kevent(2**31 + 5, -1, 0, 0, 2**33, 0)))
print("eof_repr:", repr(select.kevent(1, -1, select.KQ_EV_ADD | select.KQ_EV_EOF)))
try:
    select.kevent("x", -1)
except TypeError as e:
    print("ident_str:", e)
try:
    select.kevent(1, "x")
except TypeError as e:
    print("filter_str:", e)
try:
    select.kevent(1, -1, "x")
except TypeError as e:
    print("flags_str:", e)
try:
    select.kevent(-1, -1)
except ValueError as e:
    print("neg_ident:", e)
try:
    hash(evA)
except TypeError as e:
    print("hash_err:", e)
try:
    select.kevent(1, -1, 1, 0, 0, 0, 7)
except TypeError as e:
    print("argcount:", e)
"#,
    );
}

// ---------------------------------------------------------------------------
// Gate 3: control() round-trip on real pipes (live on BOTH interpreters)
// ---------------------------------------------------------------------------

#[test]
#[cfg(target_os = "macos")]
fn gh223_control_roundtrip() {
    assert_differential(
        r#"
import select, os
r, w = os.pipe()
kq = select.kqueue()
ev = select.kevent(r, select.KQ_FILTER_READ, select.KQ_EV_ADD)
ret = kq.control([ev], 0, 0)
print("reg:", ret, type(ret).__name__)
os.write(w, b"x")
events = kq.control(None, 4, 0)
print("n:", len(events))
e0 = events[0]
print("fields:", e0.ident, e0.filter, e0.flags, e0.fflags, e0.data)
print("repr:", repr(e0))
print("udata_rt:", end=" ")
kq.control([select.kevent(r, select.KQ_FILTER_READ, select.KQ_EV_ADD, 0, 0, 12345)], 0, 0)
os.write(w, b"k")
got = kq.control(None, 1, 1)
print(got[0].udata, repr(got[0]))
os.close(w)
eof = kq.control(None, 4, 0)
print("eof:", eof[0].flags, eof[0].data, repr(eof[0]))
evdel = select.kevent(r, select.KQ_FILTER_READ, select.KQ_EV_DELETE)
print("del:", kq.control([evdel], 0, 0))
print("readd:", kq.control([select.kevent(r, select.KQ_FILTER_READ, select.KQ_EV_ADD)], 0, 0))
print("tuple_cl:", kq.control((select.kevent(r, -1, 1),), 0, 0))
print("timeout0:", kq.control(None, 4, 0))
os.close(r)
kq.close()
print("closed_attr:", kq.closed)
"#,
    );
}

/// control() timeout/error paths — same probing shape, ValueError/
/// OverflowError/TypeError texts byte-identical.
#[test]
#[cfg(target_os = "macos")]
fn gh223_control_errors() {
    assert_differential(
        r#"
import select, os
r, w = os.pipe()
kq = select.kqueue()
ev = select.kevent(r, select.KQ_FILTER_READ, select.KQ_EV_ADD)
kq.control([ev], 0, 0)
print("t0_empty_or_event:", kq.control(None, 4, 0))
os.write(w, b"q")
print("after_write:", len(kq.control(None, 4, 5)))
try:
    kq.control(None, 1, "x")
except TypeError as e:
    print("timeout_str:", e)
try:
    kq.control(None, -1, 0)
except ValueError as e:
    print("neg_max:", e)
try:
    kq.control(None, 10**12, 0)
except OverflowError as e:
    print("huge_max:", e)
try:
    kq.control([1], 1, 0)
except TypeError as e:
    print("changelist_str:", e)
try:
    kq.control(None, 1, -1)
except ValueError as e:
    print("neg_timeout:", e)
os.close(r); os.close(w)
kq.close()
kq.close()  # idempotent
print("double_close: ok")
try:
    kq.control(None, 1, 0)
except ValueError as e:
    print("closed_control:", e)
try:
    kq.fileno()
except ValueError as e:
    print("closed_fileno:", e)
print("closed_after:", kq.closed)
"#,
    );
}

// ---------------------------------------------------------------------------
// Gate 4: kqueue object repr (address-masked), fileno, no context manager
// ---------------------------------------------------------------------------

#[test]
#[cfg(target_os = "macos")]
fn gh223_kqueue_object_face() {
    assert_differential_mask_addr(
        r#"
import select, os
kq = select.kqueue()
print("repr:", repr(kq))
print("fileno_is_int:", isinstance(kq.fileno(), int), kq.fileno() >= 0)
print("closed_initial:", kq.closed)
kq.close()
print("closed_final:", kq.closed)
print("repr_closed:", repr(kq))
try:
    with select.kqueue() as k2:
        pass
except TypeError as e:
    print("ctx:", e)
try:
    len(select.kevent(1, -1, 1))
except TypeError as e:
    print("len_err:", e)
"#,
    );
}

// ---------------------------------------------------------------------------
// Gate 5: selectors.DefaultSelector routes through the real kqueue face
// ---------------------------------------------------------------------------

#[test]
#[cfg(target_os = "macos")]
fn gh223_selectors_default_kqueue() {
    assert_differential(
        r#"
import selectors, os
print("DefaultSelector:", selectors.DefaultSelector.__name__)
s = selectors.DefaultSelector()
r, w = os.pipe()
key = s.register(r, selectors.EVENT_READ)
print("fileno_ok:", s.fileno() >= 0)
os.write(w, b"a")
fired = s.select(0.1)
print("fired:", len(fired), fired[0][0].fd, fired[0][1])
s.unregister(r)
os.close(r); os.close(w)
s.close()
print("done")
"#,
    );
}
