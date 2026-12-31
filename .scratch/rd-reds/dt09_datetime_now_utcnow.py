from datetime import datetime, timezone
n = datetime.now()
print(type(n).__name__, n.tzinfo is None)
u = datetime.now(timezone.utc)
print(u.tzinfo)
print(datetime.now().microsecond >= 0)
