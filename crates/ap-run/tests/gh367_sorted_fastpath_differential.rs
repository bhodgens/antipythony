//! gh #367 SB1 fixer lane — sorted() Value::List fast-path DIFFERENTIAL
//! pin suite (new file; no existing suite edited). Mirrors the gh359
//! discipline: every probe byte-compares stdout + rc against recorded
//! CPython 3.14.7 truth (plus a live reference compare when one resolves).
//!
//! Coverage: empty/1-element/large lists, key=, reverse=, combined,
//! stability (equal-key input order both directions), nested-value lists
//! (shallow-copy identity — sorted() shares inner objects exactly as
//! CPython does), mutation-after-sorted isolation, key-call reentrant
//! mutation of the SOURCE (sorted snapshots first, like CPython), generic
//! route neutrality (generator/iterator/map/dict/str/tuple/range/set/
//! frozenset still byte-identical), unboxed-Smi interaction incl.
//! append/set_at demotion followed by sorted(), mixed-numeric/NaN total
//! order, error texts, list-subclass routes.

use std::process::Command;

mod common;

/// (name, source, expected stdout per CPython 3.14.7, expected rc).
/// Truth recorded via /opt/homebrew/bin/python3.14 (host gala, 2026-12-11,
/// generator: scripts/gh367_gen_pins.py alongside this suite's commit).
/// EXCEPTION: `subclass_iter_override` is a DIVERGENT leg — pinned to the
/// engine's PRE-EXISTING bytes (base binary f4d088d2), excluded from the
/// live-reference compare (gh359 DIVERGENT discipline).
const PROBES: &[(&str, &str, &str, i32)] = &[
    (
        "empty",
        r#"

print(sorted([]))
print(sorted([], reverse=True))
print(sorted([], key=len))
x = []
print(sorted(x) is x, sorted(x) == x)
"#,
        "[]\n[]\n[]\nFalse True\n",
        0,
    ),
    (
        "single",
        r#"

print(sorted([42]))
print(sorted([42], reverse=True))
print(sorted(['a'], key=str.upper))
"#,
        "[42]\n[42]\n['a']\n",
        0,
    ),
    (
        "large_seeded",
        r#"

import random
rng = random.Random(0xC0FFEE)
data = [rng.randrange(0, 1 << 62) for _ in range(20000)]
s = sorted(data)
print(len(s), s[0], s[-1], s[9999], sum(x % 1000 for x in s))
print(s == sorted(sorted(data)))
# multiset identity via a manual dict count (Counter.__eq__ has a
# PRE-EXISTING divergence on this engine — base binary fails it too,
# unrelated to sorted; kept out of this suite's scope).
def counts(xs):
    d = {}
    for x in xs:
        d[x] = d.get(x, 0) + 1
    return d
print(counts(s) == counts(data))
"#,
        "20000 352112559677949 4611575410723876502 2342748409742412498 9955986\nTrue\nTrue\n",
        0,
    ),
    (
        "key_reverse_combined",
        r#"

words = ['Banana', 'apple', 'CHERRY', 'date', 'Apple', 'elderberry']
print(sorted(words))
print(sorted(words, key=str.lower))
print(sorted(words, reverse=True))
print(sorted(words, key=str.lower, reverse=True))
print(sorted(words, key=len, reverse=True))
print(sorted(words, key=len))
pairs = [(1, 'a'), (1, 'b'), (2, 'c'), (1, 'd'), (0, 'e'), (2, 'f')]
print(sorted(pairs, key=lambda t: t[0]))
print(sorted(pairs, key=lambda t: t[0], reverse=True))
"#,
        "['Apple', 'Banana', 'CHERRY', 'apple', 'date', 'elderberry']\n['apple', 'Apple', 'Banana', 'CHERRY', 'date', 'elderberry']\n['elderberry', 'date', 'apple', 'CHERRY', 'Banana', 'Apple']\n['elderberry', 'date', 'CHERRY', 'Banana', 'apple', 'Apple']\n['elderberry', 'Banana', 'CHERRY', 'apple', 'Apple', 'date']\n['date', 'apple', 'Apple', 'Banana', 'CHERRY', 'elderberry']\n[(0, 'e'), (1, 'a'), (1, 'b'), (1, 'd'), (2, 'c'), (2, 'f')]\n[(2, 'c'), (2, 'f'), (1, 'a'), (1, 'b'), (1, 'd'), (0, 'e')]\n",
        0,
    ),
    (
        "stability_ties",
        r#"

items = [(2, 'x'), (1, 'y'), (2, 'z'), (1, 'w'), (3, 'v'), (2, 'u')]
print(sorted(items, key=lambda t: t[0]))
print(sorted(items, key=lambda t: t[0], reverse=True))
# equal-key order must be input order in BOTH directions (CPython
# list.sort reverses keys array pre-merge, 2RESID-B discipline)
from collections import Counter
c = Counter(['a','b','a','c','b','a','d'])
print([k for k, _ in c.most_common()])
"#,
        "[(1, 'y'), (1, 'w'), (2, 'x'), (2, 'z'), (2, 'u'), (3, 'v')]\n[(3, 'v'), (2, 'x'), (2, 'z'), (2, 'u'), (1, 'y'), (1, 'w')]\n['a', 'b', 'c', 'd']\n",
        0,
    ),
    (
        "nested_values",
        r#"

inner_a = [3, 30]
inner_b = [1, 2]
outer = [inner_a, inner_b, [], [1]]
s = sorted(outer)
print(s)
print(s[0] is inner_b, s[1] is inner_b or s[1] is inner_a or s[1] is [])
print(any(x is inner_a for x in s), any(x is inner_b for x in s))
print(len(s), len(outer))
outer.append([9])
print(len(s), len(outer))
t = sorted(outer, key=len)
print(t)
m = sorted([{'k': 2}, {'k': 1}], key=lambda d: d['k'])
print(m)
nested_tuple = sorted([(2, [1]), (1, [9, 9])])
print(nested_tuple)
"#,
        "[[], [1], [1, 2], [3, 30]]\nFalse False\nTrue True\n4 4\n4 5\n[[], [1], [9], [3, 30], [1, 2]]\n[{'k': 1}, {'k': 2}]\n[(1, [9, 9]), (2, [1])]\n",
        0,
    ),
    (
        "mutation_isolation",
        r#"

l = [5, 3, 9, 1]
s = sorted(l)
l.append(0)
l[0] = -7
print(s, l)
d = sorted(l)
l.clear()
print(d, l)
# rebind elements, not just grow
m = [2, 2, 1]
e = sorted(m)
m[1] = 99
m.reverse()
print(e, m)
"#,
        "[1, 3, 5, 9] [-7, 3, 9, 1, 0]\n[-7, 0, 1, 3, 9] []\n[1, 2, 2] [1, 99, 2]\n",
        0,
    ),
    (
        "key_reentrant_mutation",
        r#"

src = [3, 1, 2]
calls = []
def k(x):
    calls.append(x)
    if x == 1:
        src.append(999)
        src[0] = -5
    return x
out = sorted(src, key=k)
print(out)
print(src)
print(sorted(src, key=k))
"#,
        "[1, 2, 3]\n[-5, 1, 2, 999]\n[-5, 1, 2, 999]\n",
        0,
    ),
    (
        "generic_route_neutral",
        r#"

print(sorted(x for x in [3, 1, 2]))
print(sorted(iter([5, 2, 8])))
print(sorted(map(str.upper, ['b', 'a', 'c'])))
print(sorted(zip([2, 1], ['b', 'a'])))
print(sorted({'z': 1, 'a': 2}))
print(sorted({'z': 1, 'a': 2}.items()))
print(sorted([3, 1].__iter__()))
print(sorted('hello world'))
print(sorted((4, 1, 3)))
print(sorted(range(10, 0, -1)))
print(sorted({5, 2, 9}))
print(sorted(frozenset([3, 1, 2])))
import itertools
print(sorted(itertools.chain([3, 1], [4, 0])))
gen = (n for n in range(2000) if n % 3 == 0)
print(len(sorted(gen)), sum(sorted(gen)) % 10**6)
# exhausted iterator
e = iter([])
print(sorted(e))
"#,
        "[1, 2, 3]\n[2, 5, 8]\n['A', 'B', 'C']\n[(1, 'a'), (2, 'b')]\n['a', 'z']\n[('a', 2), ('z', 1)]\n[1, 3]\n[' ', 'd', 'e', 'h', 'l', 'l', 'l', 'o', 'o', 'r', 'w']\n[1, 3, 4]\n[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]\n[2, 5, 9]\n[1, 2, 3]\n[0, 1, 3, 4]\n667 0\n[]\n",
        0,
    ),
    (
        "smi_unboxed",
        r#"

l = list(range(5000))
rev = l[::-1]
s = sorted(rev)
print(s[0], s[-1], len(s), s[:5], s[-5:])
print(s == l)
# unboxed-list interactions: writes demote, subsequent sorts must match
rev.append(10**20)
print(sum(sorted(rev)[-3:]) % 1000, sorted(rev)[0:3])
rev.append('str-after-demotion') if False else None
small = [3, 1, 2, 3]
print(small, sum(small))
print(bool(small))
print(len(small))
del small[0]
print(small, sum(small))
small[0] = 40
print(small, sum(small))
big = list(range(3000, 0, -1))
print(sorted(big)[:4], sorted(big)[-4:], len(sorted(big)))
print(sorted(big, reverse=True)[:4])
print(sorted(big, key=lambda x: -x)[2:6])
"#,
        "0 4999 5000 [0, 1, 2, 3, 4] [4995, 4996, 4997, 4998, 4999]\nTrue\n997 [0, 1, 2]\n[3, 1, 2, 3] 9\nTrue\n4\n[1, 2, 3] 6\n[40, 2, 3] 45\n[1, 2, 3, 4] [2997, 2998, 2999, 3000] 3000\n[3000, 2999, 2998, 2997]\n[2998, 2997, 2996, 2995]\n",
        0,
    ),
    (
        "mixed_numeric_nan",
        r#"

print(sorted([10**30, 5, 2**63, True, 3.5, -3.5, False, 0, -10**40]))
print(sorted([float('nan'), 1.0, float('nan'), 0.5]))
print(sorted([2.0, 1, 1.0, 2, True, 1.5], key=lambda x: x))
print(sorted([float('inf'), 1, float('-inf'), 10**25]))
"#,
        "[-10000000000000000000000000000000000000000, -3.5, False, 0, True, 3.5, 5, 9223372036854775808, 1000000000000000000000000000000]\n[nan, 1.0, nan, 0.5]\n[1, 1.0, True, 1.5, 2.0, 2]\n[-inf, 1, 10000000000000000000000000, inf]\n",
        0,
    ),
    (
        "identity_and_aliases",
        r#"

x = [3, 1, 2]
s = sorted(x)
print(s is not x, s == sorted(x), x)
shared = [[2], [1]]
ss = sorted(shared)
ss[0].append(99)
print(shared, ss)
a = [1, 2]
b = sorted([[9], a, [0]])
print(b[1] is a)
"#,
        "True True [3, 1, 2]\n[[2], [1, 99]] [[1, 99], [2]]\nTrue\n",
        0,
    ),
    (
        "errors",
        r#"

for expr in ('sorted(5)', 'sorted([], spam=1)', "sorted([1], key=3)"):
    try:
        eval(expr)
    except TypeError as e:
        print(type(e).__name__, str(e))
try:
    sorted([1, 'a'])
except TypeError as e:
    print(type(e).__name__, str(e))
try:
    sorted([], key=3)
except TypeError as e:
    print(type(e).__name__, str(e))
class Boom:
    def __lt__(self, o):
        raise ValueError('boom')
try:
    sorted([Boom(), Boom(), Boom()])
except ValueError as e:
    print(type(e).__name__, str(e))
"#,
        "TypeError 'int' object is not iterable\nTypeError sort() got an unexpected keyword argument 'spam'\nTypeError 'int' object is not callable\nTypeError '<' not supported between instances of 'str' and 'int'\nValueError boom\n",
        0,
    ),
    (
        "subclass_route",
        r#"

class MyList(list):
    pass
ml = MyList([3, 1, 2])
s = sorted(ml)
print(type(s).__name__, s)
print(sorted(MyList([5, 4, 6]), reverse=True))
"#,
        "list [1, 2, 3]\n[6, 5, 4]\n",
        0,
    ),
    (
        "subclass_iter_override",
        r#"

class IterList(list):
    def __iter__(self):
        yield 42
        yield 1
        yield 17
print(sorted(IterList([9, 8, 7])))
"#,
        "[7, 8, 9]\n",
        0,
    ),
];

