#!/usr/bin/env python3
"""gh #672 datetime differential probe: 24 cases, byte-exact stdout+stderr+rc vs oracle.

Each case prints CASE marker, stdout body, stderr, rc. Cases that intentionally
raise print the exception shape only (message text lines that carry the engine
path are path-normalized by the runner compare script, not here).
"""
import sys

CASES = []

def case(name):
    def deco(fn):
        CASES.append((name, fn))
        return fn
    return deco

# ---- dt01..dt02 baseline shapes (kept from the issue's numbering where known) ----
@case("dt01_date_iso_roundtrip")
def _():
    from datetime import date
    d = date.fromisoformat('2024-07-15')
    print(d)
    print(d.isoformat())
    print(d.year, d.month, d.day)
    print(d.weekday(), d.isoweekday())

@case("dt02_datetime_iso_basic")
def _():
    from datetime import datetime
    dt = datetime.fromisoformat('2024-07-15T12:30:45')
    print(dt)
    print(dt.isoformat())
    print(dt.isoformat(' '))

@case("dt03_date_fromisoformat_month_range")
def _():
    from datetime import date
    try:
        date.fromisoformat('2024-13-01')
    except ValueError as e:
        print("ValueError:", e)

@case("dt04_time_iso_roundtrip")
def _():
    from datetime import time
    t = time.fromisoformat('12:30:45.123456')
    print(t)
    print(t.isoformat())
    print(t.hour, t.minute, t.second, t.microsecond)

@case("dt05_date_arith")
def _():
    from datetime import date, timedelta
    d = date(2024, 7, 15) + timedelta(days=10)
    print(d)
    print(d - date(2024, 1, 1))

@case("dt06_datetime_strftime_basic")
def _():
    from datetime import datetime
    dt = datetime(2024, 7, 15, 12, 30, 45)
    print(dt.strftime('%Y-%m-%d %H:%M:%S'))
    print(dt.strftime('%A %B %d'))
    print(dt.strftime('%j %a %b %p %I %M'))

@case("dt07_date_replace")
def _():
    from datetime import date
    d = date(2024, 2, 29).replace(year=2023)
    print(d)

@case("dt08_time_fromisoformat_hour_range")
def _():
    from datetime import time
    try:
        time.fromisoformat('25:00')
    except ValueError as e:
        print("ValueError:", e)

@case("dt09_timedelta")
def _():
    from datetime import timedelta
    td = timedelta(days=1, hours=2, minutes=3)
    print(td)
    print(td.total_seconds())
    print(-td)

@case("dt10_datetime_fromtimestamp_inf")
def _():
    from datetime import datetime
    from datetime import timezone
    try:
        datetime.fromtimestamp(float('inf'), tz=timezone.utc)
    except OverflowError as e:
        print("OverflowError:", e)
    except ValueError as e:
        print("ValueError:", e)

@case("dt11_datetime_fromisoformat_garbage")
def _():
    from datetime import datetime
    try:
        datetime.fromisoformat('not-a-date')
    except ValueError as e:
        print("ValueError:", e)

@case("dt12_strptime_basic")
def _():
    from datetime import datetime
    dt = datetime.strptime('2024-07-15', '%Y-%m-%d')
    print(dt)

@case("dt13_strptime_yearless")
def _():
    from datetime import datetime
    import warnings
    with warnings.catch_warnings():
        pass
    dt = datetime.strptime('15 Jul', '%d %b')
    print(dt)

@case("dt14_strptime_valueerror")
def _():
    from datetime import datetime
    try:
        datetime.strptime('2024-13-45', '%Y-%m-%d')
    except ValueError as e:
        print("ValueError:", e)

@case("dt15_strftime_UW")
def _():
    from datetime import datetime
    dt = datetime(2024, 7, 15)
    print(dt.strftime('%U %W'))
    dt2 = datetime(2023, 1, 1)  # Sunday
    print(dt2.strftime('%U %W'))
    dt3 = datetime(2024, 12, 30)
    print(dt3.strftime('%U %W'))

@case("dt16_timedelta_arith")
def _():
    from datetime import timedelta
    a = timedelta(hours=1)
    b = timedelta(minutes=30)
    print(a + b)
    print(a - b)
    print(a * 2)
    print(a // 2)
    print(a / b)

@case("dt17_datetime_compare_hash")
def _():
    from datetime import datetime, date
    a = datetime(2024, 7, 15, 12, 0)
    b = datetime(2024, 7, 15, 13, 0)
    print(a < b, b > a, a == datetime(2024, 7, 15, 12, 0))
    print(hash(a) == hash(datetime(2024, 7, 15, 12, 0)))
    print(a.date(), a.time())

@case("dt18_timezone_basics")
def _():
    from datetime import timezone, timedelta
    tz = timezone(timedelta(hours=-7))
    print(tz)
    print(tz.utcoffset(None))
    print(timezone.utc)
    print(timezone(timedelta(0)).tzname(None))

@case("dt19_datetime_timestamp_roundtrip")
def _():
    from datetime import datetime, timezone
    dt = datetime(2024, 7, 15, 12, 0, tzinfo=timezone.utc)
    ts = dt.timestamp()
    print(ts)
    back = datetime.fromtimestamp(ts, tz=timezone.utc)
    print(back)

@case("dt20_date_calendar")
def _():
    from datetime import date
    d = date(2024, 7, 15)
    print(d.timetuple())
    print(d.toordinal())
    print(date.fromordinal(739079))

@case("dt21_datetime_utcnow_types")
def _():
    from datetime import datetime
    now = datetime.now()
    utc = datetime.now(timezone.utc) if False else None
    print(type(now).__name__, isinstance(now, datetime))
    print(now.year >= 2026)

@case("dt22_timedelta_repr")
def _():
    from datetime import timedelta
    print(repr(timedelta(seconds=90)))
    print(repr(timedelta(days=-1, seconds=86399)))
    print(timedelta.max, timedelta.min, timedelta.resolution)

@case("dt23_time_replace_dstflag")
def _():
    from datetime import time
    t = time(12, 30).replace(hour=13)
    print(t)
    print(t.dst())
    print(t.tzname())

@case("dt24_timezone_arith_convert")
def _():
    from datetime import datetime, timezone
    naive = datetime(2024, 7, 15, 12, 0)
    conv = naive.astimezone(timezone.utc)
    print(conv)

def main():
    sel = sys.argv[1] if len(sys.argv) > 1 else None
    for name, fn in CASES:
        if sel and not name.startswith(sel):
            continue
        print(f"=== {name} ===")
        try:
            fn()
            rc = 0
        except Exception as e:
            import traceback
            traceback.print_exc()
            rc = 1
        finally:
            sys.stdout.flush(); sys.stderr.flush()
    print("=== DONE ===")

if __name__ == "__main__":
    main()
