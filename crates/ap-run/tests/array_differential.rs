//! gh #483 — native `array` module face, byte-exact differential vs
//! /opt/homebrew/bin/python3.14 (this host's oracle).
//!
//! Truth table: .scratch/arr/truth.md (probes 1-8, re-verified live
//! 2026-12-18 with probes 10-13). Model: Opaque("array.array") carrying
//! the RAW C buffer (<data>, typecode-str <tc>, <isz>) with the class
//! identity riding the struct.Struct class_ref precedent (gh #316):
//! type(x) IS array.array, __name__ "array", repr <class 'array.array'>.
//!
//! The T4 floor (anyio/_backends/_asyncio.py) is `import array` +
//! array('i') + array('i', list); the pins below cover the full face:
//! ctor matrix, itemsize, reprs (incl the 'u'-as-str and f32-round-trip
//! rows), error dialects, index/slice/del, tobytes/frombytes, bytes()/
//! memoryview interop, len/bool/iter/concat/repeat, and the live-probed
//! overflow cascade (probe10/13 matrix).
//!
//! Documented deviations (truth.md Deviations — pinned as OUR behavior,
//! deliberately NOT oracle-equal):
//!   - pickle stays OUT (no _array_reconstructor in the v1 face).
//!   - buffer_info ADDRESS is a synthetic handle — normalize masks 0x…;
//!     the len component is pinned exact.
//!   - 'u' DeprecationWarning is not emitted (warnings infra out of scope).

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
    // Mask 0x… addresses (buffer_info handle, memoryview repr) on both sides.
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
        out.push(s[i..].chars().next().unwrap());
        i += s[i..].chars().next().unwrap().len_utf8();
    }
    out
}

/// Run `src` under both interpreters; assert identical (normalized) stdout.
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh483_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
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
}

/// Every row prints "expr -> value" or "expr -> raise Type : msg" so a
/// divergence is a stdout line, never an aborted script. The exec-fallback
/// arm makes statement rows (assignments, multi-stmt) work in BOTH
/// engines; a successful statement prints "<expr> -> exec ok" identically.
const T: &str = "
import warnings
warnings.simplefilter('ignore', DeprecationWarning)
def T(expr):
    try:
        print(expr, '->', eval(expr))
        return
    except SyntaxError:
        pass
    except Exception as e:
        print(expr, '-> raise', type(e).__name__, ':', e)
        return
    try:
        exec(expr, globals())
        print(expr, '-> exec ok')
    except Exception as e:
        print(expr, '-> raise', type(e).__name__, ':', e)
";

// 1. The T4 floor: import + anyio's exact usage shapes (the S5 stop).
#[test]
fn t01_anyio_floor() {
    assert_differential(
        r#"
import array
fds = array.array("i")
fds.append(3)
fdarray = array.array("i", [4, 5, 6])
print(len(fds), len(fdarray), fdarray.tolist())
print(bytes(fdarray))
print(fdarray[0], fdarray[-1])
"#,
        "anyio_floor",
    );
}

// 2. Module face: typecodes, public names, ArrayType identity, __reduce__.
#[test]
fn t02_module_face() {
    assert_differential(
        &format!(
            r#"{T}import array
T("array.typecodes")
T("array.__name__")
T("array.__doc__[:60]")
T("array.ArrayType is array.array")
T("repr(array.array)")
T("sorted(n for n in dir(array) if not n.startswith('_'))")
T("array.array('i',[1]).__reduce__()")"#
        ),
        "module_face",
    );
}

// 3. itemsize matrix (truth.md: b/B=1 u/w=4 h/H=2 i/I=4 l/L=8 q/Q=8 f=4 d=8).
#[test]
fn t03_itemsize_matrix() {
    assert_differential(
        &format!(
            r#"{T}import array
for tc in 'bBuwhHiIlLqQfd':
    print("itemsize[" + tc + "]", array.array(tc).itemsize)
    print("typecode[" + tc + "]", array.array(tc).typecode)"#
        ),
        "itemsize",
    );
}

