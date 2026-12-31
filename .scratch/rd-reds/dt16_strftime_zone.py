from datetime import datetime, timezone, timedelta
d = datetime(2024, 7, 15, 13, 45, 30, tzinfo=timezone.utc)
print(d.strftime('%Y-%m-%d %H:%M:%S%z'))
e = datetime(2024, 7, 15, 13, 45, 30, tzinfo=timezone(timedelta(hours=-7)))
print(e.strftime('%z'))
print(e.isoformat())
