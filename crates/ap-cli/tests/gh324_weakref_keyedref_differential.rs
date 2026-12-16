//! gh #324: weakref face gaps vs CPython 3.14 — the KeyedRef native-base
//! __new__ seam. The vendored weakref.py's `class KeyedRef(ref)` chains
//! __new__ through `ref.__new__(cls, ob, cb)` which resolved to
//! object.__new__; the allocated instance lost the callable-ref surface
//! ("'KeyedRef' object is not callable"). The seam now registers the real
//! weakref entry with the ALLOCATED SUBCLASS INSTANCE as the token, and
//! WeakValueDictionary flips to the vendored class (real KeyedRef values).
//!
//! Differential vs CPython 3.14 (byte-exact stdout + exit code).

mod common;

fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_gh324_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(bin).arg(&tmp));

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
        expected_out,
        actual_out,
        "stdout mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn gh324_keyedref_seam_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import weakref, gc
class K: pass
k = K()
# direct ref subclass with a vendored-shaped __new__ (KeyedRef's body)
class KR(weakref.ref):
    def __new__(cls, ob, cb, key):
        self = weakref.ref.__new__(cls, ob, cb)
        self.key = key
        return self
    def __init__(self, ob, cb, key):
        pass
x = KR(k, lambda r: None, "a")
print(type(x).__name__, x.key)
print(x() is k)
del k
gc.collect()
print(x() is None)
# WeakValueDictionary stores real KeyedRef values
wd = weakref.WeakValueDictionary()
k2 = K()
wd["a"] = k2
r = wd.data["a"]
print(type(r).__name__, r.key, r() is k2)
print(sorted(wd.keys()), wd["a"] is k2)
del k2
gc.collect()
print(r() is None, len(wd), list(wd.items()))
# WeakKeyDictionary round trip
wk = weakref.WeakKeyDictionary()
kk = K()
wk[kk] = 1
print(wk[kk], len(wk))
del kk
gc.collect()
print(len(wk))
# WeakMethod callable surface
class C:
    def m(self):
        return 42
c = C()
wm = weakref.WeakMethod(c.m)
print(wm() is not None and wm()() == 42)
del c
gc.collect()
print(wm() is None)
"#,
    );
}
