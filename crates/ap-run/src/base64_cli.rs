//! gh #240: the base64 legacy CLI-helper faces (`encode`, `decode`, `main`)
//! + module attrs (`binascii`, `struct`, `bytes_types`).
//!
//! CPython 3.14 owns these as pure-Python defs in Lib/base64.py (PSF
//! license; vendoring = the established repo pattern). They are thin
//! file-object drivers over binascii (encode: MAXBINSIZE=57 reads ->
//! b2a_base64; decode: readline -> a2b_base64) and a getopt CLI (main),
//! so the byte-exactness contract is met by EXECUTING THE VERBATIM
//! 3.14 SOURCE into the native module namespace at module-build time —
//! not by re-typing the algorithms (any paraphrase risks divergence,
//! e.g. the gh-138775 tty-stdin shape in main()).
//!
//! The source lives in vendored_stdlib/base64_cli_face.py; the tail of
//! the file (from `def encode` to the end) is parsed + lowered with the
//! engine's own parse/lower seam and registered into the live FnRegistry
//! (FnRegistry::extend_current, the same seam builtin_exec uses), then
//! the function objects are bound into the module namespace. The
//! module's native dispatch (call_base64) answers the new names by
//! calling through the registry fn values parked on the module.
//!
//! `__main__` guard: the verbatim `if __name__ == '__main__': main()`
//! tail is NOT ported (the native module never runs as __main__; the
//! CLI shape is reachable via `base64.main()` / `-m base64`, which call
//! main() explicitly).
use crate::builtins_modules::{current_interp, s};
use ap_obj::value::{PyString, Value};

/// The verbatim CPython 3.14 face source (vendored, PSF — see the file
/// header for the provenance + the `if __name__` trim note).
const FACE_SOURCE: &str = include_str!("../../../vendored_stdlib/base64_cli_face.py");

/// Names this installer binds (kept in one list so the native dispatch
/// and the dir() surface stay in sync).
pub const FACE_FNS: &[&str] = &["encode", "decode", "main"];

/// Install the CLI faces onto the native base64 module: parse+lower the
/// vendored source, extend the live registry, bind the function objects
/// into the module ns. Called from build_base64 (native-first import
/// path) — runs at most once per interpreter (module cache).
pub fn install_base64_cli_face(ns: &ap_obj::Gc<ap_obj::dict::PyDict>) {
    let Some(interp) = current_interp() else {
        return;
    };
    let parsed = match ap_parse::parse(FACE_SOURCE) {
        Ok(p) => p,
        Err(e) => {
            // A vendored-source parse failure is a BUILD-TIME bug: fail
            // loudly rather than silently shipping a half-face.
            panic!("base64_cli_face: vendored source failed to parse: {e}");
        }
    };
    let (module, scopes) = match ap_parse::lower(&parsed) {
        Ok(m) => m,
        Err(e) => panic!("base64_cli_face: vendored source failed to lower: {e}"),
    };
    let items = &module.items;
    // Register the defs into the LIVE registry (the exec seam's
    // extend_current path): the fn bodies resolve at call time against
    // this table, and free names (MAXBINSIZE / binascii / getopt / sys)
    // resolve through the module ns-backed globals at call time.
    let globals = globals_for_face(ns);
    crate::interp::FnRegistry::extend_current(&interp, items, scopes, globals.clone());
    // Bind the function objects into the module ns (the dir() surface +
    // attribute access route through ns).
    let reg = crate::interp::interp_registry(&interp);
    for it in items.iter() {
        if let ap_ir::Item::FnDef(f) = it {
            let id = reg.by_path_lookup(&f.name).unwrap_or(0);
            let func = crate::builtins::make_function(id, &f.name);
            if let Value::Obj(fo) = &func {
                // Docstring: first body stmt is a bare string constant
                // (CPython encode/decode/main all carry one; repr parity).
                let doc = f.body.blocks.iter().find_map(|st| match st {
                    ap_ir::Stmt::ExprStmt(e) => match e {
                        ap_ir::Expr::LitStr(doc) => Some(doc.clone()),
                        _ => None,
                    },
                    _ => None,
                });
                if let Some(doc) = doc {
                    let _ = fo
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("__doc__")), Value::Str(PyString::new(doc)));
                }
                // Wave-75: __module__ = 'base64' (inspect/wraps chains).
                let _ = fo
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new("__module__")), s("base64"));
            }
            let _ = ns.set(s(f.name.clone()), func);
        }
    }
}

/// The globals dict the vendored fns execute over: the module ns itself
/// (MAXBINSIZE, encode/decode/main are already there) augmented with
/// `__name__ = 'base64'` (CPython module-globals convention; the
/// wave-75 __module__ read in exec paths keys on it).
fn globals_for_face(ns: &ap_obj::Gc<ap_obj::dict::PyDict>) -> ap_obj::Gc<ap_obj::dict::PyDict> {
    let _ = ns.set(Value::Str(PyString::new("__name__")), s("base64"));
    ns.clone()
}

/// Module attrs the face family exposes (CPython: `binascii` and
/// `struct` are real imports at Lib/base64.py top level; `bytes_types`
/// is a (bytes, bytearray) tuple). The native ns gains them at build
/// time; dir() parity rides the same names.
pub fn install_base64_face_attrs(ns: &ap_obj::Gc<ap_obj::dict::PyDict>) {
    let Some(interp) = current_interp() else {
        return;
    };
    // binascii + struct as REAL module objects (import_module resolves
    // native-first; the same objects `import binascii` inside a probe
    // would bind, so `base64.binascii is binascii` holds).
    for mod_name in ["binascii", "struct"] {
        if let Ok(m) = crate::importer::import_module(&interp, mod_name) {
            let _ = ns.set(s(mod_name), m);
        }
    }
    // bytes_types = (bytes, bytearray) — the SAME type objects the
    // `bytes`/`bytearray` NAMES bind in builtins (interned_type mints a
    // FRESH Type for names not in type_objects; a fresh bytearray Type
    // answers ==-False against the builtins one — CPython's tuple is
    // identity-equal to the builtins).
    let bt = ap_obj::value::Tuple(vec![
        crate::builtins::interned_type(&interp, "bytes"),
        interp
            .builtins
            .get(&Value::Str(PyString::new("bytearray")))
            .unwrap_or_else(|| crate::builtins::interned_type(&interp, "bytearray")),
    ]);
    let _ = ns.set(
        Value::Str(PyString::new("bytes_types")),
        Value::Tuple(ap_obj::Gc::new(bt)),
    );
}
