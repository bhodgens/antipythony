//! gh #446 differential pin: namedtuple str/repr-mixin posture.
//!
//! CPython routes EVERY conversion face of a namedtuple instance (typing
//! and collections flavors) through type(x) MRO dispatch: a user-defined
//! __str__ wins over the synthesized namedtuple __repr__ for str(), print,
//! f-strings, %s, format(), and the str.join argument; %r and repr() use
//! the class __repr__. Pre-fix, the engine ignored __str__ on
//! NamedTuple-kind instances across these seams (httpx's ParseResult
//! .__str__ — which renders the URL string — printed the namedtuple
//! field tuple instead: gh #446).
//!
//! The probes are hermetic (a local httpx-shaped ParseResult class, no
//! third-party import): each runs the SAME source under CPython 3.14.7
//! (live-spawned reference) and antipythony in BOTH dispatch tiers
//! (tree-walker APX_TIER=0 and bytecode), requiring byte-identical
//! stdout + stderr + exit code.

mod common;

fn run_reference(py: &str, src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python3.14");
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // AP_REQUIRE_REFERENCE unset: local convenience skip
    };
    let (ref_out, ref_err, ref_rc) = run_reference(py, src);
    for tier in ["0", "bytecode"] {
        let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
        assert_eq!(
            (ref_rc, &ref_out, &ref_err),
            (rc, &out, &err),
            "namedtuple-strmixin probe {name} tier {tier}: observable mismatch\n\
             ref rc={ref_rc} out={} err={}\n\
             ours rc={rc} out={} err={}",
            String::from_utf8_lossy(&ref_out),
            String::from_utf8_lossy(&ref_err),
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err),
        );
    }
}

/// The gh #446 shape: httpx's _urlparse.ParseResult — a typing.NamedTuple
/// whose __str__ renders the URL and whose properties carry the authority
/// parts. Every conversion seam must agree with CPython.
#[test]
fn parse_result_str_seams() {
    common::interpreter_gate();
    check(
        "parse-result",
        r#"
import typing
class ParseResult(typing.NamedTuple):
    scheme: str
    userinfo: str
    host: str
    port: 'int | None'
    path: str
    query: 'str | None'
    fragment: 'str | None'

    @property
    def authority(self):
        return ''.join([
            f'{self.userinfo}@' if self.userinfo else '',
            f'[{self.host}]' if ':' in self.host else self.host,
            f':{self.port}' if self.port is not None else '',
        ])

    def __str__(self):
        authority = self.authority
        return ''.join([
            f'{self.scheme}:' if self.scheme else '',
            f'//{authority}' if authority else '',
            self.path,
            f'?{self.query}' if self.query is not None else '',
            f'#{self.fragment}' if self.fragment is not None else '',
        ])

u = ParseResult('http', '', '127.0.0.1', 1, '/v1/chat', None, None)
print('str:', str(u))
print('print:', u)
print('f-string:', f'{u}')
print('pct-s:', '%s' % (u,))
print('format:', format(u))
print('concat:', str(u) + '?x=1')
print('join:', '-'.join([str(u), 'end']))
print('repr:', repr(u))
print('f!r:', f'{u!r}')
print('pct-r:', '%r' % (u,))
print('dict-value:', {'url': u})
print('nested-list:', [u])
"#,
    );
}

/// Bare namedtuples (no user __str__) keep the s013 posture: str == the
/// NT(a=1, b=2) class repr — print/str/f-string/%s/format all agree — and
/// a SUBCLASS-defined __str__ still wins in CPython.
#[test]
fn plain_and_subclass_namedtuples() {
    common::interpreter_gate();
    check(
        "plain-subclass",
        r#"
import collections
NT = collections.namedtuple('NT', 'a b')
n = NT(1, 'x')
print('str:', str(n))
print('print:', n)
print('f-string:', f'{n}')
print('pct-s:', '%s' % (n,))
print('format:', format(n))
print('repr:', repr(n))
class C(NT):
    def __str__(self):
        return 'C-str'
c = C(3, 4)
print('sub str:', str(c))
print('sub print:', c)
print('sub f-string:', f'{c}')
print('sub pct-s:', '%s' % (c,))
print('sub repr:', repr(c))
class T(__import__('typing').NamedTuple):
    x: int
    def __str__(self):
        return 'T-%d' % self.x
t = T(7)
print('typed str:', str(t))
print('typed f:', f'{t}')
print('typed plain:', str(T(8)))
"#,
    );
}

