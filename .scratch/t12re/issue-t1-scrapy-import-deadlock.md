# [T1 RE-GATE] `import scrapy` DEADLOCKS at campaign tip (was graceful AttributeError at base)

Severity: T1 gate cannot even reach its crawl stage at `a85f93c7`; behavior
regressed from fast-fail to an infinite mutex deadlock.

## Evidence (release binaries, same machine, same 26MB pure-p staging)

Staging: `.scratch/t12re/stage-scrapy` (uv `--no-deps` pin-by-pin per
docs/t1-attempt.md recipe: scrapy 2.19.0, twisted 26.4.0, …, zope.interface 8.4
with `_zope_interface_coptimizations*.so` + `.pth` files stripped; joined via
`ANTIPTYHONY_PATH`).

```
# TIP a85f93c7 (/Volumes/tmp/aptarget/sl-t12re/release/antipythony):
$ timeout 500 env ANTIPTYHONY_PATH=.../stage-scrapy .../release/antipythony run t1_smoke.py
  -> NO output, rc=124 (timeout). Reproduced 3x (t1imp run, ladder run,
     single-import run). Worker thread frozen: 0:00 CPU growth over 20s+;
     sample shows main thread pthread_join, worker thread
     __psynch_mutexwait under ap_run::importer::import_module_inner /
     exec_compiled / interp exec_block chain. Import ladder stalls at the
     first `scrapy` submodule load (after `importlib.metadata` OK);
     `import twisted` alone is OK on tip.

# BASE ce85c1ef (/Volumes/tmp/aptarget/docsperf/release/antipythony), same command:
  -> FAIL scrapy AttributeError 'object' object has no attribute 'origin'
     at vendored argparse.py:1832 _prog_name (modspec.origin on a bogus
     module-spec) — graceful, rc=1, within ~40s.
```

So the T1 gate is red on BOTH arms (pre-existing argparse/modspec wall at
base; docs/t1-gate.md's green run used the older staged tree under the
`~/.cache/antipythany` site-packages + debug binaries from the W112 campaign).
BUT the tip turns that fast failure into a **hang** — a new deadlock class.

## Suspects

Same mutex-family churn merged since base: #468 `descr_mutex` held across
accessor calls (e70e9a51/dd62aac6 — documented deadlock fix for
self-referential properties; a NEW reentrancy path through module-import
attr-set would block forever), plus #470 attr_set slot intercept and #467
make_union_pub seam. The stack shows the waiting frame inside
`interp::exec_block` under importer exec (module body), not descriptors —
consistent with an attr-set/descr mutex taken twice on a module-import path
that base aborted earlier.

## Ask for owner leaf

Reproduce: `antipythony run t1_smoke.py` with ANTIPTYHONY_PATH=stage-scrapy
(two files: ladder probe in .scratch/t12re/). Expect: process makes zero CPU
progress; `sample <pid>` shows worker in __psynch_mutexwait. Fix should at
minimum restore fail-fast (no deadlock) on the argparse modspec row; then
chase the original `_prog_name` 'object' has no attribute 'origin' wall to
re-green the real T1 crawl gate.

## Provenance
- 2026-12-18 lane sl-t12re @ a85f93c7; artifacts .scratch/t12re/{t1imp_sl-t12re.txt, t1imp_docsperf.txt, lad_scrapy_tip.txt, lad_scrapy_base.txt, lad2_tip.txt}.
