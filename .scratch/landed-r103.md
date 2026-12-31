# R103 landed - THE WALL FELL: ones(2, dtype=float32) PASSES; the mint
site named; the run advances to :822 with a new method-surface wall
(2026-12-29, main @ 1071692b1)

Landed 1071692b1 (cherry-picked 5f5dc0187, linear, fmt-clean, push
verified). Verified: default posture rc=0 named-wall (unchanged).

## The round's headline: the Cannot-interpret wall FELL
THE MINT CENSUS (APX_CE_R103_FMTDIAG + apx_is_minted_probe): the
Cannot-interpret %R arg is OUR OWN MINT - the from_value UserClass
token arm (mint_type_token_block_no_spec, state.rs:6762) whose block
carries w0=1 (NOT the oracle immortal tag 0x50000c0000000) + a
PyType_Type-shaped self-referential ob_type cell + heap tp_name
'numpy.float32'. The oracle contrast (ctypes first-hand): np.float32
w0=immortal tag, +0x8 = the real metaclass static, MRO
float32->floating->number->generic->object.

THE FIX (APX_CE_R103_SCALARCLASS, default-OFF): a minted scalar-class
token answers its family descr identity - R53-registered wrap block
first (+0x3a8 probe), then the word0-gated band static, with the R63
WRITABLE COPY preferred when armed.

A/B: OFF = rc=1 the :821 wall byte-identical 3/3; ON (R103 +
R63_WRITABLE_DESCR) = **ones(2, dtype=float32) PASSES** and the run
advances to :822 x.dot(x) -> AttributeError: type object 'heaptype' has
no attribute 'dot', deterministic 3/3 rc=0 ZERO signal exits. v1
raw-static answer SIGBUSed 2/2 (superseded, recorded); +R81_DESCRTOKEN
SIGBUS 2/2 (do-not-co-arm recorded); the other faces individually clean.

## NEW named stop + R104 priced
numpy/__init__.py:822 'if not abs(x.dot(x) - float32(2.0)) < 1e-5' ->
AttributeError: type object 'heaptype' has no attribute 'dot' - the
ndarray-instance METHOD SURFACE: the dot receiver token's type_of
answers 'heaptype' without the R71 park; APX_CE_R71_ARRMETHODS armed on
top segfaults 1/1 - the R71 face needs the R103 identity posture
adapted (the method-surface registry lookup must key on the
descr-identity crossing), not co-armed blind.

Battery 108/0 serialized (one r59 suite flake reproduced on the PARENT
TIP under identical stress - pre-existing spawn nondeterminism,
recorded with evidence); dtypes band oracle 17==17; .so stock; fmt
clean. Cleanup done (89G free). Gates stay OFF (honesty rule).
