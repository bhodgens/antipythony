import sys
import typing
L = typing.List[int]
print("module", repr(L.__module__))
print("qualname", repr(L.__qualname__))
print("repr", repr(L))
print("unsub_module", repr(typing.List.__module__))
print("unsub_qualname", repr(typing.List.__qualname__))
print("unsub_repr", repr(typing.List))
C = typing.Callable[[int], str]
print("callable_repr", repr(C))
T = typing.TypeVar("T")
print("typevar_repr", repr(T))
print("typevar_module", repr(T.__module__))
U = int | str
print("union_module", repr(U.__module__))
print("union_name", repr(U.__name__))
print("union_qualname", repr(U.__qualname__))
print("union_repr", repr(U))
print("origin_module", repr(L.__origin__.__module__))
G = typing.Generic
try:
    P = typing.Pattern[str]
    print("pattern_repr", repr(P))
except AttributeError:
    print("pattern_repr ABSENT")
try:
    IT = typing.Iterable[int]
    print("iter_repr", repr(IT), IT.__module__, IT.__qualname__)
except Exception as e:
    print("iter FAIL", type(e).__name__)