// 4. repr texts: empty, ints, 'u' payload-as-STR, f32 round-trip rows.
#[test]
fn t04_repr_rows() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
T("repr(A('i'))")
T("repr(A('i',[1,2,3]))")
T("repr(A('u','ab'))")
T("repr(A('u'))")
T("repr(A('w','x'))")
T("repr(A('f',[1/3]))")
T("repr(A('f',[0.1]))")
T("repr(A('f',[1e20]))")
T("repr(A('f',[123456789.0]))")
T("repr(A('f',[float('nan')]))")
T("repr(A('f',[float('inf')]))")
T("repr(A('f',[float('-inf')]))")
T("repr(A('d',[-0.0]))")
T("repr(A('b',[-1,-2]))")
T("repr(A('q',[2**62]))")
T("str(A('i',[1])) == repr(A('i',[1]))")"#
        ),
        "repr_rows",
    );
}

// 5. ctor error dialects (arity, typecode shape, str-init guard ORDER).
#[test]
fn t05_ctor_errors() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
T("A()")
T("A('x')")
T("A(b'i')")
T("A(None)")
T("A(1)")
T("A('xy')")
T("A('i','y')")
T("A('x','y')")
T("A('i',1)")
T("A('u',1)")
T("A('i',bytes([1,2]))")
T("A('i',bytes([1,0,0,0,2,0,0,0])).tolist()")
T("A('b',[300])")
T("A('i',[256]).tolist()")
T("A('f',['x'])")
T("A('b',['x'])")
T("A('i',['a'])")
T("A('l', bytes(7))")
T("A('u', bytes([1]))")
T("A('w',bytes(3))")"#
        ),
        "ctor_errors",
    );
}

// 6. class identity (the finished type(A('i')).__name__ row) + properties.
#[test]
fn t06_class_identity() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
a = A('i',[1])
T("type(a) is A")
T("type(a).__name__")
T("type(a) is array.ArrayType")
T("array.ArrayType is array.array")
T("repr(A)")
T("A.__module__")
T("A.__name__")
T("A.__qualname__")
T("a.__class__ is A")
T("isinstance(a, A)")
T("a.typecode")
T("a.itemsize")
T("bool(A('i'))")
T("bool(A('i',[1]))")
T("len(A('i',[1,2]))")
T("A('d',[1.0]).__class__.__name__")
T("__import__('array').array is A")
T("[c.__name__ for c in type(a).__mro__]")"#
        ),
        "class_identity",
    );
}

// 7. method error dialects: extend/index/remove/pop/fromlist.
#[test]
fn t07_method_errors() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
T("A('i').extend(A('f',[1.0]))")
T("A('u','a').extend(A('w','b'))")
T("A('f',[1.0]).extend('x')")
T("A('i',[1]).extend('x')")
T("A('i').fromlist((1,2))")
T("A('i').index(9)")
T("A('i').remove(9)")
T("A('i').pop()")
T("A('i',[1]).pop(10)")
T("A('i',[1]).pop(-10)")
h = A('i',[5,1,5,2,5])
T("h.index(5)")
T("h.index(5,1)")
T("h.index(5,1,3)")
T("h.index(2,-3)")
T("h.count(5)")
T("h.count(9)")
T("h.pop()")
T("h.pop(0)")
T("h.tolist()")
T("A('i').extend(range(3))")
c = A('i')
T("c.extend(x*2 for x in range(3))")
T("c.tolist()")
T("A('f').extend([1, 2])")
T("A('f',[1]).extend((2.5,))")
T("A('i').append(object())")
T("A('f').append(object())")
T("A('b').append(1.0)")
T("A('u').append('ab')")
T("A('u').append(b'a')")
u = A('u','a')
T("u.append('z')")
T("repr(u)")"#
        ),
        "method_errors",
    );
}

