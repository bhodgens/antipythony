//! gh #600 R90 — the CFLOAT-WRAP REPAIR face (the numeric_cast wall's root
//! fix, named this round from the raise-moment census + the stock .so
//! disasm, first-hand — see r90_census_face.rs for the full trace).
//!
//! THE CHAIN (byte-exact):
//! 1. InitializeCasts' numeric_cast spec carries the id6 (get_strided_loop)
//!    row = PyArray_GetStridedNumericCastFn's DIRECT return (@0xe9978, args
//!    w0=1 w1=0x800 w2=0x800 w3=[src->meta+0x3b0] w4=[dst->meta+0x3b0]).
//! 2. GSCF's per-type_num dispatch table (file 0x289ee8, u16[24]): rows
//!    0x11..0x16 -> 0x428a8 = `mov x0, x8; ret` with x8=0 — NULL for any
//!    leg whose tnum is 0x11..0x16.
//! 3. THE LIVE DEFECT (the census, same-run pairing): the DescrFromType
//!    CELL w=14 (longdouble) resolves to meta 0x...a70 — an ODD, non-block-
//!    aligned pointer with +0x3b0 = 0x15 (datetime's tnum), +0x3b8 = 0 —
//!    and the STATIC band k=15 (complex64, in-file type_num 0xe) points at
//!    THE SAME odd block. Every other cell/static pair points at a real
//!    wrapped meta (aligned, in-range tnum, st != 0). The failing pair is
//!    the FIRST longdouble pair (w=14, w2=0xe cfloat): w3 reads 0x15 off
//!    the broken meta -> dispatch NULL -> spec id6 row 0 -> FromSpec_int
//!    @0xd7908 raises the "Must provide unaligned strided inner loop" wall.
//! 4. In-file the cfloat static descr is CORRECT (kind 0x63 'c',
//!    type_num 0xe): the wrap of THAT family wrote a garbage meta pointer
//!    into descr+0x8 (half-applied wrap; the same class as the R58/R80
//!    findings — one family left behind).
//!
//! SEAM A/B LEDGER (live, this round):
//! - PRE-EXEC repair: HARMFUL (replaces numpy's PRE-WRAP word; the failure
//!   moves earlier). DO NOT RE-LAND.
//! - EXEC-FAIL repair: too late (the failing FromSpec_int runs inside the
//!   same exec slot as the wrap).
//! - MID-EXEC (the PyType_IsSubtype seam — runs inside every FromSpec_int
//!   identity check): the live repair point. The face must be STRUCTURAL:
//!   the stat repair and the cell repair are INDEPENDENT (each gated on
//!   its own broken-word test), and the minted meta is memoized so the
//!   repeated seam crossings are cheap.
//!
//! THE FIX (gated APX_CE_R90_CFLOAT, default-OFF):
//! When the cfloat static's live [stat+0x8] fails wrapped-meta plausibility
//! (odd / unaligned / tnum != 0xe / st == 0 / flags != 9), probe-before-
//! STORE a minted wrapped meta (word0 = the immortal tag, +0x3b0 = 0xe,
//! +0x3c0 = 0x9, +0x3a8 = self-singleton, +0x3c8 = the cdouble SIBLING's
//! live dt_slots). When the cell w=14 descr's [descr+0x8] fails the SAME
//! test (tnum must be 0xd for the longdouble cell), probe-before-STORE the
//! SIBLING longdouble static's live wrapped meta (the real one — the cell
//  should alias the family meta like every other cell does). All stores
//! gated on the live word being broken (never clobber a wired word).
//! NO TypeRef synthesis; probe-before-STORE AND probe-before-deref
//! throughout (the R77 pattern).
use crate::state::{numpy_image_base, numpy_walk_shells};

/// The cfloat static band index (in-file type_num 0xe) and the longdouble
/// cell index (the DescrFromType cell whose descr->meta must carry tnum
/// 0xd — the census's broken pair).
const CFLOAT_BAND_K: usize = 15;
const CELL_TABLE_OFF: usize = 0x2f58a8 + 0x168;

fn meta_wrapped_plausible(meta: usize, expect_tnum: u32) -> bool {
    if meta <= 0x10000 || meta & 0x7 != 0 || meta >= 0x1000000000000 {
        return false;
    }
    // SAFETY: meta passed the pointer-shape gate; the tail reads are
    // read_unaligned on a mapped-range pointer (the campaign posture).
    let tnum = unsafe { std::ptr::read_unaligned((meta + 0x3b0) as *const u32) };
    if tnum != expect_tnum {
        return false;
    }
    let st = unsafe { std::ptr::read_unaligned((meta + 0x3b8) as *const usize) };
    if st <= 0x1000 {
        return false;
    }
    let flags = unsafe { std::ptr::read_unaligned((meta + 0x3c0) as *const u8) };
    flags == 0x9
}

