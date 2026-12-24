import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.table import Table
t = Table(title="Basic")
t.add_column("A")
t.add_column("B")
t.add_row("1", "two")
t.add_row("3", "four")
c.print(t)
