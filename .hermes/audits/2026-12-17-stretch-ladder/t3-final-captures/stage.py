import sys
def step(n, fn):
    print("STEP", n, flush=True)
    try:
        fn()
        print("  OK", n, flush=True)
    except Exception as e:
        print("  ERR", n, type(e).__name__, str(e)[:120], flush=True)
def s1():
    import rich.text
def s2():
    from rich.text import Text
    t = Text.from_markup("[bold]hi[/bold]")
def s3():
    from rich.text import Text
    t = Text("x")
    t.spans
def s4():
    import rich.panel
def s5():
    from rich.panel import Panel
    p = Panel("hello", title="T3")
    print("   panel built", flush=True)
    p._title
step(1, s1); step(2, s2); step(3, s3); step(4, s4); step(5, s5)
print("ALL DONE", flush=True)
