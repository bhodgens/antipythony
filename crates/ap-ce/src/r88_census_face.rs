use crate::exports_pyfunc::foreign_block_word_dump;
use crate::state::numpy_image_base;

/// gh #600 R88 — TRANSIENT census arm (stripped before merge). Env
/// APX_CE_R88_CENSUS. The @0xe9914 per-pair casting-impl loop's inputs,
/// dumped LIVE at the exec-fail seam (and post-exec):
///
/// Disasm ground truth (stock 2.4.3 .so, this round, first-hand):
/// - @0xe98e0/@0xe9a4c: the DEDUPE dict read is
///   `ldr x8,[descr+0x8]; ldr x0,[x8,#0x68]` — **+0x68 off the LEG
///   DESCR'S ob_type** (the dtypemeta itself), NOT
///   [descr->ob_type+0x3c8]->+0x68. PyDict_Contains/PyDict_SetItem cross
///   OUR exports with x0 = that word.
/// - @0xe9914: `ldrsw x11,[x25,#0x3b0]` (to-leg type_num) +
///   `ldrsw x8(w10/w9 = from-leg +0x3b0)`, byte table @0x28afac
///   (0x18x8 stride-8 categorical), branch tables @0x28af46/0x28af58.
/// - On the oracle the dict at [descr->ob_type+0x68] is a REAL PyDict
///   (ma_used=22, keys = the 22 sibling DTypeMeta classes, values =
///   ArrayMethods) — the dedupe dict lives ON THE META.
///
/// This dump answers, per static-band descr k: meta, +0x3b0 type_num,
/// +0x68 (the dict word the dedupe reads), and its PyDict-plausibility
/// head (word0/1/2 = refcnt/ob_type/ma_used).
pub fn run() {
    if std::env::var_os("APX_CE_R88_CENSUS").is_none() {
        return;
    }
    let base = numpy_image_base();
    if base <= 0x10000 {
        eprintln!("[r88census] no numpy image base");
        return;
    }
    for k in 0..24usize {
        let d = base + 0x2f4ed0 + 0x78 * k;
        let dump = foreign_block_word_dump(d as crate::state::CeHandle, 2);
        if dump.len() < 2 {
            eprintln!("[r88census] k={k} descr={d:#x} UNREADABLE");
            continue;
        }
        let meta = dump[1] as usize;
        if meta <= 0x1000 {
            eprintln!("[r88census] k={k} descr={d:#x} meta={meta:#x} BAD");
            continue;
        }
        // +0x3a0..+0x3c8 tail: type_num (0x3b0), flags (0x3c0), dt_slots
        // (0x3c8) — and +0x68 off the META directly (the dedupe read).
        let mw = foreign_block_word_dump(meta as crate::state::CeHandle, 2);
        let mw0 = if !mw.is_empty() { mw[0] } else { u64::MAX };
        let md = foreign_block_word_dump((meta + 0x3a8) as crate::state::CeHandle, 5);
        let tnum = if md.len() > 2 { md[2] } else { u64::MAX };
        let c8 = if md.len() > 5 { md[5] as usize } else { 0 };
        let d68d = foreign_block_word_dump((meta + 0x68) as crate::state::CeHandle, 1);
        let d68 = if d68d.len() == 1 { d68d[0] as usize } else { 0 };
        let mut dict_head = String::from("-");
        if d68 > 0x1000 {
            let dh = foreign_block_word_dump(d68 as crate::state::CeHandle, 3);
            dict_head = if dh.len() >= 3 {
                format!("{:x}/{:x}/mau={:x}", dh[0], dh[1], dh[2])
            } else {
                "UNREADABLE".to_string()
            };
        }
        eprintln!(
            "[r88census] k={k} descr={d:#x} meta={meta:#x} mw0={mw0:#x} tnum={tnum:#x} c8={c8:#x} meta+0x68={d68:#x} head={dict_head}"
        );
    }
    eprintln!("[r88census] done");
}
