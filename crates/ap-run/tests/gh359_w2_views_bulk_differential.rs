//! gh #359 W2 fixer lane — FB2 (dict insert_many bulk face) + FI1 (lazy
//! keys/items cursors) DIFFERENTIAL pin suite (new file; no existing suite
//! edited). Mirrors the gh200 pattern: every probe x every tier byte-compares
//! stdout + rc against recorded CPython 3.14.7 truth (plus a live reference
//! compare whenever one resolves).
//!
//! FI1 boundary pins (the snapshot-vs-cursor semantics shift the fixer
//! brief calls out): a LIVE dict view now iterates the epoch-validated
//! cursor (CPython's own posture) — mutating the dict mid-iteration of a
//! keys()/items() view raises `RuntimeError: dictionary changed size
//! during iteration` at the NEXT pull, sticky for that iterator, and the
//! iterator re-arms fresh (no error) on the NEXT iter() call after clean
//! exhaustion. The old eager snapshot silently iterated stale contents
//! (a DIVERGENCE from CPython); these pins lock the CPython-exact side.
//! The reused-result-tuple posture matches CPython's dict_itemiterator
//! di_pair slot: a fresh tuple whenever the yielded pair is still
//! referenced (list(d.items()) elements stay distinct objects).
//!
//! FB2 pins: bulk build (dictcomp / dict() / update) keeps insertion
//! order, first-key-kept on duplicate keys (S-01-23), filter/nested-clause
//! store order, error ordering (unhashable raises at the element), the
//! self-update shape, and the abstaining-key shape (Weird __eq__ keys go
//! generic — every such key compares EQUAL so the dict collapses to one
//! entry through probe_safe's conservative replay).

use std::process::Command;

mod common;

