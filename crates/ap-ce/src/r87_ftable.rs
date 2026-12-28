use crate::exports_pyfunc::foreign_block_word_dump;
use crate::state::numpy_image_base;

/// gh #600 R87 — TRANSIENT census arm (stripped before merge). Env
/// APX_CE_R87_CENSUS. Dump for all 24 static-band descrs: meta (+0x8),
/// [meta+0x3a8], its word0, its +0x28 (the WSR-8 fn-pair word), its
/// +0x30, and [meta+0x3c8]. Names which metas' f-table chains are
/// garbage/unequal on the live image (the R86 re-attribution).
pub fn run() {
    if std::env::var_os("APX_CE_R87_CENSUS").is_none() {
        return;
    }
    let base = numpy_image_base();
    if base <= 0x10000 {
        eprintln!("[r87census] no numpy image base");
        return;
    }
    for k in 0..24usize {
        let d = base + 0x2f4ed0 + 0x78 * k;
        let dump = foreign_block_word_dump(d as crate::state::CeHandle, 3);
        if dump.len() < 3 {
            eprintln!("[r87census] descr={d:#x} UNREADABLE");
            continue;
        }
        let w0 = dump[0];
        let meta = dump[1] as usize;
        if meta <= 0x1000 {
            eprintln!("[r87census] k={k} descr={d:#x} w0={w0:#x} meta={meta:#x} BAD");
            continue;
        }
        let md = foreign_block_word_dump((meta + 0x3a8) as crate::state::CeHandle, 1);
        let a8 = if md.len() == 1 { md[0] as usize } else { 0 };
        let mut s0: i64 = -1;
        let mut s28: i64 = -1;
        let mut s30: i64 = -1;
        if a8 > 0x1000 {
            let sd = foreign_block_word_dump(a8 as crate::state::CeHandle, 7);
            if !sd.is_empty() {
                s0 = sd[0] as i64;
            }
            if sd.len() > 5 {
                s28 = sd[5] as i64;
            }
            if sd.len() > 6 {
                s30 = sd[6] as i64;
            }
        }
        let c8d = foreign_block_word_dump((meta + 0x3c8) as crate::state::CeHandle, 1);
        let c8 = if c8d.len() == 1 { c8d[0] as usize } else { 0 };
        eprintln!(
            "[r87census] k={k} descr={d:#x} meta={meta:#x} a8={a8:#x} s0={s0:#x} s28={s28:#x} s30={s30:#x} c8={c8:#x}"
        );
    }
    eprintln!("[r87census] done");
}

/// gh #600 R87 — THE DT_SLOTS-SHAPED SINGLETON + THE F-TABLE WIRE.
///
/// Ground truth (this round, first-hand):
/// - Disasm (stock venv 2.4.3 .so): PyArray_InitializeCasts
///   @0xe9750..0xe975c reads `ldr x8,[x23,#0x3a8]; ldr x26,[x8,#0x28]` /
///   `ldr x8,[x25,#0x3a8]; ldr x27,[x8,#0x28]` off the pair metas, and
///   @0xe985c `cmp x26, x27; b.ne 0xe9914` — EQUAL +0x28 words with
///   in-range type_nums route the whole numeric_cast registration into
///   the table-free numeric_copy_or_byteswap FromSpec build; unequal or
///   garbage words fall into the per-pair casting-impl loop whose table
///   walk answers the WSR-8 csel fallback NULL -> the "Must provide
///   unaligned strided inner loop (numeric_cast)" TypeError wall.
/// - Oracle census (live ctypes, venv numpy 2.4.3): every real family
///   meta's dt_slots +0x28 is THE SAME heap address in every family —
///   the compare holds equal on every real in-range pair. The FILE
///   carries the templates: 15 pointers-only 0xa8-byte dt_slots at
///   0x2f5b60 + 0x178*k (dyld_info -fixups rebase rows at exactly those
///   addresses); the bool template +0x28 = 0x10d2c (a vmaddr) — the
///   shared legacy fn the live +0x28 words rebase to.
/// - On OUR image the metas' +0x3a8 chains are the censured
///   {word0,0,0,0,0} blocks of the half-applied wrap.
///
/// THE FACE (gated APX_CE_R87_FTABLE, default-OFF): build ONE
/// dt_slots-shaped 0x1f8-byte heap singleton whose +0x28 = base+0x10d2c
/// (numpy's own legacy fn, the file-verified pair word) and whose spec
/// words +0x00/+0x08/+0x10/+0x18/+0x30 are copied verbatim from numpy's
/// own live float32 meta dt_slots (probe-before-copy; fallback = the
/// walk_slots shell words, the R76 floor; word0 fallback = numpy's own
/// discover vmaddr). Then wire [meta+0x3a8] := the singleton for every
/// static-band meta whose live chain does NOT already read plausible —
/// probe-before-STORE through probe_store_u64 (read-back idempotence +
/// writability probe, the R77 posture; never clobber a wired word).
pub fn wire_all_static_metas() -> usize {
    let base = crate::state::numpy_image_base();
    if base <= 0x10000 {
        return 0;
    }
    let single = singleton();
    if single <= 0x10000 {
        return 0;
    }
    let mut wired = 0usize;
    for k in 0..24usize {
        let d = base + 0x2f4ed0 + 0x78 * k;
        // PROBE-BEFORE-DEREF (the R52 rule): the static must carry the
        // static-immortal tag.
        let w0 = unsafe { std::ptr::read_unaligned(d as *const usize) };
        if w0 != 0x50000c0000000 {
            continue;
        }
        let meta = unsafe { std::ptr::read_unaligned((d + 0x8) as *const usize) };
        if wire_meta_ftable(meta, single) {
            wired += 1;
        }
    }
    wired
}

