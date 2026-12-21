//! gh #536 — importlib.util.find_spec faces, byte-exact differential vs
//! /opt/homebrew/bin/python3.14 (this host's oracle).
//!
//! The issue: `import os; importlib.util.find_spec('os')` answered None in
//! the engine (the native face seeds __spec__ = None and the old arm
//! returned the raw slot) where CPython 3.14.7 answers a ModuleSpec with
//! name/origin/loader populated — the sys.modules path of find_spec
//! (importlib/util.py lines 97-100) derives it from the module's OWN
//! dunders without consulting the filesystem finders.
//!
//! Faces pinned (oracle-probed 2026-12-20, CPython 3.14.7 aarch64 homebrew):
//!   1. already-imported FROZEN module (os): origin 'frozen', loader
//!      FrozenImporter class object, repr
//!      `ModuleSpec(name='os', loader=<class '_frozen_importlib.FrozenImporter'>, origin='frozen')`;
//!   2. already-imported BUILTIN module (sys): origin 'built-in', loader
//!      BuiltinImporter class object;
//!   3. not-yet-imported stdlib module (csv): finder path, origin is a file
//!      path (host-specific -> presence/None-ness pinned, not bytes),
//!      loader populated, ModuleNotFoundError shape for missing parents;
//!   4. nonexistent module: returns None (NOT an exception — CPython
//!      find_spec contract);
//!   5. dotted child of a non-package: ModuleNotFoundError
//!      `__path__ attribute not found on 'os' while trying to find 'os.nothing'`;
//!   6. dotted child of a missing parent: ModuleNotFoundError
//!      `No module named 'zzz'`;
//!   7. spec_from_file_location: name/origin/loader face (path
//!      host-specific -> basename pinned);
//!   8. conditional-feature-detection shape: hasattr-style probe via
//!      find_spec in a try/except takes the FOUND path for a stdlib module
//!      and the NOT-FOUND path for a nonexistent one (the issue's impact
//!      class — ecosystem availability probes);
//!   9. `import os; import importlib.util` startup smoke rides case 1.
//!
//! Structural pins (cannot hold byte-exact cross-host by the gh #228 skew
//! discipline): file-path origins (case 3/7) compare the BASENAME /
//! not-None-ness; the loader repr for source faces carries 0x addresses —
//! normalized on BOTH sides like gh228.

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
    // Mask 0x… addresses (repr of loader instances) on both sides.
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

/// Host-specific path roots (the oracle's Cellar prefix, our vendored tree)
/// are masked to their basename so the pin holds cross-host: a '/…/csv.py'
/// origin compares as 'csv.py'.
fn mask_paths(b: &[u8]) -> String {
    let s = normalize(b);
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' {
            // Quoted literal: find the closing quote.
            let start = i + 1;
            let mut end = start;
            while end < chars.len() && chars[end] != '\'' {
                end += 1;
            }
            let inner: String = chars[start..end.min(chars.len())].iter().collect();
            if inner.contains('/') {
                let tail = inner
                    .rsplit('/')
                    .find(|seg| !seg.is_empty())
                    .unwrap_or(&inner);
                out.push('\'');
                out.push_str(tail);
                out.push('\'');
            } else {
                out.push('\'');
                out.push_str(&inner);
                out.push('\'');
            }
            i = end + 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Run `src` under both interpreters; assert identical (normalized) stdout.
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh536_{}_{}.py", std::process::id(), tag));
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
        mask_paths(&actual.stdout),
        mask_paths(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
}

// 1. the issue's repro line: find_spec on the imported frozen 'os' face.
#[test]
fn t01_find_spec_os_imported() {
    assert_differential(
        r#"
import os, importlib.util
spec = importlib.util.find_spec('os')
print(type(spec).__name__, spec is None)
print(spec.name, spec.origin)
print(type(spec.loader).__name__)
print(repr(spec))
"#,
        "os_imported",
    );
}

// 2. imported BUILTIN face ('sys') — origin 'built-in', loader class object.
#[test]
fn t02_find_spec_sys_imported() {
    assert_differential(
        r#"
import sys, importlib.util
spec = importlib.util.find_spec('sys')
print(type(spec).__name__, spec.name, spec.origin, type(spec.loader).__name__)
print(repr(spec))
"#,
        "sys_imported",
    );
}

// 3. not-yet-imported stdlib module ('csv') — finder path answers a
//    file-origin spec with a populated loader.
#[test]
fn t03_find_spec_csv_not_imported() {
    assert_differential(
        r#"
import sys, importlib.util
assert 'csv' not in sys.modules
spec = importlib.util.find_spec('csv')
print(type(spec).__name__, spec is None)
print(spec.name)
print(spec.origin is not None, spec.loader is not None)
print(type(spec.loader).__name__)
print(repr(spec))
"#,
        "csv_not_imported",
    );
}

// 4. nonexistent module: find_spec returns None (the s047 contract) — no
//    exception.
#[test]
fn t04_find_spec_missing_none() {
    assert_differential(
        r#"
import importlib.util
r = importlib.util.find_spec('no_such_mod_xyz_gh536')
print(type(r).__name__ if r is not None else None)
"#,
        "missing_none",
    );
}

// 5. dotted child of an imported NON-package: the __path__ wording.
#[test]
fn t05_find_spec_dotted_nonpackage() {
    assert_differential(
        r#"
import os, importlib.util
try:
    importlib.util.find_spec('os.nothing')
    print('NO RAISE')
except ModuleNotFoundError as e:
    print('MNFE', e)
"#,
        "dotted_nonpackage",
    );
}

// 6. dotted child of a MISSING parent: "No module named 'zzz'" propagates.
#[test]
fn t06_find_spec_missing_parent() {
    assert_differential(
        r#"
import importlib.util
try:
    importlib.util.find_spec('zzz_no_such_gh536.ddd')
    print('NO RAISE')
except ModuleNotFoundError as e:
    print('MNFE', e)
"#,
        "missing_parent",
    );
}

// 7. spec_from_file_location: the name/origin/loader face (basename pinned).
#[test]
fn t07_spec_from_file_location() {
    assert_differential(
        r#"
import os, importlib.util
here = os.path.dirname(os.__file__)
spec = importlib.util.spec_from_file_location('gh536_dyn', os.path.join(here, 'stat.py'))
print(spec.name, spec.origin.endswith('stat.py'))
print(type(spec.loader).__name__)
print(spec.has_location, spec.loader is not None)
"#,
        "sffl",
    );
}

// 8. the issue's impact class: conditional feature detection via find_spec
//    in a try/except (hasattr-style probe) — stdlib name takes the FOUND
//    path, a nonexistent module the NOT-FOUND path, in one script.
#[test]
fn t08_conditional_feature_probe() {
    assert_differential(
        r#"
import os, importlib.util
def has_feature(name):
    try:
        return importlib.util.find_spec(name) is not None
    except (ModuleNotFoundError, ValueError):
        return False
print(has_feature('csv'), has_feature('no_such_gh536_feature'))
print(has_feature('os'), has_feature('zzz_gh536.sub'))
"#,
        "conditional_probe",
    );
}

// 9. startup smoke shape: `import os; import importlib.util` then the repr
//    of the os spec (byte-exact incl. the frozen-origin wording).
#[test]
fn t09_smoke_os_then_util() {
    assert_differential(
        r#"
import os
import importlib.util
print(repr(importlib.util.find_spec('os')))
"#,
        "smoke_os_util",
    );
}
