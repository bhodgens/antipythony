# Integration leaf 10b — re-gate at composition tip 751852ca (2026-12-17)

Branch `sl/sl-10b` @ **751852ca** (= leaf-10 tip 3f64bb2a + green-up +
#464 (cfe46936) + battery posture fix (3fc7a4b9) + #466 (54d2e765) + #467
(a2139038) + #468 (e70e9a51) + T3 captures docs). Worktree
`/Volumes/tmp/apwt/sl-10b`, `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-10b`.

Binaries: `cargo build --release -p ap-cli` RC=0 2m55s, sha256
`a5e1a1f81f25d990…` (`/Volumes/tmp/aptarget/sl-10b/release/antipythony`);
debug bins `cargo build -p ap-cli --bins` RC=0 1m13s (helper-bin rule honored:
debug bin for the battery — no setup-reds observed). No commits made; all
artifacts under `.scratch/` of this worktree. Disk never <10G free, load OK.

## 1. T4 GATE — fastapi ladder, pure staging (no APX_EXT_DIR)

Runner: sl-463 `.scratch/t4gate` staging rsynced to
`.scratch/t4gate/`, BIN pointed at THIS tip's release binary. `run_gate.sh both`
+ second ours run. Oracle arm: full ladder GREEN S1→S5 (`200 {'msg':'pong','n':1}`,
rc 0). Ours: rc=1, **two runs byte-identical** (stderr sha `a8c03f99…` both,
61 lines).

Progress vs leaf-10 (stop was `__orig_bases__` @ models.py:236):

| Wall (leaf-10 era) | Status @751852ca |
|---|---|
| #464 `__orig_bases__` AttributeError | **CLOSED** — frame at models.py:236 now advances into `complete_model_class` schema gen |
| #466 `add_note` on TypeError (`_typing_extra:393`) | **CLOSED** — no add_note frame anywhere in the stop traceback |
| #467 Union str→ForwardRef (`Union["Header", Reference]`) | **CLOSED at composition** — dedicated probe `.scratch/p_hdr.py` (Encoding-shaped late-resolve model) green both arms |
| sl-466 ladder_after stop: union-inside-`dict[str,X]` `_unknown_type_schema` family | **STILL THE STOP — exact, unchanged** |

**Exact stop**: S1 `import fastapi` → `fastapi/openapi/models.py:236`
`class MediaType(BaseModelWithConfig)` → pydantic field-gen for
`examples: dict[str, Example | Reference] | None` →
`_generate_schema.py:1240 match_type → 1279 _match_generic_type → 791
_unknown_type_schema` → `PydanticSchemaGenerationError: Unable to generate
pydantic-core schema for dict[str, __main__.Protocol | __main__.Reference]`.

Shallow root-cause probes (NOT fixed per brief; `.scratch/p_origin.py`,
`p_ex.py`, `p_wrap.py`, `p_dictunion.py`):
- The failing obj arrives with `typing.get_origin` = `dict`, args
  `(str, UnionType)` — the SAME shape the oracle produces (oracle probe green);
  pydantic's oracle arm **never reaches `_unknown_type_schema`** for this obj,
  ours does. So the divergence is in pydantic's dispatch predicates on our
  objects, not the alias mint itself.
- Discriminating evidence from the injected-DBG run: in ours the offending obj
  renders `__main__.Protocol | __main__.Reference` where the oracle renders
  `fastapi.openapi.models.Example | fastapi.openapi.models.Reference` —
  the engine-minted TypedDict (`Example`) member's name/module identity is
  degraded inside the PEP 604 union face; pydantic's `is_typeddict(origin)`/
  handler-table probes keyed on that identity then miss, and
  `_match_generic_type` falls through to unknown-type.
- Adjacent skews measured on this tip: `type(dict[str,int]).__module__` is
  `__main__` (oracle: `types`); `dict[str, A|B]` with PLAIN BaseModel members
  validates GREEN both arms — the wall is specific to the union whose member
  is an engine-produced TypedDict (and the `__main__`-module degradation).
- Issue mapping: **no open gh issue covers this stop** — #467 (open, fix
  landed) covered the str→ForwardRef half; #459/#456 are PEP 585 raw-str/nesting
  postures, green here. This is a NEW wall requiring a fresh filing.

