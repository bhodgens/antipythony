//! The embedded vendored_stdlib source store (leaf tier1-linecache).
//!
//! The store lets a stdlib binary serve pure-Python imports even when the
//! build machine's vendored_stdlib/ directory is ABSENT from the filesystem
//! (standalone/AoT runs), while import machinery + linecache/traceback
//! source consumers still need the vendored pure-Python sources. The tree
//! is captured into the binary at build time (xtask/gen_embedded_stdlib.py →
//! data.rs).
//!
//! gh #416: sources ship zlib-compressed as ONE blob + an offset index.
//! The runtime binary is its own sys.executable (CPython semantics) and
//! vendored platform.libc_ver() scans that binary byte-wise; plaintext
//! libc-marker strings in the store (platform.py's own regex literals and
//! CDLL("libc.so")) were matched as false libc evidence and flipped the
//! darwin face to ('libc','') where the CPython oracle answers ('','').

mod data;

use flate2::Decompress;
use flate2::FlushDecompress;

/// The vendored dir path RECORDED AT BUILD TIME (CARGO_MANIFEST_DIR of
/// ap-run + the repo-relative vendored_stdlib). The importer discovers
/// vendored dir candidates against this: a DIFFERENT (or absent) tree means
/// the embedded store is the live source of truth.
pub fn build_time_vendored_dir() -> &'static str {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../vendored_stdlib")
}

/// Map a module name to its (compressed) store row: (offset, clen, ulen).
fn row_for(name: &str) -> Option<(usize, usize, usize)> {
    // The flat index is tiny (~470 rows); binary search over the generated
    // byte-order-sorted key table.
    data::EMBEDDED_STDLIB_INDEX
        .binary_search_by_key(&name, |&(k, _, _, _)| k)
        .ok()
        .map(|i| {
            let (_, off, clen, ulen) = data::EMBEDDED_STDLIB_INDEX[i];
            (off as usize, clen as usize, ulen as usize)
        })
}

/// Does the store carry `name`? (Existence probes — no decompression.)
pub fn has_source(name: &str) -> bool {
    row_for(name).is_some()
}

/// Map a module name to its decoded source bytes, or None for names the
/// generated store doesn't carry.
///
/// Lookup conventions (the importer's file-finder shapes):
/// - "enum" → vendored_stdlib/enum.py;
/// - "encodings.aliases" → vendored_stdlib/encodings/aliases.py;
/// - "collections.abc" has NO own file in the vendored tree (the importer
///   synthesizes it from _collections_abc.py) — None, as on disk;
/// - "package.__init__" style is not used: package keys are the bare
///   package name ("encodings" → encodings/__init__.py).
pub fn source_for(name: &str) -> Option<Vec<u8>> {
    let (off, clen, ulen) = row_for(name)?;
    let slice = data::EMBEDDED_STDLIB_BLOB.get(off..off.checked_add(clen)?)?;
    // zlib one-shot inflate (the store writes level-9 zlib streams). The
    // uncompressed length is recorded in the index — size the output slice
    // up front (flate2::Decompress writes into the given slice).
    let mut out = vec![0u8; ulen];
    let mut d = Decompress::new(true);
    let before = d.total_out();
    if d.decompress(slice, &mut out, FlushDecompress::Finish)
        .is_err()
    {
        // A corrupt stream would silently shadow a face — None is safer
        // than serving truncated source.
        return None;
    }
    let written = (d.total_out() - before) as usize;
    if written != ulen {
        return None;
    }
    Some(out)
}

/// All keys (import paths) — used by tests + the diagnostics surface.
pub fn keys() -> impl Iterator<Item = &'static str> {
    data::EMBEDDED_STDLIB_INDEX.iter().map(|&(k, _, _, _)| k)
}

/// A decoded source for `name` (lossy UTF-8 — the vendored tree is ASCII/
/// UTF-8; a decode error would be a vendored-tree bug, not a runtime one).
pub fn source_string_for(name: &str) -> Option<String> {
    source_for(name).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Store sanity: sorted + non-empty (a broken regen would silently shadow
/// nothing but also serve nothing — fail the test suite instead).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_is_sorted_and_nonempty() {
        let keys: Vec<&str> = keys().collect();
        assert!(keys.len() > 300, "store regen lost files: {}", keys.len());
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted, "store must stay sorted for binary_search");
        // Emptiness is legal: several CPython __init__.py faces (urllib,
        // email.mime) are genuinely empty files — the store mirrors the disk.
    }

    #[test]
    fn known_faces_resolve() {
        for k in [
            "enum",
            "warnings",
            "inspect",
            "traceback",
            "contextlib",
            "encodings",
            "encodings.aliases",
            "unittest",
        ] {
            assert!(source_for(k).is_some(), "missing embedded face: {k}");
        }
        // The importer synthesizes collections.abc from _collections_abc —
        // the store mirrors the DISK (no collections/abc.py), so None.
        assert!(source_for("collections.abc").is_none());
    }

    #[test]
    fn decompressed_faces_are_lossless() {
        // Round-trip spot checks: decompressed bytes must equal the disk file.
        let pairs = [
            ("enum", "enum.py"),
            ("platform", "platform.py"),
            ("encodings.aliases", "encodings/aliases.py"),
        ];
        for (k, rel) in pairs {
            let got = source_for(k).expect("face present");
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../vendored_stdlib")
                .join(rel);
            let want = std::fs::read(&path).expect("disk file");
            assert_eq!(got, want, "embedded blob diverged from disk: {k}");
        }
    }
}
