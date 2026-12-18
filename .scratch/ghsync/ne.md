Filed 2026-12-17 from the sl-t4walls ladder re-run (verdict .scratch/sl-t4walls-verdict.md; banked in .hermes/audits/2026-12-17-stretch-ladder/t4w-newstop.md).

## Wall (exact)
T4 ladder S1 next stop after #457/#456: fastapi/openapi/models.py:123 class Schema -> field dict[str, 'SchemaOrBool'] -> pydantic/_internal/_generate_schema.py:1098 _resolve_forward_ref -> errors.py:127 -> AttributeError: 'NameError' object has no attribute 'name'.

## Root cause (measured both arms)
Our NameError instances carry no .name/.msg attributes. CPython 3.14.7: eval('FooBar') -> e.name == 'FooBar' (parsed/attached from the failing id); bare raise NameError('x') -> e.name is None; .msg likewise. Pydantic forward-ref resolution reads e.name.

## Fix shape
Park name (from the 'name \'X\' is not defined' arg or the failing id) + msg on lookup-NameErrors at the raise sites (interp name-lookup arms) + NameError class face exposing .name/.msg attrs (None when unset). Pins: differential rows eval-miss name/msg, bare-raise None, str(exc) parity, forward-ref shape: exec("FooBar") inside try -> exc.name.

## Revisit condition
T4 gate - it is the current leading wall; lane dispatched same-day.