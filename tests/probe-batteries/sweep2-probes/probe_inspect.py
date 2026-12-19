"""Probe: inspect — signatures, getmembers, frame introspection (pure-object, no source)."""
import inspect

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

def f1(a, b=2, *args, c, d=4, **kw):
    pass

def f2(a: int, b: str = "x") -> float:
    pass

class C:
    def m(self, x):
        pass

    @staticmethod
    def s(y):
        pass

    @classmethod
    def cm(cls, z):
        pass

    @property
    def p(self):
        return 1

def gen():
    yield 1

async def agen():
    yield 1

async def afunc():
    pass

def deco(fn):
    return fn

@deco
def decorated():
    pass

t("sig-f1", lambda: str(inspect.signature(f1)))
t("sig-f2-annots", lambda: [(p.name, p.annotation if isinstance(p.annotation, str) else p.annotation.__name__, p.default) for p in inspect.signature(f2).parameters.values()])
t("sig-f1-kind-names", lambda: [(p.name, str(p.kind)) for p in inspect.signature(f1).parameters.values()])
t("sig-return", lambda: str(inspect.signature(f2).return_annotation.__name__))
t("sig-lambda", lambda: str(inspect.signature(lambda x, y=1: x)))
t("sig-builtin-len", lambda: inspect.signature(len))
t("sig-class", lambda: str(inspect.signature(C)))
t("sig-object", lambda: inspect.signature(42))
t("sig-empty-sig", lambda: str(inspect.signature(lambda: None)))
t("is-function", lambda: (inspect.isfunction(f1), inspect.isfunction(C), inspect.ismethod(C().m)))
t("ismethod", lambda: (inspect.ismethod(f1), inspect.ismethod(C().m), inspect.ismethod(C.m)))
t("is-generator", lambda: (inspect.isgeneratorfunction(gen), inspect.isgenerator(gen())))
t("is-coroutine", lambda: (inspect.iscoroutinefunction(afunc), inspect.isasyncgenfunction(agen)))
t("is-awaitable", lambda: inspect.isawaitable(afunc()))
t("isclass", lambda: (inspect.isclass(C), inspect.isclass(f1)))
t("isroutine", lambda: (inspect.isroutine(f1), inspect.isroutine(len)))
t("isabstract", lambda: inspect.isabstract(C))
t("getmembers-class", lambda: sorted(n for n, v in inspect.getmembers(C) if not n.startswith("__")))
t("getmembers-instance", lambda: sorted(n for n, v in inspect.getmembers(C()) if not n.startswith("__")))
t("getmembers-error", lambda: inspect.getmembers(42)[:2])
t("ismethoddescriptor", lambda: (inspect.ismethoddescriptor(C.m), inspect.ismethoddescriptor(str.upper)))
t("isdatadescriptor", lambda: (inspect.isdatadescriptor(C.p), inspect.isdatadescriptor(C.m)))
t("getdoc", lambda: inspect.getdoc(f1))
t("getcomments", lambda: inspect.getcomments(f1))
t("unwrap-chain", lambda: inspect.unwrap(decorated) is decorated)
t("getfullargspec-f1", lambda: inspect.getfullargspec(f1)[:6])
t("getfullargspec-lambda", lambda: inspect.getfullargspec(lambda x: x)[0])
t("getfullargspec-builtin", lambda: inspect.getfullargspec(len))
t("formatargvalues", lambda: hasattr(inspect, "formatargvalues"))
t("currentframe", lambda: inspect.currentframe() is not None)
t("frame-fno", lambda: (lambda fr: (fr.f_code.co_name, fr.f_lineno > 0))(_capframe()))
t("stack-depth", lambda: len(inspect.stack()) >= 1)
t("isframe-code", lambda: (lambda fr: inspect.iscode(fr.f_code) and inspect.isframe(fr))(_capframe()))
t("getouterframes", lambda: (lambda fr: inspect.getouterframes(fr)[0][3])(_capframe()))
t("getinnerframes", lambda: (lambda fr: inspect.getinnerframes(fr))(None) if False else "skip")
t("getargvalues", lambda: (lambda a: (a.args, a.varargs, a.varkw))(_capargs()))
t("ismodule", lambda: (inspect.ismodule(inspect), inspect.ismodule(42)))
t("ismapping", lambda: inspect.ismapping({}))
t("isawaitable-int", lambda: inspect.isawaitable(42))
t("getgeneratorstate", lambda: inspect.getgeneratorstate(gen()))
t("bind-partial", lambda: str(inspect.signature(f1).bind(1, c=3)))
t("bind-missing", lambda: inspect.signature(f1).bind(1))
t("bind-too-many", lambda: inspect.signature(f2).bind(1, "a", "b"))
t("signature-parameters-immutable", lambda: inspect.signature(f2).parameters["a"].replace(name="z").name)
t("Parameter-objects", lambda: (inspect.Parameter.POSITIONAL_ONLY, str(inspect.Parameter.KEYWORD_ONLY), str(inspect.Parameter.VAR_POSITIONAL)))
t("module-getmembers-count", lambda: len(inspect.getmembers(inspect)))
t("getmembers-predicate", lambda: sorted(n for n, v in inspect.getmembers(inspect, inspect.isfunction) if n.startswith("is"))[:8])
t("getmoduleinfo", lambda: inspect.getmodule(C) is __import__("__main__") or inspect.getmodule(C).__name__)
t("type2kind", lambda: str(inspect.Parameter.kind.__members__["POSITIONAL_OR_KEYWORD"]))

def _capframe():
    return inspect.currentframe()

def _capargs():
    def inner(p, *rest, **opts):
        return inspect.getargvalues(inspect.currentframe())
    return inner(1, 2, k=3)
