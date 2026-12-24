import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
c.print("hello [bold]world[/bold] end")
c.print("[italic]it[/italic] and [underline]u[/underline]")
c.print("[red]red[/] plain [on blue]onblue[/]")