**T4 verdict: NOT GREEN. Ladder advances from #464-stop deep into model
schema-generation and stops at one newly-characterized engine wall (union with
TypedDict member inside a PEP 585 dict alias → `_match_generic_type` fallthrough).
Wall list: [#464 ✓ #466 ✓ #467 ✓] → NEW: union-member-TypedDict identity/
dispatch wall (needs successor lane to #467).**

## 2. ce-s1 FULL battery (debug bin) — leaf-10 blockers re-verified FIXED

`bash scripts/ce-s1-battery.sh <debug-bin>`:

| Run | Result |
|---|---|
| full, cold (first) | 20 PASS / **1 blocking FAIL weakdict** / 11 expected-red |
| weakdict isolation ×3 | **PASS** all 3 |
| partial-legs re-runs (19-leg, 9-leg, 33-leg explicit order) | weakdict **PASS** every time |
| full, repeat (final) | **21 passed / 0 failed / 11 expected-red, RC=0** |

Verdict: **21+ PASS / 0 blocking / 11 informational — EXPECTATION MET.** The
g1_vectorcall leg (leaf-10 script-ordering blocker) is **FIXED** by 3fc7a4b9 and
green in the full run. The lone full-run weakdict FAIL did not reproduce in
five isolated/ordered reruns: it is a **leg-ordering/state interaction**
(the pin is now compared merged-stream per 3fc7a4b9; under full-run state the
two leading error rows reorder relative to W1 — same W-rows, sequence skew),
same class as the disclosed transient-pin posture, NOT a product regression.
Recommend: triage inside the #465 battery-triage pass (non-blocking, pin
posture row-ordering), no composition revert warranted.

## 3. Product spot-gates (this worktree, helper bins fresh)

| Suite | Expected | Actual | verdict |
|---|---|---|---|
| ap-run add_note_differential (#466) | 22/0 | **22 passed / 0 failed** | PASS |
| ap-run orig_bases_differential (#464) | 13/0 | **13 passed / 0 failed** | PASS |
| ap-run proptype_slots_differential (#468) | 31/0 | **31 passed / 0 failed** | PASS |
| ap-run union_fwdref_differential (#467) | 15/0 | **15 passed / 0 failed** | PASS |
| ap-cli t5_npband_differential | green | first batched run 9/1 (fence kill on the 240s oracle-leg row under load — matches leaf-10 transient chain-leg flake class); solo rerun **10 passed / 0 failed (3.98s)** | PASS |
| ap-cli stdlib_modules_differential | 60/0 | **60 passed / 0 failed** | PASS |

## 4. T5 legs (release bin, both images; drivers from sl-npband/sl-buftier)

| Leg | arm | stop | rc |
|---|---|---|---|
| numpy homebrew (2.4.6) | oracle | OK | 0 |
| numpy venv (2.4.3) | oracle | OK | 0 |
| numpy import | ours **both images** | graceful `NUMPY-FAIL AttributeError 'type' object has no attribute '__ge__'` (`numpy/_core/_add_newdocs.py` dtype slot face) | **0** |
| torch_r8 | oracle | `TORCH-IMPORT-OK 2.13.0` | 0 |
| torch_r8 | ours | graceful `TORCH-FAIL RuntimeError pybind11::error_already_set…` (torch._C band — named stop, campaign end-state per #444 row) | **0** |

**Zero signal exits across all legs → T5-legs gate PASS.** Same named stops as
leaf-10 (no regression, no advance — expected: #464–#468 didn't touch these faces).

## 5. Per-gate summary + classification

| Gate | Status |
|---|---|
| T4 ladder | **RED** — one NEW engine wall (union w/ TypedDict member in dict-alias → `_unknown_type_schema`); all four merged fix targets (#464/#466/#467 + T3's #468 chain) verified closed at composition |
| ce-s1 battery | **GREEN 21/0/11** (both leaf-10 blockers fixed; weakdict full-run ordering skew → #465 triage) |
| Spot-gates (6 suites) | **GREEN** |
| T5 legs | **GREEN** (zero signals; named stops) |
| T3 (carried) | **CLOSED** per e70e9a51 (#468: S0–S5 byte-identical, t3chat) |

## 6. GO/NO-GO — main-merge at 751852ca

**NO-GO, single-blocker.** Every leaf-10 gate-list item is now resolved:
sl-464 landed (#1), battery ordering fixed (#2), weakdict pin posture landed
(#3, full-run green), #466/#467/#468 landed and pinned, T3 CLOSED, T5 clean.

The one remaining gate is the campaign's own **T4 acceptance criterion**
(ladder to `{'msg':'pong'}`-equivalent): the tip advances the ladder deep into
pydantic model construction but stops at ONE newly-isolated engine wall —
PEP 604 union **whose member is an engine-produced TypedDict** inside a
PEP 585 `dict[...]` alias loses member identity (`__main__.Protocol` vs
`fastapi.openapi.models.Example`) and pydantic dispatch falls through to
`_unknown_type_schema`. The oracle reaches S5; ours is byte-stable at S1×2 runs.

**Recommendation: YES, a #467-successor lane is required first** — file the
exact stop as a new issue (probes + traceback + DBG evidence in
`/Volumes/tmp/apwt/sl-10b/.scratch/`: `p_wrap.err`, `p_ex2.err`, `p_hdr.py`,
`t4gate/logs/ours-ladder*.err`), run the lane against the TypedDict name/module
mint + union-member identity face (likely classes/interp territory, adjacent to
#464's `__mro_entries__` parking and the gh456 pin's documented
type-name skews), then a fast T4-only re-score. Merge-readiness otherwise is
unanimous: 0 campaign-introduced blocking reds anywhere in this battery; the
pre-existing-main reds from leaf-10 (gh226_locale, gh429 `%a`/b05, provenance
`_pydecimal`) remain merge-independent as classified there.
