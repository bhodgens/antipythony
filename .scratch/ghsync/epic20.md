## 2026-12-17 triage pass (stretch-ladder campaign, tree `plans/stretch-ladder-202612/` @ branch stretch-ladder-202612)

Sub-issues re-verified against trunk `ce85c1ef`. Dependency order UPDATED (supersedes the 2026-11-26 order in the body):

- gh #443 CLOSED - t3chat re-score landed: S0/S1/S3/S4 GREEN. Residual walls split to #445/#446.
- gh #439 RETITLED - the 47-symbol S2 delta is LANDED (all 48 names export today; sibling leaves NEXT-S2-BUFFER/CAPSULE/SLICE3 closed it before this epic triaged). Issue now tracks residual buffer SEMANTICS (bf_getbuffer slots / N-D / copy posture).
- gh #444 NEW (T5 head wall): PEP 489 multi-phase init registration for dlopen'd extensions - torch AND numpy chains both stop here now, NOT on symbols. This supersedes "full Plan 10" as T5's gate.
- gh #445 NEW (T3 S5 wall): dataclasses `_FuncBuilder.add_fns_to_class` field loss (rich ConsoleOptions.max_width) - likely shares the root with the S2 trace tail in #437.

New order to gates:
1. T3: #437 + #445 (dataclasses field-loss + re-entrant import seams - wave-1 leaves scoring both now), #446 minor.
2. T4: #438 (staged build order in the 2026-12-17 comment: stage 0 is a ONE-LINE version pin 2.50.1->2.50.5; stage 1 pure-py restructure; stages 2-3 validator face).
3. T5: #444 first, then #439 residual slices (numpy chain needs buffer semantics before torch does, per the S2 survey section 3).

Wave-0/1 evidence: `.hermes/audits/2026-12-17-stretch-ladder/` on branch (survey anchors, 443 verdict, 438 enum, 439 S2 survey).
