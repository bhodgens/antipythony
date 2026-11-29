# Cites: S-05-4 (row hashlib surface), A-3 (Class-X residual: issue #38)
# Issue #38 pin: hashlib HASH type __name__/__qualname__ are the BARE
# 'HASH' (CPython 3.14.7 live probe); the dotted path survives only in the
# class repr. (type(h).__module__ is '_hashlib' in CPython; ours answers
# '__main__' — a separate documented residual, not pinned here.)
import hashlib
h = hashlib.sha256(b"ab")
print(type(h).__name__)
print(type(h).__qualname__)
print(repr(type(h)))
