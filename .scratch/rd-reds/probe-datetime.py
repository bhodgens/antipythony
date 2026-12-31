"""Stdlib differential probe: datetime — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-collections.py (gh #650/#655/#658/#659 class).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Volumes/tmp/aptarget/rd-reds/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = "/Users/caimlas/git/antipythony/.scratch/rd-reds"

CASES = {
    "dt01_date_isoformat": (
        "from datetime import date\n"
        "print(date(2024, 7, 15))\n"
        "print(date(2024, 7, 15).isoformat())\n"
        "print(repr(date(2024, 2, 29)))\n"
        "print(date.min, date.max)\n"
    ),
    "dt02_date_today_weekday": (
        "from datetime import date\n"
        "print(type(date.today()).__name__)\n"
        "d = date(2024, 7, 15)\n"
        "print(d.weekday(), d.isoweekday())\n"
        "print(d.strftime('%A'), d.strftime('%a'))\n"
        "d2 = date(2000, 1, 1)\n"
        "print(d2.weekday(), d2.isoweekday())\n"
    ),
    "dt03_date_fromisoformat": (
        "from datetime import date\n"
        "print(date.fromisoformat('2024-07-15'))\n"
        "print(date.fromisoformat('20240715'))\n"
        "try:\n"
        "    date.fromisoformat('2024-13-01')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
        "try:\n"
        "    date.fromisoformat('2024-7-15')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt04_date_replace_compare": (
        "from datetime import date\n"
        "d = date(2024, 7, 15)\n"
        "print(d.replace(year=2025))\n"
        "print(d.replace(month=1, day=1))\n"
        "print(d == date(2024, 7, 15), d < date(2025, 1, 1))\n"
        "print(d.year, d.month, d.day)\n"
        "try:\n"
        "    date(2023, 2, 29)\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt05_date_arith": (
        "from datetime import date, timedelta\n"
        "d = date(2024, 2, 28)\n"
        "print(d + timedelta(days=1))\n"
        "print(d + timedelta(days=2))\n"
        "print(date(2024, 3, 1) - timedelta(days=1))\n"
        "print((date(2024, 12, 31) - date(2024, 1, 1)).days)\n"
        "print(date(2024, 1, 1) - date(2024, 12, 31))\n"
    ),
    "dt06_time_isoformat": (
        "from datetime import time\n"
        "print(time(13, 45, 30))\n"
        "print(time(13, 45, 30).isoformat())\n"
        "print(time(13, 45, 30, 123456).isoformat())\n"
        "print(time(0, 0))\n"
        "print(time.min, time.max)\n"
    ),
    "dt07_time_replace_tz": (
        "from datetime import time\n"
        "t = time(14, 30)\n"
        "print(t.replace(hour=9, minute=5))\n"
        "print(t.replace(tzinfo=None))\n"
        "print(t.hour, t.minute, t.second, t.microsecond)\n"
        "try:\n"
        "    time(24, 0)\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt08_time_fromisoformat": (
        "from datetime import time\n"
        "print(time.fromisoformat('13:45:30'))\n"
        "print(time.fromisoformat('13:45'))\n"
        "print(time.fromisoformat('13:45:30.123456'))\n"
        "print(time.fromisoformat('134530'))\n"
        "try:\n"
        "    time.fromisoformat('25:00')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt09_datetime_now_utcnow": (
        "from datetime import datetime, timezone\n"
        "n = datetime.now()\n"
        "print(type(n).__name__, n.tzinfo is None)\n"
        "u = datetime.now(timezone.utc)\n"
        "print(u.tzinfo)\n"
        "print(datetime.now().microsecond >= 0)\n"
    ),
    "dt10_datetime_fromtimestamp": (
        "from datetime import datetime, timezone\n"
        "print(datetime.fromtimestamp(0, tz=timezone.utc))\n"
        "print(datetime.fromtimestamp(1700000000, tz=timezone.utc))\n"
        "try:\n"
        "    datetime.fromtimestamp(float('inf'), tz=timezone.utc)\n"
        "except (OverflowError, OSError, ValueError) as e:\n"
        "    print(type(e).__name__)\n"
    ),
    "dt11_datetime_fromisoformat": (
        "from datetime import datetime\n"
        "print(datetime.fromisoformat('2024-07-15T13:45:30'))\n"
        "print(datetime.fromisoformat('2024-07-15 13:45:30.123456'))\n"
        "print(datetime.fromisoformat('2024-07-15T13:45:30+00:00'))\n"
        "print(datetime.fromisoformat('2024-07-15'))\n"
        "try:\n"
        "    datetime.fromisoformat('not a date')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt12_strptime_basic": (
        "from datetime import datetime\n"
        "print(datetime.strptime('2024-07-15', '%Y-%m-%d'))\n"
        "print(datetime.strptime('15/07/2024 13:45', '%d/%m/%Y %H:%M'))\n"
        "print(datetime.strptime('2024-07-15T13:45:30', '%Y-%m-%dT%H:%M:%S'))\n"
        "try:\n"
        "    datetime.strptime('junk', '%Y-%m-%d')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt13_strptime_zeropad_nopad": (
        "from datetime import datetime\n"
        "print(datetime.strptime('2024-7-5', '%Y-%m-%d'))\n"
        "print(datetime.strptime('20240705', '%Y%m%d'))\n"
        "print(datetime.strptime(' 5', '%d'))\n"
        "print(datetime.strptime('2024-07-15 5:3:2', '%Y-%m-%d %H:%M:%S'))\n"
    ),
    "dt14_strptime_literal_percent": (
        "from datetime import datetime\n"
        "print(datetime.strptime('2024-07-15 (Mon)', '%Y-%m-%d (%%a)'))\n"
        "print(datetime.strptime('100%', '%%d%%'))\n"
        "try:\n"
        "    datetime.strptime('x', '%%z')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt15_strftime_codes": (
        "from datetime import datetime\n"
        "d = datetime(2024, 7, 15, 13, 45, 30, 123456)\n"
        "print(d.strftime('%Y-%m-%d'))\n"
        "print(d.strftime('%H:%M:%S'))\n"
        "print(d.strftime('%f'))\n"
        "print(d.strftime('%a %A %b %B'))\n"
        "print(d.strftime('%j'))\n"
        "print(d.strftime('%U %W'))\n"
        "print(d.strftime('%%%Y'))\n"
    ),
    "dt16_strftime_zone": (
        "from datetime import datetime, timezone, timedelta\n"
        "d = datetime(2024, 7, 15, 13, 45, 30, tzinfo=timezone.utc)\n"
        "print(d.strftime('%Y-%m-%d %H:%M:%S%z'))\n"
        "e = datetime(2024, 7, 15, 13, 45, 30, tzinfo=timezone(timedelta(hours=-7)))\n"
        "print(e.strftime('%z'))\n"
        "print(e.isoformat())\n"
    ),
    "dt17_datetime_replace": (
        "from datetime import datetime\n"
        "d = datetime(2024, 7, 15, 13, 45, 30)\n"
        "print(d.replace(year=2030))\n"
        "print(d.replace(hour=0, minute=0, second=0, microsecond=0))\n"
        "print(repr(d.replace(tzinfo=None)))\n"
    ),
    "dt18_datetime_timestamp": (
        "from datetime import datetime, timezone\n"
        "d = datetime(1970, 1, 1, tzinfo=timezone.utc)\n"
        "print(d.timestamp())\n"
        "e = datetime(2024, 1, 1, tzinfo=timezone.utc)\n"
        "print(e.timestamp())\n"
        "print(datetime.fromtimestamp(0, tz=timezone.utc).timestamp())\n"
    ),
    "dt19_datetime_timedelta_arith": (
        "from datetime import datetime, timedelta\n"
        "d = datetime(2024, 7, 15, 13, 45, 30)\n"
        "print(d + timedelta(days=1, hours=2))\n"
        "print(d - timedelta(weeks=1))\n"
        "print(d + timedelta(microseconds=1))\n"
        "print(d - datetime(2024, 7, 14))\n"
    ),
    "dt20_timedelta_total_seconds": (
        "from datetime import timedelta\n"
        "print(timedelta(days=1).total_seconds())\n"
        "print(timedelta(hours=1, minutes=30).total_seconds())\n"
        "print(timedelta(seconds=1, microseconds=500).total_seconds())\n"
        "print(timedelta().total_seconds())\n"
        "print(timedelta(days=-1, seconds=86399).total_seconds())\n"
    ),
    "dt21_timedelta_arith_normalize": (
        "from datetime import timedelta\n"
        "print(timedelta(days=1, hours=25))\n"
        "print(timedelta(seconds=90))\n"
        "print(timedelta(microseconds=1500000))\n"
        "print(timedelta(days=-1))\n"
        "print(timedelta(days=1) + timedelta(hours=12))\n"
        "print(timedelta(days=2) * 0.5)\n"
        "print(timedelta(days=2) // 3)\n"
        "print(abs(timedelta(days=-2)))\n"
    ),
    "dt22_timedelta_divmod": (
        "from datetime import timedelta\n"
        "td = timedelta(days=2, hours=6)\n"
        "print(td / timedelta(days=1))\n"
        "print(divmod(td, timedelta(days=1)))\n"
        "print(td // timedelta(days=2))\n"
        "print(td / 2)\n"
    ),
    "dt23_timezone_basics": (
        "from datetime import timezone, timedelta, datetime\n"
        "print(timezone.utc)\n"
        "print(timezone(timedelta(hours=5)))\n"
        "print(timezone(timedelta(hours=-7, minutes=-30)))\n"
        "d = datetime(2024, 1, 1, tzinfo=timezone(timedelta(hours=5)))\n"
        "print(d.utcoffset())\n"
        "print(d.tzname())\n"
        "try:\n"
        "    timezone(timedelta(hours=24))\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "dt24_timezone_arith_convert": (
        "from datetime import timezone, timedelta, datetime\n"
        "utc = timezone.utc\n"
        "mst = timezone(timedelta(hours=-7))\n"
        "d = datetime(2024, 7, 15, 12, 0, tzinfo=utc)\n"
        "print(d.astimezone(mst))\n"
        "print(d + timedelta(hours=1))\n"
        "print(d.utcoffset())\n"
        "n = datetime(2024, 7, 15, 12, 0)\n"
        "print(n.astimezone(utc))\n"
    ),
}


def parse_fenced(raw):
    m = re.match(r"RC=(-?\d+) PEAK_RSS_KB=(\d+)\n--- stdout\n", raw)
    if not m:
        raise ValueError(f"unparseable fenced output: {raw[:120]!r}")
    rc = int(m.group(1))
    rest = raw[m.end():]
    idx = rest.rfind("--- stderr\n")
    if idx < 0:
        raise ValueError(f"no stderr marker in fenced output: {raw[-120:]!r}")
    return rc, rest[:idx], rest[idx + len("--- stderr\n"):]


def scrub_env(cmd):
    return (
        "for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done; "
        + cmd
    )


def run_case(case_name, src):
    path = os.path.join(HERE, f"{case_name}.py")
    with open(path, "w") as f:
        f.write(src)

    o = subprocess.run([ORACLE, path], capture_output=True, text=True, timeout=30)
    oracle = (o.stdout, o.stderr, o.returncode)

    cmd = scrub_env(f"bash {FENCE} {APX} run {path}")
    a = subprocess.run(cmd, shell=True, capture_output=True, text=True, timeout=600)
    rc, out, err = parse_fenced(a.stdout)
    apx = (out, err, rc)
    return oracle, apx


def byte_diff(a, b):
    if a == b:
        return None
    for label, (x, y) in (("stdout", (a[0], b[0])), ("stderr", (a[1], b[1]))):
        if x != y:
            i = 0
            minlen = min(len(x), len(y))
            while i < minlen and x[i] == y[i]:
                i += 1
            ctx = 40
            return (
                f"{label} diverges at byte {i}: "
                f"oracle={x[max(0,i-ctx):i+ctx]!r} "
                f"apx={y[max(0,i-ctx):i+ctx]!r}"
            )
    if a[2] != b[2]:
        return f"rc differs: oracle={a[2]} apx={b[2]}"
    return "unknown diff"


def main():
    ver = subprocess.run([ORACLE, "--version"], capture_output=True, text=True)
    print(f"ORACLE: {(ver.stdout + ver.stderr).strip()}")
    print(f"APX: {APX}")
    print()

    results = []
    greens = reds = 0
    for name, src in CASES.items():
        oracle, apx = run_case(name, src)
        verdict = "GREEN" if oracle == apx else "RED"
        if verdict == "GREEN":
            greens += 1
        else:
            reds += 1
        d = byte_diff(oracle, apx)
        print(f"[{verdict}] {name}")
        if d:
            print(f"    {d}")
        results.append((name, verdict, oracle, apx, d))

    print()
    print(f"TOTAL: {len(CASES)} cases | GREEN {greens} | RED {reds}")
    print()
    print("=== RED CASE DETAIL ===")
    for name, verdict, oracle, apx, d in results:
        if verdict == "RED":
            print(f"--- {name}")
            print(f"  ORACLE stdout: {oracle[0]!r} rc={oracle[2]}")
            print(f"  APX    stdout: {apx[0]!r} rc={apx[2]}")
            print(f"  ORACLE stderr: {oracle[1][-500:]!r}")
            print(f"  APX    stderr: {apx[1][-500:]!r}")
            print(f"  DIFF: {d}")


if __name__ == "__main__":
    main()
