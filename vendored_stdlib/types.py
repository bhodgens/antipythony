"""
Define names for built-in types that aren't directly accessible as a builtin.
"""

# Iterators in Python aren't a matter of type but of protocol.  A large
# and changing number of builtin types implement *some* flavor of
# iterator.  Don't check the type!  Use hasattr to check for both
# "__iter__" and "__next__" attributes instead.

try:
    from _types import *
except ImportError:
    import sys

    def _f(): pass
    FunctionType = type(_f)
    LambdaType = type(lambda: None)  # Same as FunctionType
    CodeType = type(_f.__code__)
    # antipythony (wave-70): type(type.__dict__) resolved to a bare
    # type whose instances answered no mapping methods — .pop on a
    # Signature's parameters proxy died with SystemError. Alias to
    # dict (read-only enforcement not needed by our targets).
    # 02.08 gap (s017): real pure-python surfaces — the dict alias made
    # type(mp).__name__ == "dict" (CPython: "mappingproxy") and
    # SimpleNamespace = type(sys.implementation) handed back the MODULE
    # type, so SimpleNamespace(a=1).a raised AttributeError.
    # gh #320: CPython's types module has NO name `mappingproxy` (the class
    # is only reachable as MappingProxyType; the bare name would be an extra
    # dir() entry) — bind it as a module-private alias.
    class mappingproxy:
        def __init__(self, mapping):
            # gh #659 fu23: CPython's MappingProxyType is a LIVE view —
            # reads reflect later mutations of the wrapped mapping (the
            # functools singledispatch `registry` closure mutates its dict
            # AFTER MappingProxyType(registry) was taken; the old dict()
            # copy froze the snapshot at decoration time, so registered
            # types never appeared in `wrapper.registry`). Enum
            # __members__ and Signature parameters pass the same dict
            # identity through — liveness is the CPython contract.
            self._mapping = mapping
        def __getitem__(self, k):
            return self._mapping[k]
        def get(self, k, default=None):
            return self._mapping.get(k, default)
        def __contains__(self, k):
            return k in self._mapping
        def __iter__(self):
            return iter(self._mapping)
        def __len__(self):
            return len(self._mapping)
        def keys(self):
            return self._mapping.keys()
        def values(self):
            return self._mapping.values()
        def items(self):
            return self._mapping.items()
        def copy(self):
            return dict(self._mapping)
        def __repr__(self):
            return f"mappingproxy({self._mapping!r})"
        # gh #650 RED-4 (c22): CPython's C mappingproxy_str answers
        # str(self._mapping) — str(mp) is the DICT spelling ('{}'), repr(mp)
        # keeps the mappingproxy(...) form (oracle-probed 3.14.7). The
        # repr-only face made str(MappingProxyType({})) render
        # 'mappingproxy({})' (enum's Base.__members__ print path).
        def __str__(self):
            return str(self._mapping)
        # gh #650 remainder: CPython's mappingproxy rejects attribute SETS
        # (no instance dict): setattr(mp, "b", 2) raises
        # AttributeError "'mappingproxy' object has no attribute 'b' and no
        # __dict__ for setting new attributes". The pure-python face silently
        # accepted writes. NOTE: object.__setattr__ is called for the
        # constructor's own `self._mapping = ...` store, so the guard must
        # let the internal name through (CPython's C type stores tp_mapping
        # off-dict; the crash above was enum's import-time MappingProxyType
        # hitting the guard).
        def __setattr__(self, name, value):
            if name == "_mapping":
                object.__setattr__(self, name, value)
                return
            raise AttributeError(
                "'mappingproxy' object has no attribute '%s' and no __dict__ "
                "for setting new attributes" % (name,)
            )
    MappingProxyType = mappingproxy
    # gh #650: type(mp).__module__ is 'builtins' in CPython (the C
    # mappingproxy type lives there); the pure-python face would resolve to
    # its defining module 'types'. Pin it post-definition.
    mappingproxy.__module__ = "builtins"
    # gh #320: keep the impl class OUT of the module dir() face (CPython has
    # no such name; MappingProxyType keeps the class alive).
    del mappingproxy
    class SimpleNamespace:
        def __init__(self, *args, **kwargs):
            if args:
                self.__dict__.update(args[0])
            self.__dict__.update(kwargs)
        def __repr__(self):
            items = ", ".join(
                f"{k}={v!r}" for k, v in self.__dict__.items()
            )
            return f"namespace({items})"
        # gh #501: CPython's SimpleNamespace.__eq__ compares the instance
        # dicts (class equality, identity difference still False).
        def __eq__(self, other):
            if other.__class__ is not self.__class__:
                return NotImplemented
            return self.__dict__ == other.__dict__

    def _cell_factory():
        a = 1
        def f():
            nonlocal a
        return f.__closure__[0]
    CellType = type(_cell_factory())

    def _g():
        yield 1
    GeneratorType = type(_g())

    async def _c(): pass
    _c = _c()
    CoroutineType = type(_c)
    _c.close()  # Prevent ResourceWarning

    async def _ag():
        yield
    _ag = _ag()
    AsyncGeneratorType = type(_ag)

    class _C:
        def _m(self): pass
    MethodType = type(_C()._m)

    BuiltinFunctionType = type(len)
    BuiltinMethodType = type([].append)  # Same as BuiltinFunctionType

    WrapperDescriptorType = type(object.__init__)
    MethodWrapperType = type(object().__str__)
    MethodDescriptorType = type(str.join)
    # W110 (T2): our dict Type.__dict__ lacks 'fromkeys' (the native
    # surface dispatches it without a class-dict entry) — fall back to
    # MethodDescriptorType so the types.py import chain proceeds.
    ClassMethodDescriptorType = MethodDescriptorType

    ModuleType = type(sys)

    try:
        raise TypeError
    except TypeError as exc:
        TracebackType = type(exc.__traceback__)
        FrameType = type(exc.__traceback__.tb_frame)

    GetSetDescriptorType = type(FunctionType.__code__)
    MemberDescriptorType = type(FunctionType.__globals__)

    GenericAlias = type(list[int])
    UnionType = type(int | str)

    EllipsisType = type(Ellipsis)
    NoneType = type(None)
    # gh #501 remainder: the runtime's type(Namespace-sentinel) route
    # degenerates to the object class; __class__ carries the correct
    # NotImplementedType interned face (same object type(ni) answers on
    # CPython).
    NotImplementedType = NotImplemented.__class__

    # gh #320: CPython exposes CapsuleType in the types face (the C
    # `PyCapsule` type). A pure-python interpreter cannot produce real
    # capsule objects, but the NAME must exist with the right kind — a
    # class. CPython-exact surface: __name__ "PyCapsule", __module__
    # "builtins", repr "<class 'PyCapsule'>".
    class PyCapsule:
        pass
    # gh #320: CPython capsule is a builtins type — mirror the module face.
    PyCapsule.__module__ = "builtins"
    CapsuleType = PyCapsule
    del PyCapsule

    del sys, _f, _g, _C, _c, _ag, _cell_factory  # Not for export


