# gh #438 stages 2-3 differential driver: real BaseModel instantiate+validate.
# Run under CPython+real pydantic_core (expected bytes) and under
# antipythony + the nested shim (must match byte-exact on the tagged lines).
import sys

from pydantic import BaseModel


class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int


# --- valid instantiation + round-trip -----------------------------------
m = ChatMessage(role="user", content="hello", turn=3)
print("OK", m.role, m.content, m.turn)
print("DICT", m.model_dump())
print("FS", sorted(m.__pydantic_fields_set__))
print("TYPE", type(m).__name__)

# --- coercion shapes ------------------------------------------------------
m2 = ChatMessage(role="u", content="c", turn="7")  # str->int parses
print("COERCE", repr(m2.role), repr(m2.content), repr(m2.turn))
try:
    ChatMessage(role=1, content="c", turn=1)  # int->str rejected
    print("ISTR_MISSED")
except Exception as e:
    errs = e.errors()
    d = errs[0]
    print("ISTR", d["type"], tuple(d["loc"]), d["msg"])
try:
    ChatMessage(role="u", content="c", turn=True)  # bool->int rejected
    print("BIT_MISSED")
except Exception as e:
    d = e.errors()[0]
    print("BIT", d["type"], tuple(d["loc"]), d["msg"])
m3 = ChatMessage(role="u", content="c", turn=7.0)  # float integral -> int ok
print("COERCE2", repr(m3.turn))
try:
    ChatMessage(role="u", content="c", turn=7.5)  # float lossy -> rejected
    print("LOSSY_OK")
except Exception as e:
    d = e.errors()[0]
    print("LOSSY", d["type"], d["msg"])

# --- invalid: int parsing -------------------------------------------------
try:
    ChatMessage(role="user", content="hello", turn="bad")
    print("ERR_MISSED")
except Exception as e:
    print("ERR_TYPE", type(e).__name__)
    print("ERR_NAME", e.__class__.__name__)
    errs = e.errors()
    e0 = errs[0]
    print("N", len(errs))
    print("T", e0["type"])
    print("LOC", tuple(e0["loc"]))
    print("MSG", e0["msg"])
    print("IN", repr(e0["input"]))
    print("URL", e0["url"])
    print("COUNT", e.error_count())
    print("TITLE", e.title)

# --- missing field --------------------------------------------------------
try:
    ChatMessage(role="user")
    print("MISS_MISSED")
except Exception as e:
    errs = e.errors()
    print("MISS_N", len(errs))
    for d in errs:
        print("MISS", d["type"], tuple(d["loc"]), d["msg"])

# --- extra field (default extra=ignore) -----------------------------------
m4 = ChatMessage(role="u", content="c", turn=1, junk=99)
print("EXTRA", hasattr(m4, "junk"))

# --- defaults / default_factory --------------------------------------------
class WithDefaults(BaseModel):
    a: int = 5
    b: str = "x"
    c: list = []


d = WithDefaults()
print("DEF", d.a, d.b, d.c)
print("DEF_FS", sorted(d.__pydantic_fields_set__))
d2 = WithDefaults(a=7)
print("DEF2", d2.a, sorted(d2.__pydantic_fields_set__))

from typing import Optional


class WithOptional(BaseModel):
    name: str
    nick: Optional[str] = None


o = WithOptional(name="n")
print("OPT", o.name, repr(o.nick))

from pydantic import ConfigDict


class StrictMsg(BaseModel):
    model_config = ConfigDict(strict=True)
    turn: int
    name: str


for bad in ("7", 7.0, 7):
    try:
        x = StrictMsg(turn=bad, name="n")
        print("STRICT-OK", repr(x.turn))
    except Exception as e:
        d = e.errors()[0]
        print("STRICT", d["type"], tuple(d["loc"]), d["msg"])

from pydantic import Field


class WithFactory(BaseModel):
    ts: list = Field(default_factory=list)
    n: int = Field(default_factory=lambda: 7)


f = WithFactory()
print("FACT", f.ts, f.n)
f.ts.append(1)
print("FACT_INDEP", WithFactory().ts)
print("FACT_FS", sorted(f.__pydantic_fields_set__))
