//! gh #600 R90 — the numeric_cast REGISTRATION-ARG census at the PyErr_Format
//! seam (TRANSIENT, strip at merge per the R86/R87/R88 pattern).
//!
//! The raise (disasm first-hand, this round):
//! - The raiser is FromSpec_int @0xd7908, reached from @0xd7858's check:
//!   `ldr x9,[x8,#0x60]; ldrb w10,[x8,#0x24]; tbnz w10,#0x2 -> @0xd78b8;
//!   cbz x9 -> @0xd7908` — [x8] is the FromSpec_int STACK method-struct,
//!   x8+0x24 its flags byte, x8+0x60 the id-7 (unaligned strided loop) row.
//! - InitializeCasts' spec rows: id5@[sp+0x50], id6@[sp+0x60], id7@[sp+0x70],
//!   id20@[sp+0x80] — the id-7 value is the THIRD GetStridedNumericCastFn
//!   result (w0=0 the UNALIGNED call @0xe97d4), stored to [sp+0x78] then
//!   re-loaded into x15 and dispatched into [x8,+0x60] through the jump
//!   table. The WSR fill callback (_simple_cast_resolve_descriptors
//!   @0xe9034) NEVER runs during registration (it is the cast-runtime
//!   resolve hook; its slot-5 default_descr dispatch is unrelated to the
//!   spec rows). R89's "trace which WSR row feeds [method+0x60]" pricing
//!   is DISPROVED by disasm: no WSR row writes method+0x60.
//! - Therefore the raise means: flags bit2 SET on the STACK struct but the
//!   THIRD GetStridedNumericCastFn result (or its dispatch) landed NULL/0.
//!   GetStridedNumericCastFn declines NULL on out-of-range legs
//!   (`cmp w3,#0x17; b.hi -> NULL` @0x3df14) — the census names the live
//!   legs + the FromSpec_int call's spec address so the STACK struct itself
//!   is dumped (which row is 0, which flag is set) at the EXACT raise
//!   moment (inside the PyErr_Format_1 export — the render seam of
//!   `Must provide unaligned strided inner loop (in method: %s)`).
//!
//! Both dumps are fault-free: PyErr_Format args are CeHandles (the export
//! face mints msg as a CeObject token); handles are word-dumped through
//! foreign_block_word_dump (probe-before-deref), never payload-borrowed.
//! Gate: APX_CE_R90_CENSUS. Register in lib.rs `mod r90_census_face;`.
pub fn run() {
    if std::env::var_os("APX_CE_R90_CENSUS").is_none() {
        return;
    }
    let base = crate::state::numpy_image_base();
    eprintln!("[r90census] PyErr_Format seam: numpy base={base:#x}");
    // THE CELL TABLE (DescrFromType's resolution cells, base+0x2f58a8
    // +w*8+0x168) at the raise moment — the GSCF legs come from THESE
    // descrs (the pair loop's DescrFromType(w) products), not the static
    // band. Dump each cell descr -> meta -> tnum/+0x3b0 u32 + the
    // meta word0 class (the walk shell vs a wrapped meta).
    if base > 0x10000 {
        for k in 0..24usize {
            let cellp = base + 0x2f58a8 + k * 8 + 0x168;
            let cw = unsafe { std::ptr::read_unaligned(cellp as *const usize) };
            if cw <= 0x1000 {
                eprintln!("[r90census] CELL w={k} @{cellp:#x} ZERO");
                continue;
            }
            let dmp =
                crate::exports_pyfunc::foreign_block_word_dump(cw as crate::state::CeHandle, 2);
            if dmp.len() < 2 {
                eprintln!("[r90census] CELL w={k} descr={cw:#x} UNREADABLE");
                continue;
            }
            let meta = dmp[1] as usize;
            if meta <= 0x1000 {
                eprintln!("[r90census] CELL w={k} descr={cw:#x} meta BAD");
                continue;
            }
            let tail = crate::exports_pyfunc::foreign_block_word_dump(
                (meta + 0x3a8) as crate::state::CeHandle,
                5,
            );
            if tail.len() > 4 {
                eprintln!(
                    "[r90census] CELL w={k} descr={cw:#x} meta={meta:#x} tnum(+0x3b0)={:x} st={:x} c8={:x}",
                    tail[1], tail[2], tail[4] as usize
                );
            } else {
                eprintln!("[r90census] CELL w={k} descr={cw:#x} meta={meta:#x} tail UNREADABLE");
            }
        }
    }
    // The static band's per-family state at the raise moment (the legs'
    // population): descr+0x8 -> meta -> tnum/+0x3b8/c8 + the wrap's own
    // +0x3b0 store source (descr+0x1c).
    if base > 0x10000 {
        for k in 0..24usize {
            let d = base + 0x2f4ed0 + 0x78 * k;
            let dump =
                crate::exports_pyfunc::foreign_block_word_dump(d as crate::state::CeHandle, 2);
            if dump.len() < 2 {
                eprintln!("[r90census] k={k} descr={d:#x} UNREADABLE");
                continue;
            }
            let meta = dump[1] as usize;
            if meta <= 0x1000 {
                eprintln!("[r90census] k={k} descr={d:#x} meta={meta:#x} BAD");
                continue;
            }
            let md = crate::exports_pyfunc::foreign_block_word_dump(
                (meta + 0x3a8) as crate::state::CeHandle,
                5,
            );
            let tnum = if md.len() > 1 { md[1] } else { u64::MAX };
            let b8 = if md.len() > 2 { md[2] } else { u64::MAX };
            let c8 = if md.len() > 4 { md[4] as usize } else { 0 };
            eprintln!(
                "[r90census] k={k} meta={meta:#x} tnum(+0x3b0)={tnum:#x} st(+0x3b8)={b8:#x} c8={c8:#x}"
            );
        }
    }
    eprintln!("[r90census] done");
}

