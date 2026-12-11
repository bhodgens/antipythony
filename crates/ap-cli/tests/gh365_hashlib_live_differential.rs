//! gh #365 F2 (W5): the hashlib live-core object model — differential vs
//! CPython 3.14 (byte-exact stdout + exit code through the shared reference
//! seam), pinning the semantics the compress-at-ctor/update rework must keep:
//! - digest()/hexdigest() types, lengths, and lowercase hex
//! - update() ACCUMULATION: byte-by-byte vs bulk feeds produce identical
//!   digests (the streaming property the old recompute-from-<data> route got
//!   right only by construction; the live core must not regress it)
//! - update-after-digest continues the stream (CPython HASH is reusable)
//! - copy(): independent state, divergent updates after the copy
//! - the public attribute surface (dir() minus dunders)
//! - sha3/sha512/blake2 (unkeyed) ride the same live shape

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return, // SKIP printed by the seam, or panic under
                        // AP_REQUIRE_REFERENCE=1
    };
    let expected = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh365_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out,
        actual_out,
        "stdout mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn gh365_digest_hexdigest_surface() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
for name, dsize in (("md5", 16), ("sha1", 20), ("sha256", 32),
                    ("sha512", 64), ("sha3_256", 32)):
    h = getattr(hashlib, name)(b"payload-" + str(dsize).encode())
    d = h.digest()
    hx = h.hexdigest()
    print(type(d).__name__, len(d) == dsize)
    print(type(hx).__name__, len(hx) == 2 * dsize, hx == hx.lower(),
          bytes.fromhex(hx) == d)
    print(h.hexdigest() == hx, h.digest() == d)
"#,
    );
}

#[test]
fn gh365_update_accumulation_semantics() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
blob = bytes(range(256)) * 40  # crosses many 64B blocks
# byte-by-byte feed vs bulk feed vs mid-chunk boundaries: ALL identical
# (the streaming contract the live core must hold).
h1 = hashlib.sha256()
for i in range(len(blob)):
    h1.update(blob[i:i+1])
h2 = hashlib.sha256(blob)
h3 = hashlib.sha256()
h3.update(blob[:1])
h3.update(blob[1:63])
h3.update(blob[63:64])
h3.update(blob[64:200])
h3.update(blob[200:])
h4 = hashlib.sha256(blob[:64])
h4.update(b"")
h4.update(blob[64:])
target = hashlib.sha256(blob).hexdigest()
print(h1.hexdigest() == target, h2.hexdigest() == target)
print(h3.hexdigest() == target, h4.hexdigest() == target)
# update AFTER digest/hexdigest continues the stream (CPython HASH reusable)
h5 = hashlib.sha256(b"a")
before = h5.hexdigest()
h5.digest(); h5.hexdigest()
h5.update(b"b")
print(h5.hexdigest() == hashlib.sha256(b"ab").hexdigest())
print(before == hashlib.sha256(b"a").hexdigest())
# md5 too (different block padding edge)
h6 = hashlib.md5()
for i in range(200):
    h6.update(bytes([i]))
print(h6.hexdigest() == hashlib.md5(bytes(range(200))).hexdigest())
"#,
    );
}

#[test]
fn gh365_copy_state_divergence() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
# copy(): NEW object, SAME state; divergent updates after.
h = hashlib.sha256(b"seed")
c = h.copy()
h.update(b"-more")
c.update(b"-other")
print(h.hexdigest() == hashlib.sha256(b"seed-more").hexdigest())
print(c.hexdigest() == hashlib.sha256(b"seed-other").hexdigest())
print(type(c) is type(h), c.name, c.digest_size, c.block_size)
# copy after digest, copy of a copy, md5/sha3 variants
m = hashlib.md5(b"x"); m.digest(); m2 = m.copy(); m2.update(b"y")
print(m2.hexdigest() == hashlib.md5(b"xy").hexdigest(), m.hexdigest() == hashlib.md5(b"x").hexdigest())
s = hashlib.sha3_256(b"q").copy(); s.update(b"r")
print(s.hexdigest() == hashlib.sha3_256(b"qr").hexdigest())
k = hashlib.sha256(); k.update(b"1"); k2 = k.copy(); k2.update(b"2"); k.update(b"3")
print(k.hexdigest(), k2.hexdigest())
"#,
    );
}

#[test]
fn gh365_attr_surface_dir() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
# CPython _hashlib.HASH public face (dir minus dunders) on every live alg.
for name in ("md5", "sha1", "sha224", "sha256", "sha384", "sha512",
             "sha3_256", "blake2b", "blake2s"):
    h = getattr(hashlib, name)(b"x")
    print(name, sorted(x for x in dir(h) if not x.startswith("__")))
# metadata attrs read live values
h = hashlib.sha256(b"")
print(h.name, h.digest_size, h.block_size)
print(hashlib.md5(b"").digest_size, hashlib.sha3_384(b"").block_size)
"#,
    );
}

#[test]
fn gh365_live_family_digests() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
# every algorithm family that now rides the live core: one-shot == ctor +
# empty update == incremental feed, across block-boundary lengths.
for name in ("md5", "sha1", "sha224", "sha256", "sha384", "sha512",
             "sha3_224", "sha3_256", "sha3_384", "sha3_512"):
    fn = getattr(hashlib, name)
    ok = True
    for n in (0, 1, 55, 56, 63, 64, 65, 119, 120, 128, 192, 300, 49152):
        data = bytes(i % 251 for i in range(n))
        a = fn(data).hexdigest()
        b0 = fn().update(data) or fn(data).hexdigest()
        h = fn()
        h.update(data)
        c = h.hexdigest()
        hh = fn(data[: max(0, n // 2)])
        hh.update(data[n // 2 :])
        ok = ok and a == c == hh.hexdigest()
    print(name, ok)
# blake2 unkeyed with custom digest_size streams too
b = hashlib.blake2b(b"ab", digest_size=20); b.update(b"c")
print(b.hexdigest() == hashlib.blake2b(b"abc", digest_size=20).hexdigest())
s = hashlib.blake2s(); s.update(b"hello")
print(s.hexdigest() == hashlib.blake2s(b"hello").hexdigest())
"#,
    );
}
