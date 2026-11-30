"""parse_http_list / parse_keqv_list behavior probes — same vectors on
CPython 3.14.7 (real urllib.request) and antipythony (vendored copy)."""
from urllib.request import parse_http_list, parse_keqv_list

VECTORS = [
    'a="x,y", b, c="q\\"z"',
    'Basic realm="foo, bar", Bearer',
    'one,two,three',
    ' a , b ,c',
    'no-commas',
    '',
    'x="unclosed, still one"',
    'a=b; c="d,e", f',
    'nested="say \\"hi, there\\"", tail',
]

print("== parse_http_list ==")
for v in VECTORS:
    print(repr(v), "->", repr(parse_http_list(v)))

print("== parse_keqv_list ==")
print(repr(parse_keqv_list(['a="x,y"', 'b=plain', 'c="q\\"z"'])))
