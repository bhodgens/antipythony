# T8 httpx sync-client differential gate (gh #603, sync scope)

Status: IN PROGRESS — results appended as cases run.

- Binary: /Users/caimlas/git/antipythony/target-r20/release/antipythony (stat'd fresh tip 50aee682)
- Oracle: /opt/homebrew/bin/python3.14 3.14.7, httpx 0.28.1
- Servers: stdlib http.server (GET/POST/redirect) + raw-socket chunked + silent-timeout, same server for both arms.
