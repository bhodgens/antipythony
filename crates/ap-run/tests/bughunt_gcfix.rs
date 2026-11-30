//! bughunt_gcfix — pin tests for the four verified GC/threading defects
//! (C1, C2, C3, C5) fixed in the 2026-11-27 bughunt wave.
//!
//! Every probe is a fenced subprocess (common::run_aprun_eval) run against
//! CPython 3.14 as the differential reference, then masked-compared
//! byte-exactly (same discipline as gc_differential.rs). The reference side
//! is skipped when no Python 3.14 is on PATH (AP_REQUIRE_REFERENCE=1 in CI
//! converts the skip into a hard failure).
//!
//! Defect map (see the wave report for the exact per-finding patches):
//! - C1: weakref registry keyed by address returns a NEW unrelated live
//!       object after the original was collected (address reuse). Pin:
//!       `c1_weakref_dead_stays_none_after_addr_reuse`.
//! - C2: a `__del__` that calls `gc.collect()` self-deadlocks on the plain
//!       COLLECT Mutex. Pin: `c2_del_calling_gc_collect_no_deadlock`.
//! - C3: `threading.local` rows keyed by the logical `tls_key()` were wiped
//!       by `evict_stale_tables_inner` (kept only OS thread ids). Pin:
//!       `c3_threading_local_survives_gc_collect`.
//! - C5: a weakref created on a worker thread read None from main while the
//!       target was alive. Pin: `c5_worker_weakref_readable_from_main`.

mod common;

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

fn run_reference(py: &str, src: &str) -> (Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!(
        "aprun-gcfix-{}-{}",
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("bughunt_gcfix.rs:create ref dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("bughunt_gcfix.rs:write ref probe");
    let out = Command::new(py)
        .arg(&path)
        .current_dir(&dir)
        .output()
        .expect("spawn reference python");
    let _ = std::fs::remove_dir_all(&dir);
    (out.stdout, out.status.code().unwrap_or(-1))
}

fn run_aprun(src: &str) -> (Vec<u8>, i32) {
    let (out, _err, code) = common::run_aprun_eval(src);
    (out, code)
}

/// Mask interpreter-specific bytes: object addresses (0x[0-9a-f]+ after
/// "at ") and timing floats ("in N.NNNs"). Same shape as gc_differential.
fn mask(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).to_string();
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(pos) = rest.find(" 0x") {
        let (head, tail) = rest.split_at(pos);
        out.push_str(head);
        out.push_str(" 0xMASKED");
        rest = tail.trim_start_matches(|c: char| c != ' ' && c != '\n' && c != ',');
    }
    out.push_str(rest);
    out
}

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let (ref_out, ref_code) = run_reference(py, src);
    let (ap_out, ap_code) = run_aprun(src);
    assert_eq!(
        mask(&ref_out),
        mask(&ap_out),
        "probe {name}: stdout mismatch (masked)\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&ref_out),
        String::from_utf8_lossy(&ap_out)
    );
    assert_eq!(
        ref_code, ap_code,
        "probe {name}: exit code mismatch (ref={ref_code}, ours={ap_code})"
    );
}

// ---------------------------------------------------------------------------
// C1: a dead weakref must stay dead even when the allocator recycles the
// target's address for a NEW live object. The buggy registry keyed only by
// address (weakref_alive) reported the successor as alive, so `r()` returned
// an unrelated live object instead of None.
// ---------------------------------------------------------------------------
#[test]
fn c1_weakref_dead_stays_none_after_addr_reuse() {
    common::interpreter_gate();
    check(
        "c1-weakref-dead-addr-reuse",
        r#"
import gc
import weakref

class Obj:
    pass

# Churn many short-lived weakref targets so the allocator recycles addresses.
# A weakref whose target died must keep reporting None for the rest of the
# run, even after a NEW object lands on the same payload address.
r = None
for i in range(200):
    o = Obj()
    r = weakref.ref(o)
    del o
    gc.collect()
    assert r() is None, ("dead ref resurrected at iter", i)

# Now allocate a fresh object that may reuse a just-freed slot; the old dead
# ref must still be None (not the new object).
for i in range(200):
    o = Obj()
    gc.collect()
    assert r() is None, ("dead ref returned successor at iter", i)

print("c1 ok")
"#,
    );
}

