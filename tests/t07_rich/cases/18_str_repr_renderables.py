import sys, os
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.text import Text
from rich.table import Table
t = Table(); t.add_column("c"); t.add_row("v")
c.print("repr(Text):", repr(Text("r")))
c.print("repr(Text styled):", repr(Text("s", style="bold")))
c.print(str(Text("via str")))
c.print(Text(str(t.__class__.__name__) + " cols=" + str(len(t.columns))))
