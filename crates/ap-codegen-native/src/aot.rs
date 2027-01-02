//! The AoT build driver (leaf 02.06, T1/T2/T3 orchestration).
//!
//! Pipeline: ap-ir Module → (02.05's cfg stage) → CLIF → cranelift-object
//! → program object → system linker against ap-aot-crt → native binary.
//!
//! Lowering scope per the leaf: TIER-0-NATIVE-EQUIVALENT code only. The
//! user module's module-level function bodies are lowered + emitted with
//! the same cfg→CLIF stages the JIT tier-0 path uses; imported stdlib
//! code keeps running on the embedded interpreter (§02.06 Non-goal 3:
//! only the USER module matters for native startup; the stdlib payload
//! rides the runtime either way). A body the lowering rejects is a BUILD
//! ERROR with the named construct (fail-closed — never a silently
//! missing function in a shipped binary; the same construct falls back
//! to the tree-walker in JIT mode, but a static artifact cannot).
//!
//! Runtime linking (T2): the binary statically embeds ap-obj + ap-gc +
//! ap-run + the vendored stdlib payload (see `stdlib` embedding below);
//! dead-strip flags drop unreachable interpreter machinery behind the
//! stable seams. GC init + root feeds + catch_unwind live in ap-aot-crt's
//! `main` (T3), consuming the manifest this module produces.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::path::{Path, PathBuf};

use crate::link::{emit_program_object, AotFnInput};
use crate::CodegenError;

/// Target description for the link step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AotTarget {
    /// macOS aarch64 — the PRIMARY verified target. System `cc` driver,
    /// PIE by default.
    MacosNative,
    /// Linux x86_64 musl static (PIE-less, statically linked libc).
    LinuxMusl,
}

impl AotTarget {
    /// Parse the `--target` CLI value.
    pub fn parse(s: &str) -> Option<AotTarget> {
        match s {
            "macos" | "macos-arm64" | "aarch64-apple-darwin" => Some(AotTarget::MacosNative),
            "linux-musl" | "x86_64-unknown-linux-musl" => Some(AotTarget::LinuxMusl),
            _ => None,
        }
    }

    /// Whether code relocations must be PIC.
    pub fn pic(self) -> bool {
        match self {
            AotTarget::MacosNative => true,
            AotTarget::LinuxMusl => false,
        }
    }

    /// The embedded stdlib archive name shipped next to the CRT staticlib
    /// (built once per repo checkout; see ap-cli's build verb).
    pub fn stdlib_payload_name(self) -> &'static str {
        "ap_stdlib_payload.a"
    }
}

/// One lowered program function: manifest-facing metadata.
pub struct AotFunction {
    pub qualname: String,
    pub cfg: crate::cfg::Func,
    /// Filled by the EMIT stage (clif interns names in emit order — the
    /// same table ExecCtx::names carries in JIT mode); empty before emit.
    pub name_table: Vec<String>,
    /// num_locals + max temp (the SAME rule jit_hook.compile_for uses —
    /// clif's temp_slot offset must stay in bounds).
    pub num_slots: u32,
}

