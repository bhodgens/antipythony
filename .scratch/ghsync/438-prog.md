Stage-1 E2E unblocked + landed 2026-12-17 (gh #450 fix merged to branch stretch-ladder-202612 @ 644c97b0).

- Stage 0 (2.50.5 pin): landed 2ee57fb9 (probe .so both spellings + version-pairing gate test 4/0; RED->GREEN on the version.py:94 SystemError proven).
- Stage 1 (pure-py restructure): nested-only shim tests/ce-s1/_pydantic_core.c (27-name real-type face, registers ONLY pydantic_core._pydantic_core per the shadow correction) + t3chat/deps_pure/ donor staging. End-to-end proof now GREEN: pure __init__ executes (pc.__file__ real, MISSING sentinel instance), pydantic 2.14.4 imports, 153/1 name sweep.
- The 1 sweep miss: pydantic_core.RootModel — pre-existing schema-gen gap on the shim face (not set-family related). Fix folds into the leaf-04 validator band.
- Note for the integration gate: the probe .so PAIRS pydantic 2.14.4 now; the gh443-era 2.14.1 cache cross-pairing will SystemError — staging must move to 2.14.4 (leaf decision recorded 79f4e86d).
Remaining for #438 closure: stage 2 (BaseModel definable — already TRUE via the deps_py path per s2-dataclass-verify.md) + stage 3 (validate_python real coercion, leaf 04).