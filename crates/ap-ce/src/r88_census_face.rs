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
        // gh #600 R89 CORRECTION: the dump starts at meta+0x3a8, so the
        // type_num word (+0x3b0) is md[1] and dt_slots (+0x3c8) is md[4]
        // — the old md[2]/md[5] indices read scalar_type (+0x3b8) and an
        // OUT-OF-RANGE slot (c8 pinned 0), which mislabeled every R88
        // census row. Live A/B (fix2.log): the real +0x3b0 words read
        // IN-RANGE (0..0x17) at the exec-fail seam while the +0x3b8
        // scalar_type words carry the pointer-class band.
        let mw = foreign_block_word_dump(meta as crate::state::CeHandle, 2);
        let mw0 = if !mw.is_empty() { mw[0] } else { u64::MAX };
        let md = foreign_block_word_dump((meta + 0x3a8) as crate::state::CeHandle, 6);
        let tnum = if md.len() > 1 { md[1] } else { u64::MAX };
        let b8 = if md.len() > 2 { md[2] } else { u64::MAX };
        let c8 = if md.len() > 4 { md[4] as usize } else { 0 };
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
            "[r88census] k={k} descr={d:#x} meta={meta:#x} mw0={mw0:#x} tnum(+0x3b0)={tnum:#x} scalar_type(+0x3b8)={b8:#x} c8={c8:#x} meta+0x68={d68:#x} head={dict_head}"
        );
        // gh #600 R89 — the GetCastFunc window: [dt_slots + tnum*8 + 0x70]
        // for THIS family's type_num (the WSR fill read at the wall), plus
        // the string legs 0x12..0x14 (the R88-named declining legs).
        if c8 > 0x1000 {
            let tn = if tnum != u64::MAX && tnum <= 0x17 {
                tnum as usize
            } else {
                usize::MAX
            };
            let mut win = String::new();
            let rows: Vec<usize> = match tn {
                usize::MAX => vec![],
                t => vec![t, 0x12, 0x13, 0x14],
            };
            for r in rows {
                let w = foreign_block_word_dump((c8 + 0x70 + r * 8) as crate::state::CeHandle, 1);
                let v = if w.len() == 1 { w[0] } else { u64::MAX };
                win.push_str(&format!(" [tn={r:#x}]={v:#x}"));
            }
            // gh #600 R89 - the casting-impl dedupe dict word the
            // registration reads: [meta->dt_slots + 0x68].
            let d68s = foreign_block_word_dump((c8 + 0x68) as crate::state::CeHandle, 3);
            let dictw = if d68s.len() >= 3 {
                format!(
                    "{:x}/head={:x}/{:x}/mau={:x}",
                    d68s[0], d68s[0], d68s[1], d68s[2]
                )
            } else {
                "UNREADABLE".to_string()
            };
            win.push_str(&format!(" [dt_slots+0x68]={dictw}"));
            eprintln!("[r88census] k={k} castfn window:{win}");
        }
    }
    // gh #600 R89 - THE DescrFromType CELL TABLE census: the WSR fill
    // loop resolves every pair leg through PyArray_DescrFromType(w)
    // (@0xe96f8), whose table (R83 ground truth) = base+0x2f58a8+w*8
    // +0x168 (the cell band). Dump each cell descr (w=k) -> its meta
    // -> +0x3b0: these are the legs w3/w4 the numeric_cast guard reads.
    for k in 0..24usize {
        let cellp = base + 0x2f58a8 + k * 8 + 0x168;
        let cw = unsafe { std::ptr::read_unaligned(cellp as *const usize) };
        if cw <= 0x1000 {
            eprintln!("[r88census] CELL w={k} @{cellp:#x} = {cw:#x} ZERO");
            continue;
        }
        let dmp = foreign_block_word_dump(cw as crate::state::CeHandle, 2);
        if dmp.len() < 2 {
            eprintln!("[r88census] CELL w={k} descr={cw:#x} UNREADABLE");
            continue;
        }
        let cmeta = dmp[1] as usize;
        if cmeta <= 0x1000 {
            eprintln!("[r88census] CELL w={k} descr={cw:#x} meta BAD");
            continue;
        }
        let cmd = foreign_block_word_dump((cmeta + 0x3a8) as crate::state::CeHandle, 6);
        let ctnum = if cmd.len() > 1 { cmd[1] } else { u64::MAX };
        let cb8 = if cmd.len() > 2 { cmd[2] } else { u64::MAX };
        let cc8 = if cmd.len() > 4 { cmd[4] as usize } else { 0 };
        eprintln!(
            "[r88census] CELL w={k} descr={cw:#x} meta={cmeta:#x} tnum(+0x3b0)={ctnum:#x} st(+0x3b8)={cb8:#x} c8={cc8:#x}"
        );
    }
    eprintln!("[r88census] done");
}
