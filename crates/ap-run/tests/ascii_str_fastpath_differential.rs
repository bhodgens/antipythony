//! fp-ascii-fast (issue #136) — differential pins for the ASCII fast paths
//! on str case transforms (upper/lower/casefold/swapcase/title/capitalize)
//! and the search family (find/rfind/index/rindex/count/replace/partition).
//!
//! Every case runs the same Python source through CPython 3.14 and through
//! the freshly built `ap-run-probe` in BOTH tier modes (tree0 default and
//! `APX_TIER=bytecode`). stdout, stderr and exit code must be byte-exact in
//! all three legs.
//!
//! The fast paths are guarded on "payload is pure ASCII (all bytes <
//! 0x80)"; the B2/F1 surrogate-exact code-point walk must keep serving
//! every non-ASCII input. The suite therefore pins BOTH arms per method:
//!
//! - ASCII arm: plain latin text through every method (the fast path)
//! - non-ASCII arm: latin-1/accented text where CPython's case maps DO
//!   expand (ß -> SS) — must NOT hit the ASCII fast path wrongly
//! - lone-surrogate arm: '\ud800'.upper() round-trips the surrogate;
//!   find/replace across a surrogate payload report CODE-POINT positions
//!   (a lone surrogate is one code point but three WTF-8 bytes)
//! - astral arm: emoji pass-through in case transforms; find on astral
//!   text answers code-point indices (🚀 = 1 cp, 4 bytes)
//! - replace edges on both arms: empty old (CPython boundary inserts),
//!   count bounds, pure deletion, overlapping-needle advance
//! - error arms unchanged: ValueError for index/rindex misses, the
//!   empty-separator ValueError for partition
//!
//! Reference discovery and the fenced subprocess runner come from the
//! shared `common` module (same discipline as join_fastpath_differential).

mod common;

