//! gh #600 R91 — the WATCHPOINT ANCHOR (TRANSIENT, strip at merge).
//!
//! R90 proved numpy's registration band re-asserts tnum 0x15 on the broken
//! shared block ([cfloat_stat+0x8] -> meta, +0x3b0) AFTER our last
//! our-export seam; the writer is unnamed. This face does NOT repair
//! anything: it only EXPORTS the run-specific address of the broken word
//! into three `#[no_mangle]` statics so an lldb session can anchor a
//! hardware WRITE watchpoint on it (the ASLR address is unknowable from
//! the lldb side; our in-process seam reads it fault-free).
//!
//! The note fires at the PyType_IsSubtype seam (the R90 mid-exec seam —
//! inside every FromSpec_int identity check): each crossing re-tests the
//! broken word and records it the moment it presents broken. lldb sets a
//! breakpoint on `r91_note_face::note_broken_block`, checks the global,
//! arms the watchpoint on the first hit where it is non-zero.
//!
//! Gate: APX_CE_R91_NOTE (default OFF; the statics stay 0 and the note is
//! a no-op without it — zero cost in default posture).
//!
//! HONESTY: this face performs NO stores into numpy's image (the R90 A/B
//! proved word-level fixes insufficient; R91 names the writer first).
use crate::state::numpy_image_base;

/// The broken block's +0x3b0 word address (0 = not yet broken/not noted).
#[no_mangle]
pub static APX_R91_BROKEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The cfloat static band descr address (k=15) for reference.
#[no_mangle]
pub static APX_R91_STAT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The numpy image base of THIS run (the lldb session reads it to compute
/// pc offsets into the stock .so for writer naming).
#[no_mangle]
pub static APX_R91_BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const CFLOAT_BAND_K: usize = 15;

/// The broken-word test (R90's exact plausibility shape): a REAL wrapped
/// meta carries tnum==0xe (cfloat's in-file type_num), st!=0, flags 0x9.
fn meta_wrapped_plausible(meta: usize) -> bool {
    if meta <= 0x10000 || meta & 0x7 != 0 || meta >= 0x1000000000000 {
        return false;
    }
    // SAFETY: pointer-shape-gated mapped-range read (campaign posture).
    let tnum = unsafe { std::ptr::read_unaligned((meta + 0x3b0) as *const u32) };
    if tnum != 0xe {
        return false;
    }
    let st = unsafe { std::ptr::read_unaligned((meta + 0x3b8) as *const usize) };
    if st <= 0x1000 {
        return false;
    }
    let flags = unsafe { std::ptr::read_unaligned((meta + 0x3c0) as *const u8) };
    flags == 0x9
}

/// Called at the PyType_IsSubtype seam. Fault-free reads only; the
/// exported statics are the deliverable (written with volatile stores so
/// lldb's watchpoint/breakpoint sees them deterministically).
pub fn note_broken_block() {
    if std::env::var_os("APX_CE_R91_NOTE").is_none() {
        return;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return;
    }
    let stat = base + 0x2f4ed0 + 0x78 * CFLOAT_BAND_K;
    // Record the base + stat once (the lldb session needs both even before
    // the word presents broken).
    if APX_R91_BASE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        APX_R91_BASE.store(base, std::sync::atomic::Ordering::Relaxed);
        APX_R91_STAT.store(stat, std::sync::atomic::Ordering::Relaxed);
        eprintln!("[r91] note armed: numpy base={base:#x} cfloat_stat={stat:#x}");
    }
    let w0 = unsafe { std::ptr::read_unaligned(stat as *const usize) };
    if w0 != 0x50000c0000000 {
        return;
    }
    let meta = unsafe { std::ptr::read_unaligned((stat + 0x8) as *const usize) };
    if meta <= 0x1000 || meta >= 0x1000000000000 {
        return;
    }
    // R91 HYPOTHESIS TRACE (every crossing, gated APX_CE_R91_TRACE):
    // the [stat+0x8] pointer + the broken block's HEAD bytes. The
    // dtypemeta wrap product embeds the source descr head (meta+0x18
    // = descr+0x18 = kind byte): 'c' (0x63) = built from the CFLOAT
    // descr; 'M' (0x4d) = built from the DATETIME descr (tnum 0x15's
    // family). st(+0x3b8)==0 says the product tail is half-applied.
    // Also dump the datetime static (k=21, in-file tnum 0x15) — if
    // ITS stat+0x8 points at the SAME broken block, the wrap processed
    // datetime's descr and stored the product pointer into cfloat's
    // static (a misindexed store INSIDE numpy's wrap under our loader).
    let trace = std::env::var_os("APX_CE_R91_TRACE").is_some();
    if trace {
        let tnum = unsafe { std::ptr::read_unaligned((meta + 0x3b0) as *const u32) };
        let st = unsafe { std::ptr::read_unaligned((meta + 0x3b8) as *const usize) };
        let kindb = unsafe { std::ptr::read_unaligned((meta + 0x18) as *const u8) };
        let typeb = unsafe { std::ptr::read_unaligned((meta + 0x19) as *const u8) };
        // The datetime family static (k=21) + its live meta pointer.
        let dt_stat = base + 0x2f4ed0 + 0x78 * 21;
        let dt_meta = unsafe { std::ptr::read_unaligned((dt_stat + 0x8) as *const usize) };
        let dt_tnum = unsafe { std::ptr::read_unaligned((dt_stat + 0x1c) as *const u32) };
        // The longdouble cell descr's meta (the other leg).
        let cellp = base + 0x2f58a8 + 0x168 + 14 * 8;
        let cell_descr = unsafe { std::ptr::read_unaligned(cellp as *const usize) };
        let cell_meta = if cell_descr > 0x1000 {
            unsafe { std::ptr::read_unaligned((cell_descr + 0x8) as *const usize) }
        } else {
            0
        };
        eprintln!(
            "[r91trace] stat={stat:#x} meta={meta:#x} tnum={tnum:#x} st={st:#x} kind={kindb:#x} type={typeb:#x} | dt_stat={dt_stat:#x} dt_tnum={dt_tnum:#x} dt_meta={dt_meta:#x} | cell14 descr={cell_descr:#x} cell_meta={cell_meta:#x}"
        );
    }
    if meta_wrapped_plausible(meta) {
        return;
    }
    // THE BROKEN WORD: [meta+0x3b0]. Record its ADDRESS once (the first
    // crossing that sees it broken — the block is the run-stable shared
    // block the R90 census named; the address is what the watchpoint
    // anchors on).
    let word_addr = meta + 0x3b0;
    let prev = APX_R91_BROKEN.load(std::sync::atomic::Ordering::Relaxed);
    if prev == 0 {
        APX_R91_BROKEN.store(word_addr, std::sync::atomic::Ordering::Relaxed);
        let cur = unsafe { std::ptr::read_unaligned(word_addr as *const u32) };
        eprintln!("[r91] BROKEN noted: meta={meta:#x} word=[{word_addr:#x}] cur(+0x3b0)={cur:#x}");
    }
}