fn minted_cfloat_meta() -> Option<usize> {
    static M: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if let Some(&m) = M.get() {
        if m > 0x1000 {
            return Some(m);
        }
    }
    let base = numpy_image_base();
    if base <= 0x10000 {
        return None;
    }
    // The cdouble SIBLING meta (k=16): its wrap succeeded per the census
    // (st != 0) — wire the +0x8 ob_type and the +0x3c8 dt_slots from it.
    let sib_stat = base + 0x2f4ed0 + 0x78 * (CFLOAT_BAND_K + 1);
    let sib_w0 = unsafe { std::ptr::read_unaligned(sib_stat as *const usize) };
    if sib_w0 != 0x50000c0000000 {
        return None;
    }
    let sib_meta = unsafe { std::ptr::read_unaligned((sib_stat + 0x8) as *const usize) };
    if sib_meta <= 0x10000 || sib_meta & 0x7 != 0 || sib_meta >= 0x1000000000000 {
        return None;
    }
    // SAFETY: sib_meta passed the pointer-shape gate (mapped range); the
    // tail reads are read_unaligned (the campaign posture).
    let sib_ob = unsafe { std::ptr::read_unaligned((sib_meta + 0x8) as *const usize) };
    let sib_c8 = unsafe { std::ptr::read_unaligned((sib_meta + 0x3c8) as *const usize) };
    if sib_ob <= 0x1000 || sib_c8 <= 0x1000 {
        return None;
    }
    let layout = std::alloc::Layout::from_size_align(0x400, 0x10)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x400, 8).unwrap());
    // SAFETY: layout is non-zero size/valid align; the block is leaked for
    // process lifetime (the R63 registry posture — never deallocated).
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return None;
    }
    let meta = raw as usize;
    unsafe {
        // word0: the static-immortal tag (the R76 fourth face value).
        std::ptr::write_unaligned(meta as *mut u64, 0x50000c0000000u64);
        // +0x8 ob_type (the sibling's wrapped-meta word), +0x3c8 dt_slots
        // (the sibling's REAL dt_slots — the +0x28 pair word carries real
        // fn pointers for the string-pair compare; never the walk shell).
        std::ptr::write_unaligned((meta + 0x8) as *mut u64, sib_ob as u64);
        std::ptr::write_unaligned((meta + 0x3c8) as *mut u64, sib_c8 as u64);
        // +0x1c type_num (the descr-struct face numpy's legacy branch reads).
        std::ptr::write_unaligned((meta + 0x1c) as *mut u32, 0xe);
        // +0x3b0 tnum, +0x3c0 flags 0x9 (oracle-exact).
        std::ptr::write_unaligned((meta + 0x3b0) as *mut u32, 0xe);
        std::ptr::write_unaligned((meta + 0x3c0) as *mut u8, 0x9u8);
        // +0x3a8 self-singleton (the R69/R76 economy).
        std::ptr::write_unaligned((meta + 0x3a8) as *mut u64, meta as u64);
    }
    crate::state::note_minted_tag(meta, "r90_cfloat_meta");
    let _ = M.set(meta);
    Some(meta)
}

