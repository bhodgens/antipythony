use std::sync::OnceLock;

/// gh #600 R98 — THE GPTD MIRROR REGISTRY (r98_gptdmirror.rs's backing
/// store). Rows are numpy's OWN registrations into the
/// __global_pytype_to_type_dict (scalar-type static -> registered
/// meta), parked under the RAW ADDRESSES (the identity-preserving
/// contract: the mirror never re-mints, the lookup answers numpy's
/// own blocks). Keyed by the scalar-type static address; the row is
/// written once (never-clobber, probe-before-STORE semantics).
pub fn gptd_mirror_rows() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// R98: park one mirrored gptd row. Called only from the mirror face
/// (the SetItem seams) when the receiver IS the gptd dict — the row is
/// numpy's own (key, item) pair. Never-clobber: the FIRST registration
/// per key wins (numpy's MapPyTypeToDType raises on a duplicate key
/// anyway, so a second write would be non-oracle state).
pub fn gptd_mirror_register(key: usize, item: usize, trace: bool) {
    {
        let mut m = gptd_mirror_rows().lock().unwrap_or_else(|p| p.into_inner());
        if m.contains_key(&key) {
            return;
        }
        m.insert(key, item);
    }
    if trace {
        eprintln!("[r98] gptd MIRROR-ROW key={key:#x} -> item={item:#x}");
    }
}

/// R98: answer the mirrored row for a scalar-type static. 0 = no row
/// (the caller keeps its decline; NEVER an unwired product is
/// substituted — DNR-21).
pub fn gptd_mirror_lookup(scalar_type_static: usize) -> usize {
    if scalar_type_static <= 0x10000 {
        return 0;
    }
    gptd_mirror_rows()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&scalar_type_static)
        .copied()
        .unwrap_or(0)
}
