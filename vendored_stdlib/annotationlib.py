"""antipythony deviation shim — annotationlib (see docs/lxml-shim.md)."""

import enum
import types


class Format(enum.IntEnum):
    # gh #348 residual: member values are byte-pinned to CPython 3.14
    # (annotationlib.Format) — VALUE_WITH_FAKE_GLOBALS exists between VALUE
    # and FORWARDREF and STRING sorts LAST (probed 3.14.7: list(Format) ->
    # VALUE=1, VALUE_WITH_FAKE_GLOBALS=2, FORWARDREF=3, STRING=4).
    VALUE = 1
    VALUE_WITH_FAKE_GLOBALS = 2
    FORWARDREF = 3
    STRING = 4


class ForwardRef:
    """Stub forward reference: v0 keeps the raw text only."""

    __slots__ = ("__forward_arg__", "__forward_module__", "__forward_is_class__",
                 "__forward_value__", "__forward_evaluated__", "__owner__",
                 "__cell__")

    __forward__names__ = ()

    def __init__(self, arg, *, module=None, owner=None, is_class=False,
                 is_argument=True, **_w110_extra):
        # W110 (T2): typing._make_forward_ref forwards is_argument= (CPython
        # 3.14 signature). Accept and ignore it — our evaluate path doesn't
        # distinguish argument vs non-argument forward refs.
        if isinstance(arg, types.FunctionType):
            arg = getattr(arg, "__name__", "")
        self.__forward_arg__ = arg
        self.__forward_module__ = module
        self.__forward_is_class__ = is_class
        # Issue #20 follow-up (T3 S2.5): typing.evaluate_forward_ref reads
        # forward_ref.__owner__ (typing.py:1024/1028) and _make_forward_ref
        # forwards it (typing.py:971) — the attribute must exist (None when
        # unset, CPython slot default). __slots__ declared it but v0 __init__
        # never assigned it, so reads raised AttributeError.
        self.__owner__ = owner

    def __repr__(self):
        return f"ForwardRef({self.__forward_arg__!r})"

    @property
    def __forward_code__(self):
        # T1-d (typing._make_forward_ref eagerly compiles the arg text so
        # __forward_code__ probes work): v0 compiles the string.
        return compile(str(self.__forward_arg__), "<forward_ref>", "eval")

    def __eq__(self, other):
        return (
            isinstance(other, ForwardRef)
            and self.__forward_arg__ == other.__forward_arg__
        )

    def __hash__(self):
        return hash(self.__forward_arg__)

    def evaluate(self, globals=None, locals=None, owner=None, defaults=None,
                 format=1, emit_values=None, **_kw):
        # W110 (T2): get_type_hints(Format.FORWARDREF) evaluates simple
        # string annotations via this path. Builtins resolve through the
        # __forward_module__ (or the eval globals' builtins) — enough for
        # singledispatch's register(func) annotation probe.
        code = getattr(self, "__forward_code__", None)
        if code is None:
            raise NotImplementedError(
                "annotationlib.ForwardRef.evaluate is not supported in v0"
            )
        g = dict(globals) if globals else {}
        if "__builtins__" not in g:
            import builtins as _b
            g["__builtins__"] = _b
        l = dict(locals) if locals else {}
        # 02.08f (s026): the recorded annotation is dump_expr_inline SOURCE
        # ('int' WITH quotes for a quoted "int" annotation) — strip one
        # layer of string-literal quoting before eval so h("int") resolves.
        arg = self.__forward_arg__
        if isinstance(arg, str) and len(arg) >= 2 and arg[0] == arg[-1] and arg[0] in "'\"":
            arg = arg[1:-1]
        val = eval(arg, g, l)
        if isinstance(val, str):
            # unresolved string stays a ForwardRef under FORWARDREF format
            return self
        return val

    def __forward_evaluate__(self, *args, **kwargs):
        raise NotImplementedError(
            "annotationlib.ForwardRef evaluation is not supported in v0"
        )