/// The repair entry. Returns the number of repaired pointers. STRUCTURAL:
/// the stat repair and the cell repair are independent (each gated on its
/// own broken-word test) so the repeated mid-exec seam crossings stay
/// correct no matter which word numpy broke when.
pub fn repair_cfloat_wrap() -> usize {
    if std::env::var_os("APX_CE_R90_CFLOAT").is_none() {
        return 0;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return 0;
    }
    let trace = std::env::var_os("APX_CE_R90_TRACE").is_some();
    let mut repaired = 0usize;

    // REPAIR 1: the cfloat static's [stat+0x8]. GROUND TRUTH (the A/B):
    // replacing the whole meta POINTER is the wrong shape — numpy holds
    // internal references to the wrap product block, and the failing GSCF
    // leg reads through whatever pointer is live AT GSCF TIME. The SAFE
    // repair: SEED THE BROKEN BLOCK'S OWN TAIL — the live word's block has
    // a ZEROED/uninitialized tail (census: tnum 0x15-class, st == 0x0 —
    // NOT a real meta; no family owns this tail), so wiring +0x3b0 := 0xe
    // (the in-file tnum) + +0x3c0 := 0x9 (LEGACY|NUMERIC) + +0x3a8 :=
    // the stat (self-singleton) makes the GSCF leg read the cfloat row
    // without moving any pointer. Probe-before-STORE, gated on the tail
    // being non-meta (st == 0 — a real family meta would have a non-zero
    // scalar_type; never touch one of those).
    let stat = base + 0x2f4ed0 + 0x78 * CFLOAT_BAND_K;
    let w0 = unsafe { std::ptr::read_unaligned(stat as *const usize) };
    if w0 == 0x50000c0000000 {
        let file_tnum = unsafe { std::ptr::read_unaligned((stat + 0x1c) as *const u32) };
        if file_tnum == 0xe {
            let live_meta = unsafe { std::ptr::read_unaligned((stat + 0x8) as *const usize) };
            if !meta_wrapped_plausible(live_meta, 0xe)
                && live_meta > 0x1000
                && live_meta < 0x1000000000000
            {
                // The tail-ownership gate: a REAL wrapped meta carries a
                // non-zero scalar_type at +0x3b8. A zeroed-tail wrap
                // product (the broken word's block) carries 0 — that tail
                // is unused garbage and safe to wire.
                let st = unsafe { std::ptr::read_unaligned((live_meta + 0x3b8) as *const usize) };
                if st == 0 {
                    let cur_t =
                        unsafe { std::ptr::read_unaligned((live_meta + 0x3b0) as *const u32) };
                    if cur_t != 0xe && crate::state::probe_store_u32(live_meta + 0x3b0, 0xe) {
                        repaired += 1;
                        if trace {
                            eprintln!(
                                "[r90] cfloat repair: broken block {live_meta:#x} +0x3b0 {cur_t:#x} -> 0xe"
                            );
                        }
                    }
                    let fl = unsafe { std::ptr::read_unaligned((live_meta + 0x3c0) as *const u8) };
                    if fl != 0x9 {
                        // Byte store gated on the containing word's
                        // writability (the R77 posture).
                        let pa = (live_meta + 0x3c0) & !0x7;
                        if crate::exports_pyfunc::apx_foreign_dest_writable(pa, 8) {
                            unsafe {
                                std::ptr::write_unaligned((live_meta + 0x3c0) as *mut u8, 0x9u8);
                            }
                            if trace {
                                eprintln!("[r90] cfloat repair: broken block +0x3c0 {fl} -> 9");
                            }
                        }
                    }
                    // Self-singleton wire (the R69/R76 economy), only when 0.
                    let a8 =
                        unsafe { std::ptr::read_unaligned((live_meta + 0x3a8) as *const usize) };
                    if a8 == 0 && crate::state::probe_store_u64(live_meta + 0x3a8, stat) {
                        if trace {
                            eprintln!("[r90] cfloat repair: broken block +0x3a8 0 -> {stat:#x}");
                        }
                    }
                }
            }
        }
    }

    // REPAIR 2: the cell w=14 descr's [descr+0x8] — the longdouble cell.
    // Its tnum must be 0xd; when the live word fails that test, point it
    // at the LONGDOUBLE static's live wrapped meta (the sibling k=14 —
    // the same aliasing every healthy cell shows: cell w's meta == the
    // static descr with the same tnum's meta).
    let cellp = base + CELL_TABLE_OFF + 14 * 8;
    let cell_descr = unsafe { std::ptr::read_unaligned(cellp as *const usize) };
    if cell_descr > 0x10000 && cell_descr & 0x7 == 0 && cell_descr < 0x1000000000000 {
        let cd_w0 = unsafe { std::ptr::read_unaligned(cell_descr as *const usize) };
        if cd_w0 > 0x10000 && cd_w0 < 0x1000000000000 && (cd_w0 >> 56) != 0x5 {
            let cmeta = unsafe { std::ptr::read_unaligned((cell_descr + 0x8) as *const usize) };
            if !meta_wrapped_plausible(cmeta, 0xd) {
                // The correct meta: the static band k=14's live wrapped
                // meta (in-file tnum 0xd, plausibility-gated).
                let ld_stat = base + 0x2f4ed0 + 0x78 * 14;
                let ld_w0 = unsafe { std::ptr::read_unaligned(ld_stat as *const usize) };
                let ld_tnum = unsafe { std::ptr::read_unaligned((ld_stat + 0x1c) as *const u32) };
                let ld_meta = unsafe { std::ptr::read_unaligned((ld_stat + 0x8) as *const usize) };
                if ld_w0 == 0x50000c0000000
                    && ld_tnum == 0xd
                    && meta_wrapped_plausible(ld_meta, 0xd)
                {
                    if crate::state::probe_store_u64(cell_descr + 0x8, ld_meta) {
                        repaired += 1;
                        if trace {
                            eprintln!(
                                "[r90] cfloat repair: cell14 descr+0x8 {cmeta:#x} -> {ld_meta:#x} (descr={cell_descr:#x})"
                            );
                        }
                    }
                } else if trace {
                    eprintln!(
                        "[r90] cfloat repair: cell14 broken but the longdouble static meta is not plausible ({ld_meta:#x}) — skipped"
                    );
                }
            }
        }
    } else if trace {
        eprintln!("[r90] cfloat repair: cell14 descr {cell_descr:#x} implausible — skipped");
    }

    // The walk-shells guard: leave them alone (the shells serve other
    // consumers; this face only repairs the broken cfloat/cell words).
    let _ = numpy_walk_shells();
    if trace && repaired > 0 {
        eprintln!("[r90] cfloat repair: {repaired} pointers repaired");
    }
    repaired
}