// 8. indexing/slicing/deletion + setitem coercion.
#[test]
fn t08_index_slice_del() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
a = A('i',[1,2,3,4])
T("a[5]")
T("a[-5]")
T("a['a']")
T("a[0.0]")
T("a[1]")
T("a[-1]")
T("repr(a[1:3])")
T("repr(a[10:20])")
T("a[::-1].tolist()")
T("a[::2].tolist()")
T("repr(a[1:3]) if True else 0")
b = A('i',[1,2])
T("b.__setitem__(0, 9)")
T("b.tolist()")
T("b.__setitem__(0, 'x')")
T("b.__setitem__(0, 1.5)")
e = A('i',[1,2,3])
T("e.__setitem__(slice(1,3), A('i',[7,8]))")
T("e.tolist()")
f2 = A('i',[1,2,3])
T("f2.__setitem__(slice(1,2), [9])")
g = A('i',[1,2,3])
T("g.__delitem__(0)")
T("g.tolist()")
h2 = A('i',[1,2,3,4])
T("h2.__delitem__(slice(1,3))")
T("h2.tolist()")
T("A('i',[1,2,3])[True]")
j = A('i',[1,2,3])
T("j.__setitem__(True, 9)")
T("j.tolist()")
T("a.__setitem__(slice(1,2), None)")
k = A('i',[1,2,3,4])
T("repr(k[1:2])")
T("repr(k[0:0])")
ins = A('i',[1,2])
T("ins.insert(10, 9)")
T("ins.insert(-1, 8)")
T("ins.tolist()")
T("ins.insert(0, [1])")
T("A('i',[1,2]).__getitem__(2**70)")"#
        ),
        "index_slice_del",
    );
}

// 9. buffer interop: tobytes/frombytes/bytes()/bytearray()/memoryview.
#[test]
fn t09_buffer_interop() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
a = A('i',[1,2])
T("a.tobytes().hex()")
T("bytes(a)")
T("bytearray(a)")
T("memoryview(a).nbytes")
T("len(memoryview(a))")
T("memoryview(a).itemsize")
T("memoryview(a).format")
T("memoryview(a).tobytes().hex()")
T("memoryview(a).cast('B').tobytes().hex()")
T("memoryview(a).cast('B').nbytes")
T("memoryview(a).tolist()")
T("list(memoryview(a))")
T("A('i',memoryview(A('i',[7,8]))).tolist()")
T("A('i',memoryview(bytes.fromhex('0100000002000000'))).tolist()")
T("memoryview(A('u','a')).format")
T("memoryview(A('w','a')).format")
T("memoryview(A('b',[1])).format")
T("memoryview(A('Q',[1])).format")
x = A('B')
T("x.frombytes(b'abc')")
T("x.tolist()")
T("A('i').frombytes('x')")
y = A('f')
T("y.frombytes(bytes.fromhex('0000c03f'))")
T("y.tolist()")
T("A('i',[1,2]).frombytes(bytes.fromhex('0300'))")
z = A('i',[1,2])
T("z.byteswap()")
T("z.tobytes().hex()")
T("A('i',[1,2]).tolist()")
T("A('u','ab').tobytes() == A('w','ab').tobytes()")
T("A('u',[chr(0x101)]).tobytes().hex()")
T("A('u','ab').tounicode()")
T("A('i',[1]).tounicode()")
uf = A('u')
T("uf.fromunicode('ab')")
T("repr(uf)")
T("A('i',[1]).fromunicode('ab')")
import io
buf = io.BytesIO()
T("A('i',[1,2]).tofile(buf)")
T("buf.getvalue().hex()")
r = A('i')
T("r.fromfile(io.BytesIO(bytes.fromhex('01000000')), 1)")
T("r.tolist()")
T("A('i').fromfile(io.BytesIO(b'ab'), 2)")
T("A('i',[1,2,3]).buffer_info()[1]")
T("A('i').buffer_info()[1]")
T("type(memoryview(A('i',[1]))).__name__")"#
        ),
        "buffer_interop",
    );
}

// 10. iteration, containment, equality/ordering cross-typecode.
#[test]
fn t10_iter_eq() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
T("list(A('i',[1,2]))")
T("list(A('u','ab'))")
T("list(A('f',[1.5]))")
T("3 in A('i',[1,2,3])")
T("9 in A('i',[1,2,3])")
T("'a' in A('u','ab')")
T("1.0 in A('f',[1.0,2.0])")
T("A('i',[1,2]) == A('i',[1,2])")
T("A('i',[1,2]) == A('B',[1,2])")
T("A('i',[1,2]) == [1,2]")
T("A('u','ab') == A('w','ab')")
T("A('f',[1.0]) == A('d',[1.0])")
T("A('i',[5]) == A('i',[5,0])")
T("A('i',[1,2]) != A('i',[1,3])")
T("A('i',[1,2]) < A('i',[1,3])")
T("A('i',[1]) < A('d',[2])")
T("A('u','a') < A('u','b')")
T("A('i',[1]) < [1]")
T("A('i') < A('i',[1])")
T("A('i',[1]) >= A('B',[1])")
T("hash(A('i',[1]))")
T("iter(A('i',[1])).__class__.__name__ != 'bad'")
T("list(A('d',[1.5,2.5]))")"#
        ),
        "iter_eq",
    );
}

