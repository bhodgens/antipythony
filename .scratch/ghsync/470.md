Filed 2026-12-17 from integration leaf 10b (report .hermes/audits/2026-12-17-stretch-ladder/integration-10b-report.md; T4 ladder 2x byte-stable at tip 751852ca). THE last T4 blocker.

## Wall (exact)
fastapi S1: models.py:236 MediaType -> pydantic _generate_schema _match_generic_type fallthrough -> _unknown_type_schema on `dict[str, Example | Reference]`: PydanticSchemaGenerationError: Unable to generate pydantic-core schema for dict[str, __main__.Protocol | __main__.Reference]. Oracle arm: full S1->S5 green (200 {'msg':'pong','n':1}).

## Root (measured by 10b)
The engine-minted union loses member IDENTITY for a TypedDict member: the members render/compare as `__main__.Protocol` where the oracle carries `fastapi.openapi.models.Example`. pydantic dispatch keys on member identity (__module__/__qualname__ of the class) and misses -> unknown-type fallthrough.

## Scope notes (10b composition evidence)
- #467's ForwardRef posture itself is GREEN (Encoding-shaped probe passes).
- Plain-BaseModel dict[str, A|B] validates green; same-shape ALIAS mints green -> wall is specific to TypedDict-in-union identity.

## Suspect seams
The union repr/identity path after gh #467's collapse/dedup (interp.rs make_union_pub arms: interp-level == dedup may merge/replace a TypedDict member with an equal-looking Protocol/typing internal, or the TypedDict class's own __qualname__/__module__ face is wrong (gh #469(c) qualname gap adjacent; sl-464 also logged 'metaclass post-mint __name__ write drop' in .scratch/ob/truth.md @ sl-464's branch record) - VERIFY which first: probe Example.__qualname__/__module__ standalone vs in-union.

## Acceptance
1. Example.__module__/__qualname__ byte-exact standalone (if that's the root, the fix is the __name__/qualname stickiness seam sl-464 recorded - NOT union logic).
2. dict[str, Example | Reference] schema resolves; fastapi S1->S5 ladder byte-stable vs oracle incl TestClient 200.
3. No regressions: gh456/459/467 pin suites stay green; union_fwdref 15/0.

## Revisit condition
IMMEDIATE - sole main-merge blocker for T4; lane dispatched same-day.
