//! bughunt_gcfix_slice — pins for the 2026-11-27 bughunt addendum findings
//! A1, A3, A4, A10 (ap-run). Each pin is differential vs CPython 3.14
//! (stdout + exit code byte-exact, via the shared `common` harness).
//!
//! Non-vacuity: every pin was proven RED against the pre-fix source (fix
//! reverted -> assertion fails; fix restored -> passes). See the wave report
//! for the RED/GREEN transcripts.

mod common;

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let src_file = std::env::temp_dir().join(format!("gcfix_slice_{name}.py"));
    std::fs::write(&src_file, src).expect("write probe");
    let reference = std::process::Command::new(py)
        .arg("-S")
        .arg(&src_file)
        .output()
        .expect("reference python");
    let (out, err, code) = common::run_aprun_eval(src);
    assert_eq!(
        reference.status.code(),
        Some(code),
        "probe {name}: exit code mismatch\n ref: {:?}\n ours: {}\n stderr: {}",
        reference.status.code(),
        code,
        String::from_utf8_lossy(&err)
    );
    assert_eq!(
        reference.stdout,
        out,
        "probe {name}: stdout mismatch\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&reference.stdout),
        String::from_utf8_lossy(&out)
    );
}

// A1: len(range(0, 2**63, 2**62)) — the (stop - start) span overflows i64;
// CPython reports the saturated length 2. Pre-fix this panicked with
// "attempt to add with overflow" (rc 134).
#[test]
fn a1_len_range_span_overflow() {
    common::interpreter_gate();
    check(
        "a1_len_range_span_overflow",
        r#"
print(len(range(0, 2**63, 2**62)))
print(len(range(0, 2**63, 2**64)))
print(len(range(0, 10, 3)))
print(len(range(10, 0, -3)))
print(len(range(5, 5)))
"#,
    );
}

// A1b: the length itself overflowing ssize_t raises OverflowError in
// CPython (len(range(2**63, 0, -1))); the message is pinned via stderr-free
// class-name printing (traceback text is format-fragile, so print the class).
#[test]
fn a1_len_range_overflow_error() {
    common::interpreter_gate();
    check(
        "a1_len_range_overflow_error",
        r#"
try:
    len(range(-(2**62), 2**62, 1))
except OverflowError as e:
    print("OverflowError", e)
else:
    print("no-overflow")
"#,
    );
}

// A3: an index that does not fit a C ssize_t raises IndexError
// "cannot fit 'int' into an index-sized integer" (CPython
// PyNumber_AsSsize_t). Pre-fix `[1,2,3][2**64]` silently returned 1
// (unwrap_or(0)).
#[test]
fn a3_index_too_large() {
    common::interpreter_gate();
    check(
        "a3_index_too_large",
        r#"
for obj in ([1, 2, 3], "abc", (1, 2, 3), b"abc"):
    try:
        obj[2**64]
    except IndexError as e:
        print(type(obj).__name__, "IndexError", e)
    try:
        obj[-2**64]
    except IndexError as e:
        print(type(obj).__name__, "IndexError", e)
# negative bigints that DO fit after wrap-around still index normally
print([1, 2, 3][-1])
"#,
    );
}

// A4: slice assignment with step==1 splices — a replacement SHORTER than
// the removed span keeps the tail. Pre-fix `a[1:4]='xy'` dropped the
// trailing element ([0,'x','y'] vs CPython [0,'x','y',4]).
#[test]
fn a4_slice_assign_shorter_replacement() {
    common::interpreter_gate();
    check(
        "a4_slice_assign_shorter_replacement",
        r#"
a = [0, 1, 2, 3, 4]
a[1:4] = 'xy'
print(a)
b = [0, 1, 2, 3, 4]
b[1:4] = 'xyz'   # equal length
print(b)
c = [0, 1, 2, 3, 4]
c[1:4] = 'wxyz'  # longer
print(c)
d = [0, 1, 2, 3, 4]
d[1:1] = 'ab'    # insert at 1
print(d)
e = [0, 1, 2, 3, 4]
e[1:4] = []      # delete span
print(e)
"#,
    );
}

// A10: list.insert clamps a negative index to [-len, len] BEFORE the
// negative shift — insert(-1, x) on [1,2,3] gives [1,2,x,3]. Pre-fix the
// clamp sent -1 to 0 ([9,1,2,3]).
#[test]
fn a10_list_insert_negative_index() {
    common::interpreter_gate();
    check(
        "a10_list_insert_negative_index",
        r#"
l = [1, 2, 3]
l.insert(-1, 9)
print(l)
l2 = [1, 2, 3]
l2.insert(-5, 9)   # below -len clamps to front
print(l2)
l3 = [1, 2, 3]
l3.insert(99, 9)   # above len clamps to end
print(l3)
l4 = [1, 2, 3]
print(l4.insert(0, 9), l4)
print(list.insert(l4, -1, 7), l4)
"#,
    );
}
