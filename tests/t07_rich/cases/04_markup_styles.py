import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
c.print("[bold red]combined[/bold red]")
c.print("[reverse]rev[/reverse] [strike]strike[/strike]")
c.print("[dim]dim[/dim] [bright_white on dark_green]bwodg[/]")
c.print("[link=https://example.com]a link[/link]")