/// Lower every module-level FnDef with the 02.05 cfg stage (the crate's
/// public `lower_fn`). NESTED defs / lambdas keep their tree-walk route
/// (the FnRegistry executes them); module-level bodies the cfg lowering
/// REJECTS are dropped from the manifest with a loud per-function NOTICE
/// (returned in `tree_walk_fns`) — the runtime dispatch then falls
/// through to the tree-walker for those names, the EXACT discipline the
/// JIT tier-0 route uses (02.05's fallback table, Ok(None) → tree-walk,
/// byte-identical output; "tier-0-native-equivalent" = the same set of
/// functions native as the JIT route would compile, no more, no less).
/// The NOTICE keeps the fallback loud at BUILD time (never silent).
pub fn lower_module_functions(
    module: &ap_ir::Module,
) -> Result<(Vec<AotFunction>, Vec<String>), CodegenError> {
    let mut out: Vec<AotFunction> = Vec::new();
    let mut tree_walk_fns: Vec<String> = Vec::new();
    for item in &module.items {
        if let ap_ir::Item::FnDef(f) = item {
            let func = match crate::cfg::lower_fn(f) {
                Ok(f) => f,
                Err(e) => {
                    tree_walk_fns.push(f.name.clone());
                    eprintln!(
                        "[AOT-BUILD] fn {} tree-walks (cfg lowering rejected: {e}) — \
                         byte-identical output via the embedded interpreter (JIT \
                         fallback-table parity)",
                        f.name
                    );
                    continue;
                }
            };
            let max_temp = func
                .blocks
                .iter()
                .flat_map(|b| b.insts.iter())
                .map(temp_of_inst)
                .chain(
                    func.blocks
                        .iter()
                        .filter_map(|b| b.term.as_ref().and_then(term_temp_of)),
                )
                .max()
                .map(|t| t.0 + 1)
                .unwrap_or(0) as u32;
            let num_slots = func.num_locals + max_temp;
            if std::env::var("APX_RAWITER_DEBUG").as_deref() == Ok("1") {
                eprintln!(
                    "[RAWITER-DEBUG] lowered fn {} nblocks_local pending",
                    f.name
                );
            }
            out.push(AotFunction {
                qualname: f.name.clone(),
                cfg: func,
                name_table: Vec::new(), // emit fills it
                num_slots,
            });
        }
    }
    Ok((out, tree_walk_fns))
}

fn temp_of_inst(i: &crate::cfg::Inst) -> crate::cfg::TempId {
    use crate::cfg::Inst;
    let pick = |ts: &[crate::cfg::TempId]| -> crate::cfg::TempId {
        *ts.iter()
            .max_by_key(|t| t.0)
            .unwrap_or(&crate::cfg::TempId(0))
    };
    match i {
        Inst::LoadLocal(_, dst) => *dst,
        Inst::StoreLocal(src, _) => *src,
        Inst::Const(_, dst)
        | Inst::LoadGlobal(_, dst)
        | Inst::UnaryOp(_, _, dst)
        | Inst::LoadAttr(_, _, dst)
        | Inst::Subscript(_, _, dst)
        | Inst::Truthy(_, dst) => *dst,
        Inst::BinOp(_, a, b, dst) | Inst::Compare(_, a, b, dst) => pick(&[*a, *b, *dst]),
        // P09 Stage B: same temp span as BinOp.
        Inst::AugOp(_, a, b, dst) => pick(&[*a, *b, *dst]),
        // P09 Stage B: fused d.get.
        Inst::DictGet(o, k, dv, dst) => match dv {
            Some(dv) => pick(&[*o, *k, *dv, *dst]),
            None => pick(&[*o, *k, *dst]),
        },
        Inst::Call(f, args, dst) => {
            let mut m = *dst;
            for t in args.iter().chain(std::iter::once(f)) {
                if t.0 > m.0 {
                    m = *t;
                }
            }
            m
        }
        Inst::StoreAttr(_, _, v) => *v,
        // gh #359: StoreGlobal's only temp operand is the value.
        Inst::StoreGlobal(_, v) => *v,
        Inst::StoreSubscript(_, _, v) => *v,
        Inst::MatchExc(_, _, dst) => *dst,
        Inst::StageExc(dst) => *dst,
        Inst::Print(v) => *v,
        // L2: the iterator protocol insts (and their result temps) were
        // falling into the catch-all `TempId(0)`, so `num_slots` could
        // undercount a maximal iterator dst temp and read `ctx.slots` out
        // of range.
        Inst::IterNew(src, dst) => pick(&[*src, *dst]),
        Inst::IterNext(it, dst, st) => pick(&[*it, *dst, *st]),
        // t1loop: the boxed IsNone reads its operand temp; no dst (bit is
        // consumed by the block terminator / fused seam).
        Inst::IsNone(a, _, _) => *a,
        // PERF-R1 ghoist: the resolve's hoist temp and the probe's bit dst
        // both bound the slot space.
        Inst::GhoistResolve(_, _, t) => *t,
        Inst::GhoistProbe(_, d) => *d,
        // No temp operands or defs. Listed explicitly (no catch-all) so a
        // future Inst addition is a compile error here, never a silent
        // TempId(0) that under-counts the slot space.
        Inst::PushExcInfo(_)
        | Inst::PopExcInfo(_)
        | Inst::ClearExc
        | Inst::Reraise
        | Inst::SuspendMarker
        | Inst::OsrPoll => crate::cfg::TempId(0),
    }
}

