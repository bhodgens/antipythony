use crate::exports_pyfunc::foreign_block_word_dump;
use crate::state::numpy_image_base;

/// The R86 census (transient face; stripped before merge). Env
/// APX_CE_R86_CENSUS. For the 24 static-band descrs (base + 0x2f4ed0 +
/// 0x78*k): read descr->ob_type (+0x8) and [ob_type+0x3b0] fault-free
/// (foreign_block_word_dump = apx_read_words). One stderr line per family
/// + a summary. This names whether numpy's REAL metas carry intact
/// type_nums on our image (the half-applied wrap question).
pub fn run() {
    if std::env::var_os("APX_CE_R86_CENSUS").is_none() {
        return;
    }
    let base = numpy_image_base();
    if base <= 0x10000 {
        eprintln!("[r86census] no numpy image base");
        return;
    }
    for k in 0..24usize {
        let d = base + 0x2f4ed0 + 0x78 * k;
        let dump = foreign_block_word_dump(d as crate::state::CeHandle, 3);
        if dump.len() < 3 {
            eprintln!("[r86census] descr={d:#x} UNREADABLE");
            continue;
        }
        let w0 = dump[0];
        let ob_type = dump[1] as usize;
        let mut mtn: i64 = -1;
        if ob_type > 0x1000 {
            let md = foreign_block_word_dump((ob_type + 0x3b0) as crate::state::CeHandle, 1);
            if !md.is_empty() {
                mtn = md[0] as i64;
            }
        }
        eprintln!(
            "[r86census] k={k} descr={d:#x} w0={w0:#x} ob_type={ob_type:#x} meta_type_num={mtn:#x}"
        );
    }
    eprintln!("[r86census] done");
}
