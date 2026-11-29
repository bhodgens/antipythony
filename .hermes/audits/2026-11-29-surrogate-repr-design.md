# B2/F1 surrogate representation — design outcome (2026-11-29)

Leaf: plans/bughunt-opens-20261128/02-surrogates/01-surrogate-repr-spike.md
Base: main@cc2976d. Read-only spike; no source edits. Reference: CPython 3.14.7.
Verdict: Option B (WTF-8 byte carriers, never a Rust `str`) — 2 landing leaves.
This document is the approved design for 02-surrogate-repr-land-a/b.

---

Design work complete. Here is the deliverable.

---

## Design outcome

**Finding:** B2 + F1 (`.hermes/audits/2026-11-27-fixwave-incident.md:66`, open ledger item 2) — lone UTF-16 surrogates reach Rust `str` through `from_utf8_unchecked`.
**Base:** `main@cc2976d`, read-only worktree `/Users/caimlas/.git/worktrees/bh-surr`. No source edits, no cargo run.
**Reference:** `/opt/homebrew/bin/python3.14` = CPython 3.14.7.
**Evidence legend:** **PROBE** = output of a script I ran on the reference interpreter (exact lines quoted). **SRC** = established by reading source at `cc2976d`. **UNVERIFIED** = could not establish without a build lane.

### 0. What the defect actually is (and what it is not)

`str` and `String` in Rust carry an invariant stronger than byte-well-formedness: every byte sequence must decode to Unicode scalar values. `0xED 0xA0 0x80` is byte-well-formed but decodes to U+D800, which is not a scalar value, so a `str` over it is invalid. `from_utf8_unchecked` therefore has undefined behaviour at the call, and every later `chars()`, `char_indices()`, `len()` (chars), `&s[a..b]`, `format!("{}")`, `{:?}`, or `Eq` on that value is UB. `Chars::next` decodes via `from_u32_unchecked`, so the failure mode is a `char` holding 0xD800 — in debug builds of std this trips an internal assert (the audit observed rc −6, "invalid value for `char`"); in release builds the optimizer may assume valid UTF-8 for vectorized scans and slicing.

The SAFETY comments at `crates/ap-obj/src/wtf8.rs:54-56` and `crates/ap-parse/src/surrogates.rs:36-41` assert "`str`'s invariant is byte-well-formedness". That claim is false; it is the root of B2/F1. Both unsafe blocks are unsound, not merely under-tested.

**The decision is not "adopt WTF-8".** The tree already stores WTF-8 (the 3-byte UTF-8-shaped encoding of a lone surrogate, `ED A0 80`..`ED BF BF`) — that is what V016 built. The tree stores it in **six** `String`/`Box<str>` carriers (section 1.2). The decision is *which container* carries the bytes, and where the container is allowed to cross a crate boundary.

Two lemmas the rest of the design leans on, both **PROBE**-verified:

- Valid UTF-8 never contains `ED A0`..`ED BF` (`has_surrogates` cannot false-positive), and the largest surrogate form `edbfbf` sorts below the smallest astral form `f0908080`.
- WTF-8 byte-lexicographic order equals code-point order over the full range including surrogates (`cp order == byte order: True` over `0x00,0x41,0x7f,0x80,0x7ff,0x800,0xd7ff,0xd800,0xdbff,0xdc00,0xdfff,0xe000,0xfffd,0xffff,0x10000,0x1f600,0x10ffff`). Consequence: `find`, `startswith`, `split`, `==`, and byte-order `sort` are already CPython-correct on WTF-8 and need no code-point path. (The comment at `crates/ap-obj/src/dict.rs:934-935` gives the wrong reason — it says surrogate bytes "would sort above astral UTF-8"; they sort below. The code is right.)

### 1. Call-site map

#### 1.1 `from_utf8_unchecked` — complete list (whole `crates/` tree)

| Site | What the value is doing | Lone surrogate can reach it? |
|---|---|---|
| `crates/ap-obj/src/wtf8.rs:57` | `push_cp` appends one encoded code point (1–4 bytes) to a `String`; the surrogate branch is the whole reason the function exists | **YES** — constructor for `chr(0xd800)`, every `surrogatepass`/`surrogateescape` decode, every `\ud800` literal |
| `crates/ap-parse/src/surrogates.rs:65` | Byte-identical duplicate of the same function (ap-obj may not depend on ap-parse; the duplication is documented at `wtf8.rs:14-17`) | **YES** — every `\u`/`\U` escape in a string literal and in an f-string chunk |
| `crates/ap-parse/src/surrogates.rs:36` | Doc comment asserting the unsafe is sound | n/a — the assertion is false |

