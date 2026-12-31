from datetime import datetime, timezone
d = datetime(1970, 1, 1, tzinfo=timezone.utc)
print(d.timestamp())
e = datetime(2024, 1, 1, tzinfo=timezone.utc)
print(e.timestamp())
print(datetime.fromtimestamp(0, tz=timezone.utc).timestamp())
