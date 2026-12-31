from datetime import timezone, timedelta, datetime
utc = timezone.utc
mst = timezone(timedelta(hours=-7))
d = datetime(2024, 7, 15, 12, 0, tzinfo=utc)
print(d.astimezone(mst))
print(d + timedelta(hours=1))
print(d.utcoffset())
n = datetime(2024, 7, 15, 12, 0)
print(n.astimezone(utc))
