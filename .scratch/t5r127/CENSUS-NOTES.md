# R127 mid-round note 19 — A/B VERDICT (the honest table, clean runner)
#
## OFF (extended-6, SEEDWIRE absent), 3+5 runs stable:
##   m.prod 0.0 | mul.reduce a 0.0 | m.sum 0.0 | min.reduce 1.0 OK | max.reduce 4.0 OK
## ON (SEEDWIRE), 3+2+5 runs:
##   m.prod 0.0 | mul.reduce a 0.0 (4/5; 1/5 <foreign object>) | m.sum 0.0
##   min.reduce 1.0 OK | max.reduce 4.0 OK (the earlier foreign-object min/max
##   readings were the earlier rq.sh full-arm posture, not reproducible under
##   the clean runner)
#
## THE FACE VERDICT: SEEDWIRE ON is behavior-neutral for min/max under the
## honest runner (10/10 stable), and for mul it produces an OCCASIONAL
## different-shaped answer (1/5 foreign object — the seeded path surfacing
## a 0-d product whose decode falls to the synthetic). NOT oracle-exact on
## any op. The face is therefore INERT-to-noisy, not a fix: the gate stays
## OFF, the A/B hazard recorded, the code lands (default-OFF) with the
## census documentation.
#
## GATE FLIP: NOT MET (no op flipped to oracle-exact; no >=10-clean stock
## streak possible). The compute set stays where R126 left it. Deliverable:
## the census (the seed path named end-to-end with bytes), the two fix
## attempts census-priced and declined with bytes, the hazards recorded.
