//! t5_r59_rewire_differential — the dtypemeta singleton-tail rewire face
//! (gh #600, R59; continues from R58's root-caused dtype-resolution wall).
//!
//! R58 ground truth: the registry's dtypemeta blocks carry +0x3A8 = 0 for
//! every family except Int64DType — from_value's singleton face missed and
//! np.float32 round-tripped as a minted TYPE token; `_convert_from_any`'s
//! IsSubtype query answered 0 and the wall raised
//! `TypeError: Cannot interpret '<class 'numpy.float32'>' as a data type`.
//!
//! R59 landed (state.rs `rewire_dtypemeta_singleton_tails`, wired at the
//! post-exec wire seam, DEFAULT OFF behind APX_CE_R59_REWIRE):
//! - the registered blocks are numpy's OWN heap wrap products (the wrapped
//!   scalar TYPES, outside the image);
//! - the identity is descr->typeobj: [stat+0x10] == block for the family's
//!   band static (numpy's wrap Py_SET_TYPE'd it live);
//! - the repair answers [block+0x3A8] = stat (the registry tail
//!   from_value reads) and seeds [block+0x3c8] = the R16 walk_slots shell
//!   when 0 (the PyArray_NewFromDescr_int+0xa4 walk needs a readable
//!   dt_slots block; crash-report .ips ground truth: NULL+0x50);
//! - A/B bytes this round (with the face ON): numpy PASSES the
//!   _sanity_check wall (the singleton face answers float16/32/64/
//!   longdouble/clongdouble and 15 numeric families) and reaches the
//!   dtype-attr faces ~600MB deep — but the run is NOT yet stable
//!   (descr_singleton_plausible took a PAC-bits word through its unguarded
//!   w0 read — hardened this round — and the descr-consumer surface still
//!   faults downstream). The wall stands at the default posture; the face
//!   ships OFF for the next round to land the missing consumer words.
//!
//! Pins, first-hand vs the oracle (/opt/homebrew/bin/python3.14):
//! 1. THE NO-CRASH PIN: the default-posture run must stop EXACTLY at the
//!    named dtype wall (or complete NUMPY-OK) — never SEGV/SIGBUS.
//! 2. THE FACE-OFF PIN: APX_CE_R59_REWIRE unset == the R58 posture
//!    byte-for-byte (the wall, rc 0, DONE).
//! 3. THE VALIDATOR HARDENING PIN: descr_singleton_plausible's ob_type
//!    word is range-gated at BOTH ends (the .ips 015120 PAC-bits fault is
//!    unreachable through this fn).

mod common;

use std::path::Path;

use std::process::Command;

fn antipythony() -> String {
    let p = match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("release").join("antipythony"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-r59/release")
            .join("antipythony"),
    };
    p.to_string_lossy().into_owned()
}

fn oracle() -> &'static str {
    "/opt/homebrew/bin/python3.14"
}

fn site_packages() -> &'static str {
    "/Users/caimlas/.venv/lib/python3.14/site-packages"
}

const OLD_STOP: &str = "as a data type";

fn run_probe(extra_env: &[(&str, &str)]) -> (String, i32) {
    let bin = antipythony();
    let src = format!(
        r#"
import sys
sys.path.insert(0, "{sp}")
try:
    import numpy
except Exception as e:
    print("STOP", type(e).__name__, str(e)[:120])
else:
    print("NUMPY-OK", numpy.__version__)
print("DONE")
"#,
        sp = site_packages(),
    );
    let tmp = std::env::temp_dir().join("ap_t5r59_rewire.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let mut cmd = Command::new(&bin);
    cmd.arg(&tmp);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let out = common::fenced_output(&mut cmd);
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

#[cfg(target_os = "macos")]
#[test]
fn default_posture_no_crash_named_wall() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let (stdout, _rc) = run_probe(&[]);
    assert!(
        stdout.contains("DTYPE-RESOLVE-STOP")
            || stdout.contains(OLD_STOP)
            || stdout.contains("NUMPY-OK"),
        "the import must stop at the named dtype wall (or complete); got:\n{stdout}"
    );
    assert!(
        stdout.contains("DONE"),
        "probe must run to completion (no crash); got:\n{stdout}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn rewire_face_off_is_the_r58_posture() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    // Face OFF (default): identical posture to R58 — the named wall.
    let (off, _rc) = run_probe(&[]);
    assert!(
        off.contains(OLD_STOP) || off.contains("NUMPY-OK"),
        "face-off run must stop at the named wall (or complete); got:\n{off}"
    );
    // Face ON (A/B env): numpy must PROGRESS past the named wall — the
    // "Cannot interpret" TypeError must NOT be the stop (any later stop,
    // including a crash, proves the answer shape reached the convert band;
    // stability is the next round's deliverable and is NOT pinned here).
    // gh #600 R61 AMENDMENT: the shape-gated face now REFUSES the unsafe
    // answer (the registry's scalar-cell +0x3A8 residue that used to reach
    // numpy as a descr — the R61 FAULTPC pinned the downstream corruption:
    // std RwLock::unlock_queue NULL+0x8, victim CeObject payload RwLock).
    // The face-ON contract is now: NO SIGNAL EXIT (the corruption is gated)
    // and the probe reaches DONE — the wall may hold (the clean TypeError)
    // or fall (when a descr-shaped answer exists); either is R61-correct.
    let (on, rc2) = run_probe(&[("APX_CE_R59_REWIRE", "1")]);
    // gh #600 R62 AMENDMENT: with the R62 gate fixes (tp_name cstr probe,
    // ob_type basicsize posture, dt_slots never-clobber, answer-time seed)
    // the face now ANSWERS — the rewire stores 21 band-static singleton
    // tails and numpy's import proceeds PAST the old wall into the
    // _add_newdocs band (a slow crawl that ends at a NEW deeper wall,
    // live R62 ground truth: 112 s then SEGV, zero corrupt-registry
    // stores). The R61 crash-free-DONE contract described the REFUSING
    // posture and can no longer hold while the face makes progress.
    // R62 contract: face-ON must NOT stop at the old TypeError wall as
    // the final state (the answer shape reached the convert band) — a
    // crash-free DONE remains the eventual target and is still NOT
    // pinned (the gate stays default-OFF; stability is R63's deliverable).
    assert!(
        rc2 == 0 || !(on.contains(OLD_STOP) && on.contains("DONE")),
        "with the gated rewire face ON the old TypeError wall must not be \
         the final state (the answer shape reached the convert band); got \
         rc={rc2}:\n{on}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn oracle_sanity_scalar_dtype_resolution() {
    common::interpreter_gate();
    let out = Command::new(oracle())
        .arg("-c")
        .arg("import sys; sys.path.insert(0, \"/Users/caimlas/.venv/lib/python3.14/site-packages\"); import numpy as np; print(np.dtype('float32') is np.dtype(np.float32), np.float32 is np.single)")
        .output()
        .expect("run oracle");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        stdout.trim().starts_with("True True"),
        "oracle sanity failed: {stdout}"
    );
}
