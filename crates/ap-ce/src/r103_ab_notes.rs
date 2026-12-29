//! gh #600 R103 — the A/B runbook (source of the round's toggles).
//!
//! Faces under test (all default-OFF; see r103_scalarclass.rs):
//!   APX_CE_R103_SCALARCLASS — the scalar-class identity answer
//!   (from_value UserClass arm: minted scalar-class token -> family descr
//!   identity; R63 writable copy first when armed, else the word0-gated
//!   band static).
//!   APX_CE_R103_TRACE — the answer-row census.
//!   APX_CE_R103_FMTDIAG — the Cannot-interpret mint census ([r103fmt]).
//!
//! A/B RESULT (release binary, probe_np.py = import numpy, fenced,
//! scrubbed env; probe_np reaches :821 ones() + :822 dot):
//!   OFF: rc=1 — TypeError: Cannot interpret 'numpy.float32' as a data
//!        type at numpy/__init__.py:821 (deterministic 3/3; [r103fmt]:
//!        the %R arg minted=1 tp_name=numpy.float32 — OUR mint, named).
//!   ON v1 (raw-static answer): SIGBUS rc=138 2/2 mid-import — the raw
//!        static descr reaches numpy's registration band and a walk
//!        lands OOB (the R63 lesson: the static band is NOT writable;
//!        numpy's own wrap stores into the answer). SUPERSEDED by the
//!        R63-copy-first shape.
//!   ON v2 (R103 + APX_CE_R63_WRITABLE_DESCR, the wrap-store-safe copy):
//!        ** THE WALL FALLS ** — ones(2, dtype=float32) PASSES; the run
//!        advances to :822 `if not abs(x.dot(x) - float32(2.0)) < 1e-5`
//!        -> AttributeError: type object 'heaptype' has no attribute
//!        'dot'. Deterministic 3/3, rc=0 (probe completes), ZERO signal
//!        exits. THE NEXT WALL (R104 priced): the ndarray instance's
//!        method surface on this posture — the receiver token's type_of
//!        answers 'heaptype' without the R71 park; APX_CE_R71_ARRMETHODS
//!        armed ON TOP segfaults 1/1 (rc=139, mid-_add_newdocs_scalars)
//!        — the R71 arm needs the R103 identity posture adapted, not
//!        co-armed blind.
//!   INTERACTION MATRIX (R103+R63 + one more face each):
//!        +R81_DESCRTOKEN: SIGBUS 2/2 (do NOT co-arm — the descr-token
//!          rewire changes the answer identity the import band sees).
//!        +R84_CASTDICT / +R84_ERRMASK / +R86_CASTFN / +R88_CASTDICT /
//!         +R92_IMPLLOOP / +R100_TNUMFIX / +R102_DESCRREPR /
//!         +R102_FLOATROW: individually clean, the same :822 advance.
//!   THE HONESTY RULE: the advance is real and deterministic but the run
//!   does NOT reach NUMPY-OK (the :822 dot wall stands), so NO gate
//!   flips this round; clean all-faces-ON probe count = 0.