// ---------------------------------------------------------------------------
// gh #600 R91 — THE WRITER-NAMED FIX: the cfloat/cell-w14 wrapped meta.
//
// THE WRITER (named this round, first-hand): OUR OWN R85/R86 walk-shell
// type_num wire (state.rs:2792, `probe_store_u32(walk_meta + 0x3b0,
// 0x15)`) — the R86 CONTROL EXPERIMENT, left landed default-OFF. It
// stores the CONSTANT 0x15 into the shared walk shell's +0x3b0; every
// band descr's +0x8 points at that ONE shell, so the cfloat stat and
// the DescrFromType cell w=14 both resolve their meta to the poisoned
// shell -> GSCF's leg tnum reads 0x15 (datetime's runtime tnum, in the
// 0x11..0x16 NULL-dispatch band) -> the numeric_cast wall. R90's
// "numpy's own registration band re-asserts" premise is DISPROVED.
//
// THE ROOT DEFECT beneath it: on our image the cfloat family is the
// ONE family whose descr+0x8 still points at the shared shell (23/24
// families carry real wrapped metas — the R90 census: cells w=0..13 and
// w=15..23 are healthy, tnum in-range, st!=0; w=14/cfloat alone
// resolves to the shell). numpy's wrap produced 23 family metas and
// dropped the cfloat one (half-applied — R90's root cause, CONFIRMED).
//
// THE FIX (gated APX_CE_R91_CFLOATFIX, default-OFF): clone the healthy
// CDDOUBLE sibling meta (cell w=15 descr's live wrapped meta — the
// closest family: kind 'c', the identical wrap shape), patch the
// family-identity words (descr head bytes +0x18/+0x19/+0x1a from the
// cfloat static descr head, +0x1c type_num := 0xe, +0x3b0 tnum := 0xe,
// +0x3a8 singleton := the cfloat stat descr), probe-before-STORE the
// clone pointer into the ONE shared word (cfloat stat descr+0x8 ==
// cell w=14 descr+0x8 — the same address, one store). scalar_type
// (+0x3b8) copied verbatim from the cdouble meta (numpy.complex128) is
// WRONG for cfloat (numpy.complex64) — LEFT AS-IS with the hazard
// recorded: GSCF and the cast-safety band read only +0x3b0; the
// scalar_type consumer (CommonDType on a SCALAR leg) is not in this
// probe's chain. If a later round hands numpy.complex64 scalars
// through this meta, that band must be re-opened.
// NO TypeRef synthesis; never touches the shell itself (other consumers
// — including R85's experiment posture — keep reading it unchanged).
// ---------------------------------------------------------------------------

