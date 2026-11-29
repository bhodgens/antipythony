# unsafe soundness verdicts: ap-aot-crt-hybrid (10 sites)

Emit-side evidence base:
- crates/ap-codegen-native/src/link.rs (manifest/source/len/script_path emitters — program object, always linked in a hybrid build)
- crates/ap-cli/src/hybrid.rs (payload object emitter: ap_aot_wasm_payload + _len + _name, all Linkage::Export)
- crates/ap-cli/src/build.rs:322-373 (build_hybrid_binary: always emits the payload object build.rs:365 and links it in build.rs:370)
- crates/ap-codegen-native/src/aot.rs:234-294 (link command, `-Wl,-dead_strip`)
- cranelift-object-0.134.4 backend.rs:614 (align = max(align.unwrap_or(1), isa.symbol_alignment())); cranelift-codegen isa/mod.rs:454-459 (symbol_alignment = 1 on aarch64/x86_64)

Snapshot-at-enqueue / pin-until-retire discipline: NOT present in this CRT. The hybrid crate's JIT-feedback path is the *static* AOT manifest (frozen all-zero IC cells, link.rs:196-218) — there is no runtime feedback snapshot or pin here; that discipline lives in the JIT tierup driver (ap-run), not in the CRT glue. Confirmed no `pin`/`retire`/snapshot symbols in the hybrid lib.

