## DUPLICATE RESOLUTION NOTE (the original R121 leaf vs the R121b salvage)

The original R121 leaf (fix/t5-r121 @ 17885668c, 10h22m runtime) reported complete with its own faces for the same instance-operations band. Resolution: **superseded by the R121b salvage (ae8290064) and NOT landed** - the diff vs current main showed it as a 1592-line deletion because its tree predated the stdres stdlib fixes (7bf09544d, +1449 lines) and the R121b salvage faces that landed in between. Landing it would have regressed both.

The band it covers (multi-axis reduce scalar decode, 2-D row-view, tp_iter) is fully landed via ae8290064. The leaf's independent census conclusions (the positional-None-axis 0-d product decode, the special_lookup iteration miss) corroborate the landed faces' design. Branch deleted; nothing lost.
