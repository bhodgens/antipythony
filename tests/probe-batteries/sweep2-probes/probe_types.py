"""Probe: types — the 3.14 face: SimpleNamespace, new_class, DynamicClassAttribute, caps."""
import types

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

t("member-count", lambda: len([n for n in dir(types) if not n.startswith("_")]))
t("names", lambda: sorted(n for n in dir(types) if not n.startswith("_")))

t("sn-ctor", lambda: repr(types.SimpleNamespace(a=1, b="two")))
t("sn-empty", lambda: repr(types.SimpleNamespace()))
t("sn-attr", lambda: (lambda ns: (setattr(ns, "c", 3), ns.c)[1])(types.SimpleNamespace()))
t("sn-del", lambda: (lambda ns: (setattr(ns, "d", 1), delattr(ns, "d"), hasattr(ns, "d"))[2])(types.SimpleNamespace()))
t("sn-eq", lambda: types.SimpleNamespace(a=1) == types.SimpleNamespace(a=1))
t("sn-eq-diff", lambda: types.SimpleNamespace(a=1) == types.SimpleNamespace(a=2))
t("sn-ne-str", lambda: types.SimpleNamespace(a=1) == "other")
t("sn-repr-order", lambda: repr(types.SimpleNamespace(b=2, a=1)))
t("sn-init-signature", lambda: str(types.SimpleNamespace.__init__))
t("sn-repr-class", lambda: type(types.SimpleNamespace()).__name__)

t("new-class-ctor", lambda: repr(types.new_class("NC")))
t("new-class-mro", lambda: [c.__name__ for c in types.new_class("NC2", (dict,)).__mro__])
t("new-class-kw", lambda: repr(types.new_class("NC3", (), {"metaclass": type, "namespace": {"x": 1}}).x))
t("resolve-mro", lambda: [c.__name__ for c in types.resolve_bases(()).values()] if False else repr(types.resolve_bases((dict,))))
t("prepare-class", lambda: sorted(types.prepare_class("PC", (), {})[1].__name__ for _ in [0]))

t("TracebackType-ctor", lambda: types.TracebackType(None, None, None, 0) if False else "skip-ctor")
t("traceback-attrs", lambda: hasattr(types.TracebackType, "tb_next"))
t("FrameType-attrs", lambda: hasattr(types.FrameType, "f_back"))
t("CodeType-attrs", lambda: hasattr(types.CodeType, "co_code"))
t("GetSetDescriptor", lambda: type(types.FrameType.f_globals).__name__)
t("MethodDescriptorType", lambda: str(types.MethodDescriptorType(str.upper)))
t("WrapperDescriptorType", lambda: str(types.WrapperDescriptorType(object.__init__)))
t("FunctionType-ctor", lambda: (lambda f: (f(), f.__name__))(types.FunctionType(types.CodeType(0, 0, 0, 0, 0, 0, b"", (), (), "", "", 0, b""), {}) if False else "skip"))
t("LambdaType-is-FunctionType", lambda: types.LambdaType is types.FunctionType)
t("MethodType-binding", lambda: types.MethodType(lambda self: self, "obj").__self__)
t("MethodType-name", lambda: types.MethodType(lambda self: self, "obj").__func__.__name__)
t("BuiltinFunctionType", lambda: str(types.BuiltinFunctionType(len)))
t("ModuleType-ctor", lambda: (lambda m: (m.__name__, "x" if not hasattr(m, "k") else "?"))(types.ModuleType("mm")) if False else types.ModuleType("mm").__name__)
t("ModuleType-setattr", lambda: (lambda m: (setattr(m, "attr", 1), m.attr)[1])(types.ModuleType("mm2")))
t("ModuleType-dict", lambda: isinstance(types.ModuleType("m3").__dict__, dict))
t("GeneratorType", lambda: str(types.GeneratorType((lambda: (yield))())))
t("coroutine-type", lambda: types.CoroutineType.__name__)
t("asyncgen-type", lambda: types.AsyncGeneratorType.__name__)
t("EllipsisType", lambda: types.EllipsisType is type(...))
t("NoneType", lambda: (types.NoneType is type(None), repr(types.NoneType())))
t("NotImplementedType", lambda: types.NotImplementedType.__name__)
t("UnionType", lambda: repr(types.UnionType(int, str)))
t("UnionType-or", lambda: repr((int | str) | float))
t("UnionType-identity", lambda: (int | str) == (int | str))
t("UnionType-flatten", lambda: repr(int | (str | float)))
t("GenericAlias", lambda: repr(types.GenericAlias(list, int)))
t("GenericAlias-origin", lambda: types.GenericAlias(list, int).__origin__ is list)
t("TracebackType-from-tb", lambda: type(_tb()) is types.TracebackType)
t("CoroutineType-not-gen", lambda: types.CoroutineType is not types.GeneratorType)
t("cell-type", lambda: types.CellType.__name__)
t("capsule-type", lambda: hasattr(types, "CapsuleType"))
t("mappingproxy", lambda: repr(types.MappingProxyType({"a": 1})))
t("mappingproxy-immutable", lambda: (lambda mp: setattr(mp, "b", 2))(types.MappingProxyType({})))

def _tb():
    try:
        1 / 0
    except ZeroDivisionError as e:
        return e.__traceback__
