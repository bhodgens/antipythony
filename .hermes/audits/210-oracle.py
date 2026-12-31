import time, os
names = sorted(n for n in dir(time) if not n.startswith('__'))
print(names)
for n in ("process_time","process_time_ns","thread_time","thread_time_ns","clock_getres","clock_gettime_ns","clock_settime","clock_settime_ns","tzname","altzone","daylight","tzset","asctime","ctime"):
    print(n, hasattr(time, n))
print("CLOCKs:", sorted(n for n in dir(time) if n.startswith('CLOCK')))
for n in sorted(n for n in dir(time) if n.startswith('CLOCK')):
    print(n, getattr(time, n))
print("_STRUCT_TM_ITEMS", getattr(time, "_STRUCT_TM_ITEMS", None))
print("process_time", time.process_time(), time.process_time_ns())
print("thread_time", time.thread_time() if hasattr(time,'thread_time') else None)
print("clock_getres MONOTONIC", time.clock_getres(time.CLOCK_MONOTONIC))
print("gi process_time:", vars(time.get_clock_info('process_time')) if hasattr(time,'process_time') else None)
print("gi thread_time:", time.get_clock_info('thread_time') if hasattr(time,'thread_time') else None)
print("gi monotonic:", vars(time.get_clock_info('monotonic')))
print("gi perf_counter:", vars(time.get_clock_info('perf_counter')))
print("gi time:", vars(time.get_clock_info('time')))
print("tzname", time.tzname, "daylight", time.daylight, "altzone", time.altzone, "timezone", time.timezone)
time.tzset()
print("asctime", repr(time.asctime()), "ctime", repr(time.ctime()))
print("asctime(0)", repr(time.asctime(0)), "ctime(0)", repr(time.ctime(0)))
os.environ['TZ']='PST8PDT'; time.tzset()
print("TZ=PST8PDT tzname", time.tzname, time.daylight, time.altzone, time.timezone)
print("localtime:", time.localtime(1700000000))
os.environ['TZ']='UTC'; time.tzset()
print("TZ=UTC tzname", time.tzname, time.daylight, time.altzone, time.timezone)
try:
    time.clock_settime(time.CLOCK_REALTIME, 0)
except Exception as e:
    print("clock_settime REALTIME:", type(e).__name__, e)
try:
    time.clock_settime_ns(time.CLOCK_REALTIME, 0)
except Exception as e:
    print("clock_settime_ns REALTIME:", type(e).__name__, e)
try:
    time.clock_settime(time.CLOCK_MONOTONIC, 0)
except Exception as e:
    print("clock_settime MONOTONIC:", type(e).__name__, e)
try:
    time.clock_settime_ns(time.CLOCK_MONOTONIC, 0)
except Exception as e:
    print("clock_settime_ns MONOTONIC:", type(e).__name__, e)
print("clock_getres REALTIME", time.clock_getres(time.CLOCK_REALTIME))
for c in ("CLOCK_UPTIME_RAW","CLOCK_UPTIME_RAW_APPROX","CLOCK_MONOTONIC_RAW","CLOCK_MONOTONIC_RAW_APPROX","CLOCK_PROCESS_CPUTIME_ID","CLOCK_THREAD_CPUTIME_ID"):
    try:
        print(c, "res", time.clock_getres(getattr(time,c)), "val", time.clock_gettime(getattr(time,c)))
    except Exception as e:
        print(c, "ERR", type(e).__name__, e)
# error shapes
try:
    time.process_time(1)
except Exception as e:
    print("process_time(1):", type(e).__name__, e)
try:
    time.asctime((1,2))
except Exception as e:
    print("asctime((1,2)):", type(e).__name__, e)
try:
    time.ctime("x")
except Exception as e:
    print("ctime('x'):", type(e).__name__, e)
try:
    time.clock_getres(999)
except Exception as e:
    print("clock_getres(999):", type(e).__name__, e)
try:
    time.clock_gettime(999)
except Exception as e:
    print("clock_gettime(999):", type(e).__name__, e)
try:
    time.clock_gettime_ns(time.CLOCK_MONOTONIC, 5)
except Exception as e:
    print("clock_gettime_ns 2args:", type(e).__name__, e)
try:
    time.tzset.__doc__ and None
except Exception:
    pass
print("tzset doc:", repr(time.tzset.__doc__))
print("asctime doc:", repr(time.asctime.__doc__))
print("ctime doc:", repr(time.ctime.__doc__))
print("process_time doc:", repr(time.process_time.__doc__))
print("tzname type:", type(time.tzname))
