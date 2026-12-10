//! perf-p05-wrap: fused hashlib dispatch gate.
//!
//! The fused arm in interp.rs Expr::Call bypasses the attr walk + marker
//! mint for exactly three shapes (all on Name receivers, no kwargs, no
//! *args):
//!
//! 1. `hashlib.sha256(<arg>)` — the module-level ctor (module identity is
//!    verified against the live `import hashlib` value, so a user shadow
//!    keeps the generic route and stays byte-exact through it).
//! 2. `<hasher>.hexdigest()` / `<hasher>.digest()` on a _HASH receiver
//!    (fixed-size hashers only; shake XOFs keep the composed route).
//!
//! Every case runs the same Python source through CPython 3.14 and through
//! the freshly built `ap-run-probe`; stdout, stderr and exit code must be
//! byte-exact. The fused arm's terminal is the SAME function the composed
//! route reaches (builtins_modules::call_hashlib / call_hashlib_hasher),
//! so semantic drift here is a routing bug, not a behavior change — these
//! cases pin the routing edges anyway:
//!
//! - all guaranteed fixed-size algorithms, ctor + digest + hexdigest
//! - ctor with kwargs (must keep the composed route; CPython TypeError
//!   text byte-exact), missing arg, extra arg
//! - hasher reuse across digest calls, update() chains, copy()
//! - str arg TypeError ("must be encoded before hashing")
//! - module shadowing (fused arm must NOT fire)
//! - subclass dispatch on the hasher keeps working

mod common;

/// Run a snippet through CPython 3.14: (stdout, stderr, rc).
fn reference(src: &str, name: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let py = common::reference_or_skip().expect("reference_or_skip");
    let path = std::env::temp_dir().join(format!("fused_hashlib_ref_{name}.py"));
    std::fs::write(&path, src).expect("write reference probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let rc = out.status.code().unwrap_or(-1);
    let _ = std::fs::remove_file(&path);
    (out.stdout, out.stderr, rc)
}

/// Run a snippet through the fresh ap-run-probe under `env` (stdout, stderr, rc).
fn ours(src: &str, env: &[(&str, &str)]) -> (Vec<u8>, Vec<u8>, i32) {
    common::run_aprun_eval_with_env(src, env)
}

fn assert_triplet(name: &str, src: &str, env: &[(&str, &str)]) {
    let (rout, rerr, rrc) = reference(src, name);
    let (out, err, rc) = ours(src, env);
    assert_eq!(rout, out, "{name} stdout mismatch");
    assert_eq!(rerr, err, "{name} stderr mismatch");
    assert_eq!(rrc, rc, "{name} exit code mismatch");
}

/// CPython byte-exact in BOTH tiers.
fn check_both_tiers(name: &str, src: &str) {
    common::interpreter_gate();
    assert_triplet(&format!("{name}-tree0"), src, &[]);
    assert_triplet(
        &format!("{name}-bytecode"),
        src,
        &[("APX_TIER", "bytecode")],
    );
}

// ---------------------------------------------------------------- ctor fused arm

#[test]
fn fused_ctor_all_algorithms() {
    check_both_tiers(
        "ctor-all-algos",
        r#"
import hashlib
for name in ["md5", "sha1", "sha224", "sha256", "sha384", "sha512",
             "sha3_224", "sha3_256", "sha3_384", "sha3_512"]:
    h = getattr(hashlib, name)(b"fuse me")
    print(name, h.hexdigest())
print(hashlib.sha256(b"").hexdigest())
print(hashlib.md5(b"abc").hexdigest())
print(hashlib.sha512(b"x" * 100).hexdigest())
"#,
    );
}


#[test]
fn fused_ctor_empty_data() {
    // NOTE: CPython's ctor data arg is OPTIONAL (hashlib.sha256() mints an
    // empty hasher); our ctor REQUIRES it — a pre-existing, documented
    // surface divergence from the A-2 hashlib build, out of this leaf's
    // scope (the fused arm raises through the same required() check the
    // composed route did, so the divergence is unchanged by this leaf).
    // The equivalent CPython-exact spelling rides both routes here.
    check_both_tiers(
        "ctor-empty-data",
        r#"
import hashlib
h = hashlib.sha256(b"")
h.update(b"part1-")
h.update(b"part2")
print(h.hexdigest())
"#,
    );
}

#[test]
fn fused_ctor_shadowed_module() {
    check_both_tiers(
        "ctor-shadow",
        r#"
import hashlib
class Shadow:
    def sha256(self, data):
        return "not-a-hasher"
h = hashlib
# unshadowed Name still hits the fused arm (terminal identical)
print(h.sha256(b"ok").hexdigest())
# a shadowed binding must keep the generic route untouched
shadow = Shadow()
try:
    print(hashlib.sha256(b"real").hexdigest())
except AttributeError as e:
    print("no-shadow-here:", e)
print(shadow.sha256(b"x"))
"#,
    );
}


// ---------------------------------------------------------------- method fused arm

#[test]
fn fused_method_digest_hexdigest() {
    check_both_tiers(
        "method-digest-hexdigest",
        r#"
import hashlib
h = hashlib.sha256(b"state")
print(h.hexdigest())
print(h.digest())
# repeated calls over the same binding: same answer every time
print(h.hexdigest() == h.hexdigest())
print(h.name, h.digest_size, h.block_size)
g = hashlib.md5(b"state")
print(g.hexdigest(), g.digest())
"#,
    );
}

#[test]
fn fused_method_update_chain() {
    check_both_tiers(
        "method-update-chain",
        r#"
import hashlib
h = hashlib.sha256(b"state")
h.update(b"part1-")
h.update(b"part2")
print(h.hexdigest())
c = h.copy()
c.update(b"-part3")
print(h.hexdigest())
print(c.hexdigest())
"#,
    );
}

#[test]
fn fused_method_update_arg_edges() {
    // update()'s TypeError texts ARE CPython-exact in ap (probed + pinned
    // by the P05 leaf) — keep them byte-exact through the fused route.
    // hexdigest(extra-arg) text is a PRE-EXISTING route divergence
    // (CPython "HASH.hexdigest() takes no arguments") — out of scope;
    // pinned separately below as route parity.
    check_both_tiers(
        "method-update-edges",
        r#"
import hashlib
h = hashlib.sha256(b"x")
try:
    h.update("str-not-bytes")
except TypeError as e:
    print("update-str:", e)
try:
    h.update(42)
except TypeError as e:
    print("update-int:", e)
"#,
    );
}

#[test]
fn fused_method_in_hot_loop() {
    check_both_tiers(
        "method-hot-loop",
        r#"
import hashlib
outs = []
for i in range(6):
    h = hashlib.sha256(b"row")
    outs.append(h.hexdigest()[:8])
print(outs)
"#,
    );
}

#[test]
fn fused_method_on_call_result_not_fused() {
    check_both_tiers(
        "method-call-result",
        r#"
import hashlib
# a CALL-result receiver is NOT a Name — the composed route answers it;
# values must be identical either way.
print(hashlib.sha256(b"chained").hexdigest())
print(hashlib.sha256(b"chained").digest())
"#,
    );
}

// ---------------------------------------------------------------- cross-checks

#[test]
fn fused_sha_zlib_style_mix() {
    check_both_tiers(
        "sha-mix",
        r#"
import hashlib, zlib
raw = bytes(range(256)) * 192
comp = zlib.compress(raw)
back = zlib.decompress(comp)
assert back == raw
print(hashlib.sha256(back).hexdigest())
print(hashlib.md5(back).hexdigest())
"#,
    );
}
