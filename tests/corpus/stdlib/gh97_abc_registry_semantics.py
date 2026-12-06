# Issue #97: ABCMeta.__subclasscheck__ registry semantics (CPython 3.14).
#
# Cites: S-05-4 (row abc); gh #97. Slice: gh-fix pins — reference bytes
# pinned by /opt/homebrew/bin/python3.14 (3.14.7).
#
# Semantics under test: the registry consulted by issubclass/isinstance is
# the one ABCMeta.register() maintains via the _abc accelerator state — a
# hand-poked _abc_registry class attribute is IGNORED (CPython 3.14 keeps
# the registry in _abc_impl-adjacent accelerator state; the pure-Python
# _py_abc fallback's plain _abc_registry attribute is hand-pokeable and
# diverged — the #97 bug: issubclass answered True where CPython answers
# False).
import abc

# Pin 1: hand-poked _abc_registry must NOT make issubclass True.
class R(abc.ABC):
    _abc_registry = set()

class S:
    pass

R._abc_registry.add(S)
print("hand-poked:", issubclass(S, R))

# Pin 2: a real register() IS honored.
R.register(S)
print("registered:", issubclass(S, R))

# Pin 3/4/5: __subclasshook__ precedence (True / False / NotImplemented).
class H1(abc.ABC):
    @classmethod
    def __subclasshook__(cls, s):
        return True

class H2(abc.ABC):
    @classmethod
    def __subclasshook__(cls, s):
        return False

class H3(abc.ABC):
    @classmethod
    def __subclasshook__(cls, s):
        return NotImplemented

class X:
    pass

print("hook True:", issubclass(X, H1))
print("hook False:", issubclass(X, H2))
print("hook NotImplemented:", issubclass(X, H3))

# Pin 6: a False hook beats the real MRO relation.
class H4(abc.ABC):
    @classmethod
    def __subclasshook__(cls, s):
        return False

class E(H4):
    pass

print("hook beats MRO:", issubclass(E, H4))

# Pin 12: NotImplemented falls through to the MRO walk.
class H5(abc.ABC):
    @classmethod
    def __subclasshook__(cls, s):
        return NotImplemented

class F(H5):
    pass

print("NotImplemented falls to MRO:", issubclass(F, H5))

# Pin 7: subclass of a REGISTERED class counts (recursive registry walk).
class P(abc.ABC):
    pass

class C(abc.ABC):
    pass

class D(C):
    pass

P.register(C)
print("subclass-of-registered:", issubclass(D, P))

# Pin 8: isinstance honors the registry (registered instance face).
class Y:
    pass

P.register(Y)
print("isinstance-registered:", isinstance(Y(), P))

# Pin 9: register(non-type) raises CPython-exact TypeError.
try:
    P.register(42)
    print("pin9: MISSING")
except TypeError as e:
    print("reg TypeError:", e)

# Pin 10/11: issubclass argument TypeErrors, CPython-exact wording.
try:
    issubclass(42, P)
    print("pin10: MISSING")
except TypeError as e:
    print("arg1:", e)

try:
    issubclass(X, 42)
    print("pin11: MISSING")
except TypeError as e:
    print("arg2:", e)

# Pin 13: tuple second arg.
print("tuple arg:", issubclass(D, (P, int)))

# Pin 14: the register() inheritance-cycle guard stays CPython-exact
# (issubclass-based cycle check must NOT mis-fire on the accelerator).
class W(abc.ABC):
    pass

try:
    W.register(W)
    print("self-register ok (no-op)")
except RuntimeError as e:
    print("cycle:", e)
