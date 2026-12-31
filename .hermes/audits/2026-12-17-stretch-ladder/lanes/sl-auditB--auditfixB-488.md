# auditfixB #488 — object.__setattr__/__delattr__ marker arm matches the Module reject

## Finding (CONFIRMED, fixed)
#445 fixed `m.__dict__ = d` on Module receivers (direct assignment raises
`AttributeError: readonly attribute` — the classes.rs Module arm), but
the object.__setattr__ MARKER arm in interp.rs (~12079) was scoped
`attr == "__dict__" && io.kind == UserInstance` — a Module receiver fell
to the plain `io.attrs.set('__dict__', ...)`: the write parked under a
key module reads never look at (module_ns routing), so
`object.__setattr__(m, '__dict__', d)` silently evaporated. Two write
routes disagreed (fix-wave class 12: guard predicates in one commit).
Also `object.__delattr__(m, '__dict__')` answered the old silent Ok no-op.

NOTE (dispatch correction): the lane brief suggested CPython ALLOWS
module __dict__ rebinding; the live 3.14.7 oracle + the issue body agree
it REJECTS (`m.__dict__ = d` -> AttributeError: readonly attribute —
module.c mp_subscript… actually the module getset is read-only). Both
routes now reject, byte-exact.

## Oracle truth (live probes, .scratch/ob/p488*.py)
- direct set / marker set / del m.__dict__ / nondict: ALL `AttributeError:
  readonly attribute`.
- object.__setattr__(E_class, any, v): `TypeError: can't apply this
  __setattr__ to type object` (instance-only descriptor) — pinned too
  (same marker seam).
- _threading_local.py:78 calls object.__setattr__(self, '__dict__', dct)
  on UserInstances — unchanged rebind path stays green.

## Fix (crates/ap-run/src/interp.rs, object.__setattr__ marker arm)
- Module receiver + attr '__dict__' -> AttributeError readonly (matches
  the direct route).
- Namespace receiver + '__dict__': C-namespace names (SimpleNamespace /
  monitoring.events) reject; plain-shaped Namespaces route through
  instance_dict_rebind (ModuleSpec-style rebind, same split as
  attr_set_protocol).
- UserInstance: bare-name SN predicate replaced by the #487 identity gate
  (crate::classes::sn_readonly_mro) + the three `.lock().unwrap()` sites
  in the touched hunks moved to unwrap_or_else poison-tolerant form.
- object.__delattr__ marker arm: Module + C-namespace (and vendored SN
  UserInstance via sn_readonly_mro) reject with readonly; class receivers
  (UserClass/Type) answer `TypeError: can't apply this __delattr__ to
  type object`; other receivers keep the legacy Ok shape.

## Pins
dict_rebind_differential: +gh488_module_object_setattr_marker_rejects
(marker set/del, direct set/del, readback MISSING, module alive, normal
attr write works). Suite 16 -> 18 tests (26 rows), green.
