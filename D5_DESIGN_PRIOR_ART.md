# D5 design prior art (salvaged from the wedged first D5 child's transcript, 2026-12-06)

The first D5 child completed its DESIGN phase (survey + emit-arm plan) but died
to provider retries before writing any code (tree clean, zero commits). This file
is its design, salvaged verbatim from its transcript tail (full text:
/private/tmp/d5_design_salvage.txt, 645 lines). Use as prior art - do NOT
re-derive; verify each decision against the code, then implement.

Key decisions it reached (verify, then implement):
1. Register-resident set: slots proven smi at region entry join a resident set;
   LoadLocal arm: resident -> stack_load -> store_ssa_temp; dict_load_slots ->
   skip (unchanged); else existing h_slot_smi_v guard (unchanged).
2. StoreLocal arm: resident -> stack_store(load_ssa_temp); else h_store_smi.
3. guard_or_cont restructure: pass FlushCtx { slots: &[u32], homes:
   HashMap<u32, StackSlot> } so the guard tail can emit stack_load/stack_store
   flushes (guard failure -> tail, flush empty).
4. Call-count reduction: getitem 4 -> 2 calls (iter_next + subscript probe);
   iter 4 -> 1 call.
5. Counter proof: TIER1_ELEM_STEPS incremented in h_iter_next_t (TIER1_FAST_EXECS
   counts invocations, not elements - insufficient alone).
6. h_subscript_dict_t reads obj from temp slot; KEY already raw i64 register
   (Stage B) - the getitem shape was already doable; D5 extends to the loop body.

Everything else in the brief (soundness rules, pins, gates, bench, ownership)
unchanged.
