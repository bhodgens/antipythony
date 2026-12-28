//! gh #639 follow-up — a USER `__hash__` return must be normalized through
//! the CPython PyHash face at EVERY builtin/lane, not leaked raw.
//!
//! CPython folds a tp_hash return through `long_hash` (2^61-1 modulo) and
//! remaps -1 → -2 (the dict-probe sentinel rule). Two call sites returned
//! the user override's int verbatim:
//!   1. `builtin_hash` (builtins.rs) never consulted the product
//!      user_hash_pub face at all — hash(C()) with `__hash__ = 2**70+5`
//!      printed the raw bigint 1180591620717411303429 where CPython answers
//!      517, and `__hash__ = -1` printed -1 where CPython answers -2.
//!   2. the tree-tier class_protocol_builtin "hash" arm (interp.rs)
//!      duplicated the consult pre-#635 and returned the override call's
//!      Ok(Value::Int) raw (same two divergences on that lane).
//! The gh #635 dict-lane consult (user_hash_pub) already normalizes
//! (hash_public_int / hash_i64), so the dict-key hash face is pinned here
//! too as the regression guard for the shared face.
//!
//! Matrix: {big-int override, -1 override, small-int control, bool
//! control, unhashable None-slot, __eq__-without-__hash__} x {hash() tree,
//! hash() bytecode, dict display build, dict subscript store, d[k] read}
//! — stdout byte-exact vs python3.14 (skips when it is unavailable;
//! AP_REQUIRE_REFERENCE=1 hard-fails instead).

mod common;

fn check(src: &str, tier: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let reference = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python")
        .stdout;
    let (ours, err, code) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
    assert_eq!(
        code,
        0,
        "tier {tier}: probe exited {code}\nstderr:\n{}",
        String::from_utf8_lossy(&err)
    );
    assert_eq!(
        reference,
        ours,
        "tier {tier}: stdout mismatch\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&reference),
        String::from_utf8_lossy(&ours)
    );
}

const HASH_BUILTIN_PROBE: &str = r#"
class Big:
    def __hash__(self): return 2**70 + 5
class NegOne:
    def __hash__(self): return -1
class Small:
    def __hash__(self): return 123
class Boolish:
    def __hash__(self): return True
print("big:", hash(Big()))
print("neg1:", hash(NegOne()))
print("small:", hash(Small()))
print("bool:", hash(Boolish()))
def probe(c):
    return hash(c)
print("in-def:", probe(NegOne()))
"#;

const DICT_LANE_PROBE: &str = r#"
class Big:
    def __hash__(self): return 2**70 + 5
class NegOne:
    def __hash__(self): return -1
b = Big()
n = NegOne()
d = {}
d[b] = "vb"
d[n] = "vn"
print("store:", len(d))
print("read-big:", d[b])
print("read-neg:", d[n])
print("contains:", b in d, n in d)
e = {b: 1, n: 2}
print("display:", sorted(e.values()))
print("get:", e.get(b), e.get(n, "miss"))
"#;

const UNHASHABLE_PROBE: &str = r#"
class NoHash:
    __hash__ = None
class EqOnly:
    def __eq__(self, other): return True
for c in (NoHash(), EqOnly()):
    try:
        hash(c)
        print("NO-RAISE")
    except TypeError as e:
        print("TypeError:", e)
"#;

#[test]
fn gh639_user_hash_wrap_tree() {
    common::interpreter_gate();
    check(HASH_BUILTIN_PROBE, "tree");
}

#[test]
fn gh639_user_hash_wrap_bytecode() {
    common::interpreter_gate();
    check(HASH_BUILTIN_PROBE, "bytecode");
}

#[test]
fn gh639_user_hash_wrap_dict_tree() {
    common::interpreter_gate();
    check(DICT_LANE_PROBE, "tree");
}

#[test]
fn gh639_user_hash_wrap_dict_bytecode() {
    common::interpreter_gate();
    check(DICT_LANE_PROBE, "bytecode");
}

#[test]
fn gh639_user_hash_unhashable_tree() {
    common::interpreter_gate();
    check(UNHASHABLE_PROBE, "tree");
}

#[test]
fn gh639_user_hash_unhashable_bytecode() {
    common::interpreter_gate();
    check(UNHASHABLE_PROBE, "bytecode");
}
