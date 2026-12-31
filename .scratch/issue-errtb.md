# R72 follow-up: the errtb error-path face (landed 89cd78eb, kept)

The R72 landing had two halves - the %s char* face (REVERTED in 6bfd315c,
see #644 - it introduced the intermittent default-posture SIGBUS) and the
errtb diagnostic face (KEPT, this issue's subject).

## What landed (kept)
- `crates/ap-ce/src/exports_errtb.rs` - the gated APX_CE_R72_TRACE errtb
  probe: fault-free word dump + registry classification before to_value.
  This diagnostic grounded the attribution (crash-report .ips + live
  [r72] ERRTB trace: h=0xabf68a1b0 words=b'numpy.bool' + pystr tags = a
  C STRING payload-borrowed as a CeObject).

## The ground truth it established
numpy's array_dot DECLINED the call (PyArray_ObjectType rejected an arg)
and its PyErr_Format('%s', <char*>) error-text walk handed the raw char*
to apx_errtb_obj_text -> to_value -> CePayload::clone -> memmove fault.
CPython's %s takes a CHAR*, not an object. The re-land of the %s face
(#644) must render the char* internally (snprintf into the stack buffer,
clamped) WITHOUT changing the downstream handoff - the first attempt did
that but still crashed 3/10, so the render path needs a redesign (see
#644 for the A/B: clamp did not fix it).

## Re-land criteria
- >=10 consecutive clean fenced default-posture probes with the face ON.
- The dot-decline error text must surface correctly (the [r72] ERRTB
  trace's live capture as ground truth).
