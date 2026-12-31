# Draft comment on gh #462 (do NOT file from this leaf — orchestrator posts)

Context: sl-ciwire landed the ce-s1 CI wiring (gh #453). This comment closes
the "Gate to wire after fixes" section of #462 and crosslinks the weakdict
rows now becoming enforced.

---

CI wiring landed (gh #453, leaf sl-ciwire): `scripts/ce-s1-battery.sh` now runs
the full tests/ce-s1 driver battery in the `rust` CI job via a new "ce-s1
driver battery" step — this closes the "Gate to wire after fixes" checkbox:
the weakdict differential and the g10_tp_new joint row are no longer
manual-only. Until your fix merges, both legs are listed EXPECTED-RED in the
battery (non-blocking, annotated in the job summary); when sl-regr lands #462,
remove `g10_tp_new` + `weakdict` from the script's `known_red_reason` case
table so they flip to blocking in the same merge — from then on, any recurrence of
the PrintEx swallow / pydict-clear watcher fire / token type_name regressions
goes red on the PR lane instead of silently living at tip for 18 days like
this one did (4e4e43ea → 60d37cd4).

---

(One-line version, if preferred: "The ce-s1 battery is now wired into CI (gh #453, `scripts/ce-s1-battery.sh` + ci.yml `rust` job); g10_tp_new + weakdict sit in its expected-red tier — drop those two rows from `known_red_reason` when this fix merges and the gate becomes enforced.")
