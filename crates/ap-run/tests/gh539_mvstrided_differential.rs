//! gh539_mvstrided_differential — memoryview element-unit slicing for
//! NON-CONTIGUOUS views (gh #539).
//!
//! The 3.14.7 oracle probes (each pin below rides a live cpython3.14 run on
//! this host, `/opt/homebrew/bin/python3.14`):
//!
//! * 1-D strided slicing: mv[a:b:c] indexes in ELEMENTS (start offsets
//!   scale by the element stride), a step != 1 sub-view carries the
//!   flattened stride (stride0 * step, SIGNED for negative steps), keeps
//!   format/itemsize/readonly, and answers element-count nbytes.
//! * Negative steps: mv[::-1] walks down with strides (-1,); bounds
//!   normalize per slice.indices (None lo -> n0-1, None hi -> before-0).
//! * mv[i] on any 1-D view reads start + i*stride; OOB raises the
//!   DIMENSIONAL IndexError text ("index out of bounds on dimension 1").
//! * Key dialect: non-int/non-slice keys -> TypeError "memoryview: invalid
//!   slice key"; mv[(i,)] == mv[i]; empty tuple -> NotImplementedError
//!   "sub-views are not implemented"; int+slice tuple -> TypeError
//!   "memoryview: invalid slice key"; all-slice tuple ->
//!   NotImplementedError "multi-dimensional slicing is not implemented".
//! * Gathered faces (tobytes/tolist/iter/hex/eq) ride the stride — a
//!   strided view of b'abcdef' gathers [a,c,e], not a packed window.
//! * N-D: axis-0 step slicing works (m2[0:2:2], m2[::-1] -> strides
//!   (-4,1)); cast(shape=[...]) reshapes onto the N-D face (mismatch:
//!   TypeError "memoryview: product(shape) * itemsize != buffer size");
//!   nested tolist over the shape.
//! * cast on a strided view raises "memoryview: casts are restricted to
//!   C-contiguous views" (both byte->i and i->B directions).
//!
//! DEFERRAL (disclosed in the commit): the WRITE faces on strided 1-D
//! views (mv[i]=v slice-assign scatter, del) stay at the v0 reject — the
//! writable element-unit assignment band is gh #439's commit 3ee6491f,
//! which is NOT on the gh #539 base (dfe24e46). The read surface is
//! oracle-exact here; the write band lands with the #439 merge.
//!
//! Differential probes vs live CPython 3.14 (resolved by tests/common).
//! Both interpreters run the SAME source; stdout bytes + exit code must
//! match byte-exactly. Repr addresses are masked on both sides.

mod common;