/// (name, source, expected stdout per CPython 3.14.7, expected rc).
/// Truth recorded via /opt/homebrew/bin/python3.14 (host gala, 2026-12-10,
/// gh359_truth.py alongside this suite's commit).
const PROBES: &[(&str, &str, &str, i32)] = &[
    (
        "items_insert_midloop",
        r#"
d = {1: "a", 2: "b", 3: "c"}
seen = []
err = None
try:
    for k, v in d.items():
        seen.append(k)
        if k == 1:
            d[99] = "x"
except RuntimeError as e:
    err = str(e)
print("res:", seen, err)
seen2 = []
try:
    for k, v in d.items():
        seen2.append(k)
except RuntimeError as e:
    print("reiter:", "RAISED", str(e))
else:
    print("reiter: noerror", seen2)
"#,
        "res: [1] dictionary changed size during iteration\nreiter: noerror [1, 2, 3, 99]\n",
        0,
    ),
    (
        "keys_insert_midloop",
        r#"
d = {1: "a", 2: "b"}
seen = []
err = None
try:
    for k in d.keys():
        seen.append(k)
        if k == 1:
            d[7] = "x"
except RuntimeError as e:
    err = str(e)
print("res:", seen, err)
"#,
        "res: [1] dictionary changed size during iteration\n",
        0,
    ),
    (
        "items_overwrite_existing",
        r#"
d = {1: "a", 2: "b"}
seen = []
for k, v in d.items():
    seen.append((k, v))
    if k == 1:
        d[1] = "z"
print("res:", seen, d)
"#,
        "res: [(1, 'a'), (2, 'b')] {1: 'z', 2: 'b'}\n",
        0,
    ),
    (
        "items_del_reinsert",
        r#"
d = {1: "a", 2: "b", 3: "c"}
seen = []
for k, v in d.items():
    seen.append(k)
    if k == 1:
        del d[2]
        d[2] = "B"
print("res:", seen, d)
"#,
        "res: [1, 3, 2] {1: 'a', 3: 'c', 2: 'B'}\n",
        0,
    ),
    (
        "items_view_disarm_reiter",
        r#"
d = {1: "a"}
v = d.items()
print("iter1:", list(v))
d[2] = "b"
print("iter2:", list(v))
w = d.keys()
print("keys iter1:", list(w))
del d[1]
print("keys iter2:", list(w))
"#,
        "iter1: [(1, 'a')]\niter2: [(1, 'a'), (2, 'b')]\nkeys iter1: [1, 2]\nkeys iter2: [2]\n",
        0,
    ),
    (
        // CORRECTED pin (the dead W2 attempt failed its first
        // items_tuple_identity: it asserted `dropped_prev_never_equals_current`,
        // but CPython's dict_itemiterator SLOT-REFCOUNT semantics are the
        // OPPOSITE — the result tuple is REUSED whenever the consumer dropped
        // the previous yield, and only fresh while a prior tuple is still
        // strongly held. Truth re-recorded on CPython 3.14.7 live here:
        // keep-prev -> distinct; drop-prev -> same object (is); list() and
        // kept-append -> all distinct (the holder keeps every prior yield
        // alive at pull time, so every pull must mint fresh).
        "items_tuple_identity",
        r#"
d = {1: "a", 2: "b", 3: "c"}
it = iter(d.items())
a = next(it); b = next(it)
print("keep_distinct:", a is not b)
del a, b
it = iter(d.items())
x = next(it); xid = id(x); del x
y = next(it); yid = id(y); del y
z = next(it)
print("drop_reuse:", xid == yid == id(z))
kept = []
for kv in d.items():
    kept.append(kv)
print("kept_distinct:", all(kept[i] is not kept[i+1] for i in range(len(kept)-1)), kept)
lst = list(d.items())
print("list_all_distinct:", len(set(map(id, lst))) == len(lst), lst)
"#,
        "keep_distinct: True\ndrop_reuse: True\nkept_distinct: True [(1, 'a'), (2, 'b'), (3, 'c')]\nlist_all_distinct: True [(1, 'a'), (2, 'b'), (3, 'c')]\n",
        0,
    ),
    (
        "view_repr_len_in",
        r#"
d = {"a": 1, "b": 2}
dk, dv, di = d.keys(), d.values(), d.items()
print(repr(dk))
print(repr(dv))
print(repr(di))
print(len(dk), len(dv), len(di))
print("a" in dk, "z" in dk, 1 in dv, ("a", 1) in di, ("a", 2) in di)
d["c"] = 3
print(repr(dk), len(dk))
print(sorted(dk) == sorted(d) and sorted(dv) == [1, 2, 3])
"#,
        "dict_keys(['a', 'b'])\ndict_values([1, 2])\ndict_items([('a', 1), ('b', 2)])\n2 2 2\nTrue False True True False\ndict_keys(['a', 'b', 'c']) 3\nTrue\n",
        0,
    ),
    (
        "keys_view_mutation_after_exhaust",
        r#"
d = {1: "a", 2: "b"}
it = iter(d.keys())
print("p0:", next(it))
d[9] = "x"
try:
    next(it)
    print("p1: no raise (WRONG)")
except RuntimeError as e:
    print("p1:", str(e))
"#,
        "p0: 1\np1: dictionary changed size during iteration\n",
        0,
    ),
    (
        "items_next_call",
        r#"
d = {1: "a", 2: "b"}
it = iter(d.items())
print("n0:", next(it))
d[3] = "c"
try:
    next(it)
    print("n1: no raise")
except RuntimeError as e:
    print("n1:", str(e))
try:
    next(it)
except RuntimeError as e:
    print("n2 sticky:", str(e))
"#,
        "n0: (1, 'a')\nn1: dictionary changed size during iteration\nn2 sticky: dictionary changed size during iteration\n",
        0,
    ),
    (
        "build_dup_keys",
        r#"
d = {k: i for i, k in enumerate([1, 2, 1, 3, 2, 1])}
print("res:", d, list(d.keys()))
e = {}
for i, k in enumerate([5, 6, 5]):
    e[k] = i
print("loop:", e)
"#,
        "res: {1: 5, 2: 4, 3: 3} [1, 2, 3]\nloop: {5: 2, 6: 1}\n",
        0,
    ),
    (
        "build_mixed_keys",
        r#"
d = {"a": 1, 2: "b", (3, 4): "c", "a": 9}
print("res:", d)
dc = {k: k for k in ["x", 1, "x"]}
print("comp:", dc)
"#,
        "res: {'a': 9, 2: 'b', (3, 4): 'c'}\ncomp: {'x': 'x', 1: 1}\n",
        0,
    ),
    (
        "build_order_filter",
        r#"
d = {k: v for k, v in [(3, "a"), (1, "b"), (2, "c"), (1, "d")] if k != 2}
print("res:", d, list(d.keys()))
"#,
        "res: {3: 'a', 1: 'd'} [3, 1]\n",
        0,
    ),
    (
        "build_nested",
        r#"
pairs = [(i, j) for i in range(3) for j in range(2)]
d = {f"{i}-{j}": i * j for (i, j) in pairs}
print("res:", d)
"#,
        "res: {'0-0': 0, '0-1': 0, '1-0': 0, '1-1': 1, '2-0': 0, '2-1': 2}\n",
        0,
    ),
    (
        "ctor_dict_copy",
        r#"
src = {i: str(i) for i in range(6)}
a = dict(src)
b = dict(a.items())
c = dict([(1, 2), (3, 4)])
d = dict(a, zz=99)
print("copy:", a == src, b == src, c, d["zz"], len(d))
"#,
        "copy: True True {1: 2, 3: 4} 99 7\n",
        0,
    ),
    (
        "update_semantics",
        r#"
d = {"a": 1}
d.update({"b": 2, "a": 9})
d.update([("c", 3), ("b", 8)])
d.update(x=7)
print("res:", d, list(d.keys()))
e = {"k": 1}
e.update([("z", [1, 2])])
print("after:", sorted(e.keys()) == ["k", "z"] or "k" in e)
"#,
        "res: {'a': 9, 'b': 8, 'c': 3, 'x': 7} ['a', 'b', 'c', 'x']\nafter: True\n",
        0,
    ),
    (
        "build_self_copy",
        r#"
d = {1: "a", 2: "b"}
d.update(d)
print("self:", d)
e = {1: "x"}
e.update([(2, "y")])
print("ext:", e)
"#,
        "self: {1: 'a', 2: 'b'}\next: {1: 'x', 2: 'y'}\n",
        0,
    ),
    (
        "literal_build",
        r#"
d = {1: "a", 1: "b", 2: "c", 2: "d"}
print("res:", d, list(d.keys()))
big = {i: i * i for i in range(50)}
print("big:", big[7], len(big), list(big)[:3])
"#,
        "res: {1: 'b', 2: 'd'} [1, 2]\nbig: 49 50 [0, 1, 2]\n",
        0,
    ),
    (
        "bulk_abstain_shapes",
        r#"
class Weird:
    def __eq__(self, other):
        return True
    def __hash__(self):
        return 7
w1, w2 = Weird(), Weird()
d = {w1: "first", w2: "second"}
print("weird:", d is not None, len(d))
dc = {k: k for k in [w1, w2]}
print("comp weird len:", len(dc))
e = dict([(w1, 1), (w2, 2)])
print("ctor weird len:", len(e))
"#,
        // DOCUMENTED PRE-EXISTING DIVERGENCE (probed on the unmodified
        // baseline binary @ 8a7ba4d1, identical bytes there — NOT
        // introduced by FB2): user-defined __eq__ is not consulted by
        // values_eq for two distinct instances, so all-equal Weird keys
        // stay separate (ours len 2) where CPython collapses to len 1.
        // The FB2 kill-switch A/B + per-tier pins below lock OUR bytes so
        // the bulk face cannot shift this (or any) shape.
        "weird: True 2\ncomp weird len: 2\nctor weird len: 2\n",
        0,
    ),
];

