import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/state.rs")
s = open(p).read()

# Insert the R97 wire fn after the wire_objsetitem fn (before wire_castfn_window)
anchor = """pub fn wire_castfn_window(walk_slots: usize) {"""
wire_fn = '''/// gh #600 R97 — THE IS_KNOWN_SCALAR_TYPE WIRE (APX_CE_R97_IKST,
/// default-OFF). The R96 round NAMED the OBJECT-dtype mis-resolution to
/// the probe chain: _PyArray_ObjectType -> _PyArray_DTypeFromObject ->
/// _PyArray_DiscoverDTypeAndShape(_Recursive) ->
/// _discover_dtype_from_pyobject @0xd4bf8, whose FIRST probe
/// (@0xd4c2c-0xd4c40, stock 700142ac disasm first-hand) is
///   ldr  x8, [x19, #0x3c8]      <- meta->dt_slots
///   ldr  x8, [x8, #0x8]        <- dt_slots->is_known_scalar_type
///   cbz  x8, 0xd4c44           <- zero = DECLINE (the standing mis-resolution)
///   mov  x0, x19               <- x0 = the meta
///   blr  x8                    <- CALLED (presence alone is not enough)
///   cbnz w0, 0xd4d38           <- nonzero => ACCEPT (the meta is the dtype)
/// R97 CENSUS (oracle ctypes in-process + dladdr, this round): on a REAL
/// numpy 2.4.3 image the legacy numeric dt_slots carry TWO shared fns at
/// +0x8 — python_builtins_are_known_scalar_types (float32/float64/uint8/
/// bool/object families) and signed_integers_is_known_scalar_types
/// (int8/int64). Signature `int fn(meta, obj)`: the bodies NEVER read x0
/// (the meta arg); every probe is `cmp x1, <type literal-pool word>` with
/// x1 = [pyobj+0x8] — the scalar's ob_type TYPE pointer (NOT the object);
/// signed_integers falls back to PyType_IsSubtype against the LONG
/// ArrType static. Live-call proof: python float/int/bool/str answer 1
/// from the float32 family's word.
///
/// ON OUR IMAGE the probe walks scalar objects whose ob_type chain lands
/// on the walk-slots shell (the half-applied-wrap posture: every
/// descr->ob_type = walk_meta, [walk_meta+0x3c8] = walk_slots) — so the
/// +0x8 word numpy reads is THE SHELL'S. The shell's init seeds +0x8 from
/// the float32 family's live dt_slots ONLY under APX_CE_R76_METAFACE; in
/// every other posture the word reads 0 and the probe declines =>
/// _PyArray_ObjectType answers 0x19/NPY_OBJECT for float32 x float32 =>
/// MatrixProduct2's OBJECT branch => the None-filled object temp =>
/// PyNumber_Multiply(Py_None, Py_None) at numpy/__init__.py:822.
///
/// THE FIX: this face wires BOTH census-exact words onto the shell —
/// +0x08 := base+python_builtins_are_known_scalar_type and +0x10 (the
/// sibling slot the probe never reads but Pack/CommonDType arms do) is
/// NOT touched; only the one word the probe reads. Per-image symtab
/// re-derivation (want[12]/want[13]; 700142ac fallbacks). Probe-before-
/// STORE, never clobber a wired word; raw walk_slots argument (rides the
/// two proven-live seams — the dlopen descr-wire seam and the R84
/// casting-dict seam; never re-enters numpy_walk_shells, the gh #448
/// rule).
pub fn wire_is_known_scalar_type(walk_slots: usize) {
    if std::env::var_os("APX_CE_R97_IKST").is_none() {
        return;
    }
    if walk_slots <= 0x10000 {
        return;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return;
    }
    let src_builtins = base + crate::numpy_image::builtins_is_known_scalar_type();
    let src_signed = base + crate::numpy_image::signed_is_known_scalar_type();
    if src_builtins <= 0x10000 || src_signed <= 0x10000 {
        return;
    }
    let dst = walk_slots + 0x08;
    // SAFETY: pointer-shape-gated reads only (campaign posture).
    let cur = unsafe { std::ptr::read_unaligned(dst as *const usize) };
    if cur != 0 {
        return; // never clobber a wired word
    }
    // The census pair: the shell serves the FLOAT band through +0x8
    // (python_builtins). The signed variant is recorded in the trace for
    // the next wave's band-split decision (numpy's own shells are
    // per-family; ours is one identity for the whole walk band — serving
    // the builtins word maximizes the Python-scalar accepts while leaving
    // the numpy-scalar accepts to the +0x3b8 scalar_type identity probe,
    // which the wrap face already seeds from the family statics).
    if crate::state::probe_store_u64(dst, src_builtins) {
        if std::env::var_os("APX_CE_R97_TRACE").is_some() {
            eprintln!(
                "[r97] is_known_scalar_type wire: walk_slots+0x08 {cur:#x} -> {src_builtins:#x} (signed fn {src_signed:#x} recorded)"
            );
        }
    }
}

pub fn wire_castfn_window(walk_slots: usize) {'''
assert anchor in s
s = s.replace(anchor, wire_fn, 1)

# Wire into wire_numpy_walk_band_tails (the dlopen seam), after wire_objsetitem call
a2 = """    wire_objsetitem(walk_slots);
    unsafe {
        std::ptr::write_unaligned((proto + 0x1a8) as *mut u64, 0u64);
    }"""
r2 = """    wire_objsetitem(walk_slots);
    // gh #600 R97 — the dt_slots+0x8 is_known_scalar_type wire (the
    // _discover_dtype_from_pyobject FIRST probe; the OBJECT-dtype
    // mis-resolution fix). Same seam discipline as the three wires above.
    wire_is_known_scalar_type(walk_slots);
    unsafe {
        std::ptr::write_unaligned((proto + 0x1a8) as *mut u64, 0u64);
    }"""
assert a2 in s
s = s.replace(a2, r2, 1)

open(p, "w").write(s)
print("state.rs patched OK")
