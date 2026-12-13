# gh #364 S3 session record (branch fix-364-s3)

## Delivered
Fused single-alloc PyString mint on the json.loads string-value path:
- `PyString::new_ascii_slice(&str)` (ap-obj value.rs): payloads <= 22 bytes
  (STR_INLINE_CAP = size_of::<Box<str>>() on 64-bit, enum-size pinned) mint
  Arc<PyString> as the ONE allocation, payload embedded (StrRepr::Inline).
  >22B falls back to new_ascii's Box lane.
- json `string_value` borrowed lane + key_memo miss mint via new_ascii_slice
  directly off the doc slice (no intermediate Box<str>).
- str.join untouched: still calls new_ascii(String) — single chokepoint kept.
- new_ascii itself restored byte-identical to main (measured: the inline
  branch there perturbed the join hot loop's codegen).
- Inline arms are UNCHECKED slices (mint-invariant n<=22; bounds-checked
  arms inlined 9 slice_index_fail panic paths into str_join_writer, -23%)
  and sit LAST in as_str/as_bytes/as_str_opt match chains (hot arms first).
- B2/F1 as_str WTF-8 panic out-of-lined #[cold].

## Measured (fenced best-of-5 interleaved, load 7-9, /tmp/ab364-raw.json)
| row | main | s3 | speedup | cp | main/cp | s3/cp |
|---|---|---|---|---|---|---|
| loads_48k | 0.522ms | 0.503ms | 1.04x | 0.337ms | 0.646 | 0.670 |
| loads_1m  | 7.194ms | 6.644ms | 1.08x | 5.925ms | 0.824 | 0.892 |
| join_48k canary | 17us | 20us | 0.85x | 20us | 1.18 | 1.00 |

Issue's baseline rows (0.654/0.844) re-confirmed on MY base (0.646/0.824).

## Gates
- fix_json 146/146 0 mismatches (s3 binary; main binary also 146/146).
- ap-obj lib 56/56 (incl. 8 new s3_inline tests), cpython_differential
  25/25 (diff_hash_str_seed0, diff_str_repr_quotes green).
- sanity script outputs byte-identical across main/s3 binaries.

## Known residual (measured, disclosed)
join-only 48KiB canary: 20us vs main 17us (0.85-0.88x main, ~1.0x
CPython). The join CODE path is byte-identical to main (nm/otool diffed);
the delta is the 3-arm repr decode inside per-piece as_str inlines
(+~6 ins in the 34-ins inner loop, incl. one Wtf8-arm guard) and
writer code size (4280->~4600B after cold-panic fix). Contextual
granularity (probe364.py in-run) reads 0.85-1.0x across builds.

## Commits
- 3ac5f7e5 S3 inline repr + new_ascii inline branch (superseded by)
- 1bcdf798 S3 final: new_ascii_slice single-alloc face, codegen-protection
  (cold panic, hot-arms-first, unchecked inline slices), 8 tests.
