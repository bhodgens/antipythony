// gh #470 (T4 lane sl-470): TypedDict-in-union member identity.
//
// ROOT (H1, measured): vendored typing_extensions._TypedDictMeta.__new__
// mints the tp_dict via `type.__new__(_TypedDictMeta, "Protocol", ...)`
// (the CPython "inherit-from-plain-Generic" trick) and REPAIRS the name
// AFTER with `tp_dict.__name__ = name` / `tp_dict.__qualname__ = name`.
// Ours parked those writes in the class DICT while every identity face
// (the __name__/__qualname__ type slots in class_attr_get, type(x).__name__
// of instances, repr(C), str(C), the union arm_repr, pybind identity arms)
// kept answering the mint-time "Protocol" — pydantic's TypedDict dispatch
// (is_typeddict / _typed_dict_schema keyed on the class face) then missed
// and `dict[str, Example | Reference]` fell through to
// _unknown_type_schema (fastapi S1 models.py:236, T4's sole blocker).
//
// FIX (CPython type.__setattr__ slot semantics, 3.14.7 oracle-verified):
//   - C.__name__ = s / C.__qualname__ = s are SLOT writes: update the
//     payload name/qualname, update the class PyObject's C-layout name
//     mirror (repr + union arms read it), NO dict entry (dict probe stays
//     KeyError), non-str raises
//     "can only assign string to {C.__name__}.__name__, not '{type}'",
//     both class-version counters bump (AttrIC invalidation discipline).
//   - The class-dict read arms for __name__/__qualname__ now answer the
//     SLOT (never the dict copy) — oracle R2/R3: a body-stored
//     __name__ = "InDict" does NOT override the slot read; the
//     qualname→name fallback now reads the live slot.
//   - __module__ body-dict entries already won (dict-first read) and stay.
//
// Adjacent seam pinned here (measured same session, T4 chain's crash site
// typing.py:459 `for type_param in getattr(None, "__type_params__", ...)`):
// None REJECTS every dunder outside CPython's NoneType surface — serving
// the object-virtual marker made the walrus truthy and iterating a builtin
// raised TypeError inside pydantic's dict handler.
//
// Rows: metaclass post-mint rename face, TypedDict-in-union member
// identity (self-contained fastapi-shaped mini), alias pollution,
// assignment errors, dict-absence.

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b).into_owned();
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
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.replace("/var/folders", "<TMP>")
        .replace("/tmp", "<TMP>")
        .replace("TEMPDIR", "<TMP>")
}