fn plausible(w: usize) -> bool {
    w > 0x10000 && w & 0x7 == 0 && (w >> 56) != 0x5 && w < 0x1000000000000
}

fn singleton() -> usize {
    static S: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if std::env::var_os("APX_CE_R87_FTABLE").is_none() {
        return 0;
    }
    if let Some(&s) = S.get() {
        return s;
    }
    let base = crate::state::numpy_image_base();
    if base < 0x10000 || base & 0xfff != 0 {
        return 0;
    }
    *S.get_or_init(|| build_singleton(base))
}

fn build_singleton(base: usize) -> usize {
    let layout = match std::alloc::Layout::from_size_align(0x1f8, 0x10) {
        Ok(l) => l,
        Err(_) => return 0,
    };
    let raw = unsafe { std::alloc::alloc_zeroed(layout) } as usize;
    if raw <= 0x10000 {
        unsafe { std::alloc::dealloc(raw as *mut u8, layout) };
        return 0;
    }
    let (_, walk_slots) = crate::state::numpy_walk_shells();
    // Source words: numpy's own live float32 meta dt_slots (the
    // representative legacy-numeric member — on a real image every
    // numeric meta's dt_slots shares these words).
    let f32_stat = base + 0x2f4ed0 + 0x5a0; // FLOAT_Descr (the R63 band base)
    let f32_meta = unsafe { std::ptr::read_unaligned((f32_stat + 0x8) as *const usize) };
    let mut src: [usize; 5] = [0; 5]; // +0x00 +0x08 +0x10 +0x18 +0x30
    let mut src_ok = false;
    if plausible(f32_meta) {
        let s = unsafe { std::ptr::read_unaligned((f32_meta + 0x3c8) as *const usize) };
        if plausible(s) {
            for (i, off) in [0x00usize, 0x08, 0x10, 0x18, 0x30].iter().enumerate() {
                src[i] = unsafe { std::ptr::read_unaligned((s + off) as *const usize) };
            }
            src_ok = true;
        }
    }
    let discover = base + (crate::numpy_image::discover());
    for (i, off) in [0x00usize, 0x08, 0x10, 0x18, 0x30].iter().enumerate() {
        let mut w = if src_ok && plausible(src[i]) {
            src[i]
        } else {
            0
        };
        if !plausible(w) && walk_slots > 0x10000 {
            let ws = unsafe { std::ptr::read_unaligned((walk_slots + off) as *const usize) };
            if plausible(ws) {
                w = ws;
            }
        }
        if plausible(w) {
            unsafe { std::ptr::write_unaligned((raw + off) as *mut u64, w as u64) };
        }
    }
    // word0 (discover) must exist — Pack's blr transfers through it.
    if !plausible(unsafe { std::ptr::read_unaligned(raw as *const usize) }) {
        unsafe { std::ptr::write_unaligned(raw as *mut u64, discover as u64) };
    }
    // +0x28: THE PAIR-COMPARE WORD. numpy's own legacy fn vmaddr from the
    // file census (bool template word @T0+0x28 = 0x10d2c, 2.4.3 venv
    // image; dyld rebase rows prove it relocates, the live oracle +0x28
    // words are its rebase). The @0xe985c `cmp x26, x27` needs BOTH metas'
    // +0x28 equal — real numpy's every numeric meta carries this value.
    let pair_fn = base + 0x10d2c;
    unsafe { std::ptr::write_unaligned((raw + 0x28) as *mut u64, pair_fn as u64) };
    if std::env::var_os("APX_CE_R87_TRACE").is_some() {
        let w0 = unsafe { std::ptr::read_unaligned(raw as *const usize) };
        let p28 = unsafe { std::ptr::read_unaligned((raw + 0x28) as *const usize) };
        eprintln!(
        "[r87] dt_slots singleton built: raw={raw:#x} w0={w0:#x} +0x28={p28:#x} src_ok={src_ok} walk_slots={walk_slots:#x}"
    );
    }
    raw
}

/// Wire [meta+0x3a8] := `single` (probe-before-STORE, R77): only when
/// the meta is pointer-plausible AND the current +0x3a8 chain does not
/// already read plausible (never clobber a wired word).
fn wire_meta_ftable(meta: usize, single: usize) -> bool {
    if single <= 0x10000 || !plausible(meta) {
        return false;
    }
    let cur = unsafe { std::ptr::read_unaligned((meta + 0x3a8) as *const usize) };
    if plausible(cur) {
        return false;
    }
    let ok = crate::state::probe_store_u64(meta + 0x3a8, single);
    if ok && std::env::var_os("APX_CE_R87_TRACE").is_some() {
        eprintln!("[r87] meta f-table wire: meta={meta:#x} +0x3a8 {cur:#x} -> {single:#x}");
    }
    ok
}
