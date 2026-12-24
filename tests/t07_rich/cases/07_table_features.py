import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.table import Table
t = Table(title="Wide", caption="cap", show_header=True, expand=False)
t.add_column("Left", justify="left")
t.add_column("Right", justify="right")
t.add_column("Center", justify="center")
t.add_row("a", "b", "c")
t.add_row("longer cell", "x", "y")
c.print(t)
t2 = Table(show_edge=False, box=None)
t2.add_column("k"); t2.add_column("v")
t2.add_row("one", "1")
c.print(t2)
