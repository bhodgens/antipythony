import time, os
# deterministic faces only
print("ctime(0)", repr(time.ctime(0)))
print("ctime(-1)", repr(time.ctime(-1)))
print("ctime(1700000000)", repr(time.ctime(1700000000)))
print("ctime(1700000000.5)", repr(time.ctime(1700000000.5)))
print("asctime(gmtime(0))", repr(time.asctime(time.gmtime(0))))
print("asctime(t)", repr(time.asctime((2023,11,14,22,13,20,1,318,0))))
for bad in ("asctime(0)", "asctime((1,2))", "ctime('x')", "process_time(1)",
            "clock_gettime_ns(time.CLOCK_MONOTONIC, 5)", "tzset(1)"):
    try:
        eval(bad)
        print(bad, "-> NO ERROR")
    except Exception as e:
        print(bad, "->", type(e).__name__, e)
print("CLOCK ids", [getattr(time, n) for n in
      ("CLOCK_REALTIME","CLOCK_MONOTONIC","CLOCK_MONOTONIC_RAW","CLOCK_MONOTONIC_RAW_APPROX",
       "CLOCK_PROCESS_CPUTIME_ID","CLOCK_THREAD_CPUTIME_ID","CLOCK_UPTIME_RAW","CLOCK_UPTIME_RAW_APPROX")])
print("_STRUCT_TM_ITEMS", time._STRUCT_TM_ITEMS)
print("res MONOTONIC", time.clock_getres(time.CLOCK_MONOTONIC))
print("res REALTIME", time.clock_getres(time.CLOCK_REALTIME))
print("res PROCESS", time.clock_getres(time.CLOCK_PROCESS_CPUTIME_ID))
print("res THREAD", round(time.clock_getres(time.CLOCK_THREAD_CPUTIME_ID), 10))
print("res RAW", round(time.clock_getres(time.CLOCK_MONOTONIC_RAW), 10))
print("res UPTIME_RAW", round(time.clock_getres(time.CLOCK_UPTIME_RAW), 10))
print("res APPROX", round(time.clock_getres(time.CLOCK_UPTIME_RAW_APPROX), 10))
for bad in ("clock_getres(999)", "clock_gettime(999)", "clock_getres(-1)"):
    try:
        eval(bad)
        print(bad, "-> NO ERROR")
    except Exception as e:
        print(bad, "->", type(e).__name__, e)
try:
    time.clock_settime(time.CLOCK_MONOTONIC, 0)
except Exception as e:
    print("settime MONOTONIC ->", type(e).__name__, e)
try:
    time.clock_settime_ns(time.CLOCK_MONOTONIC, 0)
except Exception as e:
    print("settime_ns MONOTONIC ->", type(e).__name__, e)
try:
    time.clock_settime(time.CLOCK_REALTIME, 0)
except Exception as e:
    print("settime REALTIME ->", type(e).__name__, e)
try:
    time.clock_settime_ns(time.CLOCK_REALTIME, 0)
except Exception as e:
    print("settime_ns REALTIME ->", type(e).__name__, e)
# monotonic invariants
a = time.process_time(); b = time.process_time()
print("process_time monotonic+float:", isinstance(a, float), b >= a)
an = time.process_time_ns(); bn = time.process_time_ns()
print("process_time_ns monotonic+int:", isinstance(an, int), bn >= an)
ta = time.thread_time(); tb = time.thread_time()
print("thread_time monotonic+float:", isinstance(ta, float), tb >= ta)
tan = time.thread_time_ns(); tbn = time.thread_time_ns()
print("thread_time_ns monotonic+int:", isinstance(tan, int), tbn >= tan)
r = time.clock_gettime(time.CLOCK_MONOTONIC_RAW)
rn = time.clock_gettime_ns(time.CLOCK_MONOTONIC_RAW)
print("RAW clock float/int:", isinstance(r, float), isinstance(rn, int))
# tz faces: TZ via env, re-exec under both
print("tzname", time.tzname, "daylight", time.daylight, "altzone", time.altzone, "timezone", time.timezone)
time.tzset()
print("after tzset tzname", time.tzname, time.daylight, time.altzone, time.timezone)
os.environ['TZ'] = 'PST8PDT'
os.putenv('TZ', 'PST8PDT')
time.tzset()
print("PST tzname", time.tzname, time.daylight, time.altzone, time.timezone)
os.environ['TZ'] = 'UTC'
os.putenv('TZ', 'UTC')
time.tzset()
print("UTC tzname", time.tzname, time.daylight, time.altzone, time.timezone)
del os.environ['TZ']
os.unsetenv('TZ')
time.tzset()
print("unset tzname", time.tzname, time.daylight, time.altzone, time.timezone)
gi = time.get_clock_info('process_time')
print("gi pt", gi.implementation, gi.monotonic, gi.adjustable)
gi2 = time.get_clock_info('thread_time')
print("gi tt", gi2.implementation, gi2.monotonic, gi2.adjustable)
