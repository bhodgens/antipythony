"""Probe: dataclasses — field defaults, repr/eq ordering, frozen, kw_only, slots edge."""
import dataclasses
from dataclasses import dataclass, field, fields, asdict, astuple, make_dataclass, replace, is_dataclass, InitVar

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

@dataclass
class D1:
    a: int
    b: str = "x"

@dataclass(frozen=True)
class FD:
    a: int
    b: list = field(default_factory=list)

@dataclass
class KD:
    a: int = field(kw_only=True, default=1)
    b: int = 2

@dataclass
class CD:
    a: int
    b: int
    def __post_init__(self):
        self.b = self.a * 2

@dataclass
class PD:
    x: int
    _priv: int = field(default=0, repr=False)
    hidden: int = field(default=0, repr=False, compare=False)

t("module-version", lambda: dataclasses.__version__ if hasattr(dataclasses, "__version__") else "absent")
t("d1-ctor", lambda: repr(D1(1)))
t("d1-ctor-kw", lambda: repr(D1(a=1, b="y")))
t("d1-missing-arg", lambda: D1())
t("d1-eq", lambda: D1(1) == D1(1, "x"))
t("d1-fields", lambda: [(f.name, f.type if isinstance(f.type, str) else f.type.__name__, f.default, f.default_factory == dataclasses.MISSING) for f in fields(D1)])
t("d1-asdict", lambda: asdict(D1(1)))
t("d1-astuple", lambda: astuple(D1(1)))
t("d1-replace", lambda: repr(replace(D1(1), b="z")))
t("d1-replace-bad-kw", lambda: replace(D1(1), nope=2))
t("is-dc", lambda: (is_dataclass(D1), is_dataclass(D1(1)), is_dataclass(int), is_dataclass(3)))
t("is-dc-str", lambda: (is_dataclass("D1"), is_dataclass(NotADC := type("X", (), {}))))
t("frozen-set-attr", lambda: setattr(FD(1), "a", 2))
t("frozen-del-attr", lambda: (lambda o: object.__delattr__(o, "a"))(FD(1)))
t("frozen-eq", lambda: FD(1) == FD(1))
t("frozen-hash", lambda: hash(FD(1)) == hash(FD(1)))
t("mutable-hash", lambda: hash(D1(1)))
t("frozen-default-factory", lambda: repr(FD(1).b))
t("frozen-default-factory-distinct", lambda: FD(1).b is FD(1).b)
t("kw-only-order", lambda: repr(KD(b=5)))
t("kw-only-error", lambda: KD(5))
t("post-init", lambda: repr(CD(3)))
t("post-init-arg", lambda: repr(CD(3, 9)))
t("repr-hiding", lambda: repr(PD(1, 2, 3)))
t("MISSING-repr", lambda: repr(dataclasses.MISSING))
t("MISSING-type", lambda: type(dataclasses.MISSING).__name__)
t("field-no-default-repr", lambda: repr(field(default=5)))
t("make-dc", lambda: repr(make_dataclass("P", [("x", int), ("y", int)])(1, 2)))
t("make-dc-bad-name", lambda: make_dataclass("P", [("1bad", int)]))
t("make-dc-bad-fieldname-type", lambda: make_dataclass("P", [(3, int)]))
t("non-field-default-mutable", lambda: make_dataclass("Q", [("x", int, [])]))
t("inherit-order", lambda: repr(_make_sub()()))
t("process-type-hints", lambda: hasattr(dataclasses, "_process_class") and "private" or "open")
t("d1-doc", lambda: D1.__doc__)
t("d1-dict", lambda: D1(1).__dict__)
t("frozen-dict", lambda: FD(1).__dict__)
t("d1-setattr-ok", lambda: (lambda d: (setattr(d, "a", 9), d.a)[1])(D1(1)))
t("slots-dc", lambda: repr(_make_slots()()))
t("initvar", lambda: repr(_make_initvar()(1)))
t("initvar-repr-only", lambda: repr(_make_initvar_repr()(1)))
t("pattern-match", lambda: _match(D1(5)))
t("field-metadata", lambda: field(default=0, metadata={"u": 1}).metadata["u"])
t("fields-non-dc", lambda: fields(int))
t("asdict-deep", lambda: asdict(Inner()))
t("KIND-class", lambda: (dataclasses._FIELD, dataclasses._FIELD_CLASSVAR, dataclasses._FIELD_INITVAR))
t("abc-annotation-no-default", lambda: _make_abcvar())
t("dup-field", lambda: _make_dup())
t("default-default-factory-conflict", lambda: _make_conflict())

def _make_sub():
    @dataclass
    class Base:
        a: int
        b: int = 0
    @dataclass
    class Sub(Base):
        c: int = 1
    return Sub

def _make_slots():
    try:
        @dataclass(slots=True)
        class S:
            a: int
    except TypeError:
        class S:
            pass
        S.__name__ = "S-slots-typerr"
    return S

def _make_initvar():
    @dataclass
    class IV:
        x: InitVar[int]
        y: int = 0
        def __post_init__(self, x):
            self.y = x
    return IV

def _make_initvar_repr():
    @dataclass
    class IV2:
        x: InitVar[int]
    return IV2

def _make_abcvar():
    try:
        @dataclass
        class CV:
            x: int
            y: int = 1
            z: str = "s"
            x: int = 2
    except TypeError as e:
        return e
    return "no-error"

def _make_dup():
    try:
        @dataclass
        class Dup:
            x: int = 1
            x: int = 2
    except TypeError as e:
        return e
    return "no-error"

def _make_conflict():
    try:
        @dataclass
        class C:
            x: int = field(default=1, default_factory=int)
    except TypeError as e:
        return e
    return "no-error"

@dataclass
class Inner:
    items: list = field(default_factory=lambda: [D1(1)])

def _match(d):
    match d:
        case D1(a=x):
            return x
        case _:
            return None
