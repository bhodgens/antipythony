//! facenames_large_a_differential — gh #294/#321/#307 large face-gap fleet,
//! byte-exact vs the CPython 3.14 reference (tests/common seam). Per-issue
//! test fns; each case prints a behavior/error-dialect snippet and BOTH
//! interpreters must agree on the stdout bytes + exit code.
//!
//! Covers: itertools (private type faces _grouper/_tee/_tee_dataobject +
//! tee as builtin_function_or_method), typing (TypeVar/ParamSpec/
//! TypeVarTuple class faces, NoDefaultType singleton, _Func PEP-695 alias,
//! _any_repr removal), re (private submodule faces _casefix/_constants/
//! _parser/_compiler/_sre, real dict caches, _special_chars_map,
//! _ZeroSentinel singleton, lru-wrapped _compile_template, pure-def
//! function faces, RegexFlag EnumType class face).
//!
//! Cases are kept SMALL per fn: the debug-build interpreter the fence runs
//! stays well under the 6GB test cap (the 2026-11-06 OOM discipline).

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
    let tmp = std::env::temp_dir().join(format!("ap_fla_case_{}_{}.py", std::process::id(), n));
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

// ------------------------------------------------------------------ gh #294 --

#[test]
fn itertools_private_type_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import itertools
print(type(itertools.tee).__name__)
for n in ("_grouper", "_tee", "_tee_dataobject"):
    print(n, type(getattr(itertools, n)).__name__)
print(type(itertools.count).__name__, type(itertools.batched).__name__)
print(type(itertools.accumulate).__name__)
"#,
    );
}

#[test]
fn itertools_tee_behavior() {
    common::interpreter_gate();
    assert_differential(
        r#"
import itertools
a, b = itertools.tee([1, 2, 3])
print(list(a), list(b))
c, d = itertools.tee([1, 2, 3])
print(list(zip(c, d)))
it = itertools.count(10, 2)
print(next(it), next(it))
print(list(itertools.islice(itertools.chain([1, 2], [3]), 4)))
"#,
    );
}

#[test]
fn itertools_small_adapters() {
    common::interpreter_gate();
    assert_differential(
        r#"
import itertools
print(list(itertools.batched("abcde", 2)))
print(list(itertools.accumulate([1, 2, 3])))
print(list(itertools.combinations("ab", 2)))
print(list(itertools.permutations("ab")))
print(list(itertools.product("ab", repeat=1)))
print(list(itertools.repeat("x", 2)))
print(list(itertools.starmap(pow, [(2, 3), (3, 2)])))
"#,
    );
}

#[test]
fn itertools_filter_adapters() {
    common::interpreter_gate();
    assert_differential(
        r#"
import itertools
print(list(itertools.takewhile(lambda x: x < 3, [1, 2, 5, 1])))
print(list(itertools.dropwhile(lambda x: x < 3, [1, 2, 5, 1])))
print(list(itertools.filterfalse(lambda x: x < 3, [1, 2, 5, 1])))
print(list(itertools.compress("abc", [1, 0, 1])))
print(list(itertools.zip_longest("ab", "cd")))
print(list(itertools.pairwise("abc")))
g = itertools.groupby("aab")
print([(k, len(list(gp))) for k, gp in g])
"#,
    );
}

// ------------------------------------------------------------------ gh #321 --

#[test]
fn typing_typevarlike_class_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import typing
T = typing.TypeVar("T")
print(type(T).__name__, repr(T), T.__module__)
P = typing.ParamSpec("P")
print(type(P).__name__, repr(P))
TT = typing.TypeVarTuple("TT")
print(type(TT).__name__, repr(TT))
print(type(typing.TypeVar).__name__, repr(typing.TypeVar))
print(type(typing.ParamSpec).__name__)
print(type(typing.TypeVarTuple).__name__)
print(type(typing.Union).__name__, repr(typing.Union))
print(typing.Union[int, str])
"#,
    );
}

#[test]
fn typing_typevar_instances() {
    common::interpreter_gate();
    assert_differential(
        r#"
import typing
print(type(typing.AnyStr).__name__, repr(typing.AnyStr))
print(type(typing.T).__name__, repr(typing.T))
print(type(typing.KT).__name__)
print(type(typing.VT).__name__, type(typing.V_co).__name__)
print(type(typing.CT_co).__name__, type(typing.T_co).__name__)
print(type(typing.T_contra).__name__, type(typing.VT_co).__name__)
"#,
    );
}

#[test]
fn typing_nodefault_and_func() {
    common::interpreter_gate();
    assert_differential(
        r#"
import typing
print(typing.NoDefault, type(typing.NoDefault).__name__)
print(typing._Func, type(typing._Func).__name__, typing._Func.__value__ is not None)
print(hasattr(typing, "_any_repr"))
print(repr(typing.Any), str(typing.Any))
print(typing.get_origin(list[int]), typing.get_args(typing.Union[int, str]))
print(type(typing.NamedTuple).__name__, type(typing.TypedDict).__name__)
"#,
    );
}

// ------------------------------------------------------------------ gh #307 --

#[test]
fn re_private_dict_and_sentinel_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re
print(type(re._cache).__name__, type(re._cache2).__name__, type(re._special_chars_map).__name__)
print(len(re._special_chars_map))
for code in (40, 92, 32, 10):
    print(code, repr(re._special_chars_map[code]))
print(re._MAXCACHE, re._MAXCACHE2)
print(re._zero_sentinel, int(re._zero_sentinel), type(re._zero_sentinel).__name__)
print(repr(re._ZeroSentinel))
"#,
    );
}