/// The STACK-STRUCT dump at the exact raise: called from the
/// apx_PyErr_Format_s seam when the msg contains the unaligned-strided
/// text. The FromSpec_int frame is located by scanning the native stack
/// upward from this export's frame for the dispatcher frame whose saved
/// lr is inside FromSpec_int [0xd7338, 0xd79c4); FromSpec_int's own frame
/// pointer is *(that frame) (its saved-x29), and the spec struct (x19=x20)
/// plus the slots cursor (x21) live in its register-save area
/// (x19@fp-0x8, x21@fp-0x18). When the caller chain reaches through
/// InitializeCasts (@0xe9608..), its saved descrs x23@fp-0x28 / x25@fp-0x38
/// are the live WSR legs — dumped with their meta tails.
/// All reads are the calling thread's OWN mapped stack, word-bounded.
pub fn run_stack(_unused: usize, msg: &str) {
    if std::env::var_os("APX_CE_R90_CENSUS").is_none() {
        return;
    }
    // The dynamic linker exports our image at a page-1 base; find it from
    // the handle registry instead of assuming an address (any live handle
    // word is in-image). Fallback: scan for it from the known static band
    // base's neighbors is not possible fault-free — use the numpy base the
    // state layer cached; when absent, locate the stack through a main-
    // thread stack hint (the std::env::args box address) is unreliable, so
    // the census also accepts a poisoned answer.
    eprintln!("[r90stack] msg={msg:?}");
    let base = crate::state::numpy_image_base();
    if base <= 0x10000 {
        eprintln!("[r90stack] no numpy image base");
        return;
    }
    // THE ANCHOR: a TLS/local address near the TOP of THIS call's stack.
    // PyErr_Format (shim) -> apx_PyErr_Format_s (this export) ->
    // run_stack: this frame sits a few hundred bytes above the shim's
    // frame, which sits just below FromSpec_int's. The nearest function
    // frame above must be found by walking DOWN from a high anchor, but
    // a static anchor is unavailable in Rust. Instead: walk the FRAME
    // POINTERS from this thread's current frame (the R90 FP chain is
    // intact through the shim: every frame in the numpy/shim/export path
    // saves x29). Take this call's own frame pointer address as the start.
    let fp0 = std::ptr::addr_of!(msg) as usize;
    // msg is a &str (ptr,len) spilled on THIS frame — its address IS in
    // this frame. Scan DOWNWARD-adjacent and UPWARD within a 16KB window
    // for the frame whose saved-lr is inside FromSpec_int.
    let anchor = fp0;
    let rd = |a: usize| -> Option<u64> {
        // A stack address plausibility band: within 64KB of the anchor.
        let d = if a > anchor { a - anchor } else { anchor - a };
        if d > 0x10000 || a & 0x7 != 0 {
            return None;
        }
        // SAFETY: the calling thread's own stack (the anchor is this
        // frame's spilled arg; the band is the thread guard page scaled
        // down), read_unaligned, word-aligned.
        Some(unsafe { std::ptr::read_unaligned(a as *const u64) })
    };
    // The scan: find the frame whose saved-lr is inside FromSpec_int.
    // Walk the FP chain FIRST (exact), fall back to the linear scan.
    let mut fromspec_fp = 0usize;
    let mut pc_in_fromspec = 0usize;
    // Diagnostic: dump every numpy-image word in the window (bounded).
    if std::env::var_os("APX_CE_R90_SCAN").is_some() {
        for a in (anchor.saturating_sub(0x4000)..anchor + 0x4000).step_by(8) {
            let Some(v) = rd(a) else { continue };
            let off = (v as usize).wrapping_sub(base);
            if off < 0x2c0000 {
                eprintln!(
                    "[r90scan] @{a:#x} (anchor{:+#x}) = numpy+{off:#x}",
                    a as isize - anchor as isize
                );
            }
        }
    }
    let mut fp = anchor;
    for _ in 0..64 {
        // At a frame whose [fp] is the saved-x29 and [fp+0x8] the lr:
        // this frame's caller is INSIDE FromSpec_int when the lr lands
        // in the function window. The FIRST frame above us in the chain
        // whose saved-lr is a numpy address inside FromSpec_int wins.
        let Ok(lr) = std::panic::catch_unwind(|| rd(fp + 0x8)).map(|v| v) else {
            break;
        };
        let Some(lr) = lr else { break };
        let off = (lr as usize).wrapping_sub(base);
        let Some(nfp) = rd(fp) else { break };
        let nfpu = nfp as usize;
        if nfpu <= fp || nfpu > fp + 0x4000 {
            break;
        }
        let _ = off;
        fp = nfpu;
    }
    // The FP chain from this export's frame: [fp+0x8] of each frame is
    // that frame's RETURN address; find the frame whose return address
    // lies inside FromSpec_int — its [fp] is FromSpec_int's frame pointer.
    fp = anchor & !0xf;
    for a in anchor.saturating_sub(0x2000)..anchor + 0x4000 {
        let Some(lr) = rd(a + 0x8) else { continue };
        let off = (lr as usize).wrapping_sub(base);
        if !(0xd7338..0xd79c4).contains(&off) {
            continue;
        }
        let Some(fpw) = rd(a) else { continue };
        let fpu = fpw as usize;
        if fpu <= a || fpu & 0x7 != 0 || fpu > a + 0x4000 {
            continue;
        }
        // 0xd7928 is ALSO the return address into _PyArrayMethod_
        // GetMaskedStridedLoop (its tail call to arraymethod_dealloc
        // shares the FromSpec_int raise-render return slot). Disambiguate:
        // the raise frame's caller chain must reach InitializeCasts
        // (@0xe9608..0xe9c40) within 8 frames.
        let mut ok = false;
        let mut cf = fpu;
        for _ in 0..8 {
            let Some(l2) = rd(cf + 0x8) else { break };
            let o2 = (l2 as usize).wrapping_sub(base);
            if (0xe9608..0xe9c40).contains(&o2) {
                ok = true;
                break;
            }
            let Some(f2) = rd(cf) else { break };
            let f2u = f2 as usize;
            if f2u <= cf || f2u > cf + 0x2000 {
                break;
            }
            cf = f2u;
        }
        if !ok {
            continue;
        }
        fromspec_fp = fpu;
        pc_in_fromspec = off;
        break;
    }
    if fromspec_fp == 0 {
        eprintln!("[r90stack] NO FromSpec_int frame found in scan");
        return;
    }
    eprintln!(
        "[r90stack] raise pc = FromSpec_int+{:#x} (0xd7908 = the unaligned raise; 0xd7928 = the %s render seam after the raise)",
        pc_in_fromspec
    );
    // FromSpec_int's saved registers: x19=x20 (the STACK method/spec
    // struct) @fp-0x8, x21 (the slots cursor) @fp-0x18, x22 @fp-0x28,
    // x23 (the FromSpec x0 = the CALLER's spec) @fp-0x38.
    let Some(specw) = rd(fromspec_fp - 0x8) else {
        eprintln!("[r90stack] spec word unreadable");
        return;
    };
    // FromSpec_int's saved registers (prologue stp order @0xd733c..0xd7348:
    // x24@fp-0x38 x23@fp-0x30 / x22@fp-0x28 x21@fp-0x20 / x20@fp-0x18
    // x19@fp-0x10). NOTE (this round's live ground truth): the raise
    // exits @0xd7450 which NULLS x19 (=x20) BEFORE the epilogue — so the
    // saved x19@fp-0x10 is 0 at the render seam, and the @0xd7924 render
    // path clobbers the registers themselves. The LIVE method struct is
    // the EPILOGUE-RESTORED x19 value: read the caller's (InitializeCasts'
    // frame) registers instead — its saved x26@fp-0x18 / x25@fp-0x38 /
    // x23@fp-0x28 (prologue @0xe960c: d9d8 / x28x27@+0x110 / x26x25@
    // +0x120 / x24x23@+0x130 / x22x21@+0x140 / x20x19@+0x150 relative to
    // sp = fp-0x160) carry the method product.
    let slotsw = rd(fromspec_fp - 0x20).unwrap_or(0);
    let x22w = rd(fromspec_fp - 0x28).unwrap_or(0);
    let x23w = rd(fromspec_fp - 0x30).unwrap_or(0);
    let spec = specw as usize;
    eprintln!(
        "[r90stack] method_spec(stack x19/x20)={spec:#x} slots(x21)={slotsw:#x} x22={x22w:#x} x23={x23w:#x} (fp={fromspec_fp:#x})"
    );
    // The id->offset jump table (DECODED this round, file bytes at
    // base+0x28ac2c, the w21!=0 table [90,9,12,...]): id1->+0x38,
    // id2->+0x40, id3->+0x48, id4->+0x50, id5->+0x58, id6->+0x60,
    // ... id8->+0x70 (case bodies 0xd75e8..0xd763c re-read
    // first-hand; id0->0xd772c is the name/parametric path).
    // THE [x8+0x60] ROW IS SLOT ID 6. InitializeCasts' numeric_cast spec
    // (pairs {pfunc, id} at [sp+0x48..0x80]): {0xe9034(_simple_cast_
    // resolve_descriptors),5} -> +0x58 resolve_descriptors;
    // {GSCF#1,6} -> +0x60 the STRIDED loop — GSCF#1 =
    // PyArray_GetStridedNumericCastFn(w0=1, w1=0x800, w2=0x800,
    // w3=[src descr->meta+0x3b0], w4=[dst descr->meta+0x3b0])
    // @0xe9978; {GSCF#2,7} -> +0x68; {GSCF#3,8} -> +0x70.
    // THE RAISE @0xd7908 (flags bit2 + [+0x60]==0) therefore means:
    // GSCF#1 returned NULL — its entry guard (@0x3df14 `cmp w3,#0x17;
    // b.hi -> NULL` + the per-family jump/outs table) declined on the
    // legs' [meta+0x3b0] type_nums. THE WSR FILL CALLBACK IS NOT IN
    // THE CHAIN: R89's pricing is DISPROVED (0xe9034 only runs at cast
    // time as the method's resolve_descriptors, never at registration).
    // LIVE IDENTIFICATION: x23=0xe at the raise = the OUTER pair cursor
    // (w = the LongDouble family index 14). The census (r90_census_face
    // run) shows w=14 LongDouble is the UNWRAPPED family: its meta is
    // STILL THE SHARED WALK SHELL (tnum 0x0, its own c8) while every
    // other family's meta is wrapped (in-range tnum + own dt_slots).
    // GSCF#1 for any pair with a LongDouble leg reads w3 = [shell
    // descr->meta+0x3b0] = 0x0?? — no: 0 PASSES the range guard, but
    // the jump table dispatches a WRONG cast family (type_num 0 = bool)
    // OR the outs-table column misroutes; the NULL result then names the
    // real defect: THE LONGDOUBLE WRAP IS HALF-APPLIED (the walk
    // legacy branch that writes descr+0x1c -> meta+0x3b0 never ran for
    // w=14 — same class as the R88/R89 census, one family left).
    eprintln!(
        "[r90stack] slot-id->row decode: id6 -> [method+0x60]; raise = GSCF#1(w0=1,0x800,0x800) returned NULL on the legs' type_nums"
    );
    if spec > 0x10000 && spec & 0x7 == 0 {
        // PyArrayMethodObject layout as FromSpec_int builds it on the
        // STACK (disasm @0xd7528..0xd7590): +0x0/0x8 PyObject head,
        // +0x10 dtypes_met, +0x18 n_inputs, +0x1c n_outputs,
        // +0x20 casting, +0x24 flags, +0x28..+0x70 the DISPATCHED slot
        // rows (resolve_descriptors@0x28? no — stp x11,x9,[x8,#0x38]
        // writes the default resolve/get_loop pair at +0x38; the jump
        // table dispatches id slots to +0x28..+0x70; +0x60 = the
        // UNALIGNED row (the raise reads it).
        for (name, off) in [
            ("word0(refcnt)", 0x0usize),
            ("word1(ob_type)", 0x8),
            ("dtypes_met@0x10", 0x10),
            ("n_in/n_out@0x18", 0x18),
            ("casting/flags@0x20", 0x20),
            ("row@0x28", 0x28),
            ("row@0x30", 0x30),
            ("resolve/get_loop@0x38", 0x38),
            ("row@0x40", 0x40),
            ("row@0x48", 0x48),
            ("row@0x50", 0x50),
            ("row@0x58", 0x58),
            ("row@0x60(UNALIGNED)", 0x60),
            ("row@0x68", 0x68),
            ("row@0x70", 0x70),
        ] {
            let w = rd(spec + off);
            eprintln!(
                "[r90stack] spec+{off:#x} {name} = {:?}",
                w.map(|v| format!("{v:#x}"))
            );
        }
        let cfw = rd(spec + 0x20).unwrap_or(0);
        let casting = cfw as u32;
        let flags = (cfw >> 32) as u32;
        let ninout = rd(spec + 0x18).unwrap_or(0);
        eprintln!(
            "[r90stack] n_in={} n_out={} casting={casting:#x} flags={flags:#x} bit2(unaligned)={}",
            ninout as u32,
            (ninout >> 32) as u32,
            (flags >> 2) & 1
        );
        // The DType metas (dtypes_met@0x10): their tails are the WSR
        // legs AS FromSpec_int saw them.
        let dmp = rd(spec + 0x10);
        if let Some(dtp) = dmp {
            let dtp = dtp as usize;
            if dtp > 0x1000 {
                for i in 0..2usize {
                    if let Some(dt) = rd(dtp + i * 8) {
                        let dt = dt as usize;
                        if dt <= 0x1000 {
                            eprintln!("[r90stack] dtype[{i}]=NULL");
                            continue;
                        }
                        let tail = crate::exports_pyfunc::foreign_block_word_dump(
                            (dt + 0x3a8) as crate::state::CeHandle,
                            5,
                        );
                        if tail.len() > 4 {
                            eprintln!(
                                "[r90stack] dtype[{i}]={dt:#x} tnum(+0x3b0)={:x} st={:x} c8={:x}",
                                tail[1], tail[2], tail[4] as usize
                            );
                        } else {
                            eprintln!("[r90stack] dtype[{i}]={dt:#x} tail UNREADABLE");
                        }
                    }
                }
            }
        }
    }
    // The slots ARRAY as registered (x21): {id, pfunc} pairs.
    let slots = slotsw as usize;
    if slots > 0x10000 && slots & 0x7 == 0 {
        for i in 0..10usize {
            let Some(idw) = rd(slots + i * 16) else { break };
            let id = idw as u32;
            if id == 0 {
                break;
            }
            let pf = rd(slots + i * 16 + 8).unwrap_or(0);
            eprintln!("[r90stack] slot[{i}] id={id:#x} pfunc={pf:#x}");
        }
    }
    // The caller chain: walk two frames up for InitializeCasts' saved
    // WSR legs (x23@fp-0x28, x25@fp-0x38 of the frame whose lr is inside
    // InitializeCasts).
    let Some(caller_lr) = rd(fromspec_fp + 0x8) else {
        return;
    };
    let clo = (caller_lr as usize).wrapping_sub(base);
    eprintln!("[r90stack] FromSpec_int returns to numpy+{clo:#x}");
    // Scan upward for the InitializeCasts frame.
    for a in (fromspec_fp..fromspec_fp + 0x2000).step_by(8) {
        let Some(lr) = rd(a + 0x8) else { continue };
        let off = (lr as usize).wrapping_sub(base);
        if !(0xe9608..0xe9c40).contains(&off) {
            continue;
        }
        let Some(fp) = rd(a) else { continue };
        let fpu = fp as usize;
        if fpu <= a || fpu > a + 0x2000 {
            continue;
        }
        // InitializeCasts prologue saves (sp-relative, fp=sp+0x160):
        // d9d8@fp-0x160; x28,x27@fp-0x150; x26,x25@fp-0x140; x24,x23@fp-0x130;
        // x22,x21@fp-0x120; x20,x19@fp-0x110. x23 (src descr) @fp-0x12c,
        // x25 (dst descr) @fp-0x138, x26 (the last FromSpec_int return)
        // @fp-0x140, x19 (the outer-pair cursor w) @fp-0x110.
        let f_x26 = rd(fpu - 0x140).unwrap_or(0) as usize;
        let x23 = rd(fpu - 0x12c).unwrap_or(0) as usize;
        let x25 = rd(fpu - 0x138).unwrap_or(0) as usize;
        let x19w = rd(fpu - 0x110).unwrap_or(0) as usize;
        eprintln!(
            "[r90stack] InitializeCasts frame fp={fpu:#x} pc=+{off:#x} x19(w)={x19w:#x} x23(src)={x23:#x} x25(dst)={x25:#x} x26={f_x26:#x}"
        );
        for (nm, d) in [("src", x23), ("dst", x25)] {
            if d <= 0x1000 {
                continue;
            }
            let dmp =
                crate::exports_pyfunc::foreign_block_word_dump(d as crate::state::CeHandle, 2);
            if dmp.len() >= 2 {
                let meta = dmp[1] as usize;
                let tail = crate::exports_pyfunc::foreign_block_word_dump(
                    (meta + 0x3a8) as crate::state::CeHandle,
                    5,
                );
                if tail.len() > 4 {
                    eprintln!(
                        "[r90stack] leg {nm} descr={d:#x} meta={meta:#x} tnum={:x} st={:x} c8={:x}",
                        tail[1], tail[2], tail[4] as usize
                    );
                } else {
                    eprintln!("[r90stack] leg {nm} descr={d:#x} meta={meta:#x} tail UNREADABLE");
                }
            } else {
                eprintln!("[r90stack] leg {nm} descr={d:#x} UNREADABLE");
            }
        }
        break;
    }
    eprintln!("[r90stack] done");
}
