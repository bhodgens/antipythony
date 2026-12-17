from fastapi import FastAPI
from fastapi.testclient import TestClient
app = FastAPI()
@app.get('/ping')
def ping(q: str = 'pong', n: int = 1):
    return {'msg': q, 'n': n}
c = TestClient(app)
r = c.get('/ping')
print('S5 OK', r.status_code, r.json())