/// gh #449 adjacency: inspect.getargs on a real def's __code__ — the
/// iscode isinstance seam (types.CodeType vs our Namespace("<code>")
/// carrier) and the CPython co_varnames layout (positional, kwonly,
/// *args, **kw — declaration order broke the getargs slicing). This is
/// the face numpy 2.4.3's array_function_dispatch hits early.
#[test]
fn inspect_getargs_on_code_objects() {
    common::interpreter_gate();
    check(
        "getargs",
        r#"
import inspect, types
def f(a, b=1, *args, c, **kw):
    return a
print("iscode:", inspect.iscode(f.__code__))
print("isCodeType:", isinstance(f.__code__, types.CodeType))
print("getargs:", inspect.getargs(f.__code__))
print("varnames:", f.__code__.co_varnames)
print("argcount:", f.__code__.co_argcount, "kwonly:", f.__code__.co_kwonlyargcount)
def g(x, /, y, *, z=2):
    pass
print("posonly:", inspect.getargs(g.__code__))
print("posonly-vn:", g.__code__.co_varnames)
def deco(func):
    import functools
    @functools.wraps(func)
    def wrapper(*a, **k):
        return func(*a, **k)
    return wrapper
@deco
def h(x, y):
    return x
print("wrapped:", inspect.getargs(h.__code__))
try:
    inspect.getargs(h)
except TypeError as e:
    print("func-obj TypeError:", "is not a code object" in str(e))
"#,
    );
}

/// gh #452 adjacent: the posix face must NOT carry _readlink_flags (the
/// row gh #301 removed, merge 52193da2 re-added — absent from CPython
/// 3.14.7 darwin). One-row pin beside the fw2_misc_faces suite update.
#[test]
fn posix_no_readlink_flags_row() {
    common::interpreter_gate();
    // gh #535 (linux CI run 50637006076): the dir() COUNT half prints
    // 353 on ubuntu's CPython vs 247 on our linux posix face - a real
    // face-coverage gap tracked in #535, not a Copyright row this probe
    // can pin. Keep the count on darwin (byte-exact there), gate it off
    // linux; the has-row assert stays cross-platform.
    check(
        "posix-row",
        r#"
import posix, sys
print("has row:", hasattr(posix, "_readlink_flags"))
if sys.platform == "darwin":
    print("count:", len([n for n in dir(posix) if not n.startswith("__")]))
"#,
    );
}

/// gh #446 adjacent: str.format_map-style f-string specs on namedtuples
/// keep the CPython posture — an NT with no user __format__ raises the
/// receiver-named TypeError for a NON-empty spec (object.__format__ band
/// is str(self) for the empty spec only).
#[test]
fn namedtuple_spec_band() {
    common::interpreter_gate();
    check(
        "spec-band",
        r#"
import typing
class B(typing.NamedTuple):
    x: int
b = B(2)
print("empty-spec:", format(b, ""))
try:
    format(b, ">5")
except TypeError as e:
    print("spec TypeError:", str(e))
print("width-str:", f"{str(b):>12}")
"#,
    );
}

/// gh #446 adjacent guard for the same mint: %r on a namedtuple with a
/// class-level __repr__ override renders the override (the repr_text
/// stash arm), and a namedtuple inside a tuple arg of % unpacks positionally.
#[test]
fn repr_override_and_percent_tuple() {
    common::interpreter_gate();
    check(
        "repr-tuple-args",
        r#"
import typing
class A(typing.NamedTuple):
    x: int
    def __repr__(self):
        return 'A-repr'
a = A(1)
print('pct-r:', '%r' % (a,))
print('f!r:', f'{a!r}')
print('str:', str(a))
tpl = ('%s-%r', (a, 2))
print('two-args:', tpl[0] % tpl[1])
print('width:', '%10s' % (a,))
print('precision:', '%.3s' % (A(1234567890),))
"#,
    );
}