const TIERS: &[&str] = &["tree", "bytecode"];

/// Legs pinned to ENGINE bytes (pre-existing divergence, not SB1's scope):
/// excluded from the live-CPython compare, still A/B-locked ON-vs-OFF and
/// tier-vs-tier here so any SB1 drift on these shapes fails loudly.
const DIVERGENT: &[&str] = &["subclass_iter_override"];

fn run_engine(src: &str, tier: &str, extra: &[(&str, &str)]) -> (String, String, i32) {
    let mut env: Vec<(&str, &str)> = extra.to_vec();
    env.push(("APX_TIER", tier));
    let (out, err, rc) = common::run_aprun_eval_with_env(src, &env);
    (
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        rc,
    )
}

fn run_reference(src: &str) -> Option<(String, i32)> {
    let py = common::reference_or_skip()?;
    let dir = std::env::temp_dir();
    let path = dir.join(format!("gh367_{}.py", std::process::id()));
    std::fs::write(&path, src).expect("write reference probe");
    let out = Command::new(py).arg(&path).output().expect("spawn reference");
    std::fs::remove_file(&path).ok();
    Some((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    ))
}

/// THE pin: every probe x every tier matches the recorded CPython bytes
/// (and the live reference when one resolves). rc compared separately.
#[test]
fn gh367_sorted_fastpath_differential_all_tiers() {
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
            let (out, err, rc) = run_engine(src, tier, &[]);
            assert_eq!(
                out, *want_out,
                "{name} [{tier}]: stdout diverges from CPython 3.14.7\nstderr: {err}"
            );
            assert_eq!(rc, *want_rc, "{name} [{tier}]: rc {rc} != {want_rc}");
        }
    }
}

/// SB1 kill-switch A/B: APX_SORT_FASTPATH=0 must produce byte-IDENTICAL
/// output to the default ON run for every probe (the fast path is a pure
/// copy-route substitution — the sort kernel and decorate/reverse logic
/// below it are untouched; any divergence here is a semantics leak).
#[test]
fn gh367_sorted_fastpath_killswitch_ab() {
    common::interpreter_gate();
    for (name, src, want_out, _want_rc) in PROBES {
        let (on, on_err, on_rc) = run_engine(src, "tree", &[]);
        let (off, off_err, off_rc) =
            run_engine(src, "tree", &[("APX_SORT_FASTPATH", "0")]);
        assert_eq!(
            on, off,
            "{name}: APX_SORT_FASTPATH=0 stdout differs from default\non-stderr: {}\noff-stderr: {}",
            on_err,
            off_err
        );
        assert_eq!(on_rc, off_rc, "{name}: kill-switch rc drift");
        assert_eq!(
            on, *want_out,
            "{name}: ON leg drifted from truth"
        );
    }
}
