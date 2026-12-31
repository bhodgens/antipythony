# gh #468 truth table — property-setter data-descriptor precedence on __slots__ instances

Captured LIVE vs /opt/homebrew/bin/python3.14 (3.14.7) BEFORE the fix
(probes: truth.py, probe2–probe9, probeA–probeC; ours-arm = pre-fix debug
binary @ 3fc7a4b9, then re-diffed post-fix). Post-fix rows marked MATCH;
PRE-EXISTING residuals listed at the bottom.

## Set (attr_set_protocol UserInstance arm) — CPython order:
1. `__setattr__` override dispatch (unchanged)
2. `__dict__` rebind (#445, unchanged — runs BEFORE everything below)
3. MRO-FIRST class entry decides:
   - member descriptor IS MRO-first -> slot storage write (SLOT_STORAGE
     registry when has_instance_dict, else attrs) — unchanged layout
   - property WITH setter / user __set__ class -> descr_set BEFORE slots
     check and BEFORE no-__dict__ reject (THE WALL: pre-fix raised
     "'P1' object has no attribute 'x' and no __dict__…" for T1/T2/T9/T12)
   - non-data entry + has dict -> instance-dict shadow (unchanged)
   - non-data entry + slots-only -> "'T' object attribute 'n' IS READ-ONLY"
     dialect (pre-fix: classic no-__dict__ text for all)
   - unknown name + slots-only -> "'T' object has no attribute 'n' and no
     __dict__ for setting new attributes" (classic, unchanged)

## Rows (oracle text) — all MATCH post-fix:
| probe | shape | oracle |
|---|---|---|
| T1 | property set on __slots__=('_x',) | setter runs |
| T2 | readonly property set (slots) | AttributeError: property 'x' of 'P2' object has no setter |
| I  | setter body raises ValueError | ValueError propagates |
| H  | setattr() builtin route | setter runs |
| K  | __weakref__ slot + property | works |
| T8 | user data descriptor set (__slots__=()) | __set__ runs |
| T5 | parent slot, child property same name | child property wins |
| T6/J | parent property, child slots same name | child slot wins; del -> "'JB' object has no attribute 'x'" |
| T4/G | __slots__ name shadows property/fn in own body | ValueError: 'x' in __slots__ conflicts with class variable (class creation, unchanged) |
| A/B/E/F11 | fn/classmethod/staticmethod/class-var set on slots | AttributeError: 'T' object attribute 'n' is read-only |
| T7 | unknown name on slots | …and no __dict__ for setting new attributes |
| B2 | non-data descriptor set on DICT class | instance-dict shadow |

## Read (instance_attr) — MATCH post-fix:
- T1b/F/probe6: fget raising AE -> the INNER message propagates
  ('P' object has no attribute '_x'), never rewritten to the top name.
- P1/P5 (probe7): descriptor AE is the not-found signal — __getattr__
  still runs (fallback answers); non-AE raises propagate untouched (P2).
- P4: unset slot read + __getattr__ defined -> hook answers; no hook ->
  "'T' object has no attribute 'r'" (classic, unchanged).
- E/J (probe2/probe5/probeA): P.x.__class__ IS type(P.x) ('property');
  member -> 'member_descriptor' (pre-fix degenerated to <class 'object'>).

## Del (attr_del_protocol) — MATCH post-fix:
- T3: del through property fdel works; RE-SET after del works (the old
  .deleter clone DROPPED fset -> "has no setter"; fixed in property.*
  marker: clone preserves fget/fset/fdel, .getter replaces fget).
- T3b/D (probe2): no-deleter property -> property 'x' of 'T' object has no
  deleter; user data descriptor w/o __delete__ -> bare "__delete__".
- probe5 B: unknown name slots -> "'B' object has no attribute 'nope' and
  no __dict__ for setting new attributes".
- probe5 C/E: fn/classvar slots -> "'C' object attribute 'm' is read-only".
- probe9: member del unset -> AttributeError('b') BARE NAME (3.14).

## T3 gate re-score (pure staging, NO APX_EXT_DIR) — FULL S0–S5:
- Staging: /Volumes/tmp/apwt/sl-int10/.scratch/t3gate/cache/site-packages
  (leaf-10's exact staging incl. its 4-alias shim append
  `Model/ModelFields/Str/Int` in staged pydantic_core/__init__.py,
  sha256 0ac3746479b82d23e6e61752103248e6d2ba1db00e0e5b08473d55ee6c55e97d;
  driver unmodified: t3chat/t3chat.py).
- ours arm: CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-468 release binary
  sha256 8a4ca256048727a1171cac4f495d106665ab93f5070c32656f87eed85f1e9421,
  `ANTIPTYHONY_PATH=$SP APX_GC_THRESHOLD=100000000 … run --no-cache`:
  stdout sha256 649c4bcfd44a44d922851e2b99b0e8cc87bebe804ef026af69fe81278988f9d0,
  rc=0, stderr EMPTY. 3 consecutive runs byte-stable.
- oracle arm: PYTHONPATH=$SP /opt/homebrew/bin/python3.14 t3chat/t3chat.py:
  stdout sha256 649c4bcf… (IDENTICAL), stderr empty.
- => S5 (rich Panel render) CLOSED: S0–S5 15/15 lines byte-identical.

## T3 SECOND wall found + fixed this leaf (was hidden behind #468):
`islice(it, None, n)` / `(it, None)` / step=None -> TypeError 'NoneType'
object cannot be interpreted as an integer (builtins_modules islice arm
coerced start/stop/step unconditionally). CPython: None start == 0,
None stop == unbounded, None step == 1. Pinned in proptype suite.

## Also fixed (enablers, deadlocks/clone bugs surfaced by setters running):
- descr_get/descr_set/descr_delete held the descr_kind Mutex ACROSS the
  accessor call_value (match-scrutinee temporary) -> self-referential
  property (rich Text.spans setter reads self.spans) DEADLOCKED the
  non-reentrant std Mutex. Clone kind before match (3 sites).
- property.deleter/.getter clone dropped the untouched accessors.

## PRE-EXISTING residuals (identical on sl-int10 base binary; NOT #468,
## file separately):
1. namedtuple field write: ours ACCEPTS `p.x = 5` (NamedTuple-kind
   instances skip the UserInstance descriptor arm); oracle rejects
   "can't set attribute" (_tuplegetter).
2. AttributeError instances lack .name/.obj attributes (e.name raises).
3. qualname-in-message: oracle prints 'i.<locals>.I', ours prints bare
   'I' (display_type_name shape).
