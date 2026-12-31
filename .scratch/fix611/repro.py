import enum
class NS(str, enum.Enum):
    X = 'hi'
print(NS.X.value)
