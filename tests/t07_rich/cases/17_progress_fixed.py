import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.progress import Progress, BarColumn, TextColumn, TaskProgressColumn
with Progress(TextColumn("work"), BarColumn(bar_width=40), TaskProgressColumn(), console=c, auto_refresh=False) as pr:
    tid = pr.add_task("", total=4)
    for _ in range(4):
        pr.advance(tid)
        pr.refresh()
print("END")
