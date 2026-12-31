from datetime import timezone, timedelta, datetime
print(timezone.utc)
print(timezone(timedelta(hours=5)))
print(timezone(timedelta(hours=-7, minutes=-30)))
d = datetime(2024, 1, 1, tzinfo=timezone(timedelta(hours=5)))
print(d.utcoffset())
print(d.tzname())
try:
    timezone(timedelta(hours=24))
except ValueError as e:
    print('ValueError:', e)
