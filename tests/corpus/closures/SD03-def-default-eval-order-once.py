# Cites: S-02-7 (defaults evaluated at def time, before the name binds)
# Issue #35 acceptance: default expressions evaluate exactly ONCE, at the
# def statement, and the stored value is reused by every default-bound call.
def side():
    print('side')
    return 5
def r(k=side()):
    return k
print('between')
print(r(), r())
