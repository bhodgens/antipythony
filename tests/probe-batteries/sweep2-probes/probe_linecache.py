"""Probe: linecache — getlines/clearcache/checkcache incl. tracebacks from tempfile sources."""
import linecache
import os, tempfile

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

d = tempfile.mkdtemp()
PATH = os.path.join(d, "src.py")
with open(PATH, "w") as f:
    f.write("line one\nline two\nline three\n")

def _noeol():
    p = os.path.join(d, "noeol.py")
    with open(p, "w") as f:
        f.write("only line no newline")
    return linecache.getlines(p)

def _empty():
    p = os.path.join(d, "empty.py")
    open(p, "w").close()
    return linecache.getlines(p)

def _unicode():
    p = os.path.join(d, "uni.py")
    with open(p, "w") as f:
        f.write("héllo\n")
    return linecache.getlines(p)

t("getlines-real", lambda: linecache.getlines(PATH))
t("getline-1", lambda: linecache.getline(PATH, 1))
t("getline-2", lambda: linecache.getline(PATH, 2))
t("getline-past-eof", lambda: linecache.getline(PATH, 99))
t("getline-0", lambda: linecache.getline(PATH, 0))
t("getline-negative", lambda: linecache.getline(PATH, -1))
t("getlines-nonexistent", lambda: linecache.getlines("/nonexistent/file_xyz.py"))
t("getline-nonexistent", lambda: linecache.getline("/nonexistent/file_xyz.py", 1))
t("cache-populated", lambda: PATH in linecache.cache)
t("cache-entry-shape", lambda: (type(linecache.cache[PATH]).__name__, len(linecache.cache[PATH])))
t("clearcache", lambda: (linecache.clearcache(), PATH in linecache.cache)[1])
t("getlines-after-clear-repopulate", lambda: (linecache.clearcache(), linecache.getlines(PATH))[1])
t("checkcache", lambda: (linecache.checkcache(PATH), PATH in linecache.cache)[1])
t("checkcache-noarg", lambda: (linecache.checkcache(), "ok"))
t("lazy-partial", lambda: (linecache.clearcache(), linecache.lazycache(PATH, {}), "ok")[2])
t("updatecache-nonexistent", lambda: linecache.updatecache("/nonexistent/file_xyz.py", {}))
t("getlines-lambda-src", lambda: linecache.getlines("<string>"))
t("getline-noeol", lambda: _noeol())
t("getline-empty-file", lambda: _empty())
t("unicode-content", lambda: _unicode())
t("getline-mid", lambda: (linecache.clearcache(), linecache.getline(PATH, 3))[1])

def _tb():
    try:
        1 / 0
    except ZeroDivisionError as e:
        import traceback
        return [l.rstrip() for l in traceback.format_exception(type(e), e, e.__traceback__)][-1]
t("traceback-line", lambda: _tb())
