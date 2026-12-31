import os, time
os.putenv('TZ', 'UTC')
time.tzset()
print("UTC", time.tzname, time.daylight, time.altzone, time.timezone)
os.environ['TZ'] = 'EST5EDT'; os.putenv('TZ','EST5EDT'); time.tzset()
print("EST", time.tzname, time.daylight, time.altzone, time.timezone)
del os.environ['TZ']
os.unsetenv('TZ')
time.tzset()
print("unset", time.tzname, time.daylight, time.altzone, time.timezone)