### crates/ap-aot-crt-hybrid/src/lib.rs:67 [externC]
claim: no SAFETY comment on the extern block; block note (lib.rs:65-66): "The linker resolves these against the program object's Export data (same contract as ap-aot-crt)."
check: all 7 declarations are `static …: u8` (lib.rs:67-83) — align-1, so no misaligned reference is created at declaration. Presence: manifest/source/source_len/script_path from link.rs (link.rs:227/279/289/295, all Export, in the program object always linked at build.rs:352-361); ap_aot_wasm_payload/_len/_name from hybrid.rs:67/84/95 (all Export, in the payload object always linked at build.rs:365+370). Every address use is `addr_of!`/cast at a use site (184/206/278/312/349).
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:110 [externC-decl]
claim: "Called by the C runtime start files; the link contract guarantees the manifest + payload symbols (hybrid builds always link the payload object — emit_wasm_payload_object always defines all three symbols)." (doc # Safety, lib.rs:105-108)
check: `pub extern "C" fn main` is a function *definition* — not an unsafe call (`#[cfg_attr(not(test), no_mangle)]`, lib.rs:109). "Always defines all three symbols" verified: hybrid.rs:67 (payload), hybrid.rs:84 (payload_len), hybrid.rs:95 (payload_name) are all unconditionally emitted by emit_wasm_payload_object, and build_hybrid_binary always links that object (build.rs:365, build.rs:370). Body (lib.rs:110-176) is safe calls only: rss_guard::start, arg routing (SEP at :122, emit-wasm at :136, exec-wasm at :148, default at :161), catch_unwind with 134 + PANIC_ABORT_MSG mapping (payload dropped, one-line stderr). No raw-panic-print path.
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:184 [block]
claim: "ap_aot_wasm_payload_name is emitted by ap-cli's hybrid.rs as NUL-terminated bytes in the binary's read-only data (always defined by the hybrid link contract), so the scan terminates inside the image." (lib.rs:181-183)
check: hybrid.rs:99-100 defines ap_aot_wasm_payload_name = `file_name.as_bytes()` + one pushed NUL (`nb.push(0)`), read-only (writable=false at hybrid.rs:96), Export, always linked. The scan (lib.rs:185-189) stops at the first NUL, which is inside the symbol's own byte range, so no read escapes the image. `from_raw_parts(start, n)` (lib.rs:192) is a u8 slice (align 1, valid at any address); n==0 (empty name) falls back to "app.py" (lib.rs:194).
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:206 [block]
claim: "hybrid.rs emits exactly ap_aot_wasm_payload_len (u64, read unaligned for linker placement) contiguous bytes at ap_aot_wasm_payload — the blob + length-word link contract, read-only for the process lifetime." (lib.rs:202-205)
check: hybrid.rs:66-80 defines the payload blob = `wasm_bytes.to_vec()` (exactly `wasm_bytes.len()` bytes); hybrid.rs:83-92 defines the length word = `wasm_bytes.len().to_le_bytes()` ++ b"APWASMEND". Both derive from the *same* `wasm_bytes` slice in one emit call, so `len == blob size` exactly. `lenp.read_unaligned()` (lib.rs:209) reads the first 8 bytes of the 15-byte length symbol (in-bounds, no overread) and is alignment-proof (length symbol is align-1, hybrid.rs:86 has no set_align). `from_raw_parts(s0, len)` (lib.rs:210) is a u8 slice immediately owned via `.to_vec()`; the blob itself is set_align(8) at hybrid.rs:76 but u8 slices need no alignment. Read-only, process-lifetime.
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:278 [block]
claim: "ap_aot_script_path is emitted by link.rs as NUL-terminated bytes in the binary's read-only data (link contract), so the scan terminates inside the image." (lib.rs:275-277)
check: identical to the plain-CRT :149 site. link.rs:294-305 defines ap_aot_script_path = path + NUL (link.rs:300), read-only, Export, in the program object always linked into a hybrid build (build.rs:352-361). The scan (lib.rs:279-283) terminates at the NUL inside the symbol; `from_raw_parts` (lib.rs:286) is a u8 slice; n==0 falls back to argv[0] (lib.rs:288).
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:312 [block]
claim: "ap_aot_source_len is the u64 length word link.rs defines beside the source blob (read_unaligned: linker placement makes no alignment promise)." (lib.rs:309-311)
check: identical to plain-CRT :184. link.rs:321-329 defines ap_aot_source_len = `source.len()` LE ++ b"APSRCEND"; `lenp.read_unaligned()` (lib.rs:312) reads the first 8 bytes (in-bounds, alignment-proof). Runs inside the spawned 256MB interpreter thread (lib.rs:300-332) reading a process-lifetime static — no lifetime hazard.
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:315 [block]
claim: "link.rs emits exactly `len` contiguous source bytes at ap_aot_source (blob + length + sentinel link contract)." (lib.rs:313-314)
check: identical to plain-CRT :187. link.rs:278-287 defines ap_aot_source = `source.as_bytes()`; the length word (link.ls:322-323) is the `source.len()` of the same `&str`, emitted from one build_program_object call — contiguous, `len == blob size`. `from_raw_parts(s0, len)` (lib.rs:316) is a u8 slice immediately owned into a String consumed by `run_module_embedded` (ap-run/src/lib.rs:96).
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:349 [block]
claim: "off indexes u64 words inside the manifest blob (count word + count rows), which the link contract lays out in the binary image; read_unaligned is deliberate — the symbol can land non-8-aligned (hybrid dead-strip note above)." (lib.rs:345-348)
check: this is the documented alignment-proof read-strategy fix (lib.rs:335-343). In-bounds verified: `off` is 0 (count word) or `1 + i*8 + k` with i < count, k < 8 → max off = `1 + (count-1)*8 + 7 = 8*count`, whose word covers bytes [64*count, 64*count+8) = exactly the blob tail (blob = 8 + 64*count bytes, link.rs:231). No OOB for any valid count (count=0 → only read_u64(0), within the 8-byte blob). `.read_unaligned()` is alignment-agnostic, so the misaligned-symbol case that killed the `&[ManifestRow]` slice is sound here. The count bound equals the emitted row count (link.rs:232), so the loop stays in-bounds.
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:364 [block]
claim: "w(0)/w(1) are the qualname (ptr, len) words of row i inside the link.rs manifest blob; the pair names bytes of the same read-only image (null/zero rows handled inline)." (lib.rs:361-363)
check: row word 0 = qualname_ptr, row word 1 = qualname_len. link.rs:250-258 writes word 0 = reloc into per-fn anonymous qualname blobs (link.ls:254-258 define `input.qualname.as_bytes()`); link.ls:237-238 writes word 1 = `input.qualname.len()`. So (p, n) names exactly n bytes of a read-only in-image blob. Null/zero guard (lib.rs:367) returns String::new(); else `from_raw_parts(p, n)` (lib.rs:370) is a u8 slice (align 1) immediately owned. Words arrive via read_u64 (site :349, sound).
verdict: SOUND

### crates/ap-aot-crt-hybrid/src/lib.rs:376 [block]
claim: "w(4)/w(5) name an array of n 16-byte (ptr, len) pairs inside the link.rs manifest blob, each pair's ptr living in the same read-only image (null/zero entries handled inline)." (lib.rs:373-375)
check: row word 4 = names_ptr, row word 5 = names_len. link.ls:172-194 defines ap_aot_names_<i> = n*16 bytes: per-pair len literal at +8 (link.ls:183) and ptr relocs at +0 with addend = prefix sum over the flat name-string blob (link.ls:158-166, 187-190) — each pair's `[ptr, ptr+len)` sits inside that blob. link.ls:242 writes word 5 = n. lib.rs:381-382 read the pair words via `read_unaligned` (alignment-proof); null/zero guard (lib.rs:383-389) and u8 slice (lib.rs:385) are owned immediately; n==0 yields an empty table without touching p.
verdict: SOUND

## Summary
| verdict | count | sites |
|---|---|---|
| SOUND | 10 | :67, :110, :184, :206, :278, :312, :315, :349, :364, :376 |
| NEEDS-PROOF | 0 | — |
| UNSOUND | 0 | — |

Placeholder/generic SAFETY comments: NONE. All seven block-level SAFETY comments name a concrete invariant (symbol, emitter file, byte shape, terminator). The [externC]-kind sites (:67) carry no SAFETY comment — appropriate for pure align-1 symbol declarations, discharged at use sites. The doc # Safety on main (:110) names the link contract + the three payload symbols and is verified against hybrid.rs.

Cross-crate finding (not a hybrid defect, recorded for the parent): the hybrid's word-by-word `read_unaligned` manifest walk (:349) is the correct, alignment-proof strategy — and it is exactly the strategy the SIBLING plain crate ap-aot-crt did NOT adopt at its :221 site (which still does `from_raw_parts(base.add(1) as *const ManifestRow, count)`). The plain site is the single NEEDS-PROOF in this audit: it owes proof that `ap_aot_manifest` is 8-byte aligned in the plain (non-hybrid) link, or adoption of this word-by-word strategy. The hybrid link already measured an odd-address manifest ("...f", lib.rs:337-338), so the misalignment risk is demonstrated on the same dead-strip packing regime the plain link uses.
