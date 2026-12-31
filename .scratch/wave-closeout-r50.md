# Wave closeout - T5 R50 + T3 CI wiring + T7 walls (2026-12-24)

Three lanes landed on main (all verified first-hand by the orchestrator on
fresh builds of the pushed tips):

## T5 R50 - gh #600 head wall CLEARED (9a73a9ad)
- The slot-wrapper rich-comparison face landed: tp_richcompare@0xc8 walk
  (probe-before-deref, R52-hardened), BuiltinFn-kind
  numpy.slotwrapper.<name> markers, class/instance/operator dispatch,
  measured 3.14.7 can_cast semantics, short-alias descr resolution.
- VERIFIED LIVE on the pushed tip: numpy import advances PAST __ge__ to
  the numerictypes scalar band (`type object 'numpy.float16' has no
  attribute 'as_integer_ratio'` - the next named stop, matching the leaf's
  bytes on release AND debug).
- Gates: R50 pin 11/11, numpyexec 11/0, strdtype 11/0, addtype 10/0,
  dtypes band 17==17, zero signal exits, fmt-clean.

## T3 CI wiring - gh #598 GREEN infrastructure (c22dc68b)
- tests/t03_hermes_chat/: the S0-S5 ladder as a repeatable pytest
  differential (corrected S0 probe, self-contained offline staging,
  in-suite fencing, gh #574 linux skipifs, landing-sha pin).
- Verified: 2 consecutive green runs on main post-landing (4 passed).
- GREEN definition progress: macOS leg repeatable; CI accrual + ubuntu
  leg (gh #574) remain.

## T7 rich walls - gh #602 now 15/16 (39c32434)
- Fixed: mmap module face, type.__call__ lexer-call face, pretty
  dataclass truncation (instance __new__ face + str.format attr path).
- Verified: gh602 pin 14/14 on main, stdlib 60/60.
- Remaining: case 15 renders correct bytes but hangs in a generator
  render loop (content-sensitive; priced, not pinned - would hang CI).

## Cleanup
- Leaf worktrees removed (t3ci, t7walls, t5r50, t5r50-prefix); branches
  deleted (fix/598-ci-wiring, fix/602-rich-walls, fix/t5-r50); leaf
  target dirs reclaimable: /Volumes/tmp/aptarget/{t5r50,t3ci,t7walls}.

## Next walls (owner-gated queue)
- #600: numerictypes band (float16 as_integer_ratio - the R52-gate saw
  this exact stop; the R50 face pattern extends).
- #602 case 15: generator-render hang (gh #538-adjacent).
- #598: CI green accrual + gh #574 ubuntu leg.
