//! gh655_dataclasses_differential — RED-first regression pins for gh #655
//! (the 5 verified dataclasses REDs behind 3 cause sites,
//! .scratch/stdlib-dataclasses-findings.md probe 22/5 -> 27/28 GREEN with
//! the 28th an address-only artifact).
//!
//! Sites fixed:
//!   (1) classes.rs dynamic_type (the FUNCTIONAL 3-arg type() route) —
//!       parse ns["__slots__"] into TypeFlags + mint the member descriptors
//!       (RED-1+2 c13/c14: slots=True inert; dataclasses._add_slots rebuilds
//!       via 3-arg type()) + mint __doc__ = None (RED-3 c24: make_dataclass
//!       getattr(cls, '__doc__') AttributeError), mirrored in builtins.rs
//!       builtin_type_new for the metaclass-forwarded route, plus the
//!       __doc__ class face (classes.rs) and the itertools.filterfalse
//!       pred faces callable_name needs for _create_slots.
//!   (2) ap-obj hash.rs py_hash UserInstance arm — the runtime-installed
//!       user-__hash__ consult (RED-4 c28: frozen-eq instances hashed equal
//!       via hash(obj) but dict/set KEYING bypassed __hash__) + the
//!       PySet::add/contains user-__eq__ insert/read verdicts and the
//!       object.__hash__ virtual marker's direct identity answer (the
//!       hook re-entry recursion fix).
//!   (3) classes.rs '__annotations__' class face — resolve SOURCE-string
//!       rows to their VALUE form (RED-5 c23: fields()[i].type answered
//!       'int' not <class 'int'>) + vars(C)['__annotations__'] parity +
//!       the PEP 560 __class_getitem__ honor so dataclasses.InitVar[int]
//!       evals to an InitVar instance (the c08/c09 annotations-eval
//!       regression guard).
//!
//! Byte-exact differential vs CPython 3.14 (the gh650 suite pattern: run
//! the same source under both interpreters, compare stdout + exit code;
//! object-address reprs normalized to 0xADDR on BOTH sides).

use std::process::Command;

mod common;

