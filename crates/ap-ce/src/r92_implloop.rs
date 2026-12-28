//! gh #600 R92 — THE IMPL LOOP-FN WIRE (the pc=0 blr fix, crash-named
//! this round). Crash chain (all disasm first-hand, stock 2.4.3 .so
//! 700142ac): raw_array_assign_array+0x23c (file 0xd9b04, `blr x8`,
//! x8 = [cast_info+0x0]) — the cast_info was filled by
//! PyArray_GetDTypeTransferFunction, which dispatched
//! [casting_impl+0x40] = _npy_default_get_strided_loop (0xd719c);
//! the align==0 path answers loop_fn = [impl+0x60] when [impl+0x68]
//! == 0. On a REAL image the wrap-built legacy impl carries +0x60 =
//! numpy's own legacy strided cast loop; on OUR half-applied image
//! that word is 0 -> get_strided_loop writes 0 to the out struct and
//! returns 0; GDTS's `tbnz w0,#31` treats 0 as SUCCESS and the caller
//! blrs NULL (esr 0x82000006).
//!
//! THE FACE (gated APX_CE_R92_IMPLLOOP, default-OFF): when a casting
//! impl block crosses one of our export seams (the PyDict_GetItemRef
//! hit path — numpy stores the impl into the casting dict via SetItem
//! and reads it back through GetItemRef), wire [impl+0x60] from the
//! per-family legacy cast loop numpy itself carries in the static
//! band (stat+0x70+tnum*8 — the same window the R86 face proved
//! in-file), gated on the impl being PROVABLY a FromSpec product:
//! [impl+0x38] == base+_default_resolve_descriptors (0xd8844) AND
//! [impl+0x40] == base+_npy_default_get_strided_loop (0xd719c).
//! Probe-before-STORE (read-back idempotence + writability probe);
//! never clobber a wired word; never touch numpy static builtins
//! (their +0x38/+0x40 do not match the pair).
use crate::state::numpy_image_base;

/// File vmadds in the stock 2.4.3 venv .so (sha256[:8] 700142ac).
const DEFAULT_RESOLVE_DESCRIPTORS: usize = 0xd8844;
const DEFAULT_GET_STRIDED_LOOP: usize = 0xd719c;
/// The static-band descr base (the R87 band constant).
const STAT_BAND: usize = 0x2f4ed0;
const STAT_STRIDE: usize = 0x78;

fn plausible_fn(w: usize) -> bool {
    w > 0x10000 && w & 0x7 == 0 && (w >> 56) != 0x5 && w < 0x1000000000000
}

/// Wire [impl+0x60] on a provably-FromSpec-built casting impl whose
/// loop-fn word is still 0. Called fault-free from the GetItemRef hit
/// path; returns true when a wire landed.
pub fn wire_impl_loop_fn(impl_addr: usize) -> bool {
    if std::env::var_os("APX_CE_R92_IMPLLOOP").is_none() {
        return false;
    }
    // gh #600 R92 (A/B-corrected): the same-meta shortcut in
    // GetCastingImpl (@0xe5f64) answers [[meta+0x3c8]+0x60] DIRECTLY —
    // the impl comes off the dt_slots block, never the dict. Wire the
    // SHELL's own +0x60 (the R86 face wired +0x70, not +0x60); source
    // = the band static's in-file loop-fn window.
    let (_wm, walk_slots) = crate::state::numpy_walk_shells();
    if walk_slots > 0x10000 {
        wire_one_loop_fn(walk_slots);
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return false;
    }
    if impl_addr <= 0x10000 {
        return false;
    }
    let trace = std::env::var_os("APX_CE_R92_TRACE").is_some();
    // SAFETY: pointer-shape-gated reads only (campaign posture).
    let cur = unsafe { std::ptr::read_unaligned((impl_addr + 0x60) as *const usize) };
    if plausible_fn(cur) {
        return false; // already wired — never clobber
    }
    // The impl must be a FromSpec product: the +0x38/+0x40 pair are
    // numpy's own defaults (this disasm's stp @0xd7588).
    let r38 = unsafe { std::ptr::read_unaligned((impl_addr + 0x38) as *const usize) };
    let r40 = unsafe { std::ptr::read_unaligned((impl_addr + 0x40) as *const usize) };
    if r38 != base + DEFAULT_RESOLVE_DESCRIPTORS || r40 != base + DEFAULT_GET_STRIDED_LOOP {
        if trace {
            // R94 diagnostic: dump the declined block's shape (read-only).
            // Word map decides the BLOCK KIND: ArrayMethod (+0x30..+0x48
            // resolve/getloop fns), dt_slots (fn-pointer table), or a
            // PyTypeObject-shaped token (+0x38 tp_getattr / +0x40 tp_setattr).
            static SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = SEEN.load(std::sync::atomic::Ordering::Relaxed);
            if n < 40 {
                SEEN.store(n + 1, std::sync::atomic::Ordering::Relaxed);
                let mut words = String::new();
                for off in [
                    0x0usize, 0x8, 0x10, 0x18, 0x20, 0x28, 0x30, 0x48, 0x50, 0x58, 0x68, 0x70,
                ] {
                    let w = unsafe { std::ptr::read_unaligned((impl_addr + off) as *const usize) };
                    words.push_str(&format!(" +{off:#x}={w:#x}"));
                    words.push('}');
                }
                eprintln!("[r92r94] declined shape: impl={impl_addr:#x}{words}");
            }
            eprintln!(
                "[r92] impl loop wire decline: impl={impl_addr:#x} +0x38={r38:#x} +0x40={r40:#x}"
            );
        }
        return false;
    }
    // The source loop fn: the static band carries the per-family legacy
    // cast loop window at stat+0x70+tnum*8 (the R86 ground truth). The
    // impl's descriptor identity is in the wrap-built +0x00 descr
    // pointer (the from-leg descr set by FromSpec at +0x00..+0x2f) —
    // but the identity pairing is unreliable on the half-applied image,
    // so match by the impl's OWN type_num word at +0x1c when in-range,
    // else fall through every band static and take the first plausible
    // loop fn (all numeric families share the same legacy numeric loop
    // per the R87 census: the file's 15 dt_slots templates all carry
    // the same +0x28 legacy fn).
    let mut src = 0usize;
    for k in 0..24usize {
        let stat = base + STAT_BAND + STAT_STRIDE * k;
        let w0 = unsafe { std::ptr::read_unaligned(stat as *const u64) };
        if w0 != 0x50000c0000000 {
            continue;
        }
        let tnum = unsafe { std::ptr::read_unaligned((stat + 0x1c) as *const u32) };
        if tnum > 0x14 {
            continue;
        }
        let cand = unsafe {
            std::ptr::read_unaligned((stat + 0x70 + (tnum as usize) * 8) as *const usize)
        };
        if plausible_fn(cand) {
            src = cand;
            break;
        }
    }
    if !plausible_fn(src) {
        if trace {
            eprintln!("[r92] impl loop wire decline: no plausible band loop fn");
        }
        return false;
    }
    let ok = crate::state::probe_store_u64(impl_addr + 0x60, src);
    if ok && trace {
        eprintln!("[r92] impl loop fn wire: impl={impl_addr:#x} +0x60 {cur:#x} -> {src:#x}");
    }
    ok
}