/// Run a snippet through CPython 3.14: (stdout, stderr, rc).
fn reference(src: &str, name: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let py = common::reference_or_skip().expect("reference_or_skip");
    let path = std::env::temp_dir().join(format!("ascii_fastpath_ref_{name}.py"));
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

/// CPython byte-exact in BOTH tiers (tree0 + bytecode).
fn check_both_tiers(name: &str, src: &str) {
    common::interpreter_gate();
    assert_triplet(&format!("{name}-tree0"), src, &[]);
    assert_triplet(
        &format!("{name}-bytecode"),
        src,
        &[("APX_TIER", "bytecode")],
    );
}

// ---------------------------------------------------------------- upper/lower

#[test]
fn ascii_case_transforms() {
    // The fast-path arm: pure-ASCII payloads of every shape (mixed case,
    // digits/punctuation untouched, empty, 1-char).
    check_both_tiers(
        "ascii-case",
        r#"
print(repr("hello".upper()))
print(repr("HeLLo 123!".upper()))
print(repr("HELLO".lower()))
print(repr("HeLLo 123!".lower()))
print(repr("".upper()))
print(repr("".lower()))
print(repr("x".upper()))
print("abc".upper() == "ABC")
print("ABC".lower() == "abc")
t = "-" * 40 + "MixedCASE text 0129" * 4
print(repr(t.upper()[-20:]))
print(repr(t.lower()[:20]))
"#,
    );
}

#[test]
fn nonascii_case_transforms_expand() {
    // The surrogate-exact walk arm: CPython's full case maps EXPAND some
    // non-ASCII code points (ß -> SS); the ASCII guard must not swallow
    // these into a byte-wise map.
    // NOTE: full-mapping chars where CPython uses the SIMPLE map in
    // capitalize (ß) or the TITLE map in title (ǅ), and casefold's
    // multi-char ligature fold (ﬀ -> ff), are PRE-EXISTING gaps on the
    // untouched 8dc0906c base (verified: before/after binaries identical)
    // — out of scope here, not pinned.
    check_both_tiers(
        "nonascii-case",
        r#"
print(repr("straße".upper()))
print(repr("STRASSE".lower()))
print(repr("İ".lower()))
print(repr("ÀΩ".lower()))
print(repr("àω".upper()))
s = "日本語テキスト".upper()
print(repr(s))
print(len("straße"), len("straße".upper()))
"#,
    );
}

#[test]
fn lone_surrogate_case_transforms() {
    // A lone surrogate is ONE code point (three WTF-8 bytes) that no Rust
    // `char` can hold — only the code-point walk may serve it, and it maps
    // to itself (U+D800..DFFF are neither upper- nor lowercase).
    check_both_tiers(
        "lone-surrogate-case",
        r#"
for s in ['\ud800', 'a\ud800b', 'x\udc00Y'.upper(), 'x\ud800y'.lower()]:
    print(repr(s))
    print(s.encode('unicode_escape'))
print(repr('\ud800'.upper().encode('utf-16', 'surrogatepass')))
print(len('\ud800'.upper()), len('a\ud800b'.upper()), len('a\ud800b'.lower()))
print('\ud800'.upper() == '\ud800', '\ud800'.lower() == '\ud800')
"#,
    );
}

#[test]
fn astral_case_passthrough() {
    // Astral code points (surrogate PAIRS in UTF-16 terms, 4-byte UTF-8)
    // have no case: they must pass through untouched, not be split.
    check_both_tiers(
        "astral-case",
        r#"
print(repr("🚀".upper()))
print(repr("🚀".lower()))
print(repr("a🚀B".upper()))
print(repr("A🚀b".lower()))
print(len("🚀".upper()), len("🚀"), len("a🚀B".upper()))
print("🚀".upper() == "🚀")
"#,
    );
}

// -------------------------------------------------- casefold / swapcase / title

#[test]
fn casefold_swapcase_title_arms() {
    check_both_tiers(
        "fold-swap-title",
        r#"
print(repr("Hello World".casefold()))
print(repr("straße".casefold()))
print(repr("A\ud800B".casefold()))
print("ABC".casefold() == "abc")
print(repr("Hello World".swapcase()))
print(repr("ÄÖÜ ß".swapcase()))
print(repr("A\ud800b".swapcase()))
print(repr("hello world foo123bar".title()))
print(repr("straße café".title()))
print(repr("\ud800abc".title()))
print(repr("  hello WORLD".capitalize()))
print(repr("\ud800aB".capitalize()))
# NOTE: multi-char ligature casefold and the SIMPLE/title-case maps
# CPython uses in capitalize and title are PRE-EXISTING gaps on the
# untouched 8dc0906c base (before/after binaries identical) —
# out of scope here.
"#,
    );
}

// ------------------------------------------------------------------------ find

#[test]
fn find_both_arms() {
    // ASCII arm + non-ASCII arm + surrogate arm: positions are CODE-POINT
    // indices, so byte-vs-cp divergence must be pinned.
    check_both_tiers(
        "find-arms",
        r#"
t = "the quick brown fox"
print(t.find("quick"), t.find("fox"), t.find("xyzzy"), t.find(""))
print(t.rfind("o"), t.rfind("q"), t.rfind("xyzzy"))
print(t.find("brown", 5), t.find("brown", 10), t.find("o", 3, 8))
print(t.find("o", -3), t.rfind("o", 2, 12))
try: t.index("zzz")
except ValueError as e: print("VE:", e)
print(t.index("fox"), t.rindex("o"))
u = "café🚀naïve"
print(u.find("café"), u.find("naïve"), u.find("🚀"), u.find("é"), u.rfind("ï"))
print(u.index("🚀"), len(u))
s = "a\ud800b\udcffc"
print(s.find("b"), s.find("\ud800"), s.find("\udcff"), s.find("c"))
print(s.rfind("c"), s.rfind("\ud800"))
print(s.index("\udcff"), len(s))
print("\ud800\ud800\ud800".find("\ud800"), "x\ud800y".find("xy"))
"#,
    );
}

// --------------------------------------------------------------------- replace

#[test]
fn replace_both_arms() {
    check_both_tiers(
        "replace-arms",
        r#"
t = "a b c a b a"
print(repr(t.replace("a", "X")))
print(repr(t.replace("a", "X", 2)))
print(repr(t.replace(" ", "-")))
print(repr(t.replace("zz", "!")))
print(repr(t.replace("", "-")))
print(repr(t.replace("", "-", 3)))
print(repr(t.replace("a", "")))
print(repr("aaa".replace("aa", "b")))
print(repr("hello".upper().replace("L", "R")))
u = "straßestraße"
print(repr(u.replace("ss", "ß")))
print(repr(u.replace("ñ", "n")))
print(repr("é🚀".replace("é", "e")))
s = "a\ud800b\ud800c"
print(repr(s.replace("\ud800", "X").encode('unicode_escape')))
print(repr(s.replace("a", "\ud800").encode('unicode_escape')))
print(repr("".replace("", "x")))
print(repr("".replace("a", "b")))
print(repr("x".replace("", "ab")))
"#,
    );
}

#[test]
fn count_and_partition_arms() {
    check_both_tiers(
        "count-partition",
        r#"
t = "banana"
print(t.count("a"), t.count("n"), t.count("x"), t.count(""), t.count("an"))
print(t.count("a", 2), t.count("a", 0, 3), t.count("na", -3))
u = "ä🚀ä🚀ä"
print(u.count("ä"), u.count("🚀"), u.count(""))
s = "a\ud800b\ud800c"
print(s.count("\ud800"), s.count("a"), len(s))
print(s.partition("\ud800")[1].encode('unicode_escape'), len(s.partition("z")[0]))
print(t.partition("nan"), t.partition(" "))
try: t.partition("")
except ValueError as e: print("VE:", e)
print("a\ud800b".partition("\ud800")[0].encode('unicode_escape'))
"#,
    );
}

// --------------------------------------------------- mixed workloads (stress)

#[test]
fn chained_mixed_workload() {
    // A realistic chain over all methods with payloads that hop between
    // both arms; anything wrong in a guard shows as a stdout diff.
    check_both_tiers(
        "mixed-chain",
        r#"
parts = []
for i in range(40):
    s = "item%d-%s" % (i, "straße" if i % 3 == 0 else "plain")
    if i % 7 == 0:
        s = s + "\ud800" + str(i)
    parts.append(s.upper().replace("ITEM", "it-").find("ä") if i % 3 == 0 else s.lower().find("plain"))
print(sum(1 for p in parts if p >= 0), len(parts))
blob = " ".join("Ab%d" % i for i in range(200))
print(blob.count(" "), blob.find("Ab199"), blob.replace("Ab", "X")[-12:])
print(blob.upper()[:16], blob.lower().casefold()[20:36])
print(blob.swapcase()[:12], blob.title()[:12], blob.capitalize())
print(repr("\ud800".join(["a", "b", "c"])))
print("🚀🚀🚀".count("🚀"), "🚀🚀🚀".replace("🚀", "R"))
"#,
    );
}
