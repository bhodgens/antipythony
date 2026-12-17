//! gh #450: set/frozenset in-place ops (|= -= &= ^=) — CPython 3.14 truth
//! table, object identity, and the n5 poison repro, differential vs the
//! live python3.14 oracle.
//!
//! Bug: `x = set(); x |= frozenset([...])` rebound x to a FROZEN value
//! (the mixed binary result carried the legacy (Set,Set)->Set / else
//! Frozen type rule), so a later `x.add(...)` died with SystemError
//! "bad receiver for pydict fn add (recv=frozenset)" — the stage-1 wall
//! for pydantic_core's pure __init__.
//!
//! Truth table pinned here (live-probed on /opt/homebrew/bin/python3.14):
//!   set OP= (set|frozenset|dict_keys view)
//!       -> MUTATES the LHS storage, rebinds the SAME object (id stable),
//!          type stays set; aliases see the update.
//!   frozenset OP= anything
//!       -> no nb_inplace slot: falls back to binary x OP y, rebinds a
//!          FRESH frozenset (id NOT stable).
//!   binary set-algebra RESULT TYPE follows the LHS:
//!       set | frozenset -> set; frozenset | set -> frozenset (all four
//!       ops; the old rule made every mixed binary a frozenset).
//!   set *= set / set |= list / set |= str / set |= dict -> TypeError
//!     with the AUGSYMBOL in the message ("for |=:", not "for |:").
//!
//! Skips when python3.14 is unavailable; stdout must match byte-exactly.

use std::process::Command;

mod common;

fn ap_run_eval() -> String {
    common::ap_run_eval_bin().to_string_lossy().into_owned()
}

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh450_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
}

/// t1 — the exact gh #450 / n5 repro shape: the rebind must leave x a
/// working MUTABLE set (this is what made later .add SystemError).
#[test]
fn t1_n5_repro_shape() {
    assert_differential(
        r#"s = set()
s |= frozenset(["a"])
print("OR", type(s).__name__)
s.add("b")
print("ADD_OK", sorted(s))
t = set()
t -= frozenset(["a"])
print("SUB", type(t).__name__)
t.add("c")
print("ADD2_OK", sorted(t))
u = set(["x"])
u.discard("y")
print("DISCARD_OK", sorted(u))
"#,
        "n5",
    );
}

/// t2 — truth table: result TYPES + VALUES of the in-place family over
/// every OP x {set, frozenset} RHS (LHS per-case), and the same for the
/// binary ops (result type follows the LHS).
#[test]
fn t2_truth_table() {
    let src = r#"
S = lambda: set([1,2,3])
F = lambda: frozenset([1,2,3])

# binary: result type follows LHS
a = S() | S();  print("b set|s", type(a).__name__, sorted(map(str,a)))
a = S() | F();  print("b set|f", type(a).__name__, sorted(map(str,a)))
a = F() | S();  print("b f|s", type(a).__name__, sorted(map(str,a)))
a = F() | F();  print("b f|f", type(a).__name__, sorted(map(str,a)))
a = S() & set([2,3,4]); print("b set&s", type(a).__name__, sorted(map(str,a)))
a = S() & F();  print("b set&f", type(a).__name__, sorted(map(str,a)))
a = F() & S();  print("b f&s", type(a).__name__, sorted(map(str,a)))
a = S() - set([2]);     print("b set-s", type(a).__name__, sorted(map(str,a)))
a = F() - F();          print("b f-f", type(a).__name__, sorted(map(str,a)))
a = S() ^ set([3,4]);   print("b set^s", type(a).__name__, sorted(map(str,a)))
a = F() ^ F();          print("b f^f", type(a).__name__, sorted(map(str,a)))

# in-place: set LHS (mutates), frozenset LHS (fresh rebind)
x = S(); x |= S(); print("ip s|=s", type(x).__name__, sorted(map(str,x)))
x = S(); x |= F(); print("ip s|=f", type(x).__name__, sorted(map(str,x)))
x = F(); x |= S(); print("ip f|=s", type(x).__name__, sorted(map(str,x)))
x = F(); x |= F(); print("ip f|=f", type(x).__name__, sorted(map(str,x)))
x = S(); x -= F(); print("ip s-=f", type(x).__name__, sorted(map(str,x)))
x = F(); x -= S(); print("ip f-=s", type(x).__name__, sorted(map(str,x)))
x = S(); x &= F(); print("ip s&=f", type(x).__name__, sorted(map(str,x)))
x = F(); x &= S(); print("ip f&=s", type(x).__name__, sorted(map(str,x)))
x = S(); x ^= F(); print("ip s^=f", type(x).__name__, sorted(map(str,x)))
x = F(); x ^= S(); print("ip f^=s", type(x).__name__, sorted(map(str,x)))
"#;
    assert_differential(src, "truth_table");
}

