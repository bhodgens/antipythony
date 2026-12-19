"""Probe: zoneinfo — ZoneInfo cache, key errors, UTC/FixedOffset (no tzdata, no available_timezones)."""
import zoneinfo
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

def _dt_with(tz, y, m, d, hh=0):
    import datetime
    return datetime.datetime(y, m, d, hh, tzinfo=tz)

def _dt_fold(f):
    import datetime
    return datetime.datetime(2026, 11, 1, 1, 30, fold=f, tzinfo=ZoneInfo("America/New_York"))

t("module-file", lambda: zoneinfo.ZoneInfo.__module__)
t("utc", lambda: repr(ZoneInfo("UTC")))
t("utc-utcoffset", lambda: repr(_dt_with(ZoneInfo("UTC"), 2026, 6, 15, 12).utcoffset()))
t("utc-name", lambda: repr(_dt_with(ZoneInfo("UTC"), 2026, 6, 15).tzname()))
t("cache-identity", lambda: ZoneInfo("UTC") is ZoneInfo("UTC"))
t("clear-cache", lambda: (zoneinfo.reset_tzpath(), ZoneInfo("UTC") is ZoneInfo("UTC")))
t("cache-clear-fn", lambda: (zoneinfo.ZoneInfo.clear_cache(), ZoneInfo("UTC") is ZoneInfo("UTC")))
t("bad-key", lambda: ZoneInfo("Not/AZone"))
t("empty-key", lambda: ZoneInfo(""))
t("traversal-key", lambda: ZoneInfo("../x"))
t("absolute-key", lambda: ZoneInfo("/etc/passwd"))
t("non-string-key", lambda: ZoneInfo(42))
t("no-tzpath", lambda: repr(zoneinfo.TZPATH))
t("tzpath-set", lambda: (zoneinfo.reset_tzpath(("/nonexistent",)), repr(zoneinfo.TZPATH)))
t("tzpath-reset", lambda: (zoneinfo.reset_tzpath(), len(zoneinfo.TZPATH) >= 1))
t("key-error-class", lambda: ZoneInfoNotFoundError.__mro__[1].__name__)
t("key-not-found-str", lambda: str(ZoneInfoNotFoundError("bad key")))
t("fold-behavior", lambda: repr(_dt_fold(0)))
t("fold-behavior-1", lambda: repr(_dt_fold(1)))
t("from-file-missing", lambda: ZoneInfo.from_file(open("/nonexistent", "rb")))
t("dst-utc", lambda: repr(_dt_with(ZoneInfo("UTC"), 2026, 6, 15).dst()))
t("type-dict", lambda: repr(type(ZoneInfo("UTC"))))
t("subclass-banned", lambda: type("ZSub", (ZoneInfo,), {}))
t("no-cache-variant", lambda: ZoneInfo("UTC") is not ZoneInfo.no_cache("UTC") if hasattr(ZoneInfo, "no_cache") else "absent")
t("repr", lambda: repr(ZoneInfo("UTC")))