def get_annotations(obj, *, globals=None, locals=None, eval_str=False,
                    annotation_format=Format.VALUE, owner=None, format=None):
    """Return obj.__annotations__ (v0: the raw dict, never evaluated).

    CPython semantics: __annotations__ on a CLASS returns that
    class's OWN annotations, never inherited ones. Our runtime's
    class-attr getattr walks the MRO, so read the class's own
    namespace dict directly and only fall back to getattr for
    non-class objects (modules/functions).
    """
    import os as _os_ga
    _ga = _ap_env_flag("APX_SFCDBG")
    if _ga:
        import sys as _sys_ga
        _sys_ga.stderr.write("[GA] enter %s\n" % type(obj).__name__)
    d = None
    if isinstance(obj, type):
        # antipythony (wave-80): classes (esp. typing._ProtocolMeta
        # instances) — read the OWN namespace via vars() to avoid
        # the general attr machinery (a None-descriptor call).
        try:
            d = vars(obj)
        except Exception:
            d = None
    else:
        d = getattr(obj, "__dict__", None)
    if _ga:
        _sys_ga.stderr.write("[GA] dict-ok %r\n" % (d is not None))
    if _ga:
        _sys_ga.stderr.write("[GA] pre-hasattr\n")
    # gh #348: a MODULE's __annotations__ rows carry SOURCE strings ('int');
    # CPython's get_annotations answers EVALUATED objects (Format.VALUE).
    # Route a module with an __annotate__ face through the callable (same
    # as the class path below) so the VALUE format resolves. A module whose
    # callable is missing (importer-executed modules) keeps the raw dict.
    if d is not None and hasattr(d, "get"):
        if _ga:
            _sys_ga.stderr.write("[GA] pre-dget\n")
        try:
            own = d.get("__annotations__")
        except Exception:
            own = None
        # gh #348: MODULE face — the __annotate__ callable answers the
        # EVALUATED dict (Format.VALUE); the recorded rows are source
        # strings. Module objects aren't `type`, so the class annotate_fn
        # path below never fires for them — consult the callable HERE when
        # the module carries one (importer-executed modules keep raw rows).
        if (
            own is not None
            and getattr(obj, "__class__", None).__name__ == "module"
        ):
            mod_annotate = None
            try:
                mod_annotate = getattr(obj, "__annotate__", None)
            except Exception:
                mod_annotate = None
            if callable(mod_annotate) and repr(mod_annotate).startswith(
                "<function __annotate__"
            ):
                _fmt_eff = format if format is not None else annotation_format
                # gh #348 residual: CPython keeps the SOURCE annotations
                # separately from the evaluated dict — get_annotations(STRING)
                # answers source strings even AFTER a VALUE read evaluated the
                # dict, and FORWARDREF evals the source names against the
                # module globals (probed 3.14.7). The callable itself raises
                # NotImplementedError for both; the module face answers from
                # the marker's pristine source snapshot (__ap_source_anns__)
                # instead. VWFG (2) needs an owner argument — ValueError.
                if _fmt_eff == 2 or getattr(_fmt_eff, "value", None) == 2:
                    raise ValueError(
                        "format must be Format.VALUE, Format.FORWARDREF or"
                        " Format.STRING"
                    )
                if _fmt_eff == 4 or getattr(_fmt_eff, "value", None) == 4:
                    _src = None
                    try:
                        _src = getattr(mod_annotate, "__ap_source_anns__", None)
                    except Exception:
                        _src = None
                    if isinstance(_src, dict):
                        return dict(_src)
                if _fmt_eff == 3 or getattr(_fmt_eff, "value", None) == 3:
                    # FORWARDREF answers the LIVE annotations dict with every
                    # remaining SOURCE row eval'd against the module globals
                    # (oracle: post-hoc user rows survive, probed 3.14.7).
                    if own is not None:
                        _mdict = getattr(obj, "__dict__", None) or {}
                        _out = {}
                        for _k, _v in own.items():
                            if isinstance(_v, str):
                                try:
                                    _out[_k] = eval(_v, dict(_mdict))
                                except Exception:
                                    _out[_k] = _v
                            else:
                                _out[_k] = _v
                        return _out
                try:
                    res = mod_annotate(_fmt_eff)
                    if isinstance(res, dict):
                        return res
                except Exception:
                    pass
        if own is not None:
            # 02.08f (s020): resolve single-name SOURCE strings through the
            # function's __globals__ (inspect.signature parity).
            if own:
                glo = None
                try:
                    glo = getattr(obj, "__globals__", None)
                except Exception:
                    glo = None
                # stdlib-sweep (class VALUE/FORWARDREF face): a CLASS's
                # recorded rows are source strings and a class has no
                # __globals__ — resolve against its module globals (with a
                # builtins+class-dict fallback for unregistered __main__
                # faces). CPython answers evaluated objects for VALUE and
                # resolvable names for FORWARDREF (dataclasses f.type rows).
                _fmt_eff_own = format if format is not None else annotation_format
                _is_class = isinstance(obj, type)
                if (
                    _is_class
                    and glo is None
                    and (
                        _fmt_eff_own == Format.VALUE
                        or _fmt_eff_own == Format.FORWARDREF
                    )
                ):
                    try:
                        import sys as _sys_modc
                        mod = _sys_modc.modules.get(
                            vars(obj).get("__module__", ""), None
                        )
                        glo = getattr(mod, "__dict__", None)
                    except Exception:
                        glo = None
                    if glo is None:
                        try:
                            import builtins as _builtins
                            glo = dict(_builtins.__dict__)
                            glo.update(vars(obj))
                        except Exception:
                            glo = None
                if glo is not None:
                    out = {}
                    changed = False
                    for k, v in own.items():
                        nv = v
                        if isinstance(v, str) and len(v) >= 2 and v[0] == v[-1] and v[0] in "'\"":
                            # recorder: LitStr anns recorded as repr(inner)
                            # ("'str'"), unquoted anns as bare source ('int').
                            nv = v[1:-1]
                            changed = True
                            if eval_str:
                                # eval_str=True: string-form annotations eval
                                # (CPython: b: "str" + eval_str -> class str)
                                try:
                                    nv = eval(nv, dict(glo))
                                except Exception:
                                    pass
                        elif isinstance(v, str):
                            # bare source: eval through globals
                            try:
                                nv = eval(v, dict(glo))
                                changed = True
                            except Exception:
                                pass
                        out[k] = nv
                    if changed:
                        return out
            # stdlib-sweep (PEP 649 function face): an EMPTY recorded dict
            # with a live __annotate__ callable is the make_dataclass shape —
            # fall through to the function __annotate__ arm below instead of
            # answering {} here.
            if own or not callable(getattr(obj, "__annotate__", None)):
                return own
        elif isinstance(obj, type):
            # s025 (PEP 649/749): a class may carry its annotations in
            # __annotate__ (make_dataclass sets cls.__annotate__) with no
            # __annotations__ dict at all — consult the callable before
            # answering empty (the old shape returned {} and
            # _process_class then raised "'y' is a field but has no type
            # annotation" for make_dataclass-created classes).
            annotate_fn = None
            try:
                annotate_fn = d.get("__annotate__")
            except Exception:
                annotate_fn = None
            if annotate_fn is None:
                try:
                    annotate_fn = getattr(obj, "__annotate__", None)
                except Exception:
                    annotate_fn = None
            if callable(annotate_fn):
                try:
                    # pass the RESOLVED format (dataclasses calls with
                    # format=FORWARDREF; annotation_format defaults to VALUE
                    # and would trip make_dataclass's value_blocked guard).
                    res = annotate_fn(format if format is not None else annotation_format)
                    if _ga:
                        _sys_ga.stderr.write("[GA] annotate_fn ok %r\n" % (type(res).__name__,))
                    if isinstance(res, dict):
                        # stdlib-sweep (VALUE face): CPython answers the
                        # EVALUATED annotation objects for Format.VALUE; the
                        # runtime records source strings ('int'). Resolve
                        # single-name strings through the class's module
                        # globals so field.type faces match (dataclasses
                        # f.type rows, TypedDict/NamedTuple consumers).
                        # FORWARDREF rides the same eval: CPython resolves
                        # resolvable names at class creation (3.14 _process_class
                        # reads FORWARDREF and stores the class objects on
                        # f.type); unresolvable strings KEEP the string, which
                        # is CPython's genuine-forward-ref posture.
                        _cls_fmt_eff = format if format is not None else annotation_format
                        if _cls_fmt_eff == Format.VALUE or _cls_fmt_eff == Format.FORWARDREF:
                            glo = None
                            try:
                                import sys as _sys_modg
                                mod = _sys_modg.modules.get(
                                    vars(obj).get("__module__", ""), None
                                )
                                glo = getattr(mod, "__dict__", None)
                            except Exception:
                                glo = None
                            if glo is None:
                                # stdlib-sweep: __main__ (and importer-executed
                                # faces) may not sit in sys.modules — fall back
                                # to the class namespace + builtins so plain
                                # name annotations ('int', 'str') still resolve.
                                try:
                                    import builtins as _builtins
                                    glo = dict(_builtins.__dict__)
                                    glo.update(vars(obj))
                                except Exception:
                                    glo = None
                            if glo is not None:
                                out = {}
                                changed = False
                                for k, v in res.items():
                                    nv = v
                                    if isinstance(v, str):
                                        try:
                                            nv = eval(v, dict(glo))
                                            changed = True
                                        except Exception:
                                            pass
                                    out[k] = nv
                                if changed:
                                    return out
                        return res
                except Exception as _e:
                    if _ga:
                        _sys_ga.stderr.write("[GA] annotate_fn ERR %s %r\n" % (type(_e).__name__, str(_e)[:120]))
            return {}
    # stdlib-sweep (PEP 649 function face): a FUNCTION may carry
    # __annotate__ (dataclasses' generated methods attach one) with no
    # __annotations__ dict at all. CPython's annotationlib consults the
    # callable for functions too — without this arm every dataclass-generated
    # __init__ introspects as un-annotated (inspect.signature loses ': int').
    if not isinstance(obj, (type, dict)) and d is not None:
        fn_annotate = None
        try:
            fn_annotate = getattr(obj, "__annotate__", None)
        except Exception:
            fn_annotate = None
        if callable(fn_annotate):
            try:
                fn_res = fn_annotate(format if format is not None else annotation_format)
                if isinstance(fn_res, dict):
                    # stdlib-sweep (VALUE face): resolve recorded source-string
                    # annotations through the function's defining globals so
                    # inspect.signature renders 'a: int' not (a: 'int') —
                    # same posture as the class arm above and the s020
                    # module face below.
                    _fmt_eff = format if format is not None else annotation_format
                    if _fmt_eff == Format.VALUE:
                        glo = None
                        try:
                            glo = getattr(obj, "__globals__", None)
                        except Exception:
                            glo = None
                        if glo is not None:
                            out = {}
                            changed = False
                            for k, v in fn_res.items():
                                nv = v
                                if isinstance(v, str):
                                    try:
                                        nv = eval(v, dict(glo))
                                        changed = True
                                    except Exception:
                                        pass
                                out[k] = nv
                            if changed:
                                return out
                    return fn_res
            except Exception:
                pass
    anns = getattr(obj, "__annotations__", None)
    if anns is None:
        return {}
    # 02.08f (s020): the recorded annotations are dump_expr_inline SOURCE
    # strings ('int' WITH quotes for ). VALUE format + plain names:
    # resolve each single-name string through the object's globals so
    # inspect.signature renders 'a: int' not (a: 'int'). Unquoted-string
    # annotations (b: "str") keep their inner text after the literal strip.
    if anns and isinstance(obj, dict) is False:
        glo = None
        try:
            glo = getattr(obj, "__globals__", None)
        except Exception:
            glo = None
        if glo is not None:
            out = {}
            changed = False
            for k, v in anns.items():
                nv = v
                if isinstance(v, str) and len(v) >= 2 and v[0] == v[-1] and v[0] in "'\"":
                    nv = v[1:-1]
                    changed = True
                out[k] = nv
            if changed:
                return out
    return anns


