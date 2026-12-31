//! gh #600 R103 — THE SCALAR-CLASS IDENTITY ANSWER (the ones() wall face).
//!
//! Census ground truth (this round, stock 700142ac disasm + oracle ctypes):
//! - The wall arg at numpy/__init__.py:821 `ones(2, dtype=float32)` is a
//!   MINTED scalar-CLASS token: ob_refcnt 1 (NOT the immortal tag
//!   0x50000c0000000 the oracle's np.float32 carries), tp_name text
//!   'numpy.float32'. Named live at the [r103fmt] arm ([r103fmt]
//!   Cannot-interpret arg=0x... minted=1 tp_name=numpy.float32).
//! - The DECLINE is `_convert_from_any` (@0x101654): the TypeCheck band
//!   `bl _PyType_IsSubtype(x19, base+0x2f8e80)` @0x10176c — the oracle's
//!   real np.float32 IS a subtype of _PyGenericArrType_Type (its real MRO
//!   float32 -> floating -> number -> generic); our minted token is
//!   PyType_Type-shaped (self-referential ob_type cell) so the walk misses.
//!   The fallback `_PyArray_DiscoverDTypeFromScalarType` (@0xd468c,
//!   x0 = the scalar object) then queries __global_pytype_to_type_dict
//!   ([base+0x32c9c8]) — its KEYS are numpy's REAL statics (MapPyTypeToDType
//!   @0xd44e0 <- set_typeinfo @0x8f1c during PyInit); the minted class face
//!   is not a dict key => NULL => "Cannot interpret '%R'" @0x101ab8.
//! - On the ORACLE, `DiscoverDTypeFromScalarType(np.float32)` answers the
//!   FLOAT family dtypemeta whose +0x3a8 singleton descr is the float32
//!   descr the chain already serves (the R63 writable-copy posture).
//!
//! THE FACE (APX_CE_R103_SCALARCLASS, default-OFF): the from_value
//! UserClass arm answers a MINTED scalar-class token's descr identity —
//! the R53-registered family WRITABLE COPY first (APX_CE_R63_WRITABLE_
//! DESCR: 0x4d8 alloc_zeroed heap block, the wrap-store-safe answer, the
//! DNR-02 corrective shape), then the word0-gated band static (never a
//! blind static answer). No synthesis: both are numpy's own identity.
//!
//! THE A/B VERDICT (this round, see r103_ab_notes.rs): the from_value
//! descr-identity REPLACE is a proven hazard live when it fires on the
//! IMPORT band's own round-trips (57 answers, SIGBUS 4/4 — the
//! r103_on2/r103_on3/ab_* runs) — BUT the wall fell through a DIFFERENT
//! window: the face fires at the CONVERTER crossing (the empty() path),
//! where numpy's DiscoverDTypeFromScalarType fallback needs the descr
//! for the dtype arg — and there the answer is exactly what the oracle
//! presents. POSTURE MATRIX (probe_np.py, release, fenced, scrubbed):
//!   OFF (default): rc=1, TypeError Cannot interpret 'numpy.float32'
//!        at numpy/__init__.py:821 (byte-identical to main).
//!   R103+R63: THE WALL FALLS — ones(2, dtype=float32) PASSES; the run
//!        advances to :822 `x.dot(x)` -> AttributeError: type object
//!        'heaptype' has no attribute 'dot' (the NEXT named wall, the
//!        ndarray instance method-surface face on this posture; the
//!        R71_ARRMETHODS arm segfaults 1/1 when armed ON TOP — the R104
//!        priced face). Deterministic 3/3, zero signal exits.
//!   R103+R63+R81_DESCRTOKEN: SIGBUS 2/2 (the R81 descr-token rewire
//!        changes the answer identity the import band sees; interaction
//!        hazard, recorded — do not co-arm).
//!   R103+R63+{R84,R86,R88,R92,R100,R102 faces}: all individually clean,
//!        same :822 advance.
use crate::state::dtypemeta_class_block;