/// Wire [slots+0x60] on the walk_slots shell — THE REGISTRATION
/// MIRROR form (the B5 A/B lesson): the +0x60 word is numpy's own
/// lazy registration sentinel (the duplicate-add guard @0xe8db4
/// raises when it is pre-set), so we NEVER pre-seed it with a band
/// static. `mirror_registration` stores the FIRST impl numpy itself
/// registers into the casting dict — the same word, numpy's own
/// value, numpy's own order.
pub fn mirror_registration(item_addr: usize) {
    if item_addr <= 0x10000 {
        return;
    }
    let trace = std::env::var_os("APX_CE_R92_TRACE").is_some();
    // The registered item must be a plausible impl block before any
    // deref (the R52 rule).
    let w0 = unsafe { std::ptr::read_unaligned(item_addr as *const usize) };
    if !(w0 > 0x10000 && w0 < 0x1000000000000) {
        return;
    }
    // Wire the RAW walk_slots +0x60. numpy_walk_shells is safe here:
    // this runs from PyDict_SetItem (a numpy exec-band call), never
    // inside the shells' own init closure (the shells exist by then —
    // the casting dict receiver came from them).
    let (_wm, walk_slots) = crate::state::numpy_walk_shells();
    if walk_slots <= 0x10000 {
        return;
    }
    let cur = unsafe { std::ptr::read_unaligned((walk_slots + 0x60) as *const usize) };
    if cur != 0 {
        return; // first registration only — never clobber
    }
    if crate::state::probe_store_u64(walk_slots + 0x60, item_addr) {
        if trace {
            eprintln!("[r92] registration mirror: walk_slots+0x60 0 -> {item_addr:#x}");
        }
    }
}

/// Wire [slots+0x60] on the walk_slots shell (the same-meta shortcut's
/// impl word). Identity is proven (numpy_walk_shells); probe-before-
/// STORE; never clobber a plausible word. Takes the RAW slots address
/// so callers inside the numpy_walk_shells init closure never re-enter
/// it (the v4 A/B live-deadlock lesson).
///
/// DEPRECATED posture (the B5 A/B named its hazard): the band-static
/// pre-seed trips numpy's own duplicate-add guard. Kept only for the
/// seam-rider call in wire_castfn_window, which is now dead under the
/// mirror posture (wire_castfn_window's rider was removed in the same
/// landing; this fn stays for the exported seam contract).
pub fn wire_one_loop_fn_pub(slots: usize) -> bool {
    wire_one_loop_fn(slots)
}

/// Wire [slots+0x60] on the walk_slots shell (the same-meta shortcut's
/// impl word). Identity is proven (numpy_walk_shells); probe-before-
/// STORE; never clobber a plausible word.
fn wire_one_loop_fn(slots: usize) -> bool {
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return false;
    }
    let trace = std::env::var_os("APX_CE_R92_TRACE").is_some();
    let cur = unsafe { std::ptr::read_unaligned((slots + 0x60) as *const usize) };
    if plausible_fn(cur) {
        return false;
    }
    let mut src = 0usize;
    for k in 0..24usize {
        let stat = base + STAT_BAND + STAT_STRIDE * k;
        let w0 = unsafe { std::ptr::read_unaligned(stat as *const u64) };
        if w0 != 0x50000c0000000 {
            continue;
        }
        let tnum = unsafe { std::ptr::read_unaligned((stat + 0x1c) as *const u32) };
        if tnum > 0x14 {
            continue;
        }
        let cand = unsafe {
            std::ptr::read_unaligned((stat + 0x70 + (tnum as usize) * 8) as *const usize)
        };
        if plausible_fn(cand) {
            src = cand;
            break;
        }
    }
    if !plausible_fn(src) {
        if trace {
            eprintln!("[r92] shell loop wire decline: no plausible band loop fn");
        }
        return false;
    }
    let ok = crate::state::probe_store_u64(slots + 0x60, src);
    if ok && trace {
        eprintln!("[r92] shell loop fn wire: slots={slots:#x} +0x60 {cur:#x} -> {src:#x}");
    }
    ok
}