def get_annotate_from_class_namespace(ns, *, owner=None):
    """v0: return the __annotations__-style dict as a callable shim."""
    anns = ns.get("__annotations__") if hasattr(ns, "get") else None
    if anns is None:
        return None

    def _annotate():
        return dict(anns)

    return _annotate


def call_annotate_function(annotate, format, *, owner=None,
                           globals=None, locals=None):
    # 02.08f (s026): the object-virtual __annotate__ MARKER answers None
    # (no annotations on object) — short-circuit instead of calling it
    # (the marker name is not a callable in module scope).
    if annotate is not None and getattr(annotate, '__class__', None) is not None:
        cls = getattr(annotate, '__class__', None)
        if getattr(cls, '__name__', '') == 'function' and getattr(annotate, '__module__', '') == 'builtins':
            pass
    try:
        nm = repr(annotate)
    except Exception:
        nm = ''
    if '__object_virtual___annotate____' in nm or 'object_virtual' in nm:
        return {}
    # gh #20 sweep: CPython passes the FORMAT through to the annotate fn
    # (the 3.14 __annotate__(format, /) protocol; probed upstream shim
    # behavior). The old zero-arg call TypeError'd on every TypedDict
    # base walk ("missing 1 required positional argument: 'format'").
    return annotate(format)