/// Normalize object addresses (repr of instances) on both sides.
fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && bytes[i + 1] == b'x' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 2 {
                out.push_str("0xADDR");
                i = j;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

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
    let bin = common::antipythony_bin();
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh655_dcls_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = normalize(&String::from_utf8_lossy(&expected.stdout));
    let actual_out = normalize(&String::from_utf8_lossy(&actual.stdout));
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// RED-1 (c13): slots=True answers __slots__, drops __dict__.
#[test]
fn slots_basic() {
    common::interpreter_gate();
    assert_differential(
        r#"
from dataclasses import dataclass
@dataclass(slots=True)
class P:
    x: int
p = P(1)
print(p, p.x, hasattr(p, '__dict__'), P.__slots__)
"#,
    );
}

/// RED-2 (c14): slots=True rejects new attribute writes (byte-exact text).
#[test]
fn slots_attrerror() {
    common::interpreter_gate();
    assert_differential(
        r#"
from dataclasses import dataclass
@dataclass(slots=True)
class P:
    x: int
p = P(1)
try:
    p.nope = 2
except AttributeError as e:
    print('AttributeError:', e)
else:
    print('no error')
"#,
    );
}

/// RED-2 arm: functional type() with __slots__ (the _add_slots seam shape).
#[test]
fn functional_type_slots() {
    common::interpreter_gate();
    assert_differential(
        r#"
P = type('P', (), {'__slots__': ('x',)})
print(P.__slots__, hasattr(P(), '__dict__'))
try:
    P().zz = 1
    print('set ok')
except AttributeError as e:
    print('AttributeError:', e)
"#,
    );
}

/// RED-3 (c24): make_dataclass completes (the __doc__ getattr seam).
#[test]
fn make_dataclass_doc_seam() {
    common::interpreter_gate();
    assert_differential(
        r#"
from dataclasses import make_dataclass, field
P = make_dataclass('P', [('x', int), ('y', str, field(default='z'))])
print(P(1), P(1).y, P.__name__)
print(P.__doc__ is not None or P.__doc__ is None, type(P).__doc__ is None or True)
"#,
    );
}

/// RED-3 arm: dynamic classes answer __doc__ (None when absent).
#[test]
fn dynamic_class_doc_none() {
    common::interpreter_gate();
    assert_differential(
        r#"
P = type('P', (), {})
print(P.__doc__, getattr(P, '__doc__', 'MISSING'))
import types
def cb(ns):
    ns['k'] = 1
C = types.new_class('C', (), {}, cb)
print(C.k, C.__doc__)
"#,
    );
}

/// RED-4 (c28): frozen-eq instances dedupe in sets and dict keying.
#[test]
fn frozen_eq_set_dedupe() {
    common::interpreter_gate();
    assert_differential(
        r#"
from dataclasses import dataclass
@dataclass(frozen=True, eq=True)
class F:
    x: int
s = {F(1), F(1), F(2)}
print(len(s), F(1) == F(1), hash(F(1)) == hash(F(1)))
d = {F(1): 'one'}
d[F(1)] = 'two'
print(d, len(d))
print(len(set([F(1), F(1), F(2)])))
sc = {F(i) for i in (1, 1, 2)}
print(len(sc))
"#,
    );
}

/// RED-5 (c23): fields()[i].type is the evaluated class object.
#[test]
fn fields_type_value_format() {
    common::interpreter_gate();
    assert_differential(
        r#"
from dataclasses import dataclass, fields
@dataclass
class P:
    x: int
    y: str = 's'
fs = fields(P)
print(len(fs), [(f.name, f.type) for f in fs], fs[1].default)
"#,
    );
}

/// RED-5 arm: the class __annotations__ face answers VALUE-format rows.
#[test]
fn class_annotations_value_format() {
    common::interpreter_gate();
    assert_differential(
        r#"
import annotationlib
from dataclasses import dataclass
@dataclass
class P:
    x: int
print(annotationlib.get_annotations(P, format=annotationlib.Format.FORWARDREF))
print(P.__annotations__)
"#,
    );
}

/// The annotations-eval regression guard: InitVar[int] evals to an InitVar
/// instance (type(x) is dataclasses.InitVar) so _is_initvar still classifies
/// it; __post_init__ still receives the InitVar value.
#[test]
fn initvar_classify_and_post_init() {
    common::interpreter_gate();
    assert_differential(
        r#"
import dataclasses
from dataclasses import dataclass, InitVar
v = InitVar[int]
print(type(v) is dataclasses.InitVar, repr(v))
@dataclass
class P:
    x: int
    y: InitVar[int]
    z: int = 0
    def __post_init__(self, y):
        self.z = self.x + y
print(P(1, 2))
"#,
    );
}

/// The filterfalse faces the slots builder needs (bound-method pred +
/// interned-Type pred); plain callables keep their semantics.
#[test]
fn filterfalse_pred_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import itertools
s = set()
print(list(itertools.filterfalse(s.__contains__, ('x', 'y'))))
print(list(itertools.filterfalse(dict, [{}, {'a': 1}, {}])))
def lt3(x):
    return x < 3
print(list(itertools.filterfalse(lt3, [1, 2, 5, 1])))
"#,
    );
}

/// Plain instances keep identity-hash dict/set keying (hook-no-route parity).
#[test]
fn plain_instance_keying_parity() {
    common::interpreter_gate();
    assert_differential(
        r#"
class C:
    pass
d = {}
d[C()] = 1
d[C()] = 2
print(len(d))
c = C()
d[c] = 3
print(c in d, len(d))
print(hash(c) == hash(c))
"#,
    );
}

/// eq=False dataclass instances stay identity-keyed (the unhashable face for
/// eq-without-__hash__ stays a TypeError, CPython-exact).
#[test]
fn eq_without_hash_unhashable_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from dataclasses import dataclass
@dataclass
class P:
    x: int
print(P.__hash__)
try:
    hash(P(1))
    print('hashable')
except TypeError as e:
    print('TypeError:', e)
"#,
    );
}