/// t3 — object identity: set LHS keeps its object through every in-place
/// set op (CPython nb_inplace returns self); frozenset LHS falls back to
/// binary and gets a FRESH object.
#[test]
fn t3_identity() {
    // `keep` pins each old object so CPython cannot recycle its address
    // into the fresh rebind (id-reuse made naive identity checks flaky).
    let src = r#"
x = set([1,2,3]); keep = x; oid = id(x); y = frozenset([2,9]); z = set([2,9])
x |= y; print("s|=f same", id(x) == oid, type(x).__name__)
x |= z; print("s|=s same", id(x) == oid)
x -= z; print("s-=s same", id(x) == oid)
x &= z; print("s&=z same", id(x) == oid)
x ^= z; print("s^=z same", id(x) == oid)
f = frozenset([1,2,3]); keepf = f; fid = id(f)
f |= keepf; print("f|=f same", id(f) == fid, type(f).__name__)
f2 = frozenset([4,5,6]); keep2 = f2; fid2 = id(f2)
f2 |= z; print("f|=s same", id(f2) == fid2, type(f2).__name__)
g = frozenset([1,2,3]); keepg = g; gid = id(g)
g -= z; print("g-=s same", id(g) == gid, type(g).__name__)
"#;
    assert_differential(src, "identity");
}

/// t4 — aliasing: mutation must be visible through existing references
/// (rebinding a fresh object would silently break `b = a; b |= y`).
#[test]
fn t4_aliasing() {
    let src = r#"
a = set([1])
b = a
b |= frozenset([2])
print("alias_or", sorted(map(str, a)), b is a)
c = set([1,2])
d = c
d -= {2}
print("alias_sub", sorted(map(str, c)), d is c)
e = set([1,2])
g = e
g &= frozenset([2])
print("alias_and", sorted(map(str, e)), g is e)
h = set([1,2,3])
i = h
i ^= frozenset([3,4])
print("alias_xor", sorted(map(str, h)), i is h)
"#;
    assert_differential(src, "aliasing");
}

/// t5 — binary result type downstream: a mixed binary feeding a later
/// mutation (the actual pydantic_core poison shape).
#[test]
fn t5_binary_result_type() {
    let src = r#"
r = set([1,2]) | frozenset([3])
r.add(4)
print("post_add_or", type(r).__name__, sorted(map(str, r)))
r2 = set([1,2]) ^ frozenset([2])
r2.add(9)
print("post_add_xor", type(r2).__name__, sorted(map(str, r2)))
r3 = frozenset([1,2]) | set([3])
print("frozen_bin", type(r3).__name__, sorted(map(str, r3)))
"#;
    assert_differential(src, "bin_result");
}

/// t6 — TypeError family: unsupported RHS keeps CPython's AUGSYMBOL
/// phrasing ("for |=:" not "for |:").
#[test]
fn t6_typeerror_phrasing() {
    let src = r#"
m = set([1])
try:
    m |= [2,3]
except TypeError as e:
    print("TE_LIST", str(e))
m2 = set([1])
try:
    m2 |= "ab"
except TypeError as e:
    print("TE_STR", str(e))
m3 = set([1])
try:
    m3 |= {7: 0}
except TypeError as e:
    print("TE_DICT", str(e))
n = set([1])
try:
    n *= set([2])
except TypeError as e:
    print("MUL", str(e))
q = set([1])
try:
    q ^= 5
except TypeError as e:
    print("XOR", str(e))
fz = frozenset([1])
try:
    fz |= [2]
except TypeError as e:
    print("FZ_LIST", str(e))
"#;
    assert_differential(src, "te_phrasing");
}

/// t7 — self-operation and dict_keys view RHS (snapshot-before-write:
/// x |= x must not corrupt; set |= dict.keys() unions the keys).
#[test]
fn t7_self_and_views() {
    let src = r#"
x = set([1,2,3])
x |= x
print("self_or", type(x).__name__, sorted(map(str, x)))
y = set([1,2,3])
y &= y
print("self_and", type(y).__name__, sorted(map(str, y)))
d = {1: "a", 2: "b"}
s = set([5])
s |= d.keys()
print("ior_keys", type(s).__name__, sorted(map(str, s)))
s2 = set([1,2,3])
s2 -= d.keys()
print("isub_keys", type(s2).__name__, sorted(map(str, s2)))
"#;
    assert_differential(src, "self_views");
}

/// t8 — the downstream pattern that broke stage 1: build a set via
/// in-place union with a frozenset, then use every mutating method.
#[test]
fn t8_downstream_mutations() {
    let src = r#"
opts = set()
opts |= frozenset(["a", "b"])
opts.add("c")
opts.discard("a")
opts.update(frozenset(["d"]))
opts -= {"b"}
print("final", type(opts).__name__, sorted(opts))
print("in", "c" in opts, isinstance(opts, set))
"#;
    assert_differential(src, "downstream");
}