def annotations_to_string(anns):
    return {k: str(v) for k, v in anns.items()}


def type_repr(value):
    """Convert a value to a format suitable for the STRING format (CPython
    parity, simplified: repr() for most objects; bare qualname for builtins)."""
    import inspect

    if isinstance(value, type) or inspect.isfunction(value):
        module = getattr(value, "__module__", "")
        qualname = getattr(value, "__qualname__", getattr(value, "__name__", "?"))
        if module == "builtins":
            return qualname
        return f"{module}.{qualname}"
    if value is Ellipsis:
        return "..."
    return repr(value)


# antipythony (gh #602 T7): the APX_* probes below are instrumentation this
# runtime ADDS — they must stay semantically invisible. CPython's
# os.environ.get never raises; a KeyError escaping a probe inside deep walks
# (the dataclass signature path) latches phantom __context__ state that
# corrupts later traceback renders. Non-raising read, same contract.
def _ap_env_flag(name):
    # gh #602 T7: engine face — a KeyError raised inside a try/except during
    # the dataclass exec'd-fn signature walk can escape the handler, so the
    # probe avoids raising at all: read the _Environ backing dict directly
    # (never raises; the encode/decode round-trip is str-identity on posix).
    try:
        import os as _os_probe
        env = _os_probe.environ
        key = env.encodekey(name) if hasattr(env, "encodekey") else name
        val = env._data.get(key)
        return env.decodevalue(val) if val is not None else None
    except Exception:
        return None
