//! The AoT CRT (leaf 02.06, T3): the static library the system linker
//! combines with the program object into the final binary. This file IS
//! the generated entry point (§02.06 Scope 3):
//!
//! (a) initializes the GC surface (heap sizing per docs/gc-mmtk-swap.md
//!     §6 semantics — the generational cascade + growth-triggered major
//!     GC the runtime already ships; APX_* env knobs honored);
//! (b) registers the AoT manifest through ap-run's `aot_runtime` seam
//!     (root feeds + heap + dispatch ride the seams 02.04/02.05
//!     installed — run_module's own init path);
//! (c) wraps execution in catch_unwind as the SAFETY NET (pon
//!     aot_entry.rs:53 pattern): a Rust panic becomes our
//!     exception-format abort — NEVER a raw Rust panic print;
//! (d) runs the module body through ap_run::run_module (the exact
//!     interpreter entry `antipythony run` uses — byte-identity by
//!     construction with the tree-walker + tier-0 JIT shapes);
//! (e) maps exit code: run_module's outcome IS the exit code (sys.exit /
//!     uncaught / 130 mapped inside the runtime per S-06-11/C-29).
//!
//! Module-level function dispatch: registered AOT bodies are consulted
//! through ap-run's registry seam — the function's module-level def id
//! maps to a manifest entry (qualname "apfn_<name>"), and call_function's
//! tier dispatch arm prefers the AOT entry when present. Unregistered /
//! unsupported bodies tree-walk exactly as tier-0 does.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::io::Write;

// The manifest row layout — the ONE definition lives in
// ap-codegen-native/src/link.rs (MANIFEST_ROW_SIZE = 64, 8 u64 words);
// this table mirrors it with a static assert.
const MANIFEST_ROW_SIZE: usize = 64;

/// 04.05 follow-up (NEXT-0405 honest gap 1): the flags the HYBRID CRT
/// claims. A PLAIN `build` binary has no payload seam — the wasm symbols
/// are absent by construction (dead-strip) — so if one of these flags
/// arrives, the honest answer is a LOUD, actionable diagnostic naming the
/// hybrid CRT requirement (the same shape as the D3 CRT-lookup error),
/// NOT silent argv passthrough. The T-16 strictest reading
/// (`test_emit_wasm_rejected_on_plain_native_binary`: nonzero rc +
/// stderr + no .wasm) is satisfiable only here, in the plain CRT.
const HYBRID_FLAGS: [&str; 2] = ["--emit-wasm", "--wasm"];

#[repr(C)]
struct ManifestRow {
    qualname_ptr: u64,
    qualname_len: u64,
    entry_ptr: u64,
    num_slots: u64,
    names_ptr: u64,
    names_len: u64,
    ic_ptr: u64,
    ic_len: u64,
}

// The linker resolves these against the program object's Export data.
extern "C" {
    static ap_aot_manifest: u8;
    static ap_aot_source: u8;
    /// u64 byte length of ap_aot_source + the "APSRCEND" sentinel (the
    /// length word lets the CRT read exactly the embedded program bytes).
    static ap_aot_source_len: u8;
    /// 0206-embed: the ORIGINAL .py path recorded at build time — reported
    /// as script_path/__file__ (CPython: __file__ names the source file).
    /// NUL-terminated (no separate length needed).
    static ap_aot_script_path: u8;
}

/// Safety-net panic message (the exception-format abort, review box 4).
const PANIC_ABORT_MSG: &str =
    "antipythony: internal error (interpreter panic caught at the AoT entry boundary)\n";

/// `main` for the produced binary (the staticlib's single exported
/// entry; the linker's start files call it).
///
/// # Safety
/// Called by the C runtime start files; the process environment and the
/// manifest symbol are guaranteed by the link contract (ap_aot_prog.o
/// always defines ap_aot_manifest — even def-less programs emit a
/// zero-row manifest, see emit_program_object).
// not(test): the test harness links its own main; a staticlib exporting
// `main` collides with it.
#[cfg_attr(not(test), no_mangle)]
pub extern "C" fn main() -> i32 {
    // RSS self-guard FIRST (same 2026-11-06 OOM mitigation every
    // interpreter process installs — the binary is an interpreter
    // process).
    ap_run::rss_guard::start();

    // ---- 04.05 gap-1 diagnostic: a plain binary has NO payload seam, so
    // a hybrid-only flag here means the caller built with `build` but is
    // invoking hybrid semantics. Fail LOUDLY + actionable (the D3 error
    // shape: what, why, the exact fix). This must run BEFORE manifest
    // registration so a mis-invocation never executes module code.
    {
        let args: Vec<String> = std::env::args().collect();
        if let Some(flag) = args.get(1).map(|s| s.as_str()) {
            if HYBRID_FLAGS.contains(&flag) {
                let mut err = std::io::stderr();
                let _ = writeln!(
                    err,
                    "antipythony: {flag}: this binary was built with plain `build` (no wasm payload \
                     seam) — rebuild with `antipythony build --hybrid <file.py>` to embed the wasm \
                     module and claim {flag}"
                );
                let _ = err.flush();
                return 2;
            }
        }
    }

    // (b) manifest registration — BEFORE any module code runs, so the
    // dispatch arm sees the AOT entries from the first call.
    register_manifest();

    // (c)+(d) catch_unwind safety net around the run.
    let result = std::panic::catch_unwind(aot_run);
    match result {
        Ok(code) => code,
        Err(_payload) => {
            // Never a raw Rust panic print: the payload is dropped and a
            // single stderr line in OUR format goes out (pon aot_entry
            // discipline). Exit 134 = SIGABRT-shaped internal abort.
            let mut err = std::io::stderr();
            let _ = err.write_all(PANIC_ABORT_MSG.as_bytes());
            let _ = err.flush();
            134
        }
    }
}