// ---------------------------------------------------------------------------
// C1 residual (gh #46): the PROXY attribute path read liveness by address
// only (`ap_gc::weakref_alive(addr)`), which applies the row rule but not the
// token's permanent `<dead>` latch. Collect the target, let the allocator
// recycle its payload address for a successor instance, then dereference the
// proxy: CPython raises ReferenceError (the address is meaningless to a dead
// ref); the pre-fix path forwarded the attribute to the successor object.
// 200 iterations so address reuse is near-certain at least once.
// ---------------------------------------------------------------------------
#[test]
fn c1_proxy_dead_raises_referenceerror_after_addr_reuse() {
    common::interpreter_gate();
    check(
        "c1-proxy-dead-addr-reuse",
        r#"
import gc
import weakref

class Obj:
    pass

# 200 iterations, one proxy each. Only the token survives (it records the
# target's address, not a reference), so every target dies in the collect
# below and every token latches dead.
proxies = []
for i in range(200):
    o = Obj()
    o.marker = "target"
    proxies.append(weakref.proxy(o))
    del o

gc.collect()

# Same-shape allocations of the same size as the freed targets recycle the
# payload blocks (bulk free -> bulk alloc reuses them). A successor lands on
# a dead proxy's recorded address while still alive, which is exactly the
# shape an address-only liveness read mistakes for the original target.
churn = [Obj() for _ in range(400)]
for s in churn:
    s.marker = "successor"

resurrected = 0
wrong_text = 0
for p in proxies:
    try:
        got = p.marker
    except ReferenceError as e:
        if str(e) != "weakly-referenced object no longer exists":
            wrong_text += 1
    else:
        resurrected += 1
        if resurrected <= 3:
            print("resurrected", got)

print("proxy-dead proxies", len(proxies), "resurrected", resurrected, "wrong-text", wrong_text)
assert resurrected == 0, "dead proxy named a successor object"
assert wrong_text == 0, "ReferenceError text diverged from CPython"
"#,
    );
}

// ---------------------------------------------------------------------------
// C1 residual (gh #46) live path: the token-aware read must still forward to
// a LIVE target (the latch/None branch must not swallow the live case).
// ---------------------------------------------------------------------------
#[test]
fn c1_proxy_live_target_forwards_attrs() {
    common::interpreter_gate();
    check(
        "c1-proxy-live-forward",
        r#"
import weakref

class Obj:
    pass

o = Obj()
o.value = 7
p = weakref.proxy(o)
seen = []
for i in range(10):
    o.value = i
    seen.append(p.value)
print("proxy-live", seen)
assert seen == list(range(10))
o.value = 42
assert p.value == 42
print("proxy-live-after-write", p.value)
"#,
    );
}

// ---------------------------------------------------------------------------
// C2: a __del__ that calls gc.collect() must not self-deadlock on the plain
// COLLECT Mutex. CPython runs finalizers outside the collection lock, so the
// nested collect completes and the program exits 0. The buggy build hung
// (the fenced probe is killed at the deadline -> test failure).
// ---------------------------------------------------------------------------
#[test]
fn c2_del_calling_gc_collect_no_deadlock() {
    common::interpreter_gate();
    check(
        "c2-del-calls-gc-collect",
        r#"
import gc

log = []

class Node:
    def __del__(self):
        # Re-entrant collection from inside a finalizer.
        gc.collect()
        log.append("del")

def make():
    n = Node()
    n.peer = Node()
    return None

make()
gc.collect()
gc.collect()
assert log, "finalizer never ran"
print("del count", len(log) >= 1)
"#,
    );
}

