from datetime import datetime, timezone
print(datetime.fromtimestamp(0, tz=timezone.utc))
print(datetime.fromtimestamp(1700000000, tz=timezone.utc))
try:
    datetime.fromtimestamp(float('inf'), tz=timezone.utc)
except (OverflowError, OSError, ValueError) as e:
    print(type(e).__name__)
