use crate::exports_pyfunc::foreign_block_word_dump;
use crate::state::numpy_image_base;

/// The R86/R87 census (transient face; stripped before merge). Env
/// APX_CE_R86_CENSUS. For the 24 static-band descrs (base + 0x2f4ed0 +
/// 0x78*k): read descr->ob_type (+0x8) fault-free, then the META tail:
/// type_num (+0x3b0), the +0x3a8 dt_slots pointer, its word0 (the +0x28
/// fn-pair WSR-8 reads), and the +0x3c8 word. This names which metas'
/// f-table chains are garbage on the live image (the R86 re-attribution).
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
        if ob_type <= 0x1000 {
            eprintln!("[r86census] k={k} descr={d:#x} w0={w0:#x} ob_type={ob_type:#x} BAD");
            continue;
        }
        let md = foreign_block_word_dump((ob_type + 0x3a0) as crate::state::CeHandle, 10);
        if md.len() < 10 {
            eprintln!("[r86census] k={k} meta={ob_type:#x} UNREADABLE");
            continue;
        }
        // md[0]=+0x3a0, md[1]=+0x3a8 singleton, md[2]=+0x3b0 type_num,
        // md[3]=+0x3b8 scalar_type, md[4]=+0x3c0 flags, md[5]=+0x3c8 dt_slots
        let a8 = md[1] as usize;
        let tnum = md[2];
        let c8 = md[5] as usize;
        let mut s0: i64 = -1;
        let mut s28: i64 = -1;
        let mut s5w: String = String::new();
        if a8 > 0x1000 {
            let sd = foreign_block_word_dump(a8 as crate::state::CeHandle, 8);
            if !sd.is_empty() {
                s0 = sd[0] as i64;
            }
            if sd.len() > 5 {
                s28 = sd[5] as i64;
            }
            if sd.len() > 6 {
                s5w = format!("{:x}", sd[6]);
            }
        }
        // gh #600 R102 census: the ds+0x60 same-dtype cast method row
        // (the runtime fill the oracle carries; our half-applied image may
        // carry the wrong-family word). Read fault-free; classify via the
        // R99 ArrayMethod identity (+0x38 resolve / +0x40 fn pair).
        let s60 = if c8 > 0x1000 {
            unsafe { std::ptr::read_unaligned((c8 + 0x60) as *const usize) }
        } else {
            0
        };
        let s60_kind = if s60 <= 0x1000 {
            "0".to_string()
        } else if crate::r99_castmethod::is_cast_array_method(s60) {
            "CASTMETHOD".to_string()
        } else {
            // R102: name the block — dump +0x0/+0x8/+0x38/+0x40 so the
            // wrong-family (object_to_any_cast) vs right-family question
            // is answered in bytes.
            let a = unsafe { std::ptr::read_unaligned(s60 as *const usize) };
            let b = unsafe { std::ptr::read_unaligned((s60 + 0x8) as *const usize) };
            let c = unsafe { std::ptr::read_unaligned((s60 + 0x38) as *const usize) };
            let e = unsafe { std::ptr::read_unaligned((s60 + 0x40) as *const usize) };
            let base = numpy_image_base();
            format!(
                "{s60:#x}(w0={a:#x} ob={b:#x} r38={c:#x} r40={e:#x} r38o={:#x})",
                if base > 0x10000 && c > base && c < base + 0x400000 {
                    c - base
                } else {
                    0
                }
            )
        };
        eprintln!(
            "[r86census] k={k} descr={d:#x} meta={ob_type:#x} tnum={tnum:#x} a8={a8:#x} s0={s0:#x} s28(=+0x28)={s28:#x} c8={c8:#x} s6={s5w} ds60={s60_kind}"
        );
    }
    eprintln!("[r86census] done");
}
