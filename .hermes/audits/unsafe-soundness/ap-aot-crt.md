# unsafe soundness verdicts: ap-aot-crt (9 sites)

Emit-side evidence base:
- crates/ap-codegen-native/src/link.rs (manifest/source/len/script_path emitters)
- crates/ap-codegen-native/src/aot.rs:221-294 (plain link command, `-Wl,-dead_strip`)
- crates/ap-cli/src/build.rs:223-258 (build verb: single build_program_object call)
- cranelift-object-0.134.4 backend.rs:614 (`align = max(align.unwrap_or(1), isa.symbol_alignment())`), cranelift-codegen isa/mod.rs:454 (`symbol_alignment()` = 1 on aarch64/x86_64, 2 only on s390x)

### crates/ap-aot-crt/src/lib.rs:58 [externC]
claim: no SAFETY comment on the extern block; block note (lib.rs:57): "The linker resolves these against the program object's Export data."
check: all four declarations are `static …: u8` (lib.rs:58-67) — align-1 symbols, so no misaligned reference can be created at declaration; every address use is `addr_of!`/cast at a use site (audited at 149/184/187/217). Symbol presence verified: ap_aot_manifest (link.rs:227), ap_aot_source (link.rs:279), ap_aot_source_len (link.rs:289), ap_aot_script_path (link.rs:295) are all Linkage::Export, and a plain binary always links ap_aot_prog.o (aot.rs:244, aot.rs:270-275).
verdict: SOUND

