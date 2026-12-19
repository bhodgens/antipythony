"""Probe: http.cookiejar — Cookie/cookiejar object behavior + parsing (no network)."""
import http.cookiejar as cj

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

def mk(name="n", value="v", domain="example.com", path="/"):
    return cj.Cookie(0, name, value, None, False, domain, True, False, path,
                     True, True, None, False, None, None, {})

t("module-attrs", lambda: sorted(n for n in dir(cj) if not n.startswith("_"))[:40])
t("Cookie-ctor", lambda: repr(type(mk())))
t("Cookie-attrs", lambda: (lambda c: [c.name, c.value, c.domain, c.path, c.version])(mk()))
t("Cookie-key", lambda: mk().key)
t("Cookie-NonOwnAttr", lambda: (lambda c: (setattr(c, "foo", 1), c.foo, c.non_own_attr))(mk()))
t("CookiePolicy-default", lambda: type(cj.DefaultCookiePolicy()).__name__)
t("policy-set-ok", lambda: cj.DefaultCookiePolicy().set_ok(mk(), {}))
t("policy-return-ok-domain", lambda: cj.DefaultCookiePolicy().return_ok_domain(mk(), {"http_host": "example.com"}))
t("policy-return-ok-path", lambda: cj.DefaultCookiePolicy().return_ok_path(mk(), "/"))
t("policy-return-ok-ports", lambda: cj.DefaultCookiePolicy().return_ok_ports(mk(), {"http_port": 80}))
t("jar-empty", lambda: len(list(cj.CookieJar())))
t("jar-add-cookie", lambda: (lambda jar: (jar.set_cookie(mk()), len(list(jar)))[1])(cj.CookieJar()))
t("jar-policy-attr", lambda: type(cj.CookieJar()._policy).__name__)
t("mozilla-jar-empty", lambda: len(list(cj.MozillaCookieJar())))
t("lwp-jar-empty", lambda: len(list(cj.LWPCookieJar())))
t("jar-clear", lambda: (lambda jar: (jar.set_cookie(mk()), jar.clear(), len(list(jar)))[2])(cj.CookieJar()))
t("jar-clear-domain", lambda: (lambda jar: (jar.set_cookie(mk()), jar.clear("example.com"), len(list(jar)))[2])(cj.CookieJar()))
t("jar-add-cookie-header", lambda: _add_header())
t("jar-extract-headers", lambda: (lambda jar: (jar.extract_cookies(_FakeRes(), _FakeReq()), len(list(jar)))[1])(cj.CookieJar()))
t("join-header-words", lambda: cj.join_header_words([["a", "b"], ["c"]]))
t("split-header-words", lambda: cj.split_header_words(["a=b; c=d"]))
t("parse-ns-headers", lambda: list(cj.parse_ns_headers(["a=1; path=/; domain=.example.com"])))
t("parse-ns-headers-bad", lambda: list(cj.parse_ns_headers(["garbage-no-equals"])))
t("iso2time", lambda: cj.iso2time("1995-01-31 12:59:60"))
t("http2time-rfc", lambda: cj.http2time("Wed, 09 Feb 1994 22:23:32 GMT"))
t("http2time-garbage", lambda: cj.http2time("not a date"))
t("http2time-asctime", lambda: cj.http2time("Sun Nov  6 08:49:37 1994"))
t("time2netscape", lambda: cj.time2netscape(0))
t("time2isoz", lambda: cj.time2isoz(0))
t("escape-path", lambda: cj.escape_path("/a b/c"))
t("escape-path-flat", lambda: cj.escape_path("/"))
t("escape-path-alnum", lambda: cj.escape_path("/abc123"))
t("escape-path-dot", lambda: cj.escape_path("/a.b/c.d"))
t("jar-persist-mozilla", lambda: _moz_roundtrip())
t("block-list", lambda: (lambda jar: (jar.set_cookie(mk()), len(jar.blocked_domains()))[1])(cj.CookieJar()))
t("jar-clear-expired", lambda: hasattr(cj.CookieJar, "clear_expired_cookies"))
t("escape-path-slash", lambda: cj.escape_path("/a/b"))
t("escape-path-hash", lambda: cj.escape_path("/a#b"))
t("escape-path-question", lambda: cj.escape_path("/a?b=1"))

class _FakeRes:
    def info(self):
        class H(dict):
            def get_all(self, k, d=None):
                return ["n=v; Path=/; Domain=.example.com"] if k.lower() == "set-cookie" else d
        return H()

class _FakeReq:
    def get_full_url(self):
        return "http://example.com/path"
    def get_host(self):
        return "example.com"
    def get_origin_req_host(self):
        return "example.com"
    def is_unverifiable(self):
        return False
    def get_type(self):
        return "http"
    def add_unredirected_header(self, k, v):
        pass
    def unverifiable(self):
        return False
    def has_header(self, k):
        return False
    def get_header(self, k, default=None):
        return default

def _add_header():
    jar = cj.CookieJar()
    jar.set_cookie(mk())
    req = {"http_host": "example.com", "http_port": 80}
    jar.add_cookie_header(req)
    return req.get("Cookie") or req.get("Cookie2") or "no-cookie-set"

def _moz_roundtrip():
    import tempfile, os
    jar = cj.MozillaCookieJar()
    jar.set_cookie(mk())
    f = os.path.join(tempfile.mkdtemp(), "cookies.txt")
    jar.save(f)
    jar2 = cj.MozillaCookieJar(f)
    jar2.load()
    return [(c.name, c.value) for c in jar2]