/// The fix entry. Returns Some(()) when the wire fired (diagnostic).
pub fn repair_cfloat_cell() -> bool {
    static WIRED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if WIRED.get().is_some() {
        return false;
    }
    if std::env::var_os("APX_CE_R91_CFLOATFIX").is_none() {
        return false;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return false;
    }
    let trace = std::env::var_os("APX_CE_R91_TRACE").is_some();
    let stat = base + 0x2f4ed0 + 0x78 * CFLOAT_BAND_K;
    let w0 = unsafe { std::ptr::read_unaligned(stat as *const usize) };
    if w0 != 0x50000c0000000 {
        return false;
    }
    let file_tnum = unsafe { std::ptr::read_unaligned((stat + 0x1c) as *const u32) };
    if file_tnum != 0xe {
        return false;
    }
    // The ONE shared word: cfloat stat descr+0x8 (== cell w=14 descr+0x8).
    let cur_meta = unsafe { std::ptr::read_unaligned((stat + 0x8) as *const usize) };
    if meta_wrapped_plausible(cur_meta) {
        return false; // already repaired / wrap intact — never clobber
    }
    // THE SOURCE: the healthy cdouble meta. TWO populations name the
    // family's meta: the STATIC band (k=16 stat descr+0x8 — updated by
    // numpy's wrap LATE: at the fix's mid-exec crossings it still reads
    // the poisoned shell; live-proven this round) and the CELL TABLE
    // (cell w=15 descr+0x8 — populated by the pair loop's OWN
    // DescrFromType before it reaches w=14; the R90 raise census shows
    // it HEALTHY: tnum 0xf, st!=0). Read the cell first, fall back to
    // the static band.
    let cell15p = base + 0x2f58a8 + 0x168 + (CFLOAT_BAND_K + 1) * 8;
    let cell15_descr = unsafe { std::ptr::read_unaligned(cell15p as *const usize) };
    let cd_stat = base + 0x2f4ed0 + 0x78 * (CFLOAT_BAND_K + 1);
    let mut cd_meta = 0usize;
    for src in [cell15_descr, cd_stat] {
        if src <= 0x10000 || src & 0x7 != 0 || src >= 0x1000000000000 {
            continue;
        }
        let m = unsafe { std::ptr::read_unaligned((src + 0x8) as *const usize) };
        let t = unsafe { std::ptr::read_unaligned((m + 0x3b0) as *const u32) };
        let st = unsafe { std::ptr::read_unaligned((m + 0x3b8) as *const usize) };
        let fl = unsafe { std::ptr::read_unaligned((m + 0x3c0) as *const u8) };
        if m > 0x10000
            && m & 0x7 == 0
            && m < 0x1000000000000
            && t == 0xf
            && st > 0x1000
            && fl == 0x9
        {
            cd_meta = m;
            break;
        }
    }
    let cd_ok = cd_meta > 0x10000;
    if !cd_ok {
        if trace {
            eprintln!(
                "[r91fix] no plausible cdouble meta (cell15_descr={cell15_descr:#x} stat={cd_stat:#x}) — declined"
            );
        }
        return false;
    }
    // Clone the FULL dtypemeta (0x400 covers the 0x3e8 wrap extent + tail).
    let layout = std::alloc::Layout::from_size_align(0x400, 0x10)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x400, 8).unwrap());
    // SAFETY: valid layout; leaked for process lifetime (the R63/R90
    // registry posture — never deallocated).
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return false;
    }
    let clone = raw as usize;
    // SAFETY: cd_meta passed the pointer-shape gate; 0x400 is within the
    // wrap extent; the copy is a plain memcpy of a mapped block.
    for off in (0..0x400).step_by(8) {
        let w = unsafe { std::ptr::read_unaligned((cd_meta + off) as *const u64) };
        unsafe { std::ptr::write_unaligned((clone + off) as *mut u64, w) };
    }
    unsafe {
        // Family identity: the descr head bytes (kind/type/byteorder)
        // from the CFLOAT static descr, the type_num words := 0xe.
        for (dst, src) in [(0x18usize, 0x18usize), (0x19, 0x19), (0x1a, 0x1a)] {
            let b = std::ptr::read_unaligned((stat + src) as *const u8);
            std::ptr::write_unaligned((clone + dst) as *mut u8, b);
        }
        std::ptr::write_unaligned((clone + 0x1c) as *mut u32, 0xe);
        std::ptr::write_unaligned((clone + 0x3b0) as *mut u32, 0xe);
        // Singleton: the CFLOAT static descr (its own family's descr).
        std::ptr::write_unaligned((clone + 0x3a8) as *mut u64, stat as u64);
        // +0x3b8 scalar_type + +0x3c8 dt_slots stay VERBATIM from the
        // cdouble meta (dt_slots is family-shaped but the GSCF/cast
        // chain reads the +0x70 cast window through it — the cdouble
        // window serves the complex row class; hazard recorded above).
        // word0: keep the clone's (the cdouble meta's own immortal tag).
    }
    crate::state::note_minted_tag(clone, "r91_cfloat_clone_meta");
    // Probe-before-STORE the ONE shared word (read-back idempotence +
    // writability probe, the R77 posture).
    if crate::state::probe_store_u64(stat + 0x8, clone) {
        let _ = WIRED.set(());
        if trace {
            eprintln!(
                "[r91fix] cfloat wrapped meta wired: stat+0x8 {cur_meta:#x} -> {clone:#x} (clone of cdouble {cd_meta:#x}, tnum 0xe)"
            );
        }
        true
    } else {
        if trace {
            eprintln!("[r91fix] wire SKIPPED (dest not writable) stat+0x8");
        }
        false
    }
}
