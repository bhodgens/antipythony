//! gh446_parse_result_repr_differential — gh #446: httpx `Request.url` printed
//! the raw `ParseResult(...)` tuple repr where CPython prints the URL string.
//!
//! Root chain (probed on the merge tree): httpx's `ParseResult` is a
//! `typing.NamedTuple` with `@property` members. Two faces blocked the
//! byte-exact path:
//!   1. `typing.NamedTupleMeta.__set_name__` walks every namespace member;
//!      `property.__set_name__` (fetched through the property TYPE face) was
//!      a non-callable wrapper_descriptor marker ->
//!      `TypeError: 'object' object is not callable` killed the class body.
//!   2. The instance-level `__ap_descr_{get,set,delete}__` protocol markers
//!      had no call arm at all (`NameError: name '__ap_descr_get__' is not
//!      defined`).
//!
//! This pin exercises the httpx shape through a STAGED in-tree shim (no
//! installs, no vendoring): the exact ParseResult class shape (NamedTuple +
//! f-string `__str__` + @property authority + user `__str__`/`__repr__` on
//! the URL wrapper), then the str/repr/f-string/format conversion seams.
//! CPython 3.14.7 runs the identical source.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_gh446_case_{}_{}.py", std::process::id(), n));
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
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// The httpx ParseResult class SHAPE end to end: NamedTuple with @property
/// members + f-string __str__ (the exact ctor path that died in
/// NamedTupleMeta), wrapped by a URL class whose __str__ delegates.
#[test]
fn gh446_parse_result_shape_str_repr() {
    common::interpreter_gate();
    assert_differential(
        r#"
import typing
class ParseResult(typing.NamedTuple):
    scheme: str
    userinfo: str
    host: str
    port: object
    path: str
    query: object
    fragment: object

    @property
    def authority(self):
        return (self.userinfo + "@" if self.userinfo else "") + (
            ("[" + self.host + "]") if ":" in self.host else self.host
        ) + (":" + str(self.port) if self.port is not None else "")

    def __str__(self):
        authority = self.authority
        return "".join([
            self.scheme + ":" if self.scheme else "",
            "//" + authority if authority else "",
            self.path,
            "?" + self.query if self.query is not None else "",
            chr(35) + self.fragment if self.fragment is not None else "",
        ])

class URL:
    def __init__(self, url=""):
        self._ref = ParseResult("http", "", "127.0.0.1", 1, "/v1/chat", None, None)
    def __str__(self):
        return str(self._ref)
    def __repr__(self):
        s = str(self)
        return "URL(" + repr(s) + ")"

r_url = URL("http://127.0.0.1:1/v1/chat")
# the issue's divergence rows: str/repr of the URL face
print(str(r_url))
print(r_url)
print(repr(r_url))
# the conversion seams the landed fix routes (f-string, %s, format)
print(f"{r_url}")
print("%s" % r_url)
print("{}".format(r_url))
# direct NamedTuple conversions
pr = ParseResult("https", "u:p", "example.com", None, "/", "q", "f")
print(str(pr))
print(pr)
"#,
    );
}

/// The property face mechanics the fix serves: type(p).__set_name__ exists
/// and is callable; the descriptor protocol markers on instances work.
#[test]
fn gh446_property_set_name_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
class C:
    pass

p = property(lambda self: 42)
sn = type(p).__set_name__
print("set-name attr exists:", sn is not None)
sn(p, C, "x")
print("setname-ok")
# the marker/instance __get__ face: p.__get__(inst, owner) calls fget
class D:
    def __init__(self):
        self._v = 7
    @property
    def v(self):
        return self._v

d = D()
print(D.v.fget(d))
print(d.v)
"#,
    );
}
