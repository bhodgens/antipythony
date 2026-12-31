import decimal
# wall3: str(Decimal(1)/Decimal(8))
decimal.getcontext().prec = 28
d = decimal.Decimal(1) / decimal.Decimal(8)
print(type(d).__name__, repr(d), str(d))
print("%.10f|%e" % (d, d))
print(str(-d))
# also exact vs inexact division
print(str(decimal.Decimal(2) / decimal.Decimal(4)))
print(str(decimal.Decimal(1) / decimal.Decimal(3)))