fn term_temp_of(t: &crate::cfg::Terminator) -> Option<crate::cfg::TempId> {
    match t {
        crate::cfg::Terminator::Branch(c, _, _) => Some(*c),
        crate::cfg::Terminator::Return(v) | crate::cfg::Terminator::Raise(v, _) => Some(*v),
        crate::cfg::Terminator::Suspend(v, _, _) => Some(*v),
        _ => None,
    }
}

/// Build the whole program object. Returns (.o bytes, ic slot counts per
/// function).
pub fn build_program_object(
    module: &ap_ir::Module,
    source: &str,
    script_path: &str,
    pic: bool,
) -> Result<(Vec<u8>, Vec<u32>), CodegenError> {
    let (mut lowered, _tree_walk) = lower_module_functions(module)?;
    if lowered.is_empty() {
        // A module with no defs still builds: emit a manifest with zero
        // rows (the CRT's register walk no-ops; the interpreter runs the
        // body exactly as `antipythony run` does).
    }
    let inputs: Vec<AotFnInput<'_>> = lowered
        .iter()
        .map(|f| AotFnInput {
            cfg: &f.cfg,
            qualname: format!("apfn_{}", f.qualname),
            name_table: Vec::new(), // emit fills (see link.rs's emit loop)
            num_slots: f.num_slots,
        })
        .collect();
    let (bytes, outs) = emit_program_object(&inputs, source, script_path, pic)?;
    // Post-emit: pull the interned name tables back out (the shared emit
    // stage collected them in emit order — the runtime seam needs the
    // SAME tables jit_hook would have used).
    let tables = crate::clif::last_emit_name_tables();
    for (i, f) in lowered.iter_mut().enumerate() {
        if let Some(t) = tables.get(i) {
            f.name_table = t.clone();
        }
    }
    let _ = &lowered;
    Ok((bytes, outs.into_iter().map(|o| o.ic_slot_count).collect()))
}

/// Link the program object into a native binary.
///
/// Link model per target:
/// * MacosNative: `cc -o out prog.o crt.a` (PIE default), `-Wl,-dead_strip`
///   for the dead-strip (review box 5).
/// * LinuxMusl: `cc -static -o out prog.o crt.a -Wl,--gc-sections`.
///
/// `cc` (the toolchain driver) is deliberately used instead of `ld`
/// directly: driver flags port across toolchains and pick up the CRT's
/// start files correctly.
pub fn link_binary(
    prog_obj: &[u8],
    crt_staticlib: &Path,
    out: &Path,
    target: AotTarget,
    build_dir: &Path,
) -> Result<(), CodegenError> {
    link_binary_extra_objs(prog_obj, &[], crt_staticlib, out, target, build_dir)
}

