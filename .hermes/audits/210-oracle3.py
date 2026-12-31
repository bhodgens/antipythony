import time, os
os.environ['TZ']='PST8PDT'
time.tzset()
print("ctime(1700000000.5)", repr(time.ctime(1700000000.5)))
print("ctime(-1)", repr(time.ctime(-1)))
print("asctime 9-field custom:", repr(time.asctime((2023,11,14,22,13,20,1,318,0))))
try: time.asctime((2023,11,14,22,13,20,1))
except Exception as e: print("asctime 7-field:", type(e).__name__, e)
print("daylight after set:", time.daylight)
del os.environ['TZ']; time.tzset()
print("TZ unset tzname:", time.tzname, time.daylight, time.altzone, time.timezone)
os.environ['TZ']='EST5EDT'; time.tzset()
print("EST5EDT:", time.tzname, time.daylight, time.altzone, time.timezone)
