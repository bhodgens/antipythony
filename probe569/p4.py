import re
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
p = re.compile(r"\d+")
s = "abc123def456"
t("match-pos", lambda: p.match(s, 3).group())
t("match-pos-endpos", lambda: p.match(s, 3, 6).group())
t("match-pos-kw", lambda: p.match(string=s, pos=3).group())
t("match-posend-kw", lambda: p.match(string=s, pos=3, endpos=6).group())
t("search-kw", lambda: p.search(string=s, pos=3).group())
t("fullmatch-kw", lambda: p.fullmatch(string="123", pos=0).group())
t("match-badkw", lambda: p.match(s, flags=0))
t("match-pos-only-miss", lambda: repr(p.match(s, 7)))
t("finditer-kw", lambda: [m.group() for m in p.finditer(string=s, pos=3)])
t("split-kw", lambda: p.split(string="a1b2"))
t("sub-kw", lambda: p.sub(string="a1b2", repl="@"))
