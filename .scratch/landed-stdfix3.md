# gh #661/#662/#663 stdlib RED fixes landed - 11 REDs flipped GREEN
(collections 23/24, json 19/24, typing 25/28) (2026-12-29, main @
53ef2b365)

Landed 53ef2b365 (cherry-picked aacdf73fa from fix/661-662-663-stdlib,
linear, fmt-clean, serialized suites green, push verified).
Orchestrator-verified on the FRESH merged-main binary (the stale-binary
lesson: probes must run against a target-r20 built from the landed tip).

## The 11 flips (all byte-exact differential A/B vs 3.14.7)
- typing gh #663: t06 TypeVar __bound__ + t07 __constraints__ (ctor
  parks both on the _typing.TypeVar instance + module-qualified repr
  faces), t08 __orig_class__ (alias mint parks the alias; the
  _GenericAlias call arm setattr's it post-instantiate). 22/28 -> 25/28.
- collections gh #661: co09 defaultdict.setdefault delegates to
  dict.setdefault's raw virtual (bypasses __missing__, 7/7 exact),
  co14 deque += in-place Add arm + __iadd__ surface (maxlen trim,
  returns self), co15 deque d[i]=v store-subscript arm (CPython-exact
  IndexError/TypeError texts), co18 dict-subclass eq (order-sensitive
  entrywise zip when both sides dict-derived), co19 OrderedDict.popitem
  message. 18/24 -> 23/24.
- json gh #662: js05 numeric sort comparator for Int/Float/Bool
  sort_keys, js07 default= hook (JSON_USER_DEFAULT thread_local),
  js09 parse_int= wired through JsonParser+finish_int, js11 -Infinity
  (a literal-offset bug - parse_lit probed '-Infinity' after '-' was
  consumed), js08 object_hook= wired inner-most-first. 15/24 -> 19/24.

## Gates
Serialized suites gh650 15/0, gh655 20/0, npband 10/0, strdtype 11/0;
enum probe 28/28 unchanged; fmt clean; all four probes re-run on the
fresh landed binary first-hand.

## Remaining REDs (priced, named in the report)
- typing: t12 NamedTuple did-you-mean machinery (deferred to avoid
  collateral greens), t20 type[alias] repr (render path unreachable
  from repr_text - 3 attempts), t26 Callable ParamSpec (isinstance(P,
  ParamSpec) gate).
- json: js08 caret framing (tb_caret artifact), js15 iterencode
  chunking, js16 JSONDecodeError __class__ face, js23 SyntaxWarning,
  js24 JSONDecodeError __mro__ parent.
- collections: co10 only (oracle-nondeterministic address repr).

Cleanup done; issues #661/#662/#663 stay OPEN with the remaining-REDs
comment to be posted.