No other `from_utf8_unchecked` anywhere in the tree; **zero in tests**.

#### 1.2 The six WTF-8 carriers (every one is a `String`/`Box<str>`)

| Carrier | Written at | Read at | Surrogate reachable |
|---|---|---|---|
| ruff AST `StringLiteral.value: Box<str>` / `InterpolatedStringElement::Literal.value` | `ap-parse/src/surrogates.rs:585`, `:612` (`.into_boxed_str()`) | `ap-parse/src/lowering.rs:1039` (`s.value.to_str().to_string()`), `:1470` | **YES** |
| `ap_ir::Expr::LitStr(String)` (`expr.rs:28`) | `builder.rs:65-67`, from `lowering.rs:1039` | `interp.rs:3910` → `PyString::new`, `ap-bytecode/src/lower.rs:1146`, `ap-codegen-native/src/cfg.rs:827`, `ap-codegen-wasm/src/lower.rs:797,953,4250,6748`, folding at `ap-ir/src/verify.rs:2588-2589` | **YES** |
| `ap_bytecode::Const::Str(String)` (`pool.rs:25`) / `ConstKey::Str` (`pool.rs:36`, `:54`, `:119`) | `ap-bytecode/src/lower.rs:1147` | interpreter const pool | **YES** |
| `ap_codegen_native::ConstValue::Str(String)` (`cfg.rs:137`) | `cfg.rs:827-831` | JIT data section → `runtime.rs:647 from_utf8` → `PyString::new` | **YES** (raises `SystemError "non-UTF8 string constant"` at `runtime.rs:651-655` today) |
| `PyString::StrRepr::{Ascii,Unicode}(Box<str>)` (`value.rs:226-231`) | `value.rs:234-246` (`new`), every `PyString::new(...)` (1059 sites) | `value.rs:248-252 as_str()` (714 call sites in ap-run+ap-obj) | **YES** |
| Free `String` return values from decoders/converters: `surr_codec.rs:305,470,477,609,707`, `mbc.rs:504,708,915,1384`, `mbc_utf7.rs:92`, `ap_obj/ops.rs:581 (to_str)`, `ap-run/builtins_modules.rs:6519 (str_arg)`, `ap-run/builtins.rs:33 (py_str_of)` | — | `PyString::new(...)` at `methods.rs:2833,2843`, `builtins_modules.rs:1404-1419`, `interp.rs:3910` | **YES** |

Scale for the fence argument: **714** `as_str()` call sites in `ap-run` (679) + `ap-obj` (35) — the two crates that hold `PyString`. Tree-wide `as_str()` is 941, the remainder being ruff `Identifier` (58, ap-parse) and IR/wasm names (96, ap-codegen-wasm).

#### 1.3 `from_utf8` / `from_utf8_lossy` — 224 lossy + 21 checked `String::from_utf8`

All 224 lossy sites take a **byte buffer** (`bytes`/`bytearray` payloads, subprocess stdout in test harnesses, C strings), never `PyString` bytes. Grouped: ap-run 102, ap-cli 71, xtask 10, ap-codegen-wasm 8, ap-conform 7, ap-obj 6, ap-aot-crt-hybrid 5, ap-aot-crt 4, ap-codegen-native 3, ap-ce 2, ap-host 2, ap-pack 4.

The only ones on a string-transport path, all safe by construction today:

| Site | Input |
|---|---|
| `ap-codegen-native/src/runtime.rs:647` | **JIT const payload — can be WTF-8** (the one lossy-family site that is a real defect: a `\ud800` constant in a JIT-compiled function parks `SystemError`) |
| `methods.rs:2761, 2772, 2833, 2843` | decode of a `bytes` argument |
| `builtins_modules.rs:1404, 1818, 8238, 1983` | decode of `bytes` argument / buffered-decoder accumulator |
| `methods.rs:314` | `from_utf8_lossy` over an **ASCII-only** slice (guarded by `text.is_ascii()` at `:303`) |
| `ap-ce/src/api.rs:67`, `exports_pydantic.rs:837`, `structmod.rs:59` | C strings / bytes arguments |

No lossy site consumes a `PyString` and none is a WTF-8 transport. They are listed here so the land leaf does not churn them.

#### 1.4 Product code vs tests

| Kind | Count |
|---|---|
| `from_utf8_unchecked` in product code | 2 |
| `from_utf8_unchecked` in tests | 0 |
| Test files that construct surrogate strings (`ap-obj/src/wtf8.rs:117-136`, `ap-parse/src/surrogates.rs:734-810`, `ap-run/src/surr_codec.rs:720-960`) | 3 unit modules, all via `wtf8::from_code_points` — they become the fence's regression net for free |

