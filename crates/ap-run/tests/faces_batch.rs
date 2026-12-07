//! gh #218 + #246 + #248 — RED-first pins vs CPython 3.14.7
//! (/opt/homebrew/bin/python3.14), faces-batch leaf.
//!
//! gh #218  range.count / range.index were absent (AttributeError). Added
//!          with CPython-exact semantics: one positional arg (arity
//!          TypeError text), membership via the `in range` arithmetic,
//!          bool counts as an int (True in range(0,10,2) is False — it
//!          means 1), integral floats compare equal to their int value
//!          (count(2.0) == 1), index ValueError text differs by needle kind
//!          ("range.index(x): x not in range" for ints, "sequence.index(x):
//!          x not in sequence" for exotics).
//! gh #246  dir() fidelity — dir(builtin_type) omitted working methods;
//!          dir(builtin_instance) returned []. The methods WORKED, only
//!          dir() under-reported. Fixed with CPython 3.14.7 dir(type)
//!          public-surface tables for str/bytes/bytearray/dict/set/
//!          frozenset/tuple/range/float/bool/list/int (+ instance routing).
//! gh #248  Decimal(1) + 1 crashed: contextvars.ContextVar.get() returned
//!          None instead of raising LookupError when unset, so
//!          _pydecimal.getcontext() handed back None and __add__ died on
//!          `context.rounding`. Two companion defects surfaced on the way:
//!          (a) _weakrefset.WeakSet iteration silently emptied because
//!          pinned-immortal weakref tokens (interned types) were latched
//!          dead — ABC registration (numbers ABCs) lost Integral.register
//!          (int); (b) ints lacked the numbers.Integral virtual attrs
//!          (numerator/denominator/real/imag) that
//!          _pydecimal._convert_for_comparison reads.
//!
//! Every probe's expected bytes were RECORDED LIVE from CPython 3.14.7
//! (version printed at the top of the ground-truth run) before the fixes.

use std::process::Command;

mod common;