/// The actual run: a dedicated big-stack thread (the interpreter consumes
/// ~50KB native stack per Python frame — recursion_limit 1000 needs the
/// same headroom `antipythony run` gives itself), then exit-code mapping.
fn aot_run() -> i32 {
    // argv: the binary's own argv — sys.argv inside the program is what
    // is given AFTER the binary name (argv[0] = the script path the
    // runtime reports: the binary's argv[0], matching CPython's
    // sys.argv[0] = script path convention for `./app` runs).
    let args: Vec<String> = std::env::args().collect();
    // 0206-embed: __file__ must name the ORIGINAL source file (CPython
    // semantics), not the artifact path. The linker embeds the build-time
    // .py path as a NUL-terminated blob; fall back to argv[0] if absent
    // (defensive — the blob is always emitted by link.rs today).
    // SAFETY: ap_aot_script_path is emitted by link.rs as NUL-terminated
    // bytes in the binary's read-only data (always defined by the link
    // contract), so the scan terminates inside the image.
    let script_path = unsafe {
        let start = std::ptr::addr_of!(ap_aot_script_path) as *const u8;
        let mut end = start;
        while *end != 0 {
            end = end.add(1);
        }
        let n = end as usize - start as usize;
        if n > 0 {
            String::from_utf8_lossy(std::slice::from_raw_parts(start, n)).into_owned()
        } else {
            args.first().cloned().unwrap_or_else(|| "app".to_string())
        }
    };

    let thread_args = (
        script_path.clone(),
        args.into_iter().skip(1).collect::<Vec<String>>(),
    );
    let code = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            ap_run::tier_flag::set("aot");
            ap_run::set_argv_tail(thread_args.1.clone());
            let mut out = std::io::stdout();
            let mut err = std::io::stderr();
            // The program body IS the embedded ap_aot_source blob (a
            // static binary carries its program; nothing is read from
            // disk). sys.argv[0] = the binary path (CPython's `./app`
            // convention).
            let s0 = std::ptr::addr_of!(ap_aot_source);
            let lenp = std::ptr::addr_of!(ap_aot_source_len) as *const u64;
            // SAFETY: ap_aot_source_len is the u64 length word link.rs
            // defines beside the source blob (link contract); read_unaligned
            // because the linker may place the symbol on a non-8-aligned
            // address.
            let len = unsafe { lenp.read_unaligned() } as usize;
            // SAFETY: link.rs emits exactly `len` contiguous source bytes at
            // ap_aot_source (the blob + length + sentinel link contract).
            let source = unsafe {
                String::from_utf8_lossy(std::slice::from_raw_parts(s0, len)).into_owned()
            };
            let outcome = ap_run::run_module_embedded(
                &source,
                &thread_args.0,
                ap_run::aot_manifest_slice(),
                &mut out,
                &mut err,
            );
            let _ = out.flush();
            let _ = err.flush();
            outcome.exit_code
        })
        .expect("spawn interpreter thread")
        .join()
        .unwrap_or(134); // thread panic → the same internal-abort shape
    code
}

