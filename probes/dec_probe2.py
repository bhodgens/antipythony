from decimal import Decimal
print(Decimal(1) == 1, Decimal(1) < 2, Decimal(2) > 1)
print(Decimal(1) <= 1, Decimal(1) >= 1, Decimal(1) != 2)
print(sorted([Decimal(3), Decimal(1), Decimal(2)]))
print(bool(Decimal(1)), bool(Decimal(0)))
