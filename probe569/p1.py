import enum
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class Color(enum.Enum):
    RED = 1
    GREEN = 2
    BLUE = 3
t("len-color", lambda: len(Color))
t("str-color", lambda: str(Color))
t("lt-members", lambda: Color.RED < Color.GREEN)
t("gt-members", lambda: Color.RED > Color.GREEN)
t("le-members", lambda: Color.RED <= Color.GREEN)
t("sort-members", lambda: str(sorted(Color)))
t("funcapi-str", lambda: str(enum.Enum("Color", "RED GREEN")))
t("funcapi-len", lambda: len(enum.Enum("C2", ["X", "Y"])))
t("funcapi-repr", lambda: repr(enum.Enum("C2", ["X", "Y"]).X))
t("funcapi-int-miss", lambda: enum.Enum("C2", ["X", "Y"])(5))
t("funcapi-int", lambda: int(enum.IntEnum("I", {"A": 1}).A))
t("funcapi-intenum-str", lambda: str(enum.IntEnum("I", {"A": 1}).A))
t("funcapi-strenum-str", lambda: str(enum.StrEnum("S", {"X": "x"}).X))
t("funcapi-dict", lambda: str(list(enum.Enum("C3", {"A": 10, "B": 20}))))
t("str-fmt", lambda: "%s" % Color.RED)
t("format-fmt", lambda: format(Color.RED))
t("member-call-str", lambda: str(Color.RED.name))
