//! Fast string hashing for the runtime's private name maps (issue #66).
//!
//! Frame `locals`/`my_cells`/`free_cells`, the declared-names sets, and the
//! interned-name table are keyed by `String` but NEVER cross a process
//! boundary and NEVER feed `hash()`/set membership. One surface IS
//! Python-observable: `f_locals` is built by iterating the frame `locals`
//! (`builtins.rs`/`ce_bridge.rs`), so its key ORDER is Fx-driven. That is
//! acceptable because the order was already non-insertion and per-process
//! under the previous default `RandomState` (SipHash re-seeded every
//! process), so no differential can pin it — nothing regresses, the order
//! simply becomes deterministic instead of random. SipHash-1-3 was the #1
//! leaf cost in the P09 profile (~15% of interpreter samples: every Name
//! read and local store hashes an identifier). This is the rustc FxHash
//! multiply/rotate family: deterministic, ~10x faster on identifier-length
//! keys, and collision behavior is irrelevant for maps of a few dozen
//! program names (worst case: one extra memcmp).
//!
//! NOT used for dict membership order, `hash()`, set iteration, or
//! PYTHONHASHSEED behavior: the PyDict probe path keeps CPython's siphash13
//! content hash untouched.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

const K: u64 = 0x51_7c_c1_b7_27_22_0a_95;

#[derive(Default, Clone, Copy)]
pub struct FxHasher {
    hash: u64,
}

impl FxHasher {
    #[inline]
    fn add(&mut self, w: u64) {
        self.hash = (self.hash.rotate_left(5) ^ w).wrapping_mul(K);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.add(u64::from_le_bytes(chunk.try_into().expect("8-byte chunk")));
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            // Tail: pack up to 7 bytes little-endian. No length bit is needed
            // here — the explicit length TERMINATOR below disambiguates.
            let mut buf = [0u8; 8];
            buf[..rem.len()].copy_from_slice(rem);
            self.add(u64::from_le_bytes(buf));
        }
        // Terminator: mix the TOTAL byte length in as its own word so a short
        // tail and a full 8-byte chunk that pack to the same low word cannot
        // alias. Without this the previous shape added a full chunk unmarked,
        // so e.g. b"A" (tail: 0x41 | 1<<56) and b"A\0\0\0\0\0\0\x01" (full
        // chunk 0x0100000000000041) fed the SAME word to `add`.
        self.add(bytes.len() as u64);
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64);
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64);
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
}

pub type FxBuildHasher = BuildHasherDefault<FxHasher>;

/// Name-keyed map with the fast hasher (String keys, private to the runtime).
pub type NameMap<V> = HashMap<String, V, FxBuildHasher>;
/// Name-keyed set (declared globals/nonlocals).
pub type NameSet = HashSet<String, FxBuildHasher>;

#[cfg(test)]
mod unit_tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;
    use std::hash::Hash as _;

    #[test]
    fn fx_matches_std_equality_semantics() {
        // The contract is only Eq+Hash consistency: equal keys hash equal,
        // a batch of distinct program-ish names round-trips through the map.
        let mut m: NameMap<usize> = NameMap::default();
        let names = [
            "x",
            "yy",
            "zzz",
            "hit",
            "keys",
            "_KEYS",
            "dict",
            "workload_getitem",
            "n",
            "k",
            "_",
            "a12345678",
            "b12345678",
            "\u{e9}caf\u{e9}",
            "long_identifier_name_123456789",
        ];
        for (i, name) in names.iter().enumerate() {
            m.insert(name.to_string(), i);
        }
        for (i, name) in names.iter().enumerate() {
            assert_eq!(m.get(*name), Some(&i), "lookup {name}");
        }
        // equal strings -> equal hash values
        let h = |s: &str| {
            let mut a = FxHasher::default();
            s.hash(&mut a);
            a.finish()
        };
        assert_eq!(h("dict"), {
            let mut a = FxHasher::default();
            String::from("dict").hash(&mut a);
            a.finish()
        });
        // sanity: not all distinct (collision-free on this batch)
        let mut hs = std::collections::HashSet::new();
        for name in names {
            assert!(hs.insert(h(name)));
        }
        // and the default hasher keeps working (sanity of the swap)
        let mut d = DefaultHasher::new();
        "x".hash(&mut d);
        let _ = d.finish();
    }

    fn raw(bytes: &[u8]) -> u64 {
        let mut a = FxHasher::default();
        a.write(bytes);
        a.finish()
    }

    #[test]
    fn no_alias_partial_tail_vs_full_chunk() {
        // perf-66 LOW: before the length terminator, a 1-byte tail packed to
        // the same word as a full 8-byte chunk (b"A" == b"A\0\0\0\0\0\0\x01").
        assert_ne!(raw(b"A"), raw(b"A\0\0\0\0\0\0\x01"));
        // same low word, different length: the terminator keeps them distinct.
        assert_ne!(raw(b"ab"), raw(b"ab\0\0\0\0\0\0"));
        // equal bytes still hash equal.
        assert_eq!(raw(b"hello"), raw(b"hello"));
    }

    #[test]
    fn full_length_content_roundtrips_and_distinct() {
        let mut m: NameMap<usize> = NameMap::default();
        // A batch whose byte strings differ only where the old shape aliased.
        let keys = ["A", "A\0\0\0\0\0\0\x01", "ab", "ab\0\0\0\0\0\0", "abcdefgh"];
        for (i, k) in keys.iter().enumerate() {
            m.insert((*k).to_string(), i);
        }
        for (i, k) in keys.iter().enumerate() {
            assert_eq!(m.get(*k), Some(&i), "lookup {k:?}");
        }
    }
}