fn ap_run_eval() -> std::path::PathBuf {
    common::probe_bin_path()
}

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("ap_gh539_mv_{}_{}.py", std::process::id(), stamp));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual =
        common::fenced_output(common::diagnostic_env::clean_command(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "probe {name}: exit code mismatch\n-- ref stdout --\n{expected_out}\n-- our stdout --\n{actual_out}\n-- our stderr --\n{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(expected_out, actual_out, "probe {name}: stdout mismatch");
}

/// Case 1: the gh #539 headline — 1-D step slicing faces (len/nbytes/
/// strides/shape/format/tobytes/tolist/indexing) on a bytearray view.
#[test]
fn case01_strided_slice_faces() {
    common::interpreter_gate();
    check(
        "case01-strided-slice-faces",
        r#"
ba = bytearray(b'hello world')
mv = memoryview(ba)
s = mv[2:9:2]
print(s.tolist(), s.tobytes(), len(s), s.nbytes, s.strides, s.shape, s.ndim, s.format, s.itemsize)
print(s[0], s[-1], s[1])
print(repr(type(s).__name__))
s2 = mv[1::3]
print(s2.tolist(), s2.tobytes(), s2.strides)
s3 = mv[-4::2]
print(s3.tolist(), len(s3))
s4 = mv[5:2]
print(len(s4), s4.tolist(), s4.strides, s4.nbytes)
print(mv[3:100:2].tolist(), mv[-100:3:2].tolist(), mv[8:3:2].tolist())
print(mv[-1:-5:-2].tolist())
"#,
    );
}

/// Case 2: negative steps — mv[::-1] walks down with the signed stride;
/// the sub-view's element reads index start + k*stride.
#[test]
fn case02_negative_step() {
    common::interpreter_gate();
    check(
        "case02-negative-step",
        r#"
mv = memoryview(bytearray(b'hello world'))
r = mv[::-1]
print(r.tolist(), r.strides, r.shape, r.nbytes, r.tobytes())
print(r[0], r[-1], len(r))
r2 = mv[9:1:-2]
print(r2.tolist(), r2.strides, r2.shape, r2.nbytes)
print(bool(r), bool(mv[9:10:5]))
"#,
    );
}

/// Case 3: step-0 and the indexing error dialect.
#[test]
fn case03_step0_and_index_errors() {
    common::interpreter_gate();
    check(
        "case03-step0-and-index-errors",
        r#"
mv = memoryview(b'abcdef')
try:
    mv[::0]
except Exception as e:
    print('step0:', type(e).__name__, e)
try:
    mv[100]
except Exception as e:
    print('oob:', type(e).__name__, e)
try:
    mv[-100]
except Exception as e:
    print('negoob:', type(e).__name__, e)
s = memoryview(b'abcdef')[::2]
try:
    s[-4]
except Exception as e:
    print('strided oob:', type(e).__name__, e)
"#,
    );
}

/// Case 4: the key dialect — invalid keys, singleton tuples, empty tuple,
/// mixed int+slice tuples, all-slice tuples (1-D and 2-D faces).
#[test]
fn case04_key_dialect() {
    common::interpreter_gate();
    check(
        "case04-key-dialect",
        r#"
mv = memoryview(b'abcdef')
for expr in ["mv['x']", "mv[1.5]", "mv[None]", "mv[b'a']", "mv[()]"]:
    try:
        print(expr, '->', repr(eval(expr)))
    except Exception as e:
        print(expr, '->', type(e).__name__, e)
print('tuple1:', mv[(1,)], mv[(True,)], mv[(False,)])
try:
    print(mv[(1,2)])
except Exception as e:
    print('tuple2:', type(e).__name__, e)
try:
    print(mv[(slice(1,3),)])
except Exception as e:
    print('tupleslice:', type(e).__name__, e)
m2 = memoryview(bytearray(b'abcdefgh')).cast('B', shape=[2,4])
try:
    print(m2[:, 1])
except Exception as e:
    print('2d mix1:', type(e).__name__, e)
try:
    print(m2[0, :])
except Exception as e:
    print('2d mix2:', type(e).__name__, e)
try:
    print(m2[0:1, 1])
except Exception as e:
    print('2d mix3:', type(e).__name__, e)
try:
    print(m2[0:2, 0:2])
except Exception as e:
    print('2d allslice:', type(e).__name__, e)
try:
    print(m2[()])
except Exception as e:
    print('2d empty:', type(e).__name__, e)
try:
    print(m2[(0,)])
except Exception as e:
    print('2d short tuple:', type(e).__name__, e)
"#,
    );
}

/// Case 5: gathered faces ride the stride — tobytes/tolist/iter/hex/eq
/// on a strided byte view; eq between strided and contiguous views.
#[test]
fn case05_gathered_faces() {
    common::interpreter_gate();
    check(
        "case05-gathered-faces",
        r#"
v1 = memoryview(b'abcdef')[::2]
v2 = memoryview(b'.c.e.y.')[0:6:2]
v3 = memoryview(b'..cey..')[2:5]
print(v1.tolist(), list(v1), v1.tobytes(), v1.hex())
print('eq:', v1 == v3, v1 == v2, v1 != v2)
print('eq bytes:', v1 == b'ace', v1 == bytearray(b'ace'))
print('index/count:', v1.index(99), v1.count(97))
w = memoryview(bytearray(b'0123456789'))[::-2]
print(w.tolist(), w.index(49), w.count(49))
try:
    print(w.index(48))
except ValueError as e:
    print('idx miss:', e)
ro = v1.toreadonly()
print('ro:', ro.tolist(), ro.readonly, ro.strides)
try:
    hash(ro)
    print('hash ro: ok')
except Exception as e:
    print('hash ro:', type(e).__name__, e)
"#,
    );
}

/// Case 6: format-carrying strided views (array 'i'/'h') — element-unit
/// stride rides, multi-byte LE reads skip whole elements.
#[test]
fn case06_fmt_strided() {
    common::interpreter_gate();
    check(
        "case06-fmt-strided",
        r#"
import array
a = array.array('i', [10,20,30,40,50])
mv = memoryview(a)
sa = mv[1::2]
print(sa.format, sa.itemsize, len(sa), sa.tolist(), sa.strides, sa.nbytes)
print(sa[0], sa[-1], sa[1])
print(sa.tobytes().hex())
h = array.array('h', [1,2,3,4,5,6,7])
sh = memoryview(h)[1::2]
print(sh.tolist(), sh.nbytes, sh.strides, sh.itemsize, sh.tobytes().hex())
mc = memoryview(bytearray(b'01234567')).cast('i')
sc = mc[0:4:2]
print(sc.tolist(), sc.strides, sc.format)
ec = mc[8:2:2]
print(len(ec), ec.tolist(), ec.strides, ec.nbytes)
"#,
    );
}

/// Case 7: cast on a strided view raises the C-contiguous restriction;
/// composition of strided slices multiplies strides.
#[test]
fn case07_cast_gate_and_compose() {
    common::interpreter_gate();
    check(
        "case07-cast-gate-and-compose",
        r#"
mv = memoryview(b'abcdef')
s = mv[::2]
try:
    s.cast('i')
except Exception as e:
    print('byte->i:', type(e).__name__, e)
import array
a = array.array('i', [1,2,3,4])
try:
    memoryview(a)[::2].cast('B')
except Exception as e:
    print('i->B:', type(e).__name__, e)
st = memoryview(b'abcdefghijklmnop')[::4]
print(st.tolist(), st.strides)
st2 = st[::-1]
print(st2.tolist(), st2.strides)
st3 = memoryview(b'abcdef')[::2][1::2]
print(st3.tolist(), st3.strides)
"#,
    );
}

/// Case 8: N-D axis-0 step slicing + the cast(shape) N-D reshape face.
#[test]
fn case08_nd_faces() {
    common::interpreter_gate();
    check(
        "case08-nd-faces",
        r#"
mv = memoryview(bytearray(b'abcdefgh'))
m2 = mv.cast('B', shape=[2,4])
print(m2.tolist(), m2.strides, m2.shape, m2.ndim, len(m2))
print(m2[1, 2], m2[0, 0], m2[1, 3])
m2r = m2[::-1]
print(m2r.tolist(), m2r.strides, m2r.shape)
m2s = m2[0:2:2]
print(m2s.tolist(), m2s.strides, m2s.shape)
d3 = mv.cast('B', shape=[2,2,2])
print(d3.tolist(), d3.strides)
try:
    mv.cast('B', shape=[2,5])
except Exception as e:
    print('bad shape:', type(e).__name__, e)
t = mv.cast('B', shape=(2,4))
print(t.tolist(), t.strides)
print(mv.cast('B', shape=[8]).shape)
"#,
    );
}

/// Case 9: released views + lifecycle across strided faces.
#[test]
fn case09_released_lifecycle() {
    common::interpreter_gate();
    check(
        "case09-released-lifecycle",
        r#"
s = memoryview(bytearray(b'abcdef'))[::2]
s.release()
try:
    s[0]
except Exception as e:
    print('idx:', type(e).__name__, e)
try:
    s[0:1]
except Exception as e:
    print('slice:', type(e).__name__, e)
try:
    len(s)
except Exception as e:
    print('len:', type(e).__name__, e)
inner = memoryview(bytearray(b'0123456789'))[1::3]
outer = memoryview(inner)
print('re-export:', outer.tolist(), outer.strides, outer.shape, outer.nbytes)
"#,
    );
}

/// Case 10: contiguous slice of a strided view + eq/bool faces on the
/// window sub-view; the gh #249-style 1-D packed path is untouched.
#[test]
fn case10_regression_contiguous() {
    common::interpreter_gate();
    check(
        "case10-regression-contiguous",
        r#"
mv = memoryview(b'abcdef')
s = mv[1:4]
print(type(s).__name__, len(s), repr(s.tobytes()))
print(list(mv), mv[-1], mv[-2])
t = memoryview(b'abcdef')[::2][0:2]
print(t.tolist(), t.strides, len(t))
full = mv[:]
print(full.tolist(), full.strides, len(full), full.nbytes)
c = memoryview(b'abc') == memoryview(b'abc')
print(c, memoryview(b'abc') == memoryview(b'xabcx')[1:4])
"#,
    );
}
