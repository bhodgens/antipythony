# R124 landed - THE NUMPY-OK MILESTONE: stock-env numpy 2.4.3 import
(clean, zero APX_CE_*) via the minimal 11-face default-ON set (2026-12-30,
main @ 89d32d532)

Landed 89d32d532 (cherry-picked 42e11ca42 from fix/t5-r124, linear,
fmt-clean, gh650 15/0 + gh655 20/20 re-verified, push verified).
**Orchestrator-verified first-hand on the landed tree: stock env (zero
APX_CE_*) imports numpy 2.4.3 - NUMPY-OK, DTYPES 52, DONE.**

## THE MINIMAL SET (11 faces, every member single-drop load-bearing)
R103_SCALARCLASS, R63_WRITABLE_DESCR, R105_WRAPMIRROR, R106_SCALARRESULT,
R108_FILL, R112_COPYTO, R113_UFUNCCALL, R116_SHAPEWIRE, R115_VECWIRE,
R119_INSTANCE, R122_MATMUL - bisected from the 31-face all-faces posture
by greedy elimination + interaction back-off (R121_METHODSELF/ROWVIEW
dropped from the 13-set; bulk-drop exposed an R105 interaction requiring
it back). Per-face A/B bytes recorded (minus-R103 = the :821 wall; minus
R63/R105 = RC=139; minus R106 = the str/object TypeError; minus R108/R112
= dot returns 0.0; minus R113 = not-callable; minus R116 = matmul
needs-0-dims; minus R115 = RecursionError; minus R119 = heaptype-dot;
minus R122 = the :878 @ TypeError).

## THE MECHANISM
New crates/ap-ce/src/chain_gates.rs: r124_gate_on(var) - env absent =>
ON, explicit APX_CE_<NAME>=0 => OFF (opt-out kept for A/B). 24 gate sites
flipped across ap-ce + ap-run. Three live-proof iterations (the inverted
absence=OFF helper proven by the =1/=0/absent triple; 8 missed sites
found by full re-grep; the third build passed the identity check and the
stock run went NUMPY-OK).

## VERIFICATION
- 12/12 consecutive clean fenced STOCK-env (zero APX_CE_*) NUMPY-OK
  probes - the >=10 honesty bar MET with the stock posture (the R121b
  env-laden lesson applied).
- Full #600 chain 10/10 suites GREEN 110 tests, all stock default.
- dtypes band 17==17 oracle-exact 5/5 stock runs; version banner
  NUMPY-OK 2.4.3 stock; numpy .so re-verified 700142ac (campaign copy
  AND stock venv identical).

## Beyond-sanity compute depth NOT claimed
x.sum() garbage 5.3e-315 in some reduced postures; R121b walls unchanged
(keepdims/prod/astype + the m.sum() scalar-decode face is gated outside
the minimal set). R125 priced: the remaining compute depth under the
minimal set.

## CRITICAL census invalidation recorded
All /tmp/r123p binary probes were poisoned - those binaries embed
vendored_stdlib paths under the DELETED t5r123 worktree (vendored execs
fail silently). A wrong-earlier-wall artifact, not a real wall.