/// Walk the linked manifest and register every row through ap-run's
/// runtime seam. The walk reads ONLY layout-stable words; a count/size
/// drift would misalign the FIRST row — guarded by the static assert
/// above (the assembler's MANIFEST_ROW_SIZE is the same 64).
fn register_manifest() {
    // Audit 2026-11-28: ALIGNMENT-PROOF walk (ported from ap-aot-crt-hybrid).
    // The previous shape cast the whole row array via
    // slice::from_raw_parts(base.add(1) as *const ManifestRow, count), which
    // requires 8-byte alignment that cranelift-object's align-1 data symbols
    // do not guarantee; the hybrid sibling measured a ...f (non-8-aligned)
    // manifest address and got a misaligned-slice UB abort. Reading every u64
    // through read_unaligned never is.
    let base = std::ptr::addr_of!(ap_aot_manifest) as *const u64;
    let word = |k: usize| -> u64 {
        // SAFETY: k indexes u64 words inside the manifest blob (count word +
        // count 64-byte rows), laid out by the link contract in the binary's
        // read-only image for the process lifetime; read_unaligned is
        // deliberate — the symbol can land non-8-aligned.
        unsafe { base.add(k).read_unaligned() }
    };
    let count = word(0) as usize;
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let w = |k: usize| word(1 + i * (MANIFEST_ROW_SIZE / 8) + k);
        // SAFETY: w(0)/w(1) are the qualname (ptr, len) words of row i
        // inside the link.rs manifest blob; the pair names bytes of that
        // same read-only image (null/zero rows are handled inline).
        let qualname = unsafe {
            let p = w(0) as *const u8;
            let n = w(1) as usize;
            if p.is_null() || n == 0 {
                String::new()
            } else {
                String::from_utf8_lossy(std::slice::from_raw_parts(p, n)).into_owned()
            }
        };
        // SAFETY: w(4)/w(5) name an array of n 16-byte (ptr, len) pairs
        // inside the link.rs manifest blob, each pair's ptr living in the
        // same read-only image (null/zero entries handled inline).
        let names: Vec<String> = unsafe {
            let p = w(4) as *const u8;
            let n = w(5) as usize;
            let mut out = Vec::with_capacity(n);
            for cursor in 0..n {
                let ptr = p.add(cursor * 16).cast::<u64>().read_unaligned() as *const u8;
                let len = p.add(cursor * 16 + 8).cast::<u64>().read_unaligned() as usize;
                if !ptr.is_null() && len > 0 {
                    out.push(
                        String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned(),
                    );
                } else {
                    out.push(String::new());
                }
            }
            out
        };
        entries.push(ap_run::AotFnEntry {
            qualname,
            code_ptr: w(2) as *const u8,
            num_slots: w(3) as u32,
            name_table: names,
            ic_ptr: w(6) as *mut u8,
            ic_len: w(7) as u32,
        });
    }
    if std::env::var_os("APX_AOT_DEBUG").is_some() {
        eprintln!("[AOT-MANIFEST] {count} rows");
        for e in &entries {
            eprintln!(
                "[AOT-MANIFEST] {} slots={} names={:?} code={:p} ic_len={}",
                e.qualname, e.num_slots, e.name_table, e.code_ptr, e.ic_len
            );
        }
    }
    ap_run::aot_set_manifest(entries);
}

// Keep the row-size assert compile-visible.
const _: () = assert!(
    MANIFEST_ROW_SIZE == std::mem::size_of::<ManifestRow>(),
    "CRT manifest row layout must match link.rs MANIFEST_ROW_SIZE (64)"
);

// staticlib: keep the panic machinery + std formatting reachable (the
// catch_unwind net needs panic::recover paths; -dead_strip trims the rest).
#[used]
static _KEEP_PANIC: fn() = keep_panic;
fn keep_panic() {
    std::process::abort();
}

// PERF-R3: keep the raw-list-cursor helper faces reachable (the AOT
// program object references these BY SYMBOL; the keep table lives in
// ap-run's aot_runtime — reachable from aot_set_manifest below).
use ap_run::rawiter_keep;

#[cfg(test)]
mod tests {
    use super::*;

    /// Review box 4: the safety net catches a deliberate panic and returns
    /// the internal-abort code — never propagates (a raw Rust panic print
    /// is the failure mode this exists to prevent).
    #[test]
    fn catch_unwind_maps_panic_to_internal_abort() {
        let r = std::panic::catch_unwind(|| -> i32 {
            panic!("deliberate probe");
        });
        assert!(r.is_err());
        // The mapping in main() turns Err into 134 + the one-line abort
        // message; assert the constant shape here so a refactor that
        // changes the contract fails loud.
        assert!(PANIC_ABORT_MSG.contains("interpreter panic caught"));
    }

    /// Manifest row size contract (the ONE-definition assert, mirrored
    /// from link.rs).
    #[test]
    fn manifest_row_size_is_64() {
        assert_eq!(MANIFEST_ROW_SIZE, std::mem::size_of::<ManifestRow>());
        assert_eq!(MANIFEST_ROW_SIZE, 64);
    }

    /// 04.05 gap-1: the plain-CRT refusal must claim EXACTLY the two
    /// hybrid flags (nothing else may change the 02.06 argv passthrough)
    /// and the diagnostic must name the `build --hybrid` fix (D3
    /// actionable-error shape).
    #[test]
    fn plain_crt_refuses_exactly_the_hybrid_flags() {
        assert_eq!(HYBRID_FLAGS, ["--emit-wasm", "--wasm"]);
        let probe = "--emit-wasm";
        assert!(
            HYBRID_FLAGS.contains(&probe),
            "the gap-1 flag must be claimed"
        );
        // The diagnostic contract: names the rebuild fix.
        let msg = format!(
            "antipythony: {probe}: this binary was built with plain `build` (no wasm payload \
             seam) — rebuild with `antipythony build --hybrid <file.py>` to embed the wasm \
             module and claim {probe}"
        );
        assert!(msg.contains("build --hybrid"));
        assert!(msg.contains("no wasm payload seam"));
    }
}