/// Run `src` through BOTH interpreters from the same CWD and compare
/// normalized stdout. Both sides must exit 0 (every case self-contains its
/// exception handling so a divergence shows as stdout text, never a
/// nonzero exit).
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("ap_gh470_{}_{}", std::process::id(), tag));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let tmp = dir.join("case.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .current_dir(&dir)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(
        Command::new(common::ap_run_eval_bin())
            .arg(&tmp)
            .current_dir(&dir),
    );
    assert!(
        expected.status.success(),
        "[{tag}] oracle failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        normalize(&actual.stdout),
        normalize(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn t1_metaclass_rename_identity() {
    // H1 exactly: a metaclass __new__ mints with the WRONG name and
    // repairs __name__/__qualname__ AFTER. Every identity face must follow.
    assert_differential(
        r#"
class Meta(type):
    def __new__(mcs, name, bases, ns):
        tp = type.__new__(mcs, 'WRONG', bases, ns)
        tp.__name__ = name
        tp.__qualname__ = name
        return tp

Example = Meta('Example', (object,), {'__module__': 'probed.mod'})
print('name:', Example.__name__)
print('qualname:', Example.__qualname__)
print('module:', Example.__module__)
print('repr:', repr(Example))
print('str:', str(Example))
print('issubclass:', issubclass(Example, object))
print('dict-has-name:', '__name__' in Example.__dict__)
print('dict-has-qual:', '__qualname__' in Example.__dict__)
inst = Example()
print('inst-type-name:', type(inst).__name__)
print('inst-repr-head:', repr(inst).split(' object')[0])
"#,
        "metarename",
    );
}

#[test]
fn t2_name_slot_write_semantics() {
    // type.__setattr__ slot rows: __name__ write moves the slot (not the
    // qualname), __qualname__ write moves repr + __qualname__ (not
    // __name__), non-str rejects, dict stays clean, instance faces follow
    // the live slots.
    assert_differential(
        r#"
class D:
    pass
D.__name__ = 'DNew'
print('name:', D.__name__)
print('qual:', D.__qualname__)
print('repr:', repr(D))
class H:
    pass
H.__qualname__ = 'H9'
print('h-name:', H.__name__)
print('h-qual:', H.__qualname__)
print('h-repr:', repr(H))
try:
    class F: pass
    F.__name__ = 5
except TypeError as e:
    print('int-name:', e)
try:
    class F2: pass
    F2.__qualname__ = 7
except TypeError as e:
    print('int-qual:', e)
class G:
    pass
G.__name__ = 'G2'
print('dict-entry:', G.__dict__.get('__name__', 'ABSENT'))
print('dot-in-dict:', '__name__' in vars(G))
class K:
    pass
k = K()
K.__qualname__ = 'K9'
print('inst-after:', repr(k).split(' object')[0] + ' object>')
"#,
        "slotwrite",
    );
}

#[test]
fn t3_typeddict_in_union_identity() {
    // The #470 wall, self-contained: the EXACT typing_extensions
    // _TypedDictMeta mint mechanism (`type.__new__(meta, 'Protocol',
    // (*generic_base, dict), ns)` then the post-mint __name__/__qualname__
    // repair) + dict[str, Example | Reference] read back through
    // typing.get_args — the union members must carry the minted classes'
    // own module/qualname identity, byte-exact vs oracle.
    assert_differential(
        r#"
import typing

class _TDMeta(type):
    def __new__(cls, name, bases, ns, total=True):
        tp = type.__new__(cls, 'Protocol', (dict,), ns)
        tp.__name__ = name
        if tp.__qualname__ == 'Protocol':
            tp.__qualname__ = name
        return tp

Example = _TDMeta('Example', (), {'__annotations__': {'summary': str}, '__module__': 'mymod'})
Reference = _TDMeta('Reference', (), {'__annotations__': {'ref': str}, '__module__': 'mymod'})

print('ex-module:', Example.__module__)
print('ex-qual:', Example.__qualname__)
print('ex-name:', Example.__name__)
print('ex-repr:', repr(Example))
print('ref-qual:', Reference.__qualname__)
print('ref-name:', Reference.__name__)

U = typing.Union[Example, Reference]
print('union-repr:', repr(U))
for a in typing.get_args(U):
    print('member:', a.__module__ + '.' + a.__qualname__, repr(a))

D = dict[str, Example | Reference]
print('dictalias-repr:', repr(D))
args = typing.get_args(D)
print('dictargs:', len(args), args[0].__name__)
for a in typing.get_args(args[1]):
    print('inner-member:', a.__module__ + '.' + a.__qualname__)
"#,
        "tdunion",
    );
}

#[test]
fn t4_alias_pollution() {
    // Renames must NOT leak into typing constructs built from OTHER
    // classes, and PEP 585/604 aliases made before/after a rename keep
    // their own members' faces.
    assert_differential(
        r#"
import typing

class A:
    pass

pre = dict[str, A]

class B:
    pass
B.__name__ = 'BRenamed'

post = dict[str, A | B]
print('pre-repr:', repr(pre))
print('post-repr:', repr(post))
print('a-name:', A.__name__)
print('b-name:', B.__name__)
print('b-qual:', B.__qualname__)
for a in typing.get_args(typing.get_args(post)[1]):
    print('member:', getattr(a, '__module__', '?') + '.' + getattr(a, '__qualname__', '?'))
u = typing.Union[A, A]
print('dedup:', repr(u))
print('issub-B-dict:', issubclass(B, dict))
"#,
        "pollution",
    );
}

#[test]
fn t5_none_dunder_surface() {
    // gh #470 adjacent seam: None answers ONLY the NoneType dunder surface;
    // every other dunder probe (getattr-with-default, hasattr) must miss
    // — typing.py's `owner_type_params := getattr(owner, '__type_params__',
    // None)` walrus depended on the default kicking in.
    assert_differential(
        r#"
print('type_params:', getattr(None, '__type_params__', 'DEF'))
print('annotate:', getattr(None, '__annotate__', 'DEF'))
print('required_keys:', getattr(None, '__required_keys__', 'DEF'))
print('has-tp:', hasattr(None, '__type_params__'))
print('has-ann:', hasattr(None, '__annotate__'))
print('orig_bases:', getattr(None, '__orig_bases__', 'DEF'))
print('bool-class:', getattr(None, '__class__').__name__)
tp = type(None).__type_params__
print('noneType-tp:', repr(tp))
"#,
        "nonesurf",
    );
}

#[test]
fn gh486_static_type_name_set_rejects() {
    // gh #486: the #470 name-slot intercept must carry CPython's
    // immutable-type gate — static/builtin type faces REFUSE
    // __name__/__qualname__ writes with the byte-exact TypeError (the
    // non-str value check comes AFTER the gate: `str.__name__ = 5` names
    // the immutable type, not the int). `del int.__name__` answers the
    // SET-shape text (type_set_name has no del arm; CPython renders
    // slotdeallocated's set message).
    common::interpreter_gate();
    assert_differential(
        r#"
def t(label, fn):
    try:
        r = fn()
        print(label, '->', repr(r))
    except Exception as ex:
        print(label, '-> ' + type(ex).__name__ + ': ' + str(ex))
def a():
    int.__name__ = 'NotInt'
    return int.__name__
def b():
    int.__qualname__ = 'NotInt'
def c():
    str.__name__ = 5
def d():
    del int.__name__
    return int.__name__
def e():
    del str.__qualname__
def f():
    list.__name__ = 'NotList'
t('int set', a)
t('int qual set', b)
t('str set nonstr', c)
t('int del', d)
t('str qual del', e)
t('list set', f)
print('names:', int.__name__, str.__name__, list.__name__)
"#,
        "static_name_set",
    );
}

#[test]
fn gh486_heap_type_del_and_builtin_exc_gate() {
    // gh #486 del-shape rows: heap types ARE renamable but NOT deletable —
    // `del E.__name__` raises TypeError "cannot delete" with the LIVE
    // (post-rename) name face. Builtin exception classes are static in
    // CPython (ValueError rejects) while their Python SUBCLASSES stay
    // renamable heap types (the _TypedDictMeta repair path).
    common::interpreter_gate();
    assert_differential(
        r#"
def t(label, fn):
    try:
        r = fn()
        print(label, '->', repr(r))
    except Exception as ex:
        print(label, '-> ' + type(ex).__name__ + ': ' + str(ex))
class E:
    pass
E.__name__ = 'W'
t('del name', lambda: delattr(E, '__name__'))
print('after del:', E.__name__, E.__qualname__)
t('del qual', lambda: delattr(E, '__qualname__'))
print('qual after:', E.__qualname__)
t('set nonstr', lambda: setattr(E, '__name__', 5))
t('rename again ok', lambda: (setattr(E, '__name__', 'Z'), E.__name__))
t('ValueError set', lambda: setattr(ValueError, '__name__', 'NV'))
t('ValueError del', lambda: delattr(ValueError, '__name__'))
print('ve name:', ValueError.__name__)
class MyErr(Exception):
    pass
t('user exc rename', lambda: (setattr(MyErr, '__name__', 'OK'), MyErr.__name__))
t('user exc del', lambda: delattr(MyErr, '__name__'))
"#,
        "heap_name_del",
    );
}
