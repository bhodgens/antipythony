import enum

class NS(str, enum.Enum):
    X = 'hi'
    Y = 'there'

print(NS.X.value)
print(str(NS.X))
print(repr(NS.X))
print(NS.Y.value)
print(list(NS))
print(NS('hi').name)

class NI(int, enum.Enum):
    A = 1
    B = 2
print(NI.A.value, str(NI.A), repr(NI.A))
print(NI(1).name)

class NF(float, enum.Enum):
    P = 3.5
print(NF.P.value, repr(NF.P))

class NB(bytes, enum.Enum):
    D = b'zz'
print(NB.D.value, repr(NB.D))

class NT(tuple, enum.Enum):
    T = (1, 2)
print(NT.T.value, repr(NT.T))
