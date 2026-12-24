# gh #598 t3chat differential driver - the campaign ladder with the corrected S0 probe.
# Committed fixture arm: CPython 3.14.7 + real pydantic_core (see the CI suite).
# Stages:
#   S0 import pydantic_core (corrected probe: pc.ValidationError - pc.Model is the
#      STALE shape and fails on CPython too; real core has no Model symbol)
#   S1 import pydantic (2.14.4 pin)
#   S2 from pydantic import BaseModel + ChatMessage instantiate (gh #614 face)
#   S3 import httpx + Client
#   S4 offline request build (build_request + read)
#   S5 rich Console/Panel render into a StringIO buffer
import sys

print("STAGE S0 import pydantic_core")
import pydantic_core as pc
print("S0 OK", type(pc.ValidationError).__name__)

print("STAGE S1 import pydantic")
import pydantic
print("S1 OK", pydantic.VERSION)

print("STAGE S2 from pydantic import BaseModel")
from pydantic import BaseModel


class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int


print("STAGE S2-instantiate")
msg = ChatMessage(role="user", content="hello", turn=1)
print("S2 OK", msg.role, msg.content, msg.turn)

print("STAGE S3 import httpx")
import httpx
client = httpx.Client(base_url="http://127.0.0.1:1")
print("S3 OK", type(client).__name__)

print("STAGE S4 build request (offline)")
req = client.build_request("POST", "/v1/chat", json={"role": "user", "content": "hi"})
print("S4 OK", req.method, req.url)
body = req.read()
print("S4B OK", len(body), type(body).__name__)

print("STAGE S5 import rich + render")
import io
from rich.console import Console
from rich.panel import Panel
buf = io.StringIO()
con = Console(file=buf, width=40, force_terminal=False, no_color=True)
con.print(Panel("hello, antipythony", title="T3"))
out = buf.getvalue()
print("S5 OK", len(out))
print("DONE", len(out) > 0)
