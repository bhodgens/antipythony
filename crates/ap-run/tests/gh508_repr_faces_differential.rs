//! gh #508 — two disclosed repr faces, differential vs CPython 3.14.
//!
//! (a) Generator object repr must carry the ORIGINATING function's
//!     `__qualname__` plus a hex address: `<generator object
//!     outer.<locals>.<genexpr> at 0x...>` (top-level genexpr stays bare
//!     `<genexpr>`; lambdas mint `outer.<locals>.<lambda>` /
//!     `C.m.<locals>.<lambda>` chains, CPython 3.14 semantics). Addresses
//!     are masked — the digits are UNSPECIFIED per C-24, the qualname
//!     chain is the pin. LANDMINE respected: nothing here touches the raw
//!     code-object type face; these probes only pin generator OBJECT
//!     reprs and the `__qualname__` attribute read back off the object.
//!
//! (b) OSError str face must keep errno + path:
//!     `[Errno 2] No such file or directory: '<path>'` — for a
//!     raised-and-str()'d FileNotFoundError (open of a missing path),
//!     OSError raised with errno/msg/path positionals, and the errno /
//!     filename attribute reads back off the caught object. repr(e) pins
//!     the class-qualified face `FileNotFoundError(2, ...)`.
//!
//! Every probe runs through the reference interpreter (python3.14) and
//! the tier-0 executor and requires byte-exact stdout (modulo the masked
//! address digits for face A). Skips when python3.14 is unavailable
//! (AP_REQUIRE_REFERENCE=1 hard-fails).

mod common;

fn run_reference(py: &str, src: &str) -> Vec<u8> {
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python");
    out.stdout
}

fn run_aprun(src: &str) -> Vec<u8> {
    let (out, err, code) = common::run_aprun_eval(src);
    assert_eq!(
        code,
        0,
        "probe exited {code}\nstderr:\n{}",
        String::from_utf8_lossy(&err)
    );
    out
}

/// Mask ` 0x<hex>` address digits (UNSPECIFIED per C-24) so the pin is
/// exactly the qualname chain, not where the object happens to live.
fn mask_addr(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(i) = rest.find(" at 0x") {
        out.push_str(&rest[..i]);
        out.push_str(" at 0xADDR");
        rest = rest[i + 6..].trim_start_matches(|c: char| c.is_ascii_hexdigit());
    }
    out.push_str(rest);
    out
}

fn check_masked(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let reference = run_reference(py, src);
    let ours = run_aprun(src);
    assert_eq!(
        mask_addr(&reference),
        mask_addr(&ours),
        "probe {name}: stdout mismatch (addr-masked)\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&reference),
        String::from_utf8_lossy(&ours)
    );
}

fn check_exact(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let reference = run_reference(py, src);
    let ours = run_aprun(src);
    assert_eq!(
        reference,
        ours,
        "probe {name}: stdout mismatch\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&reference),
        String::from_utf8_lossy(&ours)
    );
}

// ------------------------------------------------------------------
// FACE (a): generator repr carries the originating function qualname.
// ------------------------------------------------------------------

#[test]
fn gh508_genexpr_repr_carries_qualname() {
    check_masked(
        "genexpr_repr_qualname",
        "def outer():\n    return (x * 2 for x in range(3))\nprint(repr(outer()))\n",
    );
}

#[test]
fn gh508_lambda_generator_repr_carries_qualname() {
    check_masked(
        "lambda_gen_repr_qualname",
        "def outer():\n    lam = lambda: (yield 5)\n    return lam()\nprint(repr(outer()))\n",
    );
}

#[test]
fn gh508_method_lambda_generator_repr_carries_qualname() {
    check_masked(
        "method_lambda_gen_repr_qualname",
        "class C:\n    def m(self):\n        lam = lambda: (yield 5)\n        return lam()\nprint(repr(C().m()))\n",
    );
}

#[test]
fn gh508_genexpr_qualname_attr() {
    // Attribute face: __qualname__ read back off the generator object is
    // the full chain nested in a function, bare <genexpr> at module level.
    check_exact(
        "genexpr_qualname_attr",
        "def outer():\n    g = (x for x in range(3))\n    print(g.__qualname__)\nouter()\ng = (y for y in range(3))\nprint(g.__qualname__)\n",
    );
}

#[test]
fn gh508_generator_qualname_attr() {
    check_exact(
        "generator_qualname_attr",
        "def outer():\n    def inner():\n        yield 1\n    return inner()\nprint(outer().__qualname__)\n",
    );
}

// ------------------------------------------------------------------
// FACE (b): OSError str/repr keeps errno + path.
// ------------------------------------------------------------------

#[test]
fn gh508_file_not_found_str_keeps_errno_and_path() {
    check_exact(
        "filenotfound_str",
        "try:\n    open('/tmp/gh508_pin_missing_file_zzz')\nexcept FileNotFoundError as e:\n    print(str(e))\n    print(e.errno, e.filename)\n",
    );
}

#[test]
fn gh508_oserror_repr_class_qualified() {
    check_exact(
        "oserror_repr",
        "try:\n    open('/tmp/gh508_pin_missing_file_zzz')\nexcept OSError as e:\n    print(repr(e))\n",
    );
}

#[test]
fn gh508_oserror_positional_errno_msg_path() {
    check_exact(
        "oserror_positionals",
        "try:\n    raise OSError(13, 'Permission denied', '/tmp/gh508_pin_perm')\nexcept OSError as e:\n    print(str(e))\n    print(repr(e))\n    print(e.errno, e.filename)\n",
    );
}

#[test]
fn gh508_stat_missing_path_str() {
    check_exact(
        "stat_missing_str",
        "import os\ntry:\n    os.stat('/tmp/gh508_pin_missing_stat_zzz')\nexcept OSError as e:\n    print(str(e))\n",
    );
}