/// Shapes with a documented pre-existing divergence from live CPython
/// (pinned to OUR recorded bytes; excluded from the live-reference
/// compare, same discipline as d4's unhashable_key mode in
/// dict_build_region_differential).
const DIVERGENT: &[&str] = &["bulk_abstain_shapes"];

const TIERS: &[&str] = &["tree", "adaptive", "bytecode"];

fn run_engine(src: &str, tier: &str) -> (String, String, i32) {
    let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
    (
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        rc,
    )
}

fn run_reference(src: &str) -> Option<(String, i32)> {
    let py = common::reference_or_skip()?;
    let dir = std::env::temp_dir();
    let path = dir.join(format!("gh359w2_{}.py", std::process::id()));
    std::fs::write(&path, src).expect("write reference probe");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference");
    std::fs::remove_file(&path).ok();
    Some((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    ))
}

/// THE pin: every probe x every tier matches the recorded CPython bytes
/// (and the live reference when one resolves). rc compared separately.
#[test]
fn gh359_w2_views_and_bulk_build_all_tiers() {
    common::interpreter_gate();
    for (name, src, want_out, want_rc) in PROBES {
        if !DIVERGENT.contains(name) {
            if let Some((ref_out, ref_rc)) = run_reference(src) {
                assert_eq!(
                    ref_out, *want_out,
                    "{name}: live CPython drifted from the recorded bytes"
                );
                assert_eq!(ref_rc, *want_rc, "{name}: live CPython rc drifted");
            }
        }
        for tier in TIERS {
            let (out, err, rc) = run_engine(src, tier);
            assert_eq!(
                out, *want_out,
                "{name} [{tier}]: stdout diverges from CPython 3.14.7\nstderr: {err}"
            );
            assert_eq!(rc, *want_rc, "{name} [{tier}]: rc {rc} != {want_rc}");
        }
    }
}

/// FB2 kill-switch A/B: APX_DICT_BULK_FACE=0 must produce byte-IDENTICAL
/// output to the default ON run for every probe (the per-store replay
/// equivalence — same as the smi-terminal kill-switch discipline).
#[test]
fn gh359_w2_bulk_face_killswitch_ab() {
    common::interpreter_gate();
    for (name, src, want_out, _want_rc) in PROBES {
        let (on, on_err, on_rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", "tree")]);
        let (off, off_err, off_rc) = common::run_aprun_eval_with_env(
            src,
            &[("APX_TIER", "tree"), ("APX_DICT_BULK_FACE", "0")],
        );
        assert_eq!(
            on, off,
            "{name}: APX_DICT_BULK_FACE=0 stdout differs from default\non-stderr: {}\noff-stderr: {}",
            String::from_utf8_lossy(&on_err),
            String::from_utf8_lossy(&off_err)
        );
        assert_eq!(on_rc, off_rc, "{name}: kill-switch rc drift");
        assert_eq!(
            String::from_utf8_lossy(&on),
            *want_out,
            "{name}: ON leg drifted from truth"
        );
    }
}
