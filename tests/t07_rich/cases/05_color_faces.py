import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
c.print("[red]legacy red[/]")
c.print("[color(196)]256 color[/]")
c.print("[rgb(255,0,0)]truecolor red[/]")
c.print("[#00ff00]hex green[/]")
c.print("[color(21)]deep blue[/]")
