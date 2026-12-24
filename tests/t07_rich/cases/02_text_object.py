import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.text import Text
c.print(Text("explicit Text, no spans"))
c.print(Text("styled via style arg", style="red"))
t = Text("spans added")
t.stylize("bold", 0, 5)
c.print(t)
print("repr:", repr(Text("plain")))
print("str:", str(Text("as str")))
