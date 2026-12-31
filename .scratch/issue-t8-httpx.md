# T8 httpx: live HTTP round-trip band (new stretch tier, owner ruling 2026-12-21)

Parent: #20. New stretch-ladder target. t3chat S3/S4 proved httpx import
+ offline request build only. This tier gates the full client: real
sockets, real asyncio, chunked/streaming responses. It is the async-band
companion to T4's live-server leg (gh #599) and shares the gh #574 linux
asyncio+threading wall.

## Gate definition (GREEN)

GREEN = httpx sync + async clients complete request/response round-trips
against a local stdlib `http.server` test server with byte-identical
client-side verdicts vs CPython 3.14, gated in CI:

1. Matrix: sync + async clients; GET/POST; chunked transfer-encoding;
   streaming iteration (`client.stream()`); redirects; timeout expiry;
   connection pooling across 2+ requests.
2. Differential verdict: status, headers (case-normalized), body bytes,
   and httpx exception types for the error cases (ConnectTimeout,
   ReadTimeout) identical vs CPython.
3. h11 path: httpx's pure-Python HTTP/1.1 stack exercises
   contextlib, selectors/socket through asyncio's proactor/kqueue
   layers - pin the server behavior exactly so both arms see identical
   wire bytes.
4. Port to `tests/` as a pytest differential suite wired into CI.

## Known walls to survey first

- gh #574 linux asyncio+threading startup deadlock (hard blocker for
  the ubuntu leg)
- ssl module surface (use plain http:// for the gate; https is a
  stretch depth after GREEN)
- socket.timeout / asyncio timeout exception taxonomy
- memoryview/bytearray slice faces in the chunked-decode path (PR #561
  area)

## Exit criterion

pytest differential suite green in CI on two consecutive main runs on
BOTH macos and ubuntu legs (ubuntu gated on gh #574 resolution).