### 2. Consumer analysis, surface by surface

CPython behaviour below is **PROBE** output from `/opt/homebrew/bin/python3.14`; "repo today" is **SRC** at `cc2976d`.

| Surface | Site | Assumes valid UTF-8? | CPython (PROBE) | Repo today (SRC) |
|---|---|---|---|---|
| `json.dumps`, `ensure_ascii=True` | `builtins_modules.rs:8660 dump_string`, `:8681`/`:8723` `text[i..].chars().next().unwrap()` | **YES** — decodes each non-ASCII char to escape it | `json.dumps('\ud800')` → `'"\\ud800"'`; astral → `'"\\ud83d\\ude00"'` | UB at `:8681`; audit observed abort rc −6 (B2) |
| `json.dumps`, `ensure_ascii=False` | same | **YES** | `'"\ud800"'` (a 3-char str holding the surrogate; `.encode()` of it then raises) | UB; silent wrong bytes likely |
| `json.dumps` of dict keys / `sort_keys` | `:8499`, `:8510` | **YES** | `'{"\\ud800": 1}'`; `sort_keys` orders `'b'` before `'\ud800'` (code point order) | UB on the key writer; sort already code-point correct via `sortcmp.rs:103-112` |
| `json.loads` of `"\ud800"` | `builtins_modules.rs:8061, 8072, 8074` — `char::from_u32(cp).unwrap_or('\u{FFFD}')` | **YES** — a Rust `char` cannot hold the value | `json.loads('"\\ud800"')` → `'\ud800'` (round-trips) | **silently yields U+FFFD** — round-trip broken even after dumps is fixed |
| `codecs` encode `utf-8`, `surrogatepass` | `surr_codec.rs:147 encode_bytes` (code-point loop, `/`surrogates not allowed` | already code-point correct | `'\ud800'.encode('utf-8','surrogatepass')` → `b'\xed\xa0\x80'` | OK on the `codecs` route |
| `str.encode('utf-8')` (method surface) | `methods.rs:2165` → `encode_str` `:2917`; detector at `:2922` `s.chars().any(|c| 0xD800..0xE000)` | **YES** — and the detector is dead code: `chars()` can never yield a surrogate | `'\ud800'.encode('utf-8')` → **raises** `UnicodeEncodeError: 'utf-8' codec can't encode character '\ud800' in position 0: surrogates not allowed` | UB in the detector, then falls through to `:2936 Ok(Bytes(s.as_bytes().to_vec()))` — **returns `b'\xed\xa0\x80'` where CPython raises**. Two encodes diverge from each other and from CPython. Which route `str.encode` takes at runtime is **UNVERIFIED**. |
| `str.encode('ascii')` | `methods.rs:2938-2946` | **YES** | `'ascii' codec can't encode character '\ud800' ... ordinal not in range(128)` | `chars()` UB before the error is built |
| `encode('utf-16'/'utf-32', 'surrogatepass')` | `surr_codec.rs:210 encode_utfn` | no (code points) | `'\ud800'.encode('utf-16','surrogatepass')` → `b'\xff\xfe\x00\xd8'`; `utf-32` → `b'\xff\xfe\x00\x00\x00\xd8\x00\x00'`; strict raises `surrogates not allowed` | OK |
| decode `utf-8`, `surrogatepass` | `surr_codec.rs:305 decode_utf8` | returns `String` → **carrier is the bug** | `b'\xed\xa0\x80'.decode('utf-8','surrogatepass')` → `'\ud800'` | result bytes are WTF-8 in a `String` → UB at return |
| decode `utf-8`, `surrogateescape` | `surr_codec.rs:433, 514` | same | `b'\xed\xa0\x80'` → `'\udced\udca0\udc80'` (one U+DCxx per **byte**) | same UB; mapping itself correct |
| encode `surrogateescape` | `surr_codec.rs:650-666` | already code-point | `'\udcff'.encode('utf-8','surrogateescape')` → `b'\xff'`; `'\ud800'` → raises (`surrogateescape` covers only DC80–DCFF) | OK |
| `format`/f-string spec **parsing** | `format.rs:97 Spec.fill: Option<char>`, `:110 spec.char_indices()` | **YES**, and `char` cannot hold the fill | `format('ab','\ud800>4')` → `'\ud800ab\ud800'` (len 4); `format(5,'\ud800>5')` → `'\ud800\ud800\ud800\ud8005'` | `char_indices()` UB; fill unrepresentable → cannot be fixed without changing `Spec.fill` |
| `format` precision + padding on a surrogate value | `format.rs:198 s.chars().take(n)`, `:206 body.chars().count()` | **YES** | `format('\ud800','>3')` → `'  \ud800'`; `f"{5:\ud800>5}"` evaluates fine to 5 code points | UB at both (F1; the audit cites this block as `format.rs:85` pre-refactor) |
| `f"{x}"` / `%s` / `str(s)` | `ops.rs:581 to_str` → `as_str().to_string()`; `py_str_of` `builtins.rs:33` | **YES** — copies WTF-8 bytes into a `String` | `str('\ud800')` → `'\ud800'` | UB |
| `repr` | `ap-obj/src/str_repr.rs:11-55` | **no** — code-point loop, `None` arm emits `\uXXXX` | `repr('\ud800')` → `"'\\ud800'"`; `ascii()` same | already correct |
| `len` | `value.rs:283-300` → `wtf8::cp_len`; str-subclass at `builtins.rs:440` and `interp.rs:13456` still `chars().count()` | core **no**, the two subclass arms **YES** | `len('\ud800')` → 1; `len('a\ud800b')` → 3 | core correct; subclass arms UB |
| `ord` / `chr` | `interp.rs` str builtins; `chr` → `PyString::from_code_points` (`value.rs:256`) | ord reading one code point; `chr` OK | `ord('\ud800')` → 55296; `chr(0xd800)` → `'\ud800'`; `chr(0x110000)` → `ValueError chr() arg not in range(0x110000)` | `chr` correct; `ord` needs one code-point read |
| index / slice | `methods.rs:287-294` (index already code-point), `:306-323` slice (`:317 let chars: Vec<char> = text.chars().collect()`) | index **no**, slice **YES** | `'ab\ud800cd'[2]` → `'\ud800'`; `[2:4]` → `'\ud800c'`; `[-3]` → `'\ud800'` | slice UB on non-ASCII surrogate strings |
| `print` / `sys.stdout.write` | `builtins.rs:373 print_to_file` → `interp.write_out(&str)` `frame.rs:891` | **YES** — writes raw bytes to fd 1 | `print('\ud800')` **raises** `UnicodeEncodeError: 'utf-8' codec can't encode character '\ud800' in position 0: surrogates not allowed` (stdout is `utf-8`/`strict`, `utf8_mode 0`); for a run of surrogates the message is `characters in position 0-3` | UB; no encoder at the boundary at all |
| dict key hash / equality | `value.rs:324-346 py_hash` (surrogate branch hashes WTF-8 bytes), `:373-378 PartialEq` via `as_str() ==` | hash **no**, `PartialEq` **YES** | `hash('\ud800') == hash('\ud800')` → True; `{'\ud800': 1}[s]` → 1 | hash correct; `PartialEq` UB (byte compare would be equivalent — WTF-8 encoding is injective per code point) |
| sort / ordering | `sortcmp.rs:103-112`, `dict.rs:933-942` | **no** (both route surrogates through `code_points()`) | `sorted(['\ud800','\uffff','a','\U0001f600'])` → `a, \ud800, \uffff, \U0001f600` | correct (and byte order alone would also be correct, per the lemma) |
| `str.split` / `find` / `startswith` / `in` / `count` / concat / `*` | `methods.rs` / `ops.rs:214` | **no** — byte ops; self-synchronizing + order lemma | `'a\ud800b'.split('\ud800')` → `['a','b']`; `.find` → 1; `startswith` → True; `'x'+"\ud800"` → `'x\ud800'` | correct by construction |
| `str.upper/title/casefold/zfill/center/translate/splitlines` | `methods.rs:2383, 2955-2980`, `builtins_modules.rs:19684-20893` | **mostly YES** (`chars()`) | `'\ud800'.upper()` → `'\ud800'`; `title`, `casefold`, `zfill(3)` → `'00\ud800'`; `center(3, s)` → 3 surrogates | UB where `chars()` is used |
| `re` over surrogate text | `sre.rs:1354, 2341, 2429, 2477, 2614, 2659, 2733, 2786` (`Vec<char>`) | **YES** | matching works on code units; a `\ud800` in the pattern is a literal code point | UB / unrepresentable — **out of scope for the 2 leaves**, see §5.5 |
| `unicodedata.normalize/category` | `builtins_modules.rs:21698-21735` | **YES** | `normalize('NFC','\ud800')` → `'\ud800'`; `category` → `'Cs'` | UB |
| JIT string constant | `ap-codegen-native/src/runtime.rs:639-656` | **YES** (`from_utf8` → `SystemError`) | literal `"\ud800"` must materialize as a `str` | **raises `SystemError: non-UTF8 string constant`** — a defect independent of UB, and the earliest reproducible one on the JIT path |
| JSON surrogate **pairs** | `builtins_modules.rs:8041-8074` | partially — the fold to `0x10000+...` is correct, the lone arm is FFFD | `json.dumps('\ud83d\ude00')` → `'"\\ud83d\\ude00"'`; `len` of the pair is 2 | fold OK, lone arm wrong |

### 3. Representation options

Touch-point arithmetic counts **edit points** (a line or a small block), separated into *carrier plumbing* (must compile) and *consumer routing* (must be CPython-exact).

#### Option A — keep `String`, remove surrogates at the boundary (U+FFFD, or a PUA/supplementary sentinel un-escaped at output)

- Carriers: unchanged (1 new invariant doc per layer).
- Producers to rewrite: parser shim (`surrogates.rs:125` returns text), 12 decoders, `chr`, `surrogateescape`, `format` fill — ~20 points.
- **Disqualified on the constraint set, not on size:**
  - `surrogatepass` decode has no representation (PROBE: `b'\xed\xa0\x80'` must become `'\ud800'`).
  - json round-trip is impossible (PROBE: `json.loads(json.dumps(x)) == x` for `x='\ud800'`).
  - `surrogateescape` must round-trip `b'\xff'` → `'\udcff'` → `b'\xff'`; U+FFFD breaks it, and a PUA sentinel collides with real PUA text (corpus risk ≠ 0).
  - `format` fill of `'\ud800'` (PROBE: 4 code points) is unrepresentable.
- Split: n/a.

#### Option B — WTF-8 byte buffers, never a `String` (recommended)

Keep the existing WTF-8 encoding (zero corpus risk — it is already the wire form) and change only the **container**: a `Wtf8Bytes(Box<[u8]>)` newtype plus one new `PyString` variant. `str` is only ever produced by checked `from_utf8` or already-valid data.

- Carrier plumbing ≈ **82 points / 17 files**: `ap-obj/wtf8.rs` 5, `ap-obj/value.rs` 11, `ap-parse/surrogates.rs` 12 (side table threaded through `patch_*`), `ap-parse/lib.rs` 3, `lowering.rs` 3, `ap-ir` 12 (new `Expr::LitWtf8(Box<[u8]>)`), `ap-bytecode` 5, `ap-codegen-native` 6 (new const helper + `clif.rs:629,691` table), `ap-codegen-wasm` 6 (interned bytes; the wasm interned pool is already `Vec<Vec<u8>>` — `push_interned_str:5408-5413` compares `s.as_bytes()`), decoders 12, runtime construction 6.
- Consumer routing ≈ **30 points**: json 6, format 5, print/stdout 4, decode/encode method arms 6, `chars()`-based str methods 8, subclass `len` 1.
- Corpus risk: **zero by construction** — the new variant is only reachable when `has_surrogates` is true; every existing `String` path (and its ASCII/latin-1 fast path) is byte-identical.
- Migration order: bottom-up by crate (see §4.3).
- Split: **2 leaves** comfortably (82 vs 30 edit points).

#### Option C — tagged value carrying raw UTF-16 code units (`Vec<u16>`)

- `PyString::StrRepr::Utf16(Vec<u16>)`; every consumer must decode to act.
- Touch points ≈ **200+**: all 151 `chars()` sites in ap-run and 19 in `sre` need code-unit paths; byte-level `find`/`split`/`startswith`/`==`/`sort` (which are *already correct* for WTF-8) must be reimplemented or transcoded; `format`/json/repr need code-unit writers. Every one of the 714 `as_str()` sites must be audited for a UTF-16 arm.
- Corpus risk: zero for non-surrogate values only if the variant is added, not substituted — so it buys nothing over B and costs 2× the plumbing; astral text doubles in memory.
- Split: **no** — exceeds 2 leaves. Rejected on touch points.

#### Option D — side table of surrogate *positions* over U+FFFD text (the orchestrator's option (b))

- Every mutation must shift positions: 53 str methods in `methods.rs`, concat/repeat/join in `ops.rs`, slicing, `translate`, `%`-format — ~120 points, each a new bug class.
- Still needs a container for the restored bytes; the table is an index into nothing sound.
- Split: **no**. Rejected.

**Missed option recorded:** escaping surrogates in the *AST only* is impossible without a side table because ruff's `StringLiteral.value` is `Box<str>` — that constraint is what forces B's entry design (§4.1 step 3), and it is why "just keep WTF-8 in the AST" (today's code) can never be sound.

### 4. Recommendation: Option B, with the payload entering through a parser side table

#### 4.1 Invariant (the rule to write into the code)

> **Surrogate payloads may only enter as `Wtf8Bytes` and may only leave as bytes or escapes.**
>
> 1. A surrogate enters the process at exactly two doors: `ap_parse::surrogates` (a module-level side table keyed by literal source range, populated when a `\u`/`\U` escape decodes to D800–DFFF) and a decoder that returned `Wtf8Bytes` (`surrogatepass`, `surrogateescape`, `chr`, `from_code_points`).
> 2. It travels only inside `Wtf8Bytes` — never in a `str` or a `String`. `ap_ir::Expr::LitWtf8`, `ap_bytecode::Const::Wtf8`, `ConstValue::Wtf8` and `PyString::StrRepr::Wtf8` are the only carriers.
> 3. It leaves the process at exactly three doors: (a) an explicit encode arm producing `bytes` (`surrogatepass` → `ED A0 80`; `surrogateescape` → the DC80–DCFF map), (b) `\uXXXX` escapes from `str_repr`/the json writer, (c) a raised `UnicodeEncodeError` at the stdout boundary.
> 4. No byte sequence containing `ED A0`..`ED BF` is ever passed to `from_utf8_unchecked` (deleted), and `PyString::as_str()` is defined only when `!has_surrogates()`; the fallible accessor is `as_str_opt()`.
> 5. Every non-surrogate string takes the existing code path unchanged: same bytes, same hash, same fast paths.

Soundness follows from (2)+(4): the only `unsafe` in the family disappears, and a `str` over WTF-8 becomes unconstructible rather than merely undesired.

#### 4.2 Every file:line that must change

| File:line | Change |
|---|---|
| `ap-obj/src/wtf8.rs:33-58` | `push_cp` → writes to `&mut Vec<u8>`; delete the `unsafe` at `:57` |
| `ap-obj/src/wtf8.rs:61-67, 70-102, 105-110` | `from_code_points` → `Wtf8Bytes`; `code_points`/`cp_len` take `&[u8]` |
| `ap-obj/src/value.rs:226-231` | add `StrRepr::Wtf8(Box<[u8]>)` |
| `ap-obj/src/value.rs:234-246` | `new` unchanged; add `from_wtf8(Box<[u8]>)`, `as_bytes()`, `as_str_opt()` |
| `ap-obj/src/value.rs:248-252` | `as_str()` asserts `!has_surrogates()` (message names B2/F1) |
| `ap-obj/src/value.rs:256-268` | `from_code_points`/`code_points` route through bytes |
| `ap-obj/src/value.rs:283-300` | `len` — Wtf8 arm returns `cp_len` |
| `ap-obj/src/value.rs:324-346` | `py_hash` — Wtf8 arm hashes bytes (existing behaviour) |
| `ap-obj/src/value.rs:367-378` | `Debug` renders via `str_repr`; `PartialEq` compares `as_bytes()` |
| `ap-obj/src/ops.rs:581-586` | `to_str` → returns a `PyStr`-shaped value (or `Wtf8Bytes`), not `String` |
| `ap-parse/src/surrogates.rs:42-66` | delete `push_cp`; `decode_content:125` returns `(String /*valid*/, Option<Vec<u32>>)` |
| `ap-parse/src/surrogates.rs:568-586, 594-622` | store the U+FFFD form in the ruff AST; record `range → cps` in the side table (thread `&mut SideTable` through the `patch_*` helpers) |
| `ap-parse/src/lib.rs:54, 198-201` | `ModuleAst { module, source, surrogates: BTreeMap<(u32,u32), Vec<u32>> }` + accessor |
| `ap-parse/src/lowering.rs:1035-1043` | on a side-table hit, emit `b.wtf8_lit(&cps)`; keep `str_lit` for everything else |
| `ap-ir/src/expr.rs:28`, `builder.rs:65`, `dump.rs:961`, `walk.rs:97`, `verify.rs:420,426,1688,2243,2480,2588,2635,2671` | new `LitWtf8(Box<[u8]>)`: builder, dump, walk; verify declines to constant-fold it |
| `ap-bytecode/src/pool.rs:25,36,54,119`, `lower.rs:1146` | `Const::Wtf8(Box<[u8]>)` + key/display |
| `ap-codegen-native/src/cfg.rs:137,827` | `ConstValue::Wtf8(Box<[u8]>)` arm |
| `ap-codegen-native/src/runtime.rs:639-656`, `clif.rs:629,691` | new `apjit_h_const_wtf8` helper (bytes → `PyString::from_wtf8`); register in the helper table |
| `ap-codegen-wasm/src/lower.rs:797,953,4250,6748,5408` | `LitWtf8` → interned **bytes** segment (`push_interned_bytes`) |
| `ap-run/src/interp.rs:3910` | `LitWtf8` → `PyString::from_wtf8` |
| `ap-run/src/surr_codec.rs:305,470,477,609,707` | decode/`dec_tuple` return `Wtf8Bytes` |
| `ap-run/src/mbc.rs:504,708,915,1384`, `mbc_utf7.rs:92` | same |
| `ap-run/src/methods.rs:2833,2843` | wrap decoder output with `from_wtf8` |
| `ap-run/src/builtins_modules.rs:8061,8072,8074` | json lone-surrogate arms append code points instead of `char::from_u32(..).unwrap_or(FFFD)` |
| `ap-run/src/builtins_modules.rs:8613-8680` (`dump_string`, `esc_span_len`) | code-point loop; surrogate → `write_u16_escape` |
| `ap-run/src/format.rs:97,110,181-233` | `Spec.fill: Option<u32>`; `parse_spec` byte-walk; `format_str`/`pad_str` count code points |
| `ap-run/src/builtins.rs:33,373` + `frame.rs:891` | `print_to_file` pre-encodes strict UTF-8 (raises with CPython's position text); `write_out_bytes(&[u8])` |
| `ap-run/src/methods.rs:2917-2937` | `encode_str` utf-8/ascii arms use `code_points()`; the dead `.chars().any(0xD800..)` detector is deleted |
| `ap-run/src/methods.rs:317, 1919, 2383, 2922-2980`, `builtins_modules.rs:19684-20893`, `builtins.rs:440`, `interp.rs:13456` | route `chars()`-based bodies through `code_points()` |

#### 4.3 Migration order (bottom-up; each step compiles and leaves the corpus byte-identical)

1. `ap-obj/wtf8.rs` — byte-level helpers, delete unsafe #1. (Nothing depends on the deleted signature yet.)
2. `ap-obj/value.rs` — add `StrRepr::Wtf8` + `as_str_opt`; `as_str()` gains the assert. The fence is now closed: **UB is gone tree-wide**; un-routed consumers panic loudly instead.
3. `ap-obj/ops.rs` — `to_str`.
4. `ap-parse/surrogates.rs` + `lib.rs` — side table; AST stops holding WTF-8; delete unsafe #2.
5. `ap-parse/lowering.rs` — `wtf8_lit`.
6. `ap-ir` — `LitWtf8` (+ dump/walk/verify).
7. `ap-bytecode` — `Const::Wtf8`.
8. `ap-codegen-native` — `ConstValue::Wtf8` + `apjit_h_const_wtf8` (removes today's `SystemError`).
9. `ap-codegen-wasm` — interned bytes.
10. `ap-run` decoders → `Wtf8Bytes`; call sites wrap `from_wtf8`.
11. `ap-run` consumers: json, format, print/stdout, encode/decode method arms, `chars()`-based methods.
12. Pins (below), then the full recheck batteries.

Steps 1–10 are leaf A; 11–12 (plus its own pins) is leaf B.

#### 4.4 Pins (each must be RED before its leaf, GREEN after; stdout + rc byte-exact vs 3.14.7)

| # | Probe | Expected (PROBE) |
|---|---|---|
| 1 | `json.dumps('\ud800')` | `'"\\ud800"'` |
| 2 | `json.loads(json.dumps('\ud800'))` | `'\ud800'` |
| 3 | `json.dumps('\ud800', ensure_ascii=False)` then `repr` | `'"\\ud800"'` (1-char payload, not escaped) |
| 4 | `json.dumps({'\ud800':1})`, `sort_keys=True` over `{'b':1,'\ud800':2}` | `'{"\\ud800": 1}'`; `'{"b": 1, "\\ud800": 2}'` |
| 5 | `'\ud800'.encode('utf-8','surrogatepass')` | `b'\xed\xa0\x80'` |
| 6 | `b'\xed\xa0\x80'.decode('utf-8','surrogatepass')` | `'\ud800'` |
| 7 | `b'\xed\xa0\x80'.decode('utf-8','surrogateescape')` | `'\udced\udca0\udc80'` |
| 8 | `'\udcff'.encode('utf-8','surrogateescape')` | `b'\xff'` |
| 9 | `'\ud800'.encode('utf-8')` | raise `UnicodeEncodeError: 'utf-8' codec can't encode character '\ud800' in position 0: surrogates not allowed` |
| 10 | `codecs.lookup('ascii').encode('\ud800','surrogatepass')` | raise `... 'ascii' codec can't encode character '\ud800' in position 0: ordinal not in range(128)` |
| 11 | `len(format(5,'\ud800>5'))`, `repr` | 5, `'\ud800\ud800\ud800\ud8005'` |
| 12 | `print(format(5,'\ud800>5'))` | raise `UnicodeEncodeError: ... can't encode characters in position 0-3: surrogates not allowed` (rc 1) |
| 13 | `len(rf"\ud800")` | 6 (already fixed; must stay) |
| 14 | `len('\ud800')`, `ord('\ud800')`, `chr(0xd800)` | 1, 55296, `'\ud800'` |
| 15 | `repr('\ud800')`, `ascii('\ud800')` | `"'\\ud800'"` both |
| 16 | `sorted(['\ud800','\uffff','a','\U0001f600'])`, `hash`/dict-key lookup | `a, \ud800, \uffff, \U0001f600`; lookup hits |
| 17 | `'ab\ud800cd'[2:4]`, `[2]`, `[-3]` | `'\ud800c'`, `'\ud800'`, `'\ud800'` |
| 18 | `'\ud800'.encode('utf-16','surrogatepass')`, `utf-32` | `b'\xff\xfe\x00\xd8'`, `b'\xff\xfe\x00\x00\x00\xd8\x00\x00'` |
| 19 | literal `x="\ud800"` in a JIT-hot function, `len(x)` | 1 (today: `SystemError` from `runtime.rs:647`) |
| 20 | regression: recheck1/recheck2 batteries + `ap-conform` stdlib slice, byte-identical | zero new DIFF rows |

#### 4.5 Leaf split (2 leaves, sequential)

| Leaf | Scope | Est. edit points | Exit condition |
|---|---|---|---|
| `02-surrogate-repr-land-a.md` | steps 1–10: byte carriers, fence, side table, IR/bytecode/native/wasm nodes, decoders | ~82 / 17 files | surrogate strings can be created, `len`/`ord`/`chr`/`repr` correct, json/format/print/methods raise the fence panic (not UB); pins 5,6,7,13,14,15,16,18,19,20 green; corpus byte-identical |
| `02-surrogate-repr-land-b.md` | step 11: json dumps/loads, format spec (fill as code point), stdout encoder, `str.encode` arms, `chars()`-based methods | ~30 / 6 files | pins 1–4, 8–12, 17, 20 green; fence panic unreachable on the pinned corpus |

#### 4.6 Known gaps and follow-ups (must be filed, not silently accepted)

1. **`re` over surrogate text** (`sre.rs` `Vec<char>` engine): will hit the fence panic, not UB. Needs a `Vec<u32>` engine — a separate campaign.
2. **`as_str()` is a runtime assert, not a compile-time guarantee.** Flipping it to `Option<&str>` across 714 sites is the endgame but exceeds a 2-leaf budget; file it as the follow-up that removes the last loud-failure path.
3. **`ast.dump`/`compile(...,PyCF_ONLY_AST)`** will show `\ufffd` for a literal whose source had `\ud800` (the AST must stay ruff-valid). Documented divergence, `ap-parse` entry design.
4. **`str.encode` route ambiguity** (`methods.rs:2165` vs the `codecs` arm at `builtins_modules.rs:1360`): **UNVERIFIED** which wins; leaf B must pin the observable result, not the route.
5. **Release-build behaviour of today's `chars()` over WTF-8** is **UNVERIFIED** (no cargo lane); the argument rests on the `str` invariant, not on an observed corrupt output.

#### 4.7 Corrections to the orchestrator's plan

- `plans/.../02-surrogates/orchestrator.md:18-19` places `from_utf8_unchecked` in `ap-parse/src/surrogates.rs`; `crates/ap-obj/src/wtf8.rs:57` is the second, and it is the one every runtime value flows through.
- `orchestrator.md:57-58` says `f"{5:\ud800>5}"` should raise `UnicodeEncodeError`. **PROBE**: evaluation succeeds and yields `'\ud800\ud800\ud800\ud8005'`; only `print()` of it raises. The pin must assert the 5-code-point value, and a separate pin asserts the print error.
- `orchestrator.md` lists options (a)/(b)/(c); (a) is *today's* code (unsound), not an option, and the missing axis is the `String`-vs-bytes container, which is what §3 above decides.
- `dict.rs:934-935`'s rationale comment is factually wrong (surrogate bytes sort *below* astral, not above); the code is right either way.