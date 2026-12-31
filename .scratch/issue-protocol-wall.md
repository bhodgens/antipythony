From the str/Enum leaf (fix/599-strenum, landed 50aee682) - T4 next stop.

pydantic 2.14.4's full-ladder Protocol wall: any import chain reaching
pydantic/_internal/_generate_schema dies at functional_validators.py:527:

```
class ModelWrapValidatorHandler(core_schema.ValidatorFunctionWrapHandler, Protocol[_ModelTypeCo])
```

Our vendored typing `_ProtocolMeta` raises:
`TypeError: Protocols can only inherit from other protocols, got <class
'pydantic_core.core_schema.ValidatorFunctionWrapHandler'>`

CPython: a Protocol subclassing a runtime typing.Protocol-shaped base from
an extension-shim type must pass `_ProtocolMeta`'s protocol check.

PRE-EXISTING: verified identical on the pre-fix binary. Blocks the #599
full-ladder gate (class M(BaseModel)); the t3chat shim's
ValidatorFunctionWrapHandler eager-list addition (T4 staging leaf) was the
workaround that unblocked pydantic 2.14.4 on the shim route - the Protocol
check itself is still wrong for the pure route.
