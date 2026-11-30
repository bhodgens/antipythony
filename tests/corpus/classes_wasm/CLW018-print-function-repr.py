# Cites: S-06-3, Dnew3 (owner ruling: option 1 = match CPython byte shape)
#
# Function objects must repr as CPython does:
#     <function QUALNAME at 0xHEX>
# QUALNAME is class-qualified for a method (A.m) and the bare name otherwise
# (<lambda> for a lambda). The wasm slice has no object pointer, so the
# address is a MINTED per-object identity (F_FN_IDENT, assigned by a
# module-global counter at creation) rendered in lowercase hex — distinct
# between live objects, stable for an object's life.
#
# Addresses differ every run on BOTH interpreters, so this probe masks every
# `0x<hex>` run to the literal 0xADDR before printing — the same masking
# tests/corpus/gc/gc009_finalizer_raises_unraisable.py applies to its
# unraisable report. What stays pinned is the SHAPE (the words, the
# qualifier, the " at 0x" join, the closing bracket) plus the two
# identity PROPERTIES at the end (the masked bytes are identical, but a
# fixed placeholder would print False for `differs`).
def mask(s):
    out = ""
    st = 0
    for c in s:
        if st == 0:
            if c == "0":
                st = 1
            else:
                out = out + c
        else:
            if st == 1:
                if c == "x":
                    st = 2
                else:
                    if c == "0":
                        out = out + "0"
                    else:
                        out = out + "0" + c
                        st = 0
            else:
                if st == 2:
                    if c in "0123456789abcdefABCDEF":
                        st = 3
                    else:
                        if c == "0":
                            out = out + "0x"
                            st = 1
                        else:
                            out = out + "0x" + c
                            st = 0
                else:
                    if c in "0123456789abcdefABCDEF":
                        st = 3
                    else:
                        out = out + "0xADDR"
                        st = 0
                        if c == "0":
                            st = 1
                        else:
                            out = out + c
    if st == 1:
        out = out + "0"
    else:
        if st == 2:
            out = out + "0x"
        else:
            if st == 3:
                out = out + "0xADDR"
    return out


def f():
    pass


class A:
    def m(self):
        pass


g = lambda: 0
h = lambda: 1

print(mask(repr(f)))
print(mask(repr(A.m)))
print(mask(repr(g)))
print(mask(str([f, A.m])))
# Identity properties: two distinct function objects must carry DIFFERENT
# minted identities (a fixed placeholder would fail the first line), and an
# object's identity must be stable across reads.
print(repr(g) != repr(h))
print(repr(f) == repr(f))