### crates/ap-aot-crt/src/lib.rs:85 [externC-decl]
claim: "Called by the C runtime start files; the process environment and the manifest symbol are guaranteed by the link contract (ap_aot_prog.o always defines ap_aot_manifest — even def-less programs emit a zero-row manifest, see emit_program_object)." (doc # Safety, lib.rs:77-81)
check: `pub extern "C" fn main` is a function *definition* — not unsafe in Rust (`#[cfg_attr(not(test), no_mangle)]`, lib.rs:84, is the staticlib's exported entry by documented design). Zero-row manifest verified: link.rs:231-232 allocates `8 + fns.len()*64` bytes and writes `count = fns.len()` as LE u64 — zero functions yields a valid 8-byte count-only manifest. Body (lib.rs:85-131) is safe calls only: rss_guard::start, HYBRID_FLAGS refusal, register_manifest (separately audited), catch_unwind(aot_run) with 134 + PANIC_ABORT_MSG mapping; the payload-drop + one-line stderr discipline holds (no raw panic print path).
verdict: SOUND

### crates/ap-aot-crt/src/lib.rs:149 [block]
claim: "ap_aot_script_path is emitted by link.rs as NUL-terminated bytes in the binary's read-only data (always defined by the link contract), so the scan terminates inside the image." (lib.rs:146-148)
check: link.rs:294-305 defines ap_aot_script_path as `script_path.as_bytes()` + one pushed NUL (link.rs:300), read-only (writable=false at link.rs:295), Export, always linked into a plain binary. The scan (lib.rs:150-154) stops at the first NUL, which is inside the symbol's own emitted byte range, so no read escapes the image. `from_raw_parts(start, n)` (lib.rs:157) is a u8 slice — align 1, valid at any address. n==0 (empty path) falls back to argv[0] (lib.rs:158-160).
verdict: SOUND

### crates/ap-aot-crt/src/lib.rs:184 [block]
claim: "ap_aot_source_len is the u64 length word link.rs defines beside the source blob (link contract); read_unaligned because the linker may place the symbol on a non-8-aligned address." (lib.rs:180-183)
check: link.rs:321-329 defines ap_aot_source_len = `source.len().to_le_bytes()` ++ b"APSRCEND" (16 bytes; the first 8 are the length word). `lenp.read_unaligned()` (lib.rs:184) reads exactly those first 8 bytes — valid at any alignment, no overread (the 16-byte symbol contains the 8-byte read). Symbol is Export and always present.
verdict: SOUND

### crates/ap-aot-crt/src/lib.rs:187 [block]
claim: "link.rs emits exactly `len` contiguous source bytes at ap_aot_source (the blob + length + sentinel link contract)." (lib.rs:185-186)
check: link.rs:278-287 defines ap_aot_source = `source.as_bytes()` (exactly `source.len()` bytes, link.rs:283); the length word (link.rs:322-323) is the `source.len()` of the *same* `&str` — both are emitted from the single `build_program_object`/`emit_program_object` call (build.rs:243-244), so `len == blob size`, contiguous. Read-only data, valid for the process lifetime. `from_raw_parts(s0, len)` (lib.rs:188) is a u8 slice (align 1); the result is immediately owned into a String and consumed by `run_module_embedded` (ap-run/src/lib.rs:96) — no dangling pointer escapes the unsafe block.
verdict: SOUND

### crates/ap-aot-crt/src/lib.rs:217 [block]
claim: "ap_aot_manifest is the u64 row count link.rs emits as the first word of the manifest blob (read_unaligned: linker placement makes no alignment promise)." (lib.rs:214-216)
check: link.rs:226-232 declares ap_aot_manifest Export and defines `8 + count*64` bytes whose first 8 are the count (LE u64, link.rs:232). `base.read_unaligned()` (lib.rs:217) reads the first 8 bytes of the symbol — valid at any alignment. Zero-row program: count=0, the rows loop (lib.rs:222-223) is a no-op.
verdict: SOUND

### crates/ap-aot-crt/src/lib.rs:221 [block]
claim: "link.rs emits count 64-byte rows (MANIFEST_ROW_SIZE, pinned by the const assert below) immediately after the count word, in the binary's read-only data for the process lifetime." (lib.rs:218-220)
check: the claimed layout invariant holds: link.rs:231-245 emits count contiguous 64-byte rows right after the 8-byte count word; row word offsets (qualname_ptr@0, qualname_len@8, entry@16, num_slots@24, names@32, names_len@40, ic@48, ic_len@56) match ManifestRow's field order (lib.rs:45-55) and relocations land at base+0/+16/+32/+48 (link.rs:248-270); the const assert at lib.rs:279-282 pins `size_of::<ManifestRow>() == 64`; read-only + process lifetime holds (writable=false at link.rs:227; the final binary's data sections stay mapped). BUT the code `std::slice::from_raw_parts(base.add(1) as *const ManifestRow, count)` additionally requires the slice pointer to be 8-aligned, and NO invariant establishes that: cranelift-object declares the manifest symbol at alignment `max(align.unwrap_or(1), isa.symbol_alignment())` = 1 on aarch64/x86_64 (cranelift-object backend.rs:614; symbol_alignment=1, cranelift-codegen isa/mod.rs:454-459), and link.rs:226-274 never calls `desc.set_align` on the manifest's DataDescription (only the IC blob does, link.rs:214). Final address placement is therefore the linker's choice under `-Wl,-dead_strip` (aot.rs:264-275) — the sibling HYBRID link measured exactly this failure ("the manifest landed on an odd address (...f) in the first hybrid link", ap-aot-crt-hybrid/src/lib.rs:335-343) and its read-strategy fix is word-by-word read_unaligned. The plain CRT still carries the aligned-slice cast.
verdict: NEEDS-PROOF — owed: proof that `ap_aot_manifest` is 8-byte aligned in the final binary for every plain-link target (a link-time gate asserting symbol alignment via otool/llvm-readobj, or a runtime `debug_assert!(base as usize % 8 == 0)`), otherwise the misaligned `&[ManifestRow]` is UB and SIGBUSes on aarch64's aligned 64-bit loads. The plain link uses the same dead-strip packing regime as the hybrid link that already produced an odd address, so the scenario is live, not hypothetical.
fix: adopt the hybrid's word-by-word strategy (ap-aot-crt-hybrid read_u64, crates/ap-aot-crt-hybrid/src/lib.rs:344-354): read each row's 8 u64 words via `(base.add(1 + i*8 + k) as *const u64).read_unaligned()` and drop the `from_raw_parts::<ManifestRow>` slice (or prove/enforce 8-byte alignment at link time).

### crates/ap-aot-crt/src/lib.rs:227 [block]
claim: "qualname_ptr/len come from a row inside the link.rs manifest blob; the pair names bytes of that same read-only image (null/zero rows are handled inline)." (lib.rs:224-226)
check: link.rs:250-258 writes word 0 = data relocations into per-function anonymous qualname string blobs (link.rs:254-258 define `input.qualname.as_bytes()`), and word 1 = `input.qualname.len()` (link.rs:237-238) — so (p, n) names exactly n bytes of a read-only in-image blob. Null/zero guard at lib.rs:230 returns String::new(); otherwise `from_raw_parts(p, n)` (lib.rs:233) is a u8 slice (align 1) immediately owned. (The row data itself arrives through the lib.rs:221 slice; the alignment concern is attributed to that site, not this one.)
verdict: SOUND

### crates/ap-aot-crt/src/lib.rs:240 [block]
claim: "names_ptr/len come from a row inside the link.rs manifest blob and name an array of n 16-byte (ptr, len) pairs, each pair's ptr living in the same read-only image (null/zero entries handled inline)." (lib.rs:236-239)
check: link.rs:172-194 defines ap_aot_names_<i> as n*16 bytes: per-pair len literals at +8 (link.rs:183) and ptr relocations at +0 with addend = prefix sum over the flat concatenated name-string blob (link.rs:158-166, 187-190) — so `p` names n 16-byte pairs and each pair's `[ptr, ptr+len)` sits inside that blob's byte range (contiguous by construction). Word 5 = `names.len()` = n (link.rs:242). lib.rs:245-246 read pair words via `read_unaligned` (alignment-proof); the null/zero guard (lib.rs:247-253) and u8 slice (lib.rs:249) are owned immediately. n==0 yields an empty table without touching `p`.
verdict: SOUND

## Summary
| verdict | count | sites |
|---|---|---|
| SOUND | 8 | :58, :85, :149, :184, :187, :217, :227, :240 |
| NEEDS-PROOF | 1 | :221 (manifest rows slice: 8-byte alignment of ap_aot_manifest unproven; align-1 symbol under dead-strip packing — the exact misalignment the hybrid link measured and fixed) |
| UNSOUND | 0 | — |

Placeholder/generic SAFETY comments: NONE. All seven block-level SAFETY comments name a concrete invariant (which symbol, which emitter file, byte shape, terminator). The two [externC]-kind sites (:58 declaration block) carry no SAFETY comment — appropriate for pure align-1 symbol declarations; their safety is discharged at the use sites. The one structural finding: the plain CRT's `register_manifest` still casts to `*const ManifestRow` while the sibling hybrid crate documents that the same link regime produced an odd-address manifest and switched to word-by-word `read_unaligned` — the plain crate did not inherit that fix.