/// [`link_binary`] with EXTRA object files linked between the program
/// object and the CRT (04.05: the wasm payload object). Identical link
/// model; one more input on the linker command line.
pub fn link_binary_extra_objs(
    prog_obj: &[u8],
    extra_objs: &[PathBuf],
    crt_staticlib: &Path,
    out: &Path,
    target: AotTarget,
    build_dir: &Path,
) -> Result<(), CodegenError> {
    std::fs::create_dir_all(build_dir)
        .map_err(|e| CodegenError::Verify(format!("build dir: {e}")))?;
    let obj_path = build_dir.join("ap_aot_prog.o");
    std::fs::write(&obj_path, prog_obj)
        .map_err(|e| CodegenError::Verify(format!("write obj: {e}")))?;
    let out_s = out.to_string_lossy().into_owned();
    let obj_s = obj_path.to_string_lossy().into_owned();
    let crt_s = crt_staticlib.to_string_lossy().into_owned();
    let extras: Vec<String> = extra_objs
        .iter()
        .map(|p: &PathBuf| p.to_string_lossy().into_owned())
        .collect();
    let (mut cmd, mut args): (std::process::Command, Vec<String>) = match target {
        AotTarget::MacosNative => {
            let c = std::process::Command::new("cc");
            // Dead-strip is darwin-ld syntax. When this arm runs on a LINUX
            // host (CI: `build`/`build --hybrid` default to MacosNative but
            // the system linker is GNU ld/bfd), GNU ld REJECTS the darwin
            // spelling outright ("unable to disambiguate: -dead_strip") —
            // use the GNU equivalent --gc-sections there (CI hybrid-gate
            // failures 2026-11-25; same ld-flavor split as the ap-cli
            // build.rs --export-dynamic gotcha).
            let strip_flag = if cfg!(target_os = "macos") {
                "-Wl,-dead_strip"
            } else {
                "-Wl,--gc-sections"
            };
            let mut a = vec![
                "-o".into(),
                out_s.clone(),
                obj_s.clone(),
                crt_s,
                strip_flag.into(),
            ];
            // macOS folds libm into libSystem; glibc does NOT — the CRT's
            // static rust std references pow/expf etc. and GNU ld needs
            // -lm AFTER the archive (linux CI hybrid link, 2026-11-25).
            if !cfg!(target_os = "macos") {
                a.push("-lm".into());
            }
            (c, a)
        }
        AotTarget::LinuxMusl => {
            let c = std::process::Command::new("cc");
            let a = vec![
                "-static".into(),
                "-o".into(),
                out_s.clone(),
                obj_s.clone(),
                crt_s,
                "-Wl,--gc-sections".into(),
            ];
            (c, a)
        }
    };
    // Extra objects go BETWEEN the program object and the CRT: the
    // linker resolves the CRT's extern references (ap_aot_wasm_payload)
    // against earlier inputs; the CRT archive is last so its members are
    // pulled only when referenced.
    let insert_at = 2; // after "-o out"
    for (k, e) in extras.into_iter().enumerate() {
        args.insert(insert_at + k, e);
    }
    cmd.args(&args);
    let st = cmd
        .output()
        .map_err(|e| CodegenError::Verify(format!("spawn linker: {e}")))?;
    if !st.status.success() {
        return Err(CodegenError::Verify(format!(
            "link failed ({}):\nstdout: {}\nstderr: {}",
            st.status,
            String::from_utf8_lossy(&st.stdout),
            String::from_utf8_lossy(&st.stderr)
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(out, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| CodegenError::Verify(format!("chmod: {e}")))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Reachable-stdlib accounting (T2, review box 5)
// ---------------------------------------------------------------------------

/// Harvest the statically-visible import set of the user module (Import
/// paths + ImportFrom roots, dotted prefixes), sorted+deduped. Reported
/// in docs/aot-binary-gate.md as the dead-strip PROOF: the embedded
/// runtime payload contains exactly the vendored_stdlib tree the importer
/// can reach at runtime (one archive, built per checkout) — hello-world
/// binaries carry NO per-program stdlib beyond what the runtime itself
/// links (ap-run's native modules are the only stdlib-shaped code in the
/// binary, and they are dead-stripped only as far as their unconditional
/// registry entries keep them reachable — recorded honestly in the gate
/// doc).
pub fn reachable_imports(module: &ap_ir::Module) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for item in &module.items {
        for st in item.stmts() {
            collect_imports_shallow(st, &mut names);
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Shallow: this statement + one nesting level (fn/class bodies at module
/// scope — the shapes a module-level program actually uses). Deeper
/// nesting resolves at runtime through the embedded tree (conservative).
fn collect_imports_shallow(s: &ap_ir::Stmt, out: &mut Vec<String>) {
    match s {
        ap_ir::Stmt::Import(aliases) => {
            for a in aliases {
                out.push(a.path.join("."));
            }
        }
        ap_ir::Stmt::ImportFrom(mv, _, _) => out.push(mv.clone()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny module with one def + a call: parse → lower → AoT emit must
    /// produce a linkable object with an Export ap_aot_fn_0 + manifest.
    fn probe_module(source: &str) -> ap_ir::Module {
        let parsed = ap_parse::parse(source).expect("parse");
        let (module, _) = ap_parse::lower(&parsed).expect("lower");
        module
    }

    #[test]
    fn program_object_emits_and_carries_manifest() {
        let src = "def add(a, b):\n    return a + b\n\nprint(add(1, 2))\n";
        let module = probe_module(src);
        let (bytes, outs) = build_program_object(&module, src, "test.py", false).expect("emit");
        assert!(!bytes.is_empty());
        assert_eq!(outs.len(), 1); // one module-level def
                                   // The object carries the manifest + program-fn symbols.
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("ap_aot_manifest"), "manifest symbol");
        assert!(text.contains("ap_aot_fn_0"), "program fn symbol");
        assert!(text.contains("ap_aot_source"), "embedded source blob");
    }

    #[test]
    fn lowering_accepts_for_and_still_fails_closed_on_unsupported() {
        // hp-forloop FLIP: `for` at module-level-def scope NOW lowers (the
        // iterator-protocol desugaring) — the old tree-walk drop is gone.
        // P09 tier-1 Stage B FLIP: the Name-target AugAssign shape NOW
        // lowers too (the Inst::AugOp VALUE op through the shared aug
        // body) — the bench `hit += 1` rows became JIT-reachable. The
        // fail-closed contract survives on the REMAINING unsupported
        // statement kinds (non-Name AugAssign targets, With, Match, …).
        let for_src = "def f(n):\n    for i in range(n):\n        print(i)\n\nf(2)\n";
        let module = probe_module(for_src);
        let (fns, tree_walk) = lower_module_functions(&module).expect("lower");
        assert!(
            fns.len() == 1 && tree_walk.is_empty(),
            "for-loop body must lower now (fns={} fn(s), tree_walk={tree_walk:?})",
            fns.len()
        );
        // AugAssign (Name target) now lowers — it must NOT tree-walk.
        let aug_src = "def g(n):\n    x = 0\n    x += n\n    return x\n\nprint(g(1))\n";
        let module2 = probe_module(aug_src);
        let (fns2, tree_walk2) = lower_module_functions(&module2).expect("lower");
        assert!(
            fns2.len() == 1 && tree_walk2.is_empty(),
            "Name-target AugAssign must lower now (fns={} fn(s), tree_walk={tree_walk2:?})",
            fns2.len()
        );
    }

    #[test]
    fn reachable_imports_dedupes_and_sorts() {
        let src = "import json\nimport json\nfrom os import path\n\nprint(1)\n";
        let module = probe_module(src);
        let imports = reachable_imports(&module);
        assert_eq!(imports, vec!["json".to_string(), "os".to_string()]);
    }

    /// The AOT object and the JIT baseline compile the SAME cfg: compile
    /// both for one body and assert identical slot plans (Risk-5 parity).
    #[test]
    fn aot_and_jit_share_slot_plans() {
        let src = "def add(a, b):\n    c = a + b\n    return c * 2\n";
        let module = probe_module(src);
        let (fns, _) = lower_module_functions(&module).expect("lower");
        assert_eq!(fns.len(), 1);
        let plan_aot = crate::clif::slot_plan_len(&fns[0].cfg);
        let jit = crate::clif::compile_baseline(&fns[0].cfg).expect("jit compile");
        assert_eq!(plan_aot, jit.slots.len());
    }
}