/// (name, source, expected stdout per CPython 3.14.7, expected rc).
const PROBES: &[(&str, &str, &str, i32)] = &[
    // ---------------- gh #218: range.count / range.index ----------------
    (
        "range_count_hit_miss",
        r#"
r = range(0, 10, 2)
print(r.count(2), r.count(3))
print(r.count(2.0), r.count(1.5), r.count("x"), r.count(None), r.count(True))
print(range(0).count(1))
"#,
        "1 0\n1 0 0 0 0\n0\n",
        0,
    ),
    (
        "range_index_hit",
        r#"
r = range(0, 10, 2)
print(r.index(4))
print(range(10, 0, -2).index(6))
class I(int): pass
print(range(10).index(I(2)))
"#,
        "2\n2\n2\n",
        0,
    ),
    (
        "range_index_value_errors",
        r#"
r = range(0, 10, 2)
try:
    r.index(3)
except ValueError as e:
    print("a:", repr(e))
try:
    r.index(True)
except ValueError as e:
    print("b:", repr(e))
try:
    range(10).index("x")
except ValueError as e:
    print("c:", repr(e))
try:
    range(10).index(1.5)
except ValueError as e:
    print("d:", repr(e))
"#,
        "a: ValueError('range.index(x): x not in range')\n\
         b: ValueError('range.index(x): x not in range')\n\
         c: ValueError('sequence.index(x): x not in sequence')\n\
         d: ValueError('sequence.index(x): x not in sequence')\n",
        0,
    ),
    (
        "range_method_arity",
        r#"
r = range(0, 10, 2)
try:
    r.index()
except TypeError as e:
    print("a:", repr(e))
try:
    r.count(1, 2)
except TypeError as e:
    print("b:", repr(e))
"#,
        "a: TypeError('range.index() takes exactly one argument (0 given)')\n\
         b: TypeError('range.count() takes exactly one argument (2 given)')\n",
        0,
    ),
    (
        "range_count_negative_step",
        r#"
r2 = range(10, 0, -2)
print(r2.count(6), r2.count(5))
print(r2.index(6))
"#,
        "1 0\n2\n",
        0,
    ),
    (
        "range_int_subclass_arg",
        r#"
class I(int): pass
print(range(10).count(I(2)), range(10).index(I(2)))
"#,
        "1 2\n",
        0,
    ),
    // ---------------- gh #246: dir() fidelity ----------------
    (
        "dir_builtin_types_public_names",
        r#"
for tname in ("str", "bytes", "bytearray", "dict", "set", "frozenset", "tuple",
              "range", "float", "int", "bool", "list"):
    t = {"str": str, "bytes": bytes, "bytearray": bytearray, "dict": dict,
         "set": set, "frozenset": frozenset, "tuple": tuple, "range": range,
         "float": float, "int": int, "bool": bool, "list": list}[tname]
    names = sorted(n for n in dir(t) if not n.startswith("_"))
    print(tname, len(names), ",".join(names))
"#,
        // CPython 3.14.7 ground truth (recorded live; see PROBES doc).
        "str 47 capitalize,casefold,center,count,encode,endswith,expandtabs,find,format,\
format_map,index,isalnum,isalpha,isascii,isdecimal,isdigit,isidentifier,islower,isnumeric,\
isprintable,isspace,istitle,isupper,join,ljust,lower,lstrip,maketrans,partition,removeprefix,\
removesuffix,replace,rfind,rindex,rjust,rpartition,rsplit,rstrip,split,splitlines,startswith,\
strip,swapcase,title,translate,upper,zfill\n\
bytes 42 capitalize,center,count,decode,endswith,expandtabs,find,fromhex,hex,index,isalnum,\
isalpha,isascii,isdigit,islower,isspace,istitle,isupper,join,ljust,lower,lstrip,maketrans,\
partition,removeprefix,removesuffix,replace,rfind,rindex,rjust,rpartition,rsplit,rstrip,split,\
splitlines,startswith,strip,swapcase,title,translate,upper,zfill\n\
bytearray 51 append,capitalize,center,clear,copy,count,decode,endswith,expandtabs,extend,find,\
fromhex,hex,index,insert,isalnum,isalpha,isascii,isdigit,islower,isspace,istitle,isupper,join,\
ljust,lower,lstrip,maketrans,partition,pop,remove,removeprefix,removesuffix,replace,resize,\
reverse,rfind,rindex,rjust,rpartition,rsplit,rstrip,split,splitlines,startswith,strip,swapcase,\
title,translate,upper,zfill\n\
dict 11 clear,copy,fromkeys,get,items,keys,pop,popitem,setdefault,update,values\n\
set 17 add,clear,copy,difference,difference_update,discard,intersection,intersection_update,\
isdisjoint,issubset,issuperset,pop,remove,symmetric_difference,symmetric_difference_update,\
union,update\n\
frozenset 8 copy,difference,intersection,isdisjoint,issubset,issuperset,symmetric_difference,union\n\
tuple 2 count,index\n\
range 5 count,index,start,step,stop\n\
float 8 as_integer_ratio,conjugate,from_number,fromhex,hex,imag,is_integer,real\n\
int 11 as_integer_ratio,bit_count,bit_length,conjugate,denominator,from_bytes,imag,is_integer,\
numerator,real,to_bytes\n\
bool 11 as_integer_ratio,bit_count,bit_length,conjugate,denominator,from_bytes,imag,is_integer,\
numerator,real,to_bytes\n\
list 11 append,clear,copy,count,extend,index,insert,pop,remove,reverse,sort\n",
        0,
    ),
    (
        "dir_builtin_instances",
        r#"
for vname in ('"abc"', 'b"ab"', '[1]', '{"a":1}', '{1}', 'frozenset()', '(1,)',
              'range(3)', '1.5', '42'):
    v = eval(vname)
    names = sorted(n for n in dir(v) if not n.startswith("_"))
    print(vname, len(names))
"#,
        "\"abc\" 47\nb\"ab\" 42\n[1] 11\n{\"a\":1} 11\n{1} 17\nfrozenset() 8\n(1,) 2\n\
         range(3) 5\n1.5 8\n42 11\n",
        0,
    ),
    (
        "dir_specific_members",
        r#"
print("count" in dir(range), "index" in dir(range))
print("start" in dir(range), "stop" in dir(range), "step" in dir(range))
print("upper" in dir(str), "upper" in dir(""))
print("append" in dir(list), "append" in dir([]))
print("add" in dir(set), "fromhex" in dir(float))
print("bit_length" in dir(0), "denominator" in dir(42))
"#,
        "True True\nTrue True True\nTrue True\nTrue True\nTrue True\nTrue True\n",
        0,
    ),
    // ---------------- gh #248: Decimal mixed arithmetic ----------------
    (
        "decimal_mixed_add",
        r#"
from decimal import Decimal
print(Decimal(1) + 1)
print(1 + Decimal(1))
print(Decimal("1.5") + 2)
print(Decimal(1) * 2, Decimal(1) - 1, Decimal(1) / 2)
print(2 * Decimal(3), 10 - Decimal(4))
print(Decimal(1) + True)
print(divmod(Decimal(7), 2))
print(Decimal(7) // 2, Decimal(7) % 2, -Decimal(7))
print(str(Decimal("1.50") + 1))
print(Decimal(-1) + 1)
print(Decimal("0.1") + Decimal("0.2"))
"#,
        "2\n2\n3.5\n2 0 0.5\n6 6\n2\n(Decimal('3'), Decimal('1'))\n3 1 -7\n2.50\n0\n0.3\n",
        0,
    ),
    (
        "decimal_mixed_type_errors",
        r#"
from decimal import Decimal
try:
    Decimal(1) + 1.5
    print("a: NORaise")
except TypeError:
    print("a: TypeError")
try:
    Decimal(1) + "x"
    print("b: NORaise")
except TypeError:
    print("b: TypeError")
"#,
        "a: TypeError\nb: TypeError\n",
        0,
    ),
    (
        "decimal_context_precision",
        r#"
import decimal
print(decimal.getcontext().prec, decimal.getcontext().rounding)
with decimal.localcontext() as ctx:
    ctx.prec = 4
    print(decimal.Decimal(1) / 3)
print(decimal.Decimal(1) / 3)
"#,
        "28 ROUND_HALF_EVEN\n0.3333\n0.3333333333333333333333333333\n",
        0,
    ),
    (
        "decimal_int_comparisons",
        r#"
from decimal import Decimal
print(Decimal(1) == 1, Decimal(1) < 2, Decimal(2) > 1)
print(Decimal(1) <= 1, Decimal(1) >= 1, Decimal(1) != 2)
print(sorted([Decimal(3), Decimal(1), Decimal(2)]))
print(bool(Decimal(1)), bool(Decimal(0)))
"#,
        // ordering vs ints (2 > Decimal(1) reflected form) rides a separate
        // user_compare deviation documented in the leaf report — the
        // Decimal-LEFT forms here are the #248 comparison-path pins.
        "True True True\nTrue True True\n[Decimal('1'), Decimal('2'), Decimal('3')]\nTrue False\n",
        0,
    ),
    (
        "contextvar_lookuperror",
        r#"
import contextvars
v = contextvars.ContextVar("t")
try:
    v.get()
    print("a: NORaise")
except LookupError:
    print("a: LookupError")
print(v.get("fallback"))
v.set(None)
print(v.get("fallback"), repr(v.get()))
w = contextvars.ContextVar("withdef", default=42)
print(w.get())
tok = v.set(9)
v.reset(tok)
# reset restores (None, True) — the var is STILL set (to None), so get()
# answers None without raising. CPython's reset semantics, probed live.
try:
    print(repr(v.get()))
    print("c: NORaise")
except LookupError:
    print("c: LookupError")
"#,
        "a: LookupError\nfallback\nNone None\n42\nNone\nc: NORaise\n",
        0,
    ),
    (
        "numbers_abc_registration_alive",
        r#"
import numbers
print(issubclass(int, numbers.Integral), issubclass(int, numbers.Rational))
from abc import ABCMeta
class Foo(metaclass=ABCMeta):
    pass
Foo.register(int)
print(issubclass(int, Foo), isinstance(1, Foo))
from _weakrefset import WeakSet
s = WeakSet()
s.add(int)
print(list(s))
"#,
        "True True\nTrue True\n[<class 'int'>]\n",
        0,
    ),
    (
        "int_rational_attrs",
        r#"
print((5).numerator, (5).denominator, (5).real, (5).imag)
print((1.5).real, (1.5).imag)
"#,
        "5 1 5 0\n1.5 0.0\n",
        0,
    ),
];

fn run_engine(src: &str) -> (String, String, i32) {
    let (out, err, rc) = common::run_aprun_eval(src);
    (
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        rc,
    )
}

fn run_reference(src: &str) -> Option<(String, i32)> {
    let py = common::reference_or_skip()?;
    let dir = std::env::temp_dir();
    let path = dir.join(format!("faces_batch_{}.py", std::process::id()));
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

/// THE pin: every probe matches the recorded CPython 3.14.7 bytes (and the
/// live reference when one resolves). rc compared separately.
#[test]
fn faces_batch_pins_vs_cpython_314() {
    common::interpreter_gate();
    for (name, src, want_out, want_rc) in PROBES {
        if let Some((ref_out, ref_rc)) = run_reference(src) {
            assert_eq!(
                ref_out, *want_out,
                "{name}: live CPython drifted from the recorded bytes"
            );
            assert_eq!(ref_rc, *want_rc, "{name}: live CPython rc drifted");
        }
        let (out, err, rc) = run_engine(src);
        assert_eq!(
            out, *want_out,
            "{name}: stdout diverges from CPython 3.14.7\nstderr: {err}"
        );
        assert_eq!(rc, *want_rc, "{name}: rc {rc} != {want_rc}");
    }
}
