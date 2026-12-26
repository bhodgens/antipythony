"""T7 rich render corpus (gh #602). Both arms run this identical file.

Environment discipline: rich Console is pinned (width=80,
force_terminal=False, legacy_windows=False, _environ={}), NO_COLOR is
forced by the corpus itself (os.environ) so terminal detection cannot
leak in, and both arms execute the SAME file (sys.path insert points at
the staged rich site-packages).
"""
import io
import os
import sys

os.environ["NO_COLOR"] = "1"
os.environ["TERM"] = "dumb"
os.environ["COLUMNS"] = "80"
os.environ["LINES"] = "25"

sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")

from rich.console import Console
from rich.table import Table
from rich.panel import Panel
from rich.text import Text
from rich.markup import render
from rich.syntax import Syntax
from rich.progress import Progress, TextColumn, BarColumn, TaskProgressColumn
from rich import box

console = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})

def section(name):
    console.print("=== " + name + " ===")

# 1. table
section("table")
t = Table(title="Fruits", box=box.ROUNDED)
t.add_column("Name", style="bold")
t.add_column("Qty", justify="right")
t.add_column("Note", style="italic")
t.add_row("apple", "12", "crisp")
t.add_row("banana", "3", "long")
t.add_row("ch6érry", "4096", "unicode ✓")
console.print(t)

# 2. panel
section("panel")
console.print(Panel(Text("hello panel", justify="center"), title="Box", subtitle="sub", expand=False))

# 3. markup paragraph
section("markup")
console.print(render("[bold red]Alert[/bold red] and [i]plain[/i] with [link=x]ignored[/link] esc [b]nested [green]in[/green][/b]"))

# 4. syntax highlight
section("syntax")
code = 'def greet(name):\n    """Say hi."""\n    return f"hi {name}"\n'
console.print(Syntax(code, "python", theme="monokai", line_numbers=True))

# 5. progress bar at 3 fixed ticks
section("progress")
for tick in (0, 42, 100):
    p = Progress(
        TextColumn("[progress.description]{task.description}"),
        BarColumn(bar_width=40),
        TaskProgressColumn(),
        console=console,
    )
    p.add_task("download", total=100, completed=tick)
    console.print(p)

# 6. pretty traceback
section("traceback")

def boom(x):
    return x.rsplit(":")

try:
    boom(12345)
except Exception:
    console.print_exception(width=80)