/// The scalar-family tail spellings (mirror of
/// ap-run::classes::scalar_family_spelling — ap-ce cannot depend on ap-run).
pub fn is_scalar_family_tail(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    const FAMILIES: &[&str] = &[
        "half",
        "float16",
        "single",
        "float32",
        "double",
        "float64",
        "longdouble",
        "float128",
        "csingle",
        "complex64",
        "cdouble",
        "complex128",
        "clongdouble",
        "complex256",
        "bool",
        "bool_",
        "byte",
        "int8",
        "ubyte",
        "uint8",
        "short",
        "int16",
        "ushort",
        "uint16",
        "int",
        "int32",
        "uint",
        "uint32",
        "long",
        "int64",
        "ulong",
        "uint64",
        "longlong",
        "ulonglong",
    ];
    FAMILIES.contains(&last)
}

/// The face: the family descr identity for a minted scalar-class token
/// name ('numpy.float32', 'float32', ...), probe-gated. Returns 0 = miss
/// (the caller keeps the exact prior posture).
pub fn scalar_class_singleton(name: &str) -> usize {
    if !crate::chain_gates::r124_gate_on("APX_CE_R103_SCALARCLASS") {
        return 0;
    }
    if !is_scalar_family_tail(name) {
        return 0;
    }
    // The R53 seeds register the ns spellings (float32, numpy.float32, ...)
    // -> the family's WRAPPED dtypemeta BLOCK (heap, this image). Probe the
    // registry for the block, then read the block's +0x3a8 singleton tail.
    // LIVE CENSUS (this round, probe_block): this image's wrap meta carries
    // +0x3a8 = 0 (the [r58fv] MISS row; the same word the R58 round
    // recorded), so the wrapped-meta route declines — the descr identity
    // comes from the DESCR BAND static the wrap wraps (word0-gated), or
    // the R63 writable COPY of it when that face is armed.
    let block = dtypemeta_class_block(name).or_else(|| {
        let last = name.rsplit('.').next().unwrap_or(name);
        dtypemeta_class_block(&format!("numpy.{last}"))
    });
    if let Some(block) = block {
        if block > 0x1000 {
            // SAFETY: registry block is a live numpy-mapped word (the R53
            // seeds record real blocks); pointer-shape-gated read only.
            let s = unsafe { std::ptr::read_unaligned((block + 0x3A8) as *const usize) };
            if s > 0x1000 {
                return s;
            }
        }
    }
    // The wrapped-meta singleton tail is unwired on this image (+0x3a8 = 0,
    // live census) — the band static IS the descr identity the wrap wraps.
    // DNR-02 discipline: the static is WORD0-GATED here (the static-immortal
    // tag) AND reached only behind a live R53-registered family block when
    // one exists — never the unvalidated blind answer DNR-02 recorded.
    let base = crate::state::numpy_image_base();
    if base <= 0x10000 {
        return 0;
    }
    let last = name.rsplit('.').next().unwrap_or(name);
    let band_off: usize = match last {
        "bool" | "bool_" => 0x000,
        "int8" | "byte" => 0x078,
        "uint8" | "ubyte" => 0x0f0,
        "int16" | "short" => 0x168,
        "uint16" | "ushort" => 0x1e0,
        "int32" | "int" | "intc" => 0x258,
        "uint32" | "uint" | "uintc" => 0x2d0,
        "int64" | "long" | "longlong" => 0x348,
        "uint64" | "ulong" | "ulonglong" => 0x3c0,
        "float16" | "half" => 0x528,
        "float32" | "single" => 0x5a0,
        "float64" | "double" => 0x618,
        "float128" | "longdouble" => 0x690,
        "complex64" | "csingle" => 0x708,
        "complex128" | "cdouble" => 0x780,
        "complex256" | "clongdouble" => 0x7f8,
        _ => return 0,
    };
    let stat = base + 0x2f4ed0 + band_off;
    let w0 = unsafe { std::ptr::read_unaligned(stat as *const usize) };
    if w0 != 0x50000c0000000 {
        return 0;
    }
    // The R63 WRITABLE COPY wins when armed: the 0x4d8 heap block the wrap
    // can store into (the static band is NOT writable on our image — the
    // R63 round proved the wrap's `str x20,[x21,#0x8]` lands where the next
    // mapped page puts it). The copy mints + memoizes on first call.
    if crate::chain_gates::r124_gate_on("APX_CE_R63_WRITABLE_DESCR") {
        if let Some(copy) = crate::state::writable_descr_copy_for(stat) {
            return copy;
        }
    }
    stat
}
