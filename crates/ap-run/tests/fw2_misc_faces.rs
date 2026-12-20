//! gh #331/#336/#343/#345 — face-gap fleet wave 2, mixed-modules leaf.
//! RED-first pins vs CPython 3.14.7 (/opt/homebrew/bin/python3.14).
//!
//! gh #331  email.policy/email.mime.* were unimportable
//!          (`'HeaderRegistry' object has no attribute '__doc__'` — instance
//!          __doc__ reads must resolve via the type / answer None);
//!          http.cookies.SimpleCookie.load KeyError (dict.__setitem__ unbound
//!          on a dict-subclass instance silently no-op'd).
//! gh #336  absent-modules band: vendored pristine CPython 3.14 pure-Python
//!          modules (runpy/site/getpass/tarfile/mailbox/graphlib/... band).
//! gh #343  concurrent.futures executor trio: the lazy `__getattr__` chain
//!          died on `_global_shutdown_lock._at_fork_reinit` (missing
//!          _thread.Lock method).
//! gh #345  bz2/lzma Compressor/Decompressor class KIND (type, not function);
//!          _builtin_open/_streams/_decode_filter_properties/
//!          _encode_filter_properties present.
//!
//! Every probe's expected bytes were RECORDED LIVE from CPython 3.14.7
//! before the fixes land (same RED-first protocol as faces_batch.rs).

use std::process::Command;

mod common;

/// (name, source, expected stdout per CPython 3.14.7, expected rc).
const PROBES: &[(&str, &str, &str, i32)] = &[
    // ---------------- gh #331: email.policy/mime importability ----------------
    (
        "email_policy_mime_import",
        r#"
import email.policy, email.mime.text
m = email.mime.text.MIMEText("hello", "plain")
print(m["Content-Type"])
print(email.policy.default.content_manager is not None)
"#,
        "text/plain; charset=\"us-ascii\"\nTrue\n",
        0,
    ),
    // ---------------- gh #331: SimpleCookie.load ----------------
    (
        "simple_cookie_load",
        r#"
import http.cookies
c = http.cookies.SimpleCookie()
c.load("k=v; k2=v2")
print(sorted(c.keys()))
print(c["k"].value)
"#,
        "['k', 'k2']\nv\n",
        0,
    ),
    // ---------------- gh #336: absent-modules band imports ----------------
    (
        "absent_band_imports",
        r#"
import runpy, getpass, tarfile, mailbox, graphlib, fileinput, filecmp, smtplib, poplib, imaplib, optparse, trace, tabnanny, zipapp, modulefinder, pstats, profile, _aix_support, _threading_local, wsgiref, cmd, _sitebuiltins
print("band-ok", runpy.__name__, graphlib.TopologicalSorter is not None)
"#,
        "band-ok runpy True\n",
        0,
    ),
    (
        "site_imports",
        r#"
import site
print(site.ENABLE_USER_SITE in (True, False))
print("usersite", site.getusersitepackages() != "")
"#,
        "True\nusersite True\n",
        0,
    ),
    // ---------------- gh #343: concurrent.futures executor trio ----------------
    (
        "futures_executor_trio",
        r#"
from concurrent.futures import ThreadPoolExecutor
with ThreadPoolExecutor(max_workers=2) as ex:
    print(sorted(ex.map(lambda x: x * 2, [1, 2, 3])))
import concurrent.futures as cf
print(cf.ThreadPoolExecutor is not None)
"#,
        "[2, 4, 6]\nTrue\n",
        0,
    ),
    // ---------------- gh #345: bz2/lzma face ----------------
    (
        "bz2_lzma_kinds",
        r#"
import bz2, lzma
print(type(bz2.BZ2Compressor).__name__, type(lzma.LZMACompressor).__name__)
print(bz2.decompress(bz2.compress(b"payload")) )
print(lzma.decompress(lzma.compress(b"payload")))
print(hasattr(bz2, "_builtin_open"), hasattr(bz2, "_streams"))
print(hasattr(lzma, "_decode_filter_properties"), hasattr(lzma, "_encode_filter_properties"))
"#,
        "type type\nb'payload'\nb'payload'\nTrue True\nTrue True\n",
        0,
    ),
    // ---------------- gh #339: posix/os.path face ----------------
    (
        "posix_ospath_faces",
        r#"
import posix, os.path
print(len([n for n in dir(posix) if not n.startswith("__")]))
print(hasattr(posix, "_readlink_flags"), hasattr(posix, "_fcopyfile"))
print(hasattr(posix, "walk"), hasattr(posix, "sep"), hasattr(posix, "environb"))
print(posix._fcopyfile is not None, posix._COPYFILE_DATA, len(posix._have_functions))
print(posix.__name__, posix._path_splitroot_ex("/usr/local/bin"))
print(os.path.splitroot("/usr/local/bin"), os.path.splitroot("rel/path"))
print(os.path.isjunction("/tmp"), os.path.isdevdrive("/x"), os.path.supports_unicode_filenames)
print(hasattr(os.path, "errno"), hasattr(os.path, "genericpath"), hasattr(os.path, "sys"))
print(os.path.join("a", "b"))
"#,
        "256\nFalse True\nFalse False False\nTrue 8 29\nposix ('', '/', 'usr/local/bin')\n('', '/', 'usr/local/bin') ('', '', 'rel/path')\nFalse False True\nTrue True True\na/b\n",
        0,
    ),
    // ---------------- gh #346: misc small-face remainder ----------------
    (
        "misc_346_faces",
        r#"
import gc, time, marshal, atexit, faulthandler, _ast, _weakref
import xmlrpc.client, gzip, pydoc
print(type(gc.get_count).__name__, type(time.time).__name__, type(marshal.dumps).__name__, type(atexit.register).__name__)
print(type(faulthandler.dump_traceback).__name__, type(faulthandler._sigabrt).__name__)
print(faulthandler.dump_traceback(), faulthandler.enable(), faulthandler.is_enabled())
print(type(_weakref.ReferenceType).__name__, type(_weakref.ProxyType).__name__, type(_weakref.CallableProxyType).__name__)
print(hasattr(_ast, "TypeIgnore"), hasattr(_ast, "type_param"), hasattr(_ast, "NodeVisitor"), hasattr(_ast, "walk"))
print(type(gzip.GzipFile).__name__, type(xmlrpc.client.GzipDecodedResponse).__name__)
print(type(pydoc.deque).__name__)
"#,
        "builtin_function_or_method builtin_function_or_method builtin_function_or_method builtin_function_or_method\nbuiltin_function_or_method builtin_function_or_method\nNone None True\ntype type type\nTrue True False False\nABCMeta ABCMeta\ntype\n",
        0,
    ),
];