// 11. concat/repeat operators incl the exact TypeError dialects.
#[test]
fn t11_ops() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
T("repr(A('i',[1,2]) + A('i',[3]))")
T("A('i',[1,2]) + [3]")
T("A('i',[1,2]) + A('d',[1])")
T("repr(A('i',[1,2]) * 2)")
T("repr(3 * A('i',[1,2]))")
T("repr(A('i',[1,2]) * 0)")
T("repr(A('i',[1,2]) * -1)")
T("A('i',[1,2]) * 2.5")
T("A('i',[1,2]) * 'x'")
T("repr(A('w','a') + A('w','b'))")
T("repr(A('f',[1.0]) + A('f',[2.0]))")
T("repr(A('u','a') + A('u','b'))")
x = A('i',[1])
T("x.__iadd__(A('i',[2]))")
T("repr(x)")
T("x.__iadd__([3])")
y = A('i',[1])
T("y.__imul__(2)")
T("repr(y)")
T("y.__imul__(2.5)")
z = A('u','a')
T("z.extend(A('u','b'))")
T("repr(z)")
T("A('i',[1,2]).copy() if hasattr(A('i'),'copy') else 'nocopy'")
w = A('i',[1,2])
T("w.reverse()")
T("w.tolist()")
T("w.clear()")
T("repr(w)")
q = A('i',[9])
T("q.fromlist([1,2])")
T("repr(q)")
T("A('B', bytearray(b'ab')).tolist()")
T("A('B', range(3)).tolist()")
T("A('i', (x for x in [1,2])).tolist()")
T("A('i', A('d',[1.9]))")
T("A('b', A('i',[1])).tolist()")
T("A('i', frozenset()).tolist()")"#
        ),
        "ops",
    );
}

// 12. overflow dialect matrix (probe10/13 live-verified): the in-i64
// signed cascade texts + the outside-i64 band per typecode.
#[test]
fn t12_overflow_dialects() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
for tc in 'bBhHiIlLqQ':
    for x in (256, -256, 65536, 70000, -70000, 2147483648, -2147483649, 4294967296, 2**40, -2**40, 2**63, -2**63-1, 2**64, 2**100, -2**100):
        T(f"A({{tc!r}},[{{x}}])")
T("A('f').append(1e40)")
T("A('f').append(2**100)")
T("A('d').append(2**100)")
T("A('i').append(True)")
T("A('i').tolist()")"#
        ),
        "overflow_dialects",
    );
}

// 13. surface rows: instance/class dir, docs, tolist shape rows.
#[test]
fn t13_surface_rows() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
T("dir(A('i')) == dir(A)")
T("sorted(n for n in dir(A('i')) if not n.startswith('__'))")
T("A.__doc__[:60]")
T("array.__doc__[:60]")
T("A('w','x').tolist()")
T("A('u',chr(0x1F600)).tolist()")
T("A('d',[0.1,0.2]).tolist() == [0.1,0.2]")
T("A('f',[0.1]).tolist()")
T("A('f',[1e300]).tolist()")
T("repr(A('f',[1e300]))")
T("repr(A('f',[-1e300]))")
T("A('u',['a','b']).tolist()")
T("len(A('w','abc'))")
T("bool(A('w',''))")
T("A('i',[True,False]).tolist()")
T("A('i',[-0]).tolist()")
T("repr(A('i',[-0]))")
T("A('f',[1.0,2.0]) + A('f',[3.0]) != 0")"#
        ),
        "surface_rows",
    );
}

// 14. str-init guard ordering + bad typecode with initializer (truth.md
// ctor line: A('x','y') fires cannot-use-str BEFORE bad-typecode).
#[test]
fn t14_guard_order() {
    assert_differential(
        &format!(
            r#"{T}import array
A = array.array
T("A('x','y')")
T("A('i','y')")
T("A('u','y').tolist()")
T("A('b','xy')")
T("A('f','1.5')")"#
        ),
        "guard_order",
    );
}
