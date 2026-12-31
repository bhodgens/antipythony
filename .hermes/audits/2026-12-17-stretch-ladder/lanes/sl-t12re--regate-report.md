# T1/T2 re-gate report — campaign tip a85f93c7 (lane sl-t12re, 2026-12-18)

TL;DR verdicts:
- **Conformance corpus**: reference self-check **257/257 = 100%** (exact leaf-10 match). Our tip release binary vs live reference: **244/257**. A/B vs old base binary (ce85c1ef, docsperf): 12 shared (pre-existing), **1 NEW campaign regression** (s026 union equality), 1 case base-red→tip-green (s020).
- **T2 pytest gate**: **NOT REPRODUCIBLE** on this machine, on EITHER binary (tip and base hang identically at `collecting ...`) → no campaign-attributable red; gate UNVERIFIED this round. Root blocker: the gate harness was never committed and the W112 staging tree it used is gone (see §Harness gap).
- **T1 scrapy gate**: **RED at tip — NEW failure mode**: `import scrapy` **deadlocks** (was a fast graceful AttributeError on base). Full crawl byte-compare unreachable. Draft issues filed below.

Binaries (both sha-current, built in-lane at a85f93c7; load-checked <9 before build):
- tip: `/Volumes/tmp/aptarget/sl-t12re/{debug,release}/antipythony` (+ ap-conform)
- base: `/Volumes/tmp/aptarget/docsperf/release/antipythony` (Dec 17, pre-campaign)

## 1. Conformance corpus (257 cases)

Commands (run from worktree root):
```
/Volumes/tmp/aptarget/sl-t12re/release/ap-conform run \
  --corpus 'tests/corpus/<fam>/*.py' --impl /opt/homebrew/bin/python3.14 --json
# fstrings glob: tests/corpus/fstrings/cases/*.py
# ours:  --impl "/Volumes/tmp/aptarget/sl-t12re/release/antipythony run"
# base:  --impl "/Volumes/tmp/aptarget/docsperf/release/antipythony run"
```

| family | ref self-check | tip vs ref | base vs ref | NEW at tip | base-only (fixed) |
|---|---|---|---|---|---|
| values | 53/53 | 53/53 | — | — | — |
| classes | 33/33 | 30/33 | 30/33 | — | — |
| exceptions | 20/20 | 18/20 | 18/20 | — | — |
| gc | 20/20 | 20/20 | — | — | — |
| stdlib | 55/55 | 49/55 | 49/55 | **s026_typing_runtime** | s020_inspect_basics |
| threading | 22/22 | 21/22 | 21/22 | — | — |
| tier1-transparency | 19/19 | 19/19 | — | — | — |
| fstrings | 35/35 | 34/35 | 34/35 | — | — |
| **TOTAL** | **257/257** | **244/257** | **245/257** | 1 | 1 |

Shared pre-existing reds (identical diffs on both binaries): c002, c030, c031, e002, e014, f33, s016, s025, s036, s047, tb001, T109.
Artifacts: `.scratch/t12re/conform-{ref,ours,base}-*.json`.

### Regression detail: s026_typing_runtime (NEW campaign-introduced)
`typing.Optional[int] == typing.Union[int, None]` → **False** at tip (True on base AND oracle 3.14.7). Discriminating matrix: same-mint-path union pairs still compare True (`Union[int,None] == (int|None)` True); `__args__` are `is`-identical and tuple-equal; `type(x) is type(y)`; repr byte-identical. Bisected to the #467 union-eq arm (`eeb66b83`): the new early-return in `eval_compare_body` compares `slice_parts` only and `_Union` Namespace values minted via the Optional/vendored path park arms elsewhere (slice_parts empty) → len mismatch → False. The pre-fix generic values_eq fallthrough (which worked) is bypassed whenever both names match `_Union`. Existing pins (union_fwdref 15/0, union_member_identity 13/0) only compare same-path mints; s026 is report-only in the battery → slipped through.
→ Draft: `.scratch/t12re/issue-union-eq-optional-regression.md`

## 2. T2 pytest gate

Harness per AGENTS.md/HANDOFF (plain_driver form): `pytest.main(["-v","test_gate.py"])`, default config, expected `1 failed / 1 passed / 1 skipped`, MAIN_RC 1, zero INTERNALERROR, byte-compare vs CPython arm.
- **Oracle arm GREEN**: `/opt/homebrew/bin/python3.14` + uv-staged pytest 9.1.1/pluggy 1.7.0/iniconfig 2.3.1/packaging 26.3 → exactly `1 failed, 1 passed, 1 skipped`, MAIN_RC 1 (`.scratch/t12re/oracle_t2.txt`).
- **Fixture matrix (oracle)**: tmp_path (+isolation), monkeypatch(setenv/setattr/raises), generator fixtures (setup/teardown order), module-scope, parametrize(+ids): **11/11 pass** (`.scratch/t12re/oracle_fixtures.txt`).
- **Ours (tip) arm**: import level + `pytest.main(["--version"])` → `MAIN_RC 0` OK on tip AND base release. The run-phase (collection) **hangs at `collecting ...` on tip (release AND debug), and hangs identically on the base binary** — same `__psynch_mutexwait` stack under importer exec. Because base reproduces it, this is NOT campaign-attributable; it is this fresh staging tree + current runtime combination (the historical gate ran against the old `~/.cache/antipythany/site-packages` tree, which no longer exists — verified).
- Verdict: **UNVERIFIED / blocked by harness loss** (below). No T2 regression signal; do not claim T2 green at this tip.

