Landed on origin/main b50773d3 (fix(ce) gh #523): PyExc_BaseExceptionGroup wired into exports_alias.rs (alias_data! decl + pub_cell! install from the existing exports_pydantic accessor) and mapped in include/apx_python.h for source-built extensions.

Proof first-hand at the tip:
- nm -gU: exported _PyExc_BaseExceptionGroup in the release binary
- A .dylib with a genuine undefined _PyExc_BaseExceptionGroup data ref (the exact pydantic_core wheel shape) binds at load inside the runtime and reads the live cell value
- A/B: pre-fix binary fails the same load with 'symbol not found in flat namespace' - the exact failure this issue recorded
- ap-ce lib 28/0, cargo fmt clean

The pydantic import chain now passes the dlopen gate; the previously recorded __unpacked__ GenericAlias face (#467-family) is the expected next wall if `import pydantic` still stops later in its chain (not yet probed end-to-end - no pip-installed pydantic available on this host).