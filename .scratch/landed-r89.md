# R89 landed - the R88 "pointer-class garbage" premise DISPROVED; the tnum seed face landed inert (2026-12-28, main @ 870bc745)

Landed 870bc745 (cherry-picked 7cb6ef88, linear, fmt-clean, push
verified). Verified: default posture clean named-wall TypeError
(unchanged).

## The round's headline: another DISPROOF with a whole-image census
The R88 "pointer-class garbage at [meta+0x3b0]" premise is DISPROVED:
R88's census mislabeled +0x3b8 (scalar_type) as type_num. With the
indices corrected (md[1]/md[2]/md[4] = +0x3b0/+0x3b8/+0x3c8), the live
A/B at the InitializeCasts-time exec-FAIL seam proves the real
[meta+0x3b0] words read IN-RANGE (per-family 0x0..0x14) on every meta -
there was never pointer-class garbage to repair. A whole-image +0x3b0
store census (stock .so disasm) names only @0x1082dc (the -1 sentinel)
and @0x108788 (the legacy branch, str w8 from descr+0x1c) - no garbage
writer exists.

## Landed (env-gated default-OFF, live-proven correctly INERT)
The per-family tnum seed face (APX_CE_R89_TNUMSEED: value from
descr+0x1c, the same source as the wrap's legacy-branch store @0x108788;
probe_store_u32; pointer-class gate; hooked pre-exec + exec-fail) - 0
seeds live (nothing to repair), which moots the constant-seed Class-X
hazard.

## The remaining wall (re-named to the next seam)
The numeric_cast TypeError persists with every input now proven
correct/in-range: DescrFromType cell table resolves per-w descrs, leg
metas in-range, [dt_slots+0x68] holds real empty PyDicts, castfn-window
string rows carry real fn pointers, numeric rows are 0 exactly as on the
healthy oracle. R90 priced: the raiser is FromSpec_int @0xd7908 (flags
bit2 + [method+0x60]==0); the remaining suspect is the WSR fill callback
@0xe9034 (slot ids 5/6/7/20 into the stack spec rows) - trace which row
feeds [method+0x60] and why it stays 0. The corrected census face (kept
in the commit) is the diagnostic.

Battery 108/0; .so stock. Cleanup done (41G free).

## R90 priced
Trace the WSR fill callback @0xe9034 (slot ids 5/6/7/20) - which row
feeds [method+0x60] and why it stays 0. The corrected census face is the
diagnostic.
