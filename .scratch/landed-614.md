## LANDED: full t3chat ladder GREEN (2026-12-23, main @ 2120f9a3)

**t3chat S0-S5: RC=0, stdout byte-identical vs CPython 3.14.7** - verified
first-hand on the pushed tip (fresh release binary + rebuilt .so in the main
tree). The ladder that was CLOSED-at-scope in 2026-12 now passes at its full
depth with the same bytes as the oracle.

Root cause (gh #614): the ce shim's `sv_validate_python` populated model
instances via `PyObject_SetAttr`, which routes through pydantic 2.14.4's
`__setattr__` handler - it reads `__pydantic_fields_set__` before the shim
sets it, raising AttributeError, wrapped as SystemError. Fix: direct
instance-`__dict__` merge + fields_set published after (real-core ordering).
Five more parity defects fixed in the same band (PEP-562 re-entrancy,
bare-name install, Generic-subclass mint, METH_KEYWORDS factory faces,
CoreConfig kwargs tp_init).

Landed as 2120f9a3 (linear - the first push was rejected by the no-merge-
commits rule; cherry-picked onto origin/main instead). fmt-clean; suites:
stdlib_modules_differential 60/60 on the merged tree; ap-run 1757/0 +
t04 pins on the branch.

Remaining for #598's GREEN definition: port the ladder into tests/ as a
CI-wired pytest differential suite (the pin exists:
tests/t04_fastapi_reach/test_gh614_validate_python_populate.py + the driver
in tests/ce-s1/) and run it on the ubuntu leg (gh #574 pending).
