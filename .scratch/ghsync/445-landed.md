Landed 2026-12-17 on branch stretch-ladder-202612 (commit 7b48878a, merged 95415aa7; reaches main at campaign closeout).

## Fix
`inst.__dict__ = d` now REBINDS: the Gc<PyDict> handle in PyObject.attrs is swapped in place, so every read arm (getattr, vars(), a.__dict__ identity) sees the new dict immediately. Intercepted in attr_set_protocol's UserInstance arm BEFORE the slot arm (pydantic BaseModel declares __slots__=('__dict__',...)), mirrored in the object.__setattr__/setattr marker arm (the pydantic store-dict validator route), with CPython-exact del semantics (UserInstance resets to a fresh dict; BaseException/Function TypeError cannot-delete; slots classes keep rejecting) and readonly rejects for Module/Namespace/SimpleNamespace.

## Evidence (orchestrator re-ran first-hand on the merged tip)
- dict_rebind_differential 24/24 byte-exact vs live CPython 3.14.7 (fresh/populated rebind, both-direction write-through, identity, TypeError texts, del matrix, slots, object.__setattr__ route, custom __setattr__ forward, subclass + item-del, double rebind, the rich Console.copy dataclass shape verbatim, the pydantic store-dict shape, function/exception rebind+del).
- t3chat S2 pure-py store-dict shim variant: GREEN exit 0 stderr 0 bytes (this was the S2 instantiation failure mode).
- Composition check at the merged tip: dict_rebind 24/0 + set_inplace 16/0 + traceback_lifecycle 15/0 + import_relative_levels 9/0 + ap-cli stdlib 60/0.

## Consequence for this campaign's walls
The S5 rich wall root (ConsoleOptions.copy losing post-__new__ attrs) is this bug: fixed -> probe_qb_min/min2/min3/min4/rich/richcopy all byte-exact vs oracle; con.options.copy().max_width end-state GREEN. t3chat S5 full-render re-score folds into the integration leaf.

## Accepted divergences (disclosed, pinned-out)
1. dict-SUBCLASS rebind binds the backing PyDict: contents + write-through match, but `a.__dict__ is d` and type(a.__dict__) don't (our store is exact-PyDict).
2. BaseException.args lives in the namespace for us (CPython slot survives rebinds). Pre-existing representation gap; pins avoid str(e)/args around rebinds.