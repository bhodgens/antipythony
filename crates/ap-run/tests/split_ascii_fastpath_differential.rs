//! fp-split-ascii (issue #136 remainder) — differential pins for the
//! pure-ASCII fast path added to the `pystr` split/rsplit arms.
//!
//! fdf6b75f routed the split arms through a code-point `Vec<u32>` walk plus
//! a per-piece `Vec<u32>` + WTF-8 re-encode (4 allocations per piece);
//! that is the 0.08x regression this leaf removes. The fix mirrors the
//! fp-ascii-fast guard idiom: an all-ASCII receiver (O(1) repr-arm check —
//! an `StrRepr::Ascii` payload is pure ASCII by construction) with an
//! ASCII-or-absent separator runs the SAME state machines over `&str` byte
//! slices and mints each piece with ONE `PyString::new` copy (the
//! fp-split-fuse single-materialization shape: pieces land directly in the
//! final `Vec<Value>`). Code points map 1:1 to bytes under the guard, so
//! the fast lane's output is byte-identical to the code-point walk; every
//! non-ASCII input (latin-1, astral, WTF-8 lone surrogates, non-ASCII
//! separators) keeps the unchanged B2/F1 path.
//!
//! Each case runs the same Python source through CPython 3.14.7 (reference)
//! and through the fresh ap-run-probe in BOTH tier modes (tree0 default and
//! `APX_TIER=bytecode`); stdout, stderr and exit code must be byte-exact in
//! all legs. The suite pins BOTH arms:
//!
//! - ASCII arm: text.split() whitespace runs, text.split('x'), maxsplit
//!   (incl. 0 and negative), empty/whitespace-only inputs, sep-not-found,
//!   pieces round-tripped through join — all fast-lane shapes
//! - non-ASCII arm: latin-1 accents, astral emoji separators (multi-byte)
//! - lone-surrogate arm: 'a\ud800b'.split('a') payload preservation — the
//!   fast-path pieces and the code-point-walk pieces must survive identically
//! - error arms: empty-separator ValueError text on both lanes (ASCII and
//!   surrogate receivers)
//!
//! KNOWN PRE-EXISTING divergences, deliberately NOT pinned here (present
//! byte-identically on the untouched 570c5028 base — this leaf changes
//! performance, not semantics): CPython treats U+001C..U+001F as split
//! whitespace and raises TypeError for a non-str separator; this engine's
//! generic arm (char::from_u32(c).is_whitespace() / sep-v fallback) does
//! not, and the ASCII lane replicates the GENERIC arm's whitespace set
//! {0x09..0x0D, 0x20} exactly so the two lanes cannot diverge from EACH
//! OTHER (the property this leaf must preserve). The surrogate pins use
//! .encode('unicode_escape') so the payload bytes are compared, not repr.

mod common;