# Provide a PEP 3115 compliant mechanism for class creation
def new_class(name, bases=(), kwds=None, exec_body=None):
    """Create a class object dynamically using the appropriate metaclass."""
    resolved_bases = resolve_bases(bases)
    meta, ns, kwds = prepare_class(name, resolved_bases, kwds)
    if exec_body is not None:
        exec_body(ns)
    if resolved_bases is not bases:
        ns['__orig_bases__'] = bases
    return meta(name, resolved_bases, ns, **kwds)

def resolve_bases(bases):
    """Resolve MRO entries dynamically as specified by PEP 560."""
    new_bases = list(bases)
    updated = False
    shift = 0
    for i, base in enumerate(bases):
        if isinstance(base, type):
            continue
        if not hasattr(base, "__mro_entries__"):
            continue
        new_base = base.__mro_entries__(bases)
        updated = True
        if not isinstance(new_base, tuple):
            raise TypeError("__mro_entries__ must return a tuple")
        else:
            new_bases[i+shift:i+shift+1] = new_base
            shift += len(new_base) - 1
    if not updated:
        return bases
    return tuple(new_bases)

def prepare_class(name, bases=(), kwds=None):
    """Call the __prepare__ method of the appropriate metaclass.

    Returns (metaclass, namespace, kwds) as a 3-tuple

    *metaclass* is the appropriate metaclass
    *namespace* is the prepared class namespace
    *kwds* is an updated copy of the passed in kwds argument with any
    'metaclass' entry removed. If no kwds argument is passed in, this will
    be an empty dict.
    """
    if kwds is None:
        kwds = {}
    else:
        kwds = dict(kwds) # Don't alter the provided mapping
    if 'metaclass' in kwds:
        meta = kwds.pop('metaclass')
    else:
        if bases:
            meta = type(bases[0])
        else:
            meta = type
    if isinstance(meta, type):
        # when meta is a type, we first determine the most-derived metaclass
        # instead of invoking the initial candidate directly
        meta = _calculate_meta(meta, bases)
    if hasattr(meta, '__prepare__'):
        ns = meta.__prepare__(name, bases, **kwds)
    else:
        ns = {}
    return meta, ns, kwds

