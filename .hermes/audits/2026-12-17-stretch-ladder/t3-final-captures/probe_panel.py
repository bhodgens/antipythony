from rich.panel import Panel
p = Panel("hello, antipythony", title="T3")
print("PANEL OK", type(p).__name__)
print("HASATTR _title", hasattr(p, "_title"))
print("title attr", p.title)
try:
    t = p._title
    print("_title OK", repr(str(t) if t is not None else None))
except Exception as e:
    print("_title FAIL", type(e).__name__, e)
import io
from rich.console import Console
buf = io.StringIO()
con = Console(file=buf, width=40, force_terminal=False, no_color=True)
try:
    con.print(p)
    print("RENDER OK", len(buf.getvalue()))
except Exception as e:
    print("RENDER FAIL", type(e).__name__, str(e)[:200])