## 3. T1 scrapy gate

Per docs/t1-gate.md + docs/t1-attempt.md recipe: full pure-p staging rebuilt (`uv pip install --target ... --no-deps` pin-by-pin, zope.interface 8.4 with the `_zope_interface_coptimizations.so` + `.pth` stripped → `.scratch/t12re/stage-scrapy`, joined via `ANTIPTYHONY_PATH`).
- **Oracle leg GREEN**: CPython 3.14.7 + full scrapy staging runs the rebuilt CrawlerProcess file:// spider to `HARNESS-DONE` rc=0 with items.jsonl byte-matching the docs/t1-gate.md pin shape (ALPHA WIDGET/BETA GADGET/GAMMA GIZMO/SUMMARY count=3; URLs differ only by my scratch path).
- **Ours (tip)**: `import scrapy` **DEADLOCKS** — zero CPU progress, worker parked in `__psynch_mutexwait` under `importer::import_module_inner → exec_compiled → interp exec_block`; reproduced 3x with timeout rc=124; ladder shows stall at the first scrapy submodule exec (twisted alone OK).
- **Ours (base)**: fast graceful `AttributeError: 'object' object has no attribute 'origin'` in vendored argparse.py:1832 `_prog_name` (rc=1, ~40s) — i.e. the documented W112-era crawl environment (older vendored argparse + `--no-cache` CLI staging + the W112 LocalWeakReferencedCache shim state) is not recoverable from the committed tree, and the gate is red pre-existing too. But tip turns fast-fail into a **hang** → classified campaign-introduced failure-mode regression (suspect the #468 descr-mutex / #470 attr-set-slot reentrancy family on module-import paths).
- CrawlerProcess leg on tip: NOT ATTEMPTED beyond import (import itself hangs; the "pre-parse ~190s" leg cannot start).
→ Draft: `.scratch/t12re/issue-t1-scrapy-import-deadlock.md`

## 4. Harness gap (process finding, recommend an issue)

The task brief says "the scrapy harness + pytest gate runners are committed" — **they are not**. Exhaustive search (tests/, scripts/, crates/*/tests, git log --diff-filter=A for test_gate.py/plain_driver.py/bridge-e6.py/spider.py): zero hits; the gate artifacts lived in /tmp during the W112 campaign (NEXT-STEPS-W112.md references /tmp/w110_t2drv_trap2.py, /tmp/w112_t2fix/plain_driver.py, /tmp/t1/spider.py) and the staged site-packages under ~/.cache/antipyth{any,ony} are deleted. docs/t1-gate.md's "Compare: diff /tmp/t1/items_cpy.jsonl" cannot be replayed by anyone without /tmp/t1. I reconstructed equivalent harnesses in `.scratch/t12re/` (plain_driver.py, test_gate.py, fixture matrix, t1ladder/spider.py + oracle staging) — all reproducible, exact commands in the artifact headers above. Recommend committing the T1/T2 gate drivers + a `scripts/t1_gate.sh`/`scripts/t2_gate.sh` so these gates are re-runnable (this lane's reconstruction is uncommitted per brief).

## 5. Red classification summary

| Red | class |
|---|---|
| s026_typing_runtime union-eq | **campaign-introduced regression** (eeb66b83 / gh#467 arm) — drafted |
| `import scrapy` deadlock at tip | **campaign-introduced failure-mode regression** (fast-fail → hang; base-repro'd non-hang) — drafted |
| pytest collection hang (tip AND base) | pre-existing/environmental (new staging + current runtime); NOT campaign |
| 12 shared corpus reds (c002/c030/c031/e002/e014/f33/s016/s025/s036/s047/tb001/T109) | pre-existing (base-identical diffs) |
| T1 crawl gate un-reproducible | harness/staging loss (see §4) |

## 6. GO/NO-GO (re-gate contract)

**NO-GO clean**: the older T1/T2 byte-compare gates do NOT hold at a85f93c7 in re-runnable form (T1 hangs at import on tip; T2 un-reproducible on either arm), and the corpus shows exactly one new campaign-attributable regression (s026). The campaign's disclosed evidence (integration-10 report) is intact — reference self-check 257/257 reproduced exactly — and net corpus movement vs base is +1 fixed / +1 broken. Cheapest path to re-green: (1) fix the #467 union-eq arm fallback (draft has two candidate shapes), (2) T1 import-deadlock leaf starting at the descr/attr-set mutex family, (3) commit the gate harnesses.

## Files created (all under .scratch/, nothing committed, tree clean at a85f93c7)
- `.scratch/t12re/regate-report.md` (this file)
- `.scratch/t12re/issue-union-eq-optional-regression.md`
- `.scratch/t12re/issue-t1-scrapy-import-deadlock.md`
- Harnesses + artifacts: plain_driver.py, drv2.py, smoke_driver.py, t1_smoke.py, t1ladder.py, t1ladder2.py, test_gate.py+matrix (t2proj/), spider.py+page.html (t1proj/, t1proj-ref/), stage-pytest/, stage-cpy-oracle/, stage-scrapy/, stage-scrapy-cpy/, conform-*.json, *_t2_*.txt, t1imp_*.txt, u5–u13.py (union-eq minimals), s026_*.out
