# gh #469 truth matrix (live 3.14.7 oracle, probes in .scratch/probe*.py)

## Face A — namedtuple field writes
- `Point = collections.namedtuple("Point","x y")`; `p=Point(1,2)`
- `p.x` read OK. `type(Point.x).__name__ == "_tuplegetter"`; `isinstance(Point.x, property)` False; MRO = (_tuplegetter, object)
- `Point.x.__doc__ == "Alias for field number 0"`; `Point.x.index` MISSING (AttributeError)
- `repr(Point.x) == "_tuplegetter(0, 'Alias for field number 0')"`
- set field: AttributeError "can't set attribute" (name=None, obj=None)
- del field: AttributeError "can't delete attribute" (name=None, obj=None)
- set/del NON-field: AttributeError "'Point' object has no attribute 'foo' and no __dict__ for setting new attributes" (name='foo', obj SET)
- Sub(Point) subclasses: same tuplegetter rejects; new attrs ACCEPTED (dict-bearing subclass)
- setattr(Point,'x',1) on the CLASS works (type.__setattr__)
- typing.NamedTuple: same "can't set attribute" for fields, "'T' object has no attribute 'b' and no __dict__..." for new names

## Face B — AttributeError .name/.obj (None/None unless raise site passes them)
| form | name | obj |
|---|---|---|
| inst attr miss (getattr + attribute access) | attr id | subject |
| class attr miss "type object 'T' ..." | attr id | the class |
| module attr miss "module 'sys' has no attribute 'x'" | attr id | module |
| module delattr miss | attr id | module |
| class delattr miss (delattr(L,'zz')) | attr id | class |
| instance delattr miss (delattr(obj,'x') / del obj.x) | None | None |
| setattr no-dict dialect | attr id | subject |
| unset-slot read miss "'T' object has no attribute 'a'" | attr id | subject |
| "can't set attribute" (tuplegetter) | None | None |
| "can't delete attribute" | None | None |
| property no setter/deleter | None | None |
| bare member-del AttributeError('b') | None | None |
| manual AttributeError('m') | None | None |
| AttributeError('m', name='n') ctor kwarg | 'n' | None (kwarg NOT in args) |
| e.name / e.obj writable from Python | yes | yes |

## Face C — qualname in "has no attribute" messages
- "'mk.<locals>.M' object has no attribute 'a'" (unset slot, fn-local class) — QUALNAME
- "'M.N' object has no attribute 's'" (nested class) — QUALNAME (dotted, no <locals>)
- qualname REWRITE respected: N.__qualname__='REWRITTEN' -> "'REWRITTEN' object ..."
- BUT: "'SL' object has no attribute 'b' and no __dict__ for setting new attributes" (setattr no-dict dialect) — BARE NAME
- "'D' object ..." etc: plain "'T' object has no attribute 'x'" via object lookup = QUALNAME for the instance-miss family (object_getattribute uses the type's QUALIFIED name)
- property no-setter/deleter: QUALNAME ("'mkprop.<locals>.PR'")
- engine note: OUR __qualname__ mint is bare ('P' not 'i.<locals>.P') -> creation gap; #470 adjacent (metaclass __name__ stickiness). Rows whose truth needs the minted <locals> chain get pinned against OUR-minted qualname only where oracle == bare-name behavior.