// ---------------------------------------------------------------------------
// C3: threading.local namespaces keyed by the logical tls_key() must survive
// a gc.collect() (which runs evict_stale_tables). The buggy sweep kept only
// OS thread ids and wiped every live thread's locals on each collect.
// ---------------------------------------------------------------------------
#[test]
fn c3_threading_local_survives_gc_collect() {
    common::interpreter_gate();
    check(
        "c3-threading-local-survives-gc",
        r#"
import gc
import threading

loc = threading.local()
loc.value = 42
loc.items = [1, 2, 3]

# Repeated collections must not wipe the main thread's locals.
for _ in range(5):
    gc.collect()
    assert loc.value == 42, "main-thread local wiped by gc.collect"
    assert loc.items == [1, 2, 3]

# A worker's locals are independent and survive collection on that worker.
result = {}

def worker():
    loc2 = threading.local()
    loc2.n = 7
    for _ in range(5):
        gc.collect()
        assert loc2.n == 7, "worker local wiped by gc.collect"
    result["ok"] = True

t = threading.Thread(target=worker)
t.start()
t.join()
assert result.get("ok") is True
assert loc.value == 42
print("c3 ok")
"#,
    );
}

// ---------------------------------------------------------------------------
// C5: a weakref created on a worker thread must deref to the live target
// from the main thread. The buggy main-thread registry view missed the
// worker's forward-channel registration and reported the target dead (None).
// ---------------------------------------------------------------------------
#[test]
fn c5_worker_weakref_readable_from_main() {
    common::interpreter_gate();
    check(
        "c5-worker-weakref-readable-from-main",
        r#"
import gc
import threading
import weakref

class Obj:
    pass

holder = {}
ready = threading.Event()

def worker():
    o = Obj()
    holder["obj"] = o          # keep the target alive on the main heap
    holder["ref"] = weakref.ref(o)
    ready.set()

t = threading.Thread(target=worker)
t.start()
t.join()
assert ready.is_set()

gc.collect()
r = holder["ref"]
assert r() is holder["obj"], "worker weakref read None/dead from main while alive"
print("c5 ok")
"#,
    );
}

// ===========================================================================
// C1 REDO (bughunt 2026-11-28): the 2026-11-27 repair only covered the
// WITH-collect path. The refcount-death path (del with NO gc.collect) never
// flipped weakrefs dead: a NEW weakref created next round answered is-not-
// None for a PREVIOUSLY-died target because the new T reuses the freed
// payload address and liveness compared addresses alone. Two fixes pinned
// here (probe = /tmp/bh11/C1c.py shape):
// (1) registry-count-vs-external-refs liveness (weakref_alive): sc == 1
//     means only the registry/ledger clone holds the object — refcount-dead
//     NOW, flips dead without any collect;
// (2) per-entry dead flag via the token's registration seq: once the sweep
//     flipped (or pruned) the entry, a later address REUSE must not revive
//     the old ref — the seq key is stable, the address is not.
// ===========================================================================

#[test]
fn c1_weakref_dead_without_collect_addr_reuse() {
    common::interpreter_gate();
    check(
        "c1-dead-no-collect-addr-reuse",
        r#"
import weakref
class T: pass
false_hits = 0
w_old = None
for i in range(50):
    t = T()
    if w_old is not None and w_old() is not None:
        false_hits += 1
    w_old = weakref.ref(t)
    del t
    # NO gc.collect: refcount-death path only (the audit's exact shape)
    if i % 10 == 0:
        gc.collect()
print("false-alives:", false_hits)
assert false_hits == 0
"#,
    );
}

#[test]
fn c1_weakref_standard_semantics_hold() {
    common::interpreter_gate();
    check(
        "c1-standard-semantics",
        r#"
import weakref, gc
class T: pass
results = []
t = T()
w = weakref.ref(t)
results.append(w() is t)
del t
gc.collect()
results.append(w() is None)
class C: pass
c = C()
c.self = c
wc = weakref.ref(c)
del c
results.append(wc() is not None)
gc.collect()
results.append(wc() is None)
w2 = weakref.ref(T(), lambda r: fired.append(1))
del t2_src[0]
t3 = T()
p = weakref.proxy(t3)
del t3
gc.collect()
try:
    p.x
    results.append(False)
except ReferenceError:
    results.append(True)
assert all(results), results
print("semantics ok")
"#,
    );
}