fn run_engine(src: &str) -> (String, String, i32) {
    let (out, err, rc) = common::run_aprun_eval(src);
    (
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        rc,
    )
}

fn run_reference(src: &str) -> Option<(String, i32)> {
    let py = common::reference_or_skip()?;
    let dir = std::env::temp_dir();
    let path = dir.join(format!("fw2_misc_{}.py", std::process::id()));
    std::fs::write(&path, src).expect("write reference probe");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference");
    std::fs::remove_file(&path).ok();
    Some((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    ))
}

/// THE pin: every probe matches the recorded CPython 3.14.7 bytes (and the
/// live reference when one resolves). rc compared separately.
#[test]
fn fw2_misc_pins_vs_cpython_314() {
    common::interpreter_gate();
    for (name, src, want_out, want_rc) in PROBES {
        // The posix pin records darwin-only content (_fcopyfile/_COPYFILE_DATA +
        // the darwin 3.14.7 posix surface, 256 names): on linux CPython the posix
        // module exposes a different (larger, 353-name) surface and lacks
        // _fcopyfile entirely - gh #338/gh #212 platform-gate precedent.
        if *name == "posix_ospath_faces" && !cfg!(target_os = "macos") {
            eprintln!("SKIP: {name} records darwin-only posix content");
            continue;
        }
        if let Some((ref_out, ref_rc)) = run_reference(src) {
            assert_eq!(
                ref_out, *want_out,
                "{name}: live CPython drifted from the recorded bytes"
            );
            assert_eq!(ref_rc, *want_rc, "{name}: live CPython rc drifted");
        }
        let (out, err, rc) = run_engine(src);
        assert_eq!(
            out, *want_out,
            "{name}: stdout diverges from CPython 3.14.7\nstderr: {err}"
        );
        assert_eq!(rc, *want_rc, "{name}: rc {rc} != {want_rc}");
    }
}
