import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.panel import Panel
from rich import box
c.print(Panel("double", box=box.DOUBLE))
c.print(Panel("rounded", box=box.ROUNDED))
c.print(Panel("ascii", box=box.ASCII))
c.print(Panel("simple", box=box.SIMPLE))