#[test]
fn re_def_function_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re
print(type(re._pickle).__name__, type(re.compile).__name__)
print(type(re.escape).__name__, type(re.match).__name__, type(re.search).__name__)
print(type(re.fullmatch).__name__, type(re.sub).__name__, type(re.subn).__name__)
print(type(re.split).__name__, type(re.findall).__name__, type(re.finditer).__name__)
print(type(re.purge).__name__, type(re._compile).__name__)
print(type(re._compile_template).__name__)
"#,
    );
}

#[test]
fn re_regexflag_enum_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re
print(type(re.RegexFlag).__name__, repr(re.RegexFlag), re.RegexFlag.__name__)
print(int(re.I), int(re.IGNORECASE), re.IGNORECASE == re.I)
print(int(re.NOFLAG), int(re.NOFLAG) == 0)
print(int(re.DEBUG), int(re.A), int(re.ASCII), int(re.M), int(re.MULTILINE))
print(int(re.S), int(re.DOTALL), int(re.X), int(re.VERBOSE))
print(int(re.L), int(re.LOCALE), int(re.U), int(re.UNICODE))
# flags still compose arithmetically and feed the engine
flags = re.I | re.M
print(re.findall(r"abc", "AbC", flags))
"#,
    );
}

#[test]
fn re_submodule_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re
import re._constants as rc
print(re._constants is rc, type(re._constants).__name__, re._constants.MAGIC)
print(type(re._compiler).__name__, type(re._parser).__name__, type(re._casefix).__name__)
print(type(re._sre).__name__, re._sre.MAGIC, re._sre.MAXREPEAT, re._sre.MAXGROUPS)
"#,
    );
}

#[test]
fn re_engine_end_to_end() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re
p = re.compile(r"a+")
m = p.match("aaa")
print(m.group(), m.start(), m.end())
print(re.findall(r"\d+", "a1b22c333"))
print(re.sub(r"(\w+)", r"<\1>", "hi there"))
print(re.split(r"[,;]", "a;b,c"))
print(re.escape("a.c(*"))
print(re.findall(r"(?i)ABC", "xAbCy"))
print(re.fullmatch(r"\d+", "123") is not None)
try:
    re.compile("(")
except re.PatternError as e:
    print("PatternError:", e)
re.purge()
print(re._cache, re._cache2)
"#,
    );
}

// ------------------------------------------------------------------ gh #510 --

/// gh #501 narrowing (gh #510 CI triage): unbound method markers answer
/// CPython's method_descriptor ONLY for builtin-TYPE methods, and native
/// MODULE function markers keep their CPython truth — `type(mod.fn)` for
/// the module-function space (os._exit: builtin_function_or_method,
/// str.join: method_descriptor) must not collapse into method_descriptor,
/// and the type() route + the .__class__ attr route must AGREE.
#[test]
fn unbound_method_marker_vs_module_fn_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os, re
# builtin-type unbound methods: method_descriptor (main's #501 intent)
print(type(str.join).__name__)
print(type(list.append).__name__, type(dict.get).__name__, type(int.bit_length).__name__)
print(type(bytes.join).__name__, type(set.union).__name__, type(frozenset.union).__name__)
# module-function markers: NOT method_descriptor
print(type(os._exit).__name__)
print(type(re.compile).__name__, type(re.match).__name__)
print(re.compile.__class__.__name__, os._exit.__class__.__name__)
# the types.py binding rows (MethodDescriptorType = type(str.join))
import types
print(types.MethodDescriptorType is type(str.join))
print(type(types.MethodDescriptorType).__name__)
"#,
    );
}

// ------------------------------------------------------------------ gh #433 --

/// gh #433: the sre first-set prefilter must NOT fire for ANY
/// ignorecase-flagged pattern — compile re.I AND the inline forms
/// (global (?i), scoped (?i:...), negation (?-i:...) re-enabling inside an
/// (?i) pattern). Regression from the gh #431 landing: the inline forms
/// skipped the compile-flags guard and got an UNfolded first set, so
/// findall(r"(?i)ABC","xAbCy") skipped the 'AbC' at pos 1 (ubuntu CI
/// facenames_large_a_differential::re_engine_end_to_end). Also pins the
/// scoped-flag parse ORDER (flags in effect while the body parses) that
/// the same investigation exposed: (?s:.) must match \n, (?x: a b ) must
/// strip spaces, (?i:abc) must fold.
#[test]
fn re_inline_ignorecase_prefilter_off() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re
# the exact issue shapes: inline global flag + findall
print(re.findall(r"(?i)ABC", "xAbCy"))
print(re.compile(r"(?i)ABC").findall("xAbCy"))
# scoped form
print(re.findall(r"(?i:ABC)", "xAbCy"))
print(re.findall(r"(?i:a)BC", "AbC"))
# negation re-enables case inside an ic pattern
print(re.findall(r"(?i)a(?-i:BC)", "xAbCy"))
print(re.findall(r"(?i)a(?-i:BC)", "xaBC"))
# compile-flag variant (the gh #431-guarded shape, still correct)
print(re.findall(r"ABC", "xAbCy", re.I))
# case-sensitive shapes keep their answers (prefilter still sound there)
print(re.findall(r"ABC", "xAbCy"))
print(re.findall(r"(?s:.)", "a\nb"))
print(re.match(r"(?s:.)(?:x)", "\nx").group(0))
print(re.findall(r"(?x: a b )", "ab"))
print(re.search(r"(?i:abc)", "ABC").group(0))
print(re.search(r"(?i)abc", "ABC").group(0))
print(re.search(r"(?m:b$)", "ab\nc").group(0))
"#,
    );
}
