Landed on origin/main **8b694d28** (fix(objmodel) gh #524). All three wrong rows now oracle-exact (3.14.7 first-hand, byte-compared):

| face | before | after | oracle |
|---|---|---|---|
| type(tb).__name__ | `<traceback>` | `traceback` | `traceback` |
| type(fr).__name__ | `<frame>` | `frame` | `frame` |
| type(tb).__module__ | `__main__` | `builtins` | `builtins` |
| tb.__class__ | `<class 'object'>` | `<class 'traceback'>` | `<class 'traceback'>` |

Landed routes (per the dispatch map in the earlier comment):

- `tn` fallthrough of the UserClass-callee `type(x)` arm (interp.rs) - bracket strip.
- `class_attr_get` BUILTIN_TYPE_NAMES allowlist (classes.rs) - gains traceback/frame/code for the `builtins` __module__.
- early `__class__` block (interp.rs ~23578) - interned bare-name type for `<traceback>`/`<frame>`.

`<code>` deliberately EXCLUDED from the __class__ arm: the first cut included it and broke `import asyncio` (vendored types.py coroutine decorator; async_with 9/15) - narrowed back and the suite is 24/0/1. type(co).__name__ == "code" was already right via gh #275.

Gates at 8b694d28 (first-hand): ap-run lib 37/0, async_with 24/0/1, add_note 22/0, traceback_lifecycle 15/0, tier_seam 12/0, ap-obj lib 62/0, 5-probe oracle matrix byte-exact, fmt clean. attrs_faces 17/1 remains - the pre-existing gh #526/#470 qualname-stickiness pin (red on clean main too, tracked separately).

The tb.__class__ identity is face-equal but not identity-equal to types.TracebackType; isinstance passes via the gh #502 bracket-strip rule and no 3.14 differential pins identity, so not chased here.
