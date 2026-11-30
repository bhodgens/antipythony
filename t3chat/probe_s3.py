print("STAGE S3 import httpx")
import httpx
client = httpx.Client(base_url="http://127.0.0.1:1")
print("S3 OK", type(client).__name__)
req = client.build_request("POST", "/v1/chat", json={"role": "user", "content": "hi"})
print("S4 OK", req.method, req.url)
body = req.read()
print("S4B OK", len(body), type(body).__name__)
from urllib.request import parse_http_list, parse_keqv_list
print("PHL", parse_http_list('a="x,y", b, c="q\\"z"'))
print("PKV", parse_keqv_list(['a="x,y"']))
