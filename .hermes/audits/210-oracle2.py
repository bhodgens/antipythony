import time, os
print("asctime(0)", repr(time.asctime((1970,1,1,0,0,0,3,1,0))), "ctime(0)", repr(time.ctime(0)))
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
print("tzset doc:", repr(time.tzset.__doc__))
print("asctime doc:", repr(time.asctime.__doc__))
print("ctime doc:", repr(time.ctime.__doc__))
print("process_time doc:", repr(time.process_time.__doc__))
print("tzname type:", type(time.tzname))
print("ctime float:", repr(time.ctime(1700000000.5)))
print("ctime neg:", repr(time.ctime(-1)))
print("asctime gmtime:", repr(time.asctime(time.gmtime(0))))
print("tzset args err:")
try:
    time.tzset(1)
except Exception as e:
    print(" tzset(1):", type(e).__name__, e)
try:
    time.daylight = 5
    print("daylight settable:", time.daylight)
except Exception as e:
    print(" daylight set:", type(e).__name__, e)