def _calculate_meta(meta, bases):
    """Calculate the most derived metaclass."""
    winner = meta
    for base in bases:
        base_meta = type(base)
        if issubclass(winner, base_meta):
            continue
        if issubclass(base_meta, winner):
            winner = base_meta
            continue
        # else:
        raise TypeError("metaclass conflict: "
                        "the metaclass of a derived class "
                        "must be a (non-strict) subclass "
                        "of the metaclasses of all its bases")
    return winner


def get_original_bases(cls, /):
    """Return the class's "original" bases prior to modification by `__mro_entries__`.

    Examples::

        from typing import TypeVar, Generic, NamedTuple, TypedDict

        T = TypeVar("T")
        class Foo(Generic[T]): ...
        class Bar(Foo[int], float): ...
        class Baz(list[str]): ...
        Eggs = NamedTuple("Eggs", [("a", int), ("b", str)])
        Spam = TypedDict("Spam", {"a": int, "b": str})

        assert get_original_bases(Bar) == (Foo[int], float)
        assert get_original_bases(Baz) == (list[str],)
        assert get_original_bases(Eggs) == (NamedTuple,)
        assert get_original_bases(Spam) == (TypedDict,)
        assert get_original_bases(int) == (object,)
    """
    try:
        return cls.__dict__.get("__orig_bases__", cls.__bases__)
    except AttributeError:
        raise TypeError(
            f"Expected an instance of type, not {type(cls).__name__!r}"
        ) from None


class DynamicClassAttribute:
    """Route attribute access on a class to __getattr__.

    This is a descriptor, used to define attributes that act differently
    when accessed through an instance and through a class.  Instance access
    remains normal, but access to an attribute through a class will be
    routed to the class's __getattr__ method; this is done by raising
    AttributeError.

    This allows one to have properties active on an instance, and have
    virtual attributes on the class with the same name.  (Enum used this
    between Python versions 3.4 - 3.9 .)

    Subclass from this to use a different method of accessing virtual
    attributes and still be treated properly by the inspect module.  (Enum
    uses this since Python 3.10 .)

    """
    def __init__(self, fget=None, fset=None, fdel=None, doc=None):
        self.fget = fget
        self.fset = fset
        self.fdel = fdel
        # next two lines make DynamicClassAttribute act the same as property
        self.__doc__ = doc or fget.__doc__
        self.overwrite_doc = doc is None
        # support for abstract methods
        self.__isabstractmethod__ = bool(getattr(fget, '__isabstractmethod__', False))

    def __get__(self, instance, ownerclass=None):
        if instance is None:
            if self.__isabstractmethod__:
                return self
            raise AttributeError()
        elif self.fget is None:
            raise AttributeError("unreadable attribute")
        return self.fget(instance)

    def __set__(self, instance, value):
        if self.fset is None:
            raise AttributeError("can't set attribute")
        self.fset(instance, value)

    def __delete__(self, instance):
        if self.fdel is None:
            raise AttributeError("can't delete attribute")
        self.fdel(instance)

    def getter(self, fget):
        fdoc = fget.__doc__ if self.overwrite_doc else None
        result = type(self)(fget, self.fset, self.fdel, fdoc or self.__doc__)
        result.overwrite_doc = self.overwrite_doc
        return result

    def setter(self, fset):
        result = type(self)(self.fget, fset, self.fdel, self.__doc__)
        result.overwrite_doc = self.overwrite_doc
        return result

    def deleter(self, fdel):
        result = type(self)(self.fget, self.fset, fdel, self.__doc__)
        result.overwrite_doc = self.overwrite_doc
        return result


