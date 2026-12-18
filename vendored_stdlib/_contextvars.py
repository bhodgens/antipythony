# antipythony v0 stub: the ContextVar surface _py_warnings uses.
# Real context-isolation semantics are a documented v0 gap — a single global
# slot backs every ContextVar.
#
# gh #248: ContextVar.get() MUST raise LookupError when the var is unset and
# no default is supplied (CPython semantics). Returning None made
# _pydecimal.getcontext() hand back None, and Decimal(1) + 1 crashed with
# "'NoneType' object has no attribute 'rounding'". get(default) also must
# distinguish "default given" from "default=None" — CPython returns the
# CALLER's default verbatim, including None.
#
# gh #482: the CONSTRUCTOR side of the same distinction. default=None in the
# signature conflated "no default supplied" with "explicit default=None":
# ContextVar('x', default=None).get() wrongly raised LookupError (live
# CPython 3.14.7 returns None). _MISSING is the sentinel CPython uses; an
# unset var raises LookupError only when no default was supplied.

_MISSING = object()


class ContextVar:
    def __init__(self, name, default=_MISSING):
        self._name = name
        self._default = default
        self._value = default
        self._set = False

    @property
    def name(self):
        return self._name

    def get(self, *args):
        if len(args) > 1:
            raise TypeError(
                "get expected at most 1 argument, got %d" % len(args)
            )
        if self._set:
            return self._value
        if args:
            return args[0]
        if self._default is not _MISSING:
            return self._default
        raise LookupError(f"no context value set for {self._name!r}")

    def set(self, value):
        token = (self._value, self._set)
        self._value = value
        self._set = True
        return token

    def reset(self, token):
        self._value, self._set = token


class Token:
    __slots__ = ("_var", "_old", "_used")

    def __init__(self, var, old):
        self._var = var
        self._old = old
        self._used = False


class Context:
    """Inert single-context surface: every ContextVar shares one slot, so
    run()/copy() are identity-like operations (documented v0 gap)."""

    def run(self, callable, *args, **kwargs):
        return callable(*args, **kwargs)

    def copy(self):
        return self

    def get(self, name):
        raise AttributeError(name)


def copy_context():
    return Context()