/// Run a snippet through CPython 3.14: (stdout, stderr, rc).
fn reference(src: &str, name: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let py = common::reference_or_skip().expect("reference_or_skip");
    let path = std::env::temp_dir().join(format!("split_ascii_fastpath_ref_{name}.py"));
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

// ------------------------------------------------------- ASCII arm: whitespace

#[test]
fn ascii_split_whitespace_arm() {
    // The dominant fast-lane shape: whitespace mode over pure-ASCII text,
    // including the maxsplit remainder rule (trailing whitespace stays in
    // the final piece) and every ASCII whitespace char the generic arm's
    // char::is_whitespace accepts.
    check_both_tiers(
        "ascii-ws",
        r#"
print(repr("a b c".split()))
print(repr("  a  b \tc\n d  ".split()))
print(repr(" \t\n\v\r f o o ".split()))
print(repr("hello".split()))
print(repr("".split()))
print(repr("   ".split()))
print(repr(" \t \n ".split()))
print(repr("a\x0bb\x0cc\x0dd".split()))
print(repr("a b c d e".split(None, 2)))
print(repr("a b c d e".split(None, 0)))
print(repr("a b c d e".split(None, 100)))
print(repr("a b c d e".split(None, -1)))
print(repr("a b c d e".split(None, -5)))
print(repr("  a  b  c  ".split(None, 1)))
print(repr("a b".split(None)))
words = "one two\tthree\nfour".split()
print(words, len(words), "|".join(words))
big = " ".join("word%d" % i for i in range(2000))
parts = big.split()
print(len(parts), parts[0], parts[-1], sum(len(p) for p in parts))
"#,
    );
}

#[test]
fn ascii_rsplit_whitespace_arm() {
    // rsplit mirror: right-side trimming, the left-side remainder rule,
    // reverse ordering, maxsplit edges.
    check_both_tiers(
        "ascii-rws",
        r#"
print(repr("a b c".rsplit()))
print(repr("  a  b \tc\n d  ".rsplit()))
print(repr("".rsplit()))
print(repr("   ".rsplit()))
print(repr("a b c d e".rsplit(None, 2)))
print(repr("a b c d e".rsplit(None, 0)))
print(repr("  x  y  z  ".rsplit(None, 1)))
print(repr("  x  y  z  ".rsplit(None, 2)))
print(repr("a b c d e".rsplit(None, 100)))
print(repr("a b c d e".rsplit(None, -1)))
print(repr(" \t\n\v\r f o o ".rsplit()))
print(repr("a\x0bb\x0cc".rsplit()))
"#,
    );
}

// ------------------------------------------------------- ASCII arm: separator

#[test]
fn ascii_split_separator_arm() {
    // sep mode over ASCII: single/multi-byte separators, sep-not-found,
    // empty pieces at every boundary, maxsplit (0/negative/large),
    // overlapping-needle advance, memchr hop vs the window scan.
    check_both_tiers(
        "ascii-sep",
        r#"
print(repr("a-b-c".split("-")))
print(repr("a--b--c".split("-")))
print(repr("-a-b-".split("-")))
print(repr("---".split("-")))
print(repr("".split("-")))
print(repr("abc".split("x")))
print(repr("abc".split("abcdefg")))
print(repr("a,b,,c".split(",")))
print(repr("a,b,c,".split(",")))
print(repr("aaa".split("aa")))
print(repr("a-b-c-d-e".split("-", 0)))
print(repr("a-b-c-d-e".split("-", 1)))
print(repr("a-b-c-d-e".split("-", 2)))
print(repr("a-b-c-d-e".split("-", 100)))
print(repr("a-b-c-d-e".split("-", -1)))
print(repr("a-b-c-d-e".split("-", -5)))
print(repr("abXbcXcb".split("X")))
print(repr("line1\r\nline2\r\n".split("\r\n")))
csv = ",".join(str(i) for i in range(1500))
cols = csv.split(",")
print(len(cols), cols[3], cols[-1])
print(cols[0] + cols[1])
"#,
    );
}

#[test]
fn ascii_rsplit_separator_arm() {
    check_both_tiers(
        "ascii-rsep",
        r#"
print(repr("a-b-c".rsplit("-")))
print(repr("a--b--c".rsplit("-")))
print(repr("-a-b-".rsplit("-")))
print(repr("abc".rsplit("x")))
print(repr("a-b-c-d-e".rsplit("-", 0)))
print(repr("a-b-c-d-e".rsplit("-", 1)))
print(repr("a-b-c-d-e".rsplit("-", 2)))
print(repr("a-b-c-d-e".rsplit("-", 100)))
print(repr("a-b-c-d-e".rsplit("-", -5)))
print(repr("aaa".rsplit("aa")))
print(repr("abXbcXcb".rsplit("X")))
big = ".".join("t%d" % i for i in range(2000))
print(len(big.rsplit(".", 3)), big.rsplit(".", 3)[-1][:20])
"#,
    );
}

// ------------------------------------------------------- generic (non-ASCII) arm

#[test]
fn nonascii_latin1_split_arm() {
    // latin-1 payloads: the is_ascii() guard must fall through to the
    // unchanged code-point walk (byte offsets are NOT code-point offsets
    // here, and CPython's is_whitespace covers U+0085/U+00A0).
    check_both_tiers(
        "latin1",
        r#"
print(repr("café split".split()))
print(repr("naïve\tx".split("\t")))
print(repr("a\x85b\xa0c".split()))
print(repr("αβγδ".split("β")))
print(repr("straße".split("ß")))
print(repr("ünïcodé,sep,here".split(",")))
print(repr("ünïcodé,sep,here".rsplit(",", 1)))
print(repr("a b\xA0c".split()))
s = "".join("é" if i % 7 == 0 else chr(97 + i % 26) for i in range(500))
parts = s.split("é")
print(len(parts), sum(len(p) for p in parts))
"#,
    );
}

#[test]
fn astral_split_arm() {
    // Astral code points are 4-byte UTF-8 (1 cp, 4 bytes): separator mode
    // must split on the FULL sequence, never mid-code-point.
    check_both_tiers(
        "astral",
        r#"
print(repr("a🚀b🚀c".split("🚀")))
print(repr("a🚀b🚀c".rsplit("🚀", 1)))
print(repr("Δεινα splitting 中文".split()))
print(repr("中文".split("文")))
print(repr("x🚀y".split("x")))
print(repr("🚀🚀".split("🚀")))
print([len(p) for p in "🚀sep🚀".split("sep")])
print(repr("café🚀naïve".split()))
print("a🚀b".rsplit(None, 1), len("a🚀b".rsplit(None, 1)))
"#,
    );
}

#[test]
fn lone_surrogate_split_arm() {
    // B2/F1 exactness: a lone surrogate is ONE code point (three WTF-8
    // bytes) no Rust char can hold — only the code-point walk may serve
    // it, and the pieces must round-trip the surrogate payload byte-exact
    // (compare via unicode_escape/utf-16 bytes, not repr).
    check_both_tiers(
        "lone-surrogate",
        r#"
print(repr('a\ud800b'.split('a')))
print('a\ud800b'.split('a')[1].encode('unicode_escape'))
print('a\ud800b'.split('a')[1].encode('utf-16', 'surrogatepass').hex())
print(repr('x\ud800y\ud800z'.split('\ud800')))
print([p.encode('unicode_escape') for p in 'x\ud800y\ud800z'.split('\ud800')])
print(repr('a\ud800b'.split('x')))
print(repr('a\ud800b'.split()))
print(repr('a\ud800b'.rsplit('b')))
print([p.encode('unicode_escape') for p in 'a\ud800b\ud800c'.rsplit('\ud800')])
print(repr('\ud800\ud800\ud800'.split('\ud800')))
print(repr('a\ud800b'.split('a\ud800b')))
print(len('a\ud800b'.split('a')), len('a\ud800b'.split('x')))
print([len(p) for p in 'a\ud800b'.split('a')])
mix = 'ok \ud800 bad\tmore'
print(len(mix.split()), [p.encode('unicode_escape') for p in mix.split()])
print([p.encode('unicode_escape') for p in mix.split('\t')])
print(len('a\udc00b'.split('a')), 'a\udc00b'.split('a')[1].encode('utf-16','surrogatepass').hex())
"#,
    );
}

// ------------------------------------------------------- error shapes (both arms)

#[test]
fn empty_separator_valueerror_both_arms() {
    // Empty-separator ValueError with exact text, on the ASCII lane (the
    // fast path must raise BEFORE any slicing) and the generic lane
    // (surrogate / non-ASCII receivers), for both split and rsplit.
    check_both_tiers(
        "empty-sep",
        r#"
for s in ("", "abc", "a\ud800b", "ß🙂", "hello world"):
    for fn in ("split", "rsplit"):
        try:
            getattr(s, fn)("")
        except BaseException as e:
            print(type(e).__name__, repr(str(e)))
print(repr("abc".split(None)))
print(repr("abc".split(None, 0)))
"#,
    );
}

// ------------------------------------------------------- cross-lane consistency

#[test]
fn cross_lane_and_roundtrip() {
    // Mixed payloads where pieces hop lanes (ASCII pieces minted by the
    // fast path; a later join+split lands on the generic lane), the
    // non-ASCII-separator fallthrough guard, and identity/type pins on
    // fast-lane pieces.
    check_both_tiers(
        "cross-lane",
        r#"
parts = "a b c".split()
print([type(p).__name__ for p in parts])
print(parts is not None, parts[0] == "a", hash(parts[0]) == hash("a"))
joined = "-".join(parts)
print(repr(joined.split("-")))
weird = "plain \ud800 tail"
print(repr(weird.split()), [p.encode('unicode_escape') for p in weird.split()])
print(repr(weird.split(" ")))
# non-ASCII separator vs ASCII receiver -> generic lane (can never match):
print(repr("a-b-c".split("é")))
print(repr("a b c".split(" ")))
print(repr("abc".rsplit("é")))
# split-of-split chains (fast lane feeding itself in a loop):
acc = []
line = "x1 y2 z3 w4"
for i in range(300):
    acc.extend(line.split())
print(len(acc), acc[0], acc[-1])
grid = "\n".join("r%d,c1,c2" % r for r in range(120))
rows = grid.split("\n")
cells = [c for row in rows for c in row.split(",")]
print(len(cells), cells[0], cells[-1])
head = grid.split("\n", 1)
print(len(head), head[1][:8])
# maxsplit loop (the str.splitlines-style read pattern):
rest = "a:b:c:d:e:f"
chunks = []
while rest and len(chunks) < 4:
    pair = rest.split(":", 1)
    if len(pair) == 2:
        a_, rest = pair
    else:
        a_, rest = pair[0], ""
    chunks.append(a_)
print(chunks)
"#,
    );
}
