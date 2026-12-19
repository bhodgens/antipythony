from fastapi import FastAPI
from pydantic import BaseModel
class In(BaseModel):
    n: int
app = FastAPI()
@app.get('/ping')
def ping(q: str = 'pong', n: int = 1):
    return {'msg': q, 'n': n}
print('S4 OK', [r.path for r in app.routes if hasattr(r,'path')])
