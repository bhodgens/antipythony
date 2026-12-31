//! gh #600 R124 — THE STOCK-DEFAULT GATE FLIP for the minimal 11-face set.
//!
//! Round R124 bisected the 31-face all-faces env-laden posture down to an
//! 11-face minimal set that passes the stock numpy import + _sanity_check
//! (numpy/__init__.py:821 ones(2, dtype=float32) + x.dot(x) + blas_fpe_check),
//! verified single-drop load-bearing per face. This flip makes those 11 gates
//! default-ON: absence of the env var means ON; an explicit `APX_CE_<NAME>=0`
//! opts OUT (kept so the per-face A/B bisection still works without a rebuild).
//! Non-set gates (every other APX_CE_* face, incl. R81_DESCRTOKEN) keep their
//! landed default-OFF posture.

/// Default-ON gate read for the R124 minimal set. `APX_CE_<NAME>=0` => OFF,
/// anything else (absent, "1", any other value) => ON.
pub fn r124_gate_on(var: &str) -> bool {
    match std::env::var(var) {
        Ok(v) => v != "0",
        Err(_) => true, // absent => default-ON (the R124 flip)
    }
}

/// gh #600 R136 — THE TINY-SIG TIGHTENING gate (the stock-band fix, the
/// census root: freed float-sized numpy allocs decoding stale words through
/// the loose sig18b). Absent => ON on the flipped branch (the census-named
/// garbage class dies by construction); explicit `APX_CE_R136_TIGHTSIG=0`
/// opts out (the A/B arm — the pre-fix ~12% garbage band reproduces).
pub fn r136_tight_sig_on() -> bool {
    match std::env::var("APX_CE_R136_TIGHTSIG") {
        Ok(v) => v != "0",
        Err(_) => true,
    }
}
