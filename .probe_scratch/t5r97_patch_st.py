import os, sys
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/state.rs")
s = open(p).read()

# Seed [walk_meta+0x3b8] := base+pylong_arrtype — gated APX_CE_R97_SCALARTYPE.
# Insert right after the R85 type_num wire block (after its closing brace
# which ends with the SHELLTYNUM env check block).
anchor = """            // Pack's second hop: slots[0x30] = setitem. Seed it from the"""
seed = """            // gh #600 R97 — THE WALK-SHELL scalar_type WIRE
            // (APX_CE_R97_SCALARTYPE, default-OFF). The census-extended
            // probe-site decode: _discover_dtype_from_pyobject's FIRST
            // probe is `ldr x1,[obj+0x8]; ldr x8,[x2,#0x3b8]; cmp;
            // b.eq accept` — the IDENTITY compare between the OBJECT's
            // ob_type and [meta+0x3b8] scalar_type. On the shell meta
            // the +0x3b8 word reads 0 (alloc_zeroed; the R89 census
            // proved in-range per-family words only on numpy's OWN
            // metas). On real numpy the family metas carry their
            // SCALAR ARRTYPE statics there (float32's =
            // PyFloatArrType_Type — census live-read this round). The
            // shell serves the LONG family (its +0x3a8 singleton IS
            // the LONG static, the R16 face) — seed its +0x3b8 with
            // the same family's scalar arrtype static
            // (base+pylong_arrtype, want[1], the R78 seed source).
            // Probe-before-STORE; never clobber a wired word.
            if std::env::var_os("APX_CE_R97_SCALARTYPE").is_some() {
                let cur8 = unsafe { std::ptr::read_unaligned((walk_meta + 0x3b8) as *const usize) };
                if cur8 == 0 {
                    let st = base + (numpy_image::pylong_arrtype());
                    if st > 0x10000
                        && unsafe { crate::state::probe_store_u64(walk_meta + 0x3b8, st) }
                    {
                        if std::env::var_os("APX_CE_R97_TRACE").is_some() {
                            eprintln!(
                                "[r97] walk-shell scalar_type wire: walk_meta={walk_meta:#x} +0x3b8 0 -> {st:#x}"
                            );
                        }
                    }
                }
            }
            // Pack's second hop: slots[0x30] = setitem. Seed it from the"""
assert anchor in s, "anchor missing"
s = s.replace(anchor, seed, 1)
open(p, "w").write(s)
print("state.rs scalar_type wire patched OK")
