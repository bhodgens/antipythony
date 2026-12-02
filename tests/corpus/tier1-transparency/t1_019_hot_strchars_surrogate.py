# Cites: S-01-18 (codec contract), C-31 (tier modes invisible)
# Stresses: issue #180 — `for ch in s` over a lone-surrogate str (built via
# surrogatepass decode) on the BYTECODE seam leg. Pre-fix the bytecode
# StrChars fast pull called st.as_str() (B2/F1 fence: panics on WTF-8
# lone surrogates) -> rc 134 abort, while the tree tier yielded the
# surrogate as one \ud800 element. Non-surrogate iteration must stay
# byte-identical (that is the same arm, so a regression there fails too).
def chars(s):
    out = []
    for ch in s:
        out.append(ch)
    return out

def hot(mixed, n):
    k = 0
    for i in range(n):
        for ch in chars(mixed):
            k += ord(ch) % 97
    return k

sur = b"\xed\xa0\x80".decode("utf-8", "surrogatepass")
mixed = "a" + sur + "b"
total = 0
for _ in range(30):
    total = hot(mixed, 20)
print(total)
print([repr(c) for c in chars(mixed)])
print(len(chars(mixed)), len(chars("plain-ascii")))
print([repr(c) for c in chars("héllo\U0001F600")])
esc = b"\x80\x81".decode("utf-8", "surrogateescape")
print([repr(c) for c in chars(esc)])
