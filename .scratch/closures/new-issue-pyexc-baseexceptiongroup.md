## Summary
`import pydantic` (2.14.4) fails at dlopen of `pydantic_core/_pydantic_core.cpython-314....so` with:

```
ImportError: dlopen failed: Symbol not found: _PyExc_BaseExceptionGroup
```

## Context
Discovered by the wave-4 landing verification (2026-12-19, first-hand) after gh #20's typing/pydict receiver wall was fixed (b77be84d) and the previous wall (`__unpacked__` GenericAlias face, gh #467-family) was closed. The typing wall is gone; the CE export gap is now the sole pydantic blocker.

## Root cause
`BaseExceptionGroup`'s C-level exception object (`PyExc_BaseExceptionGroup`) is not exposed in the C-extension export table (`crates/ap-ce/src/exports_*`). pydantic_core's native module references the symbol at load time.

## Repro
```
ANTIPATHONY_PATH=<main binary> python3 -c "import pydantic"
# -> ImportError: dlopen failed: Symbol not found: _PyExc_BaseExceptionGroup
```

## Fix direction
Add the `PyExc_BaseExceptionGroup` export (and likely `PyExc_GetItem`-family group-exception accessors) to the CE export table, matching how the other built-in exception pointers are exported. Then re-probe `import pydantic` -> the NEXT wall will surface (recorded candidate: `__unpacked__` GenericAlias face, confirmed present by wave-4 verification).

## Gates
- `import pydantic_core` + `import pydantic` + `BaseModel` definition + `model_dump()` byte-exact vs CPython 3.14.7
- Existing CE exception-identity differential suites stay green