class _GeneratorWrapper:
    # TODO: Implement this in C.
    def __init__(self, gen):
        self.__wrapped = gen
        self.__isgen = gen.__class__ is GeneratorType
        self.__name__ = getattr(gen, '__name__', None)
        self.__qualname__ = getattr(gen, '__qualname__', None)
    def send(self, val):
        return self.__wrapped.send(val)
    def throw(self, tp, *rest):
        return self.__wrapped.throw(tp, *rest)
    def close(self):
        return self.__wrapped.close()
    @property
    def gi_code(self):
        return self.__wrapped.gi_code
    @property
    def gi_frame(self):
        return self.__wrapped.gi_frame
    @property
    def gi_running(self):
        return self.__wrapped.gi_running
    @property
    def gi_yieldfrom(self):
        return self.__wrapped.gi_yieldfrom
    @property
    def gi_suspended(self):
        return self.__wrapped.gi_suspended
    cr_code = gi_code
    cr_frame = gi_frame
    cr_running = gi_running
    cr_await = gi_yieldfrom
    cr_suspended = gi_suspended
    def __next__(self):
        return next(self.__wrapped)
    def __iter__(self):
        if self.__isgen:
            return self.__wrapped
        return self
    __await__ = __iter__

def coroutine(func):
    """Convert regular generator function to a coroutine."""

    if not callable(func):
        raise TypeError('types.coroutine() expects a callable')

    if (func.__class__ is FunctionType and
        getattr(func, '__code__', None).__class__ is CodeType):

        co_flags = func.__code__.co_flags

        # Check if 'func' is a coroutine function.
        # (0x180 == CO_COROUTINE | CO_ITERABLE_COROUTINE)
        if co_flags & 0x180:
            return func

        # Check if 'func' is a generator function.
        # (0x20 == CO_GENERATOR)
        if co_flags & 0x20:
            # TODO: Implement this in C.
            co = func.__code__
            # 0x100 == CO_ITERABLE_COROUTINE
            func.__code__ = co.replace(co_flags=co.co_flags | 0x100)
            return func

    # The following code is primarily to support functions that
    # return generator-like objects (for instance generators
    # compiled with Cython).

    # Delay functools and _collections_abc import for speeding up types import.
    import functools
    import _collections_abc
    @functools.wraps(func)
    def wrapped(*args, **kwargs):
        coro = func(*args, **kwargs)
        if (coro.__class__ is CoroutineType or
            coro.__class__ is GeneratorType and coro.gi_code.co_flags & 0x100):
            # 'coro' is a native coroutine object or an iterable coroutine
            return coro
        if (isinstance(coro, _collections_abc.Generator) and
            not isinstance(coro, _collections_abc.Coroutine)):
            # 'coro' is either a pure Python generator iterator, or it
            # implements collections.abc.Generator (and does not implement
            # collections.abc.Coroutine).
            return _GeneratorWrapper(coro)
        # 'coro' is either an instance of collections.abc.Coroutine or
        # some other object -- pass it through.
        return coro

    return wrapped

__all__ = [n for n in globals() if not n.startswith('_')]  # for pydoc
