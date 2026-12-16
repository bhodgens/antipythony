"""antipythony vendored http/__init__ — gh #370 RFC-9110 alias rows.

3.14 renamed the 413/414/416/422 rows to the RFC-9110 names (the old
aliases are GONE, not kept) and added 418 IM_A_TEAPOT. Phrase table
matches 3.14's responses module.
"""

import enum


class HTTPStatus(enum.IntEnum):
    def phrase(self):
        return _PHRASES.get(int(self), "")

    def description(self):
        return _DESCRIPTIONS.get(int(self), "")

    CONTINUE = 100
    SWITCHING_PROTOCOLS = 101
    PROCESSING = 102
    EARLY_HINTS = 103
    OK = 200
    CREATED = 201
    ACCEPTED = 202
    NON_AUTHORITATIVE_INFORMATION = 203
    NO_CONTENT = 204
    RESET_CONTENT = 205
    PARTIAL_CONTENT = 206
    MULTI_STATUS = 207
    ALREADY_REPORTED = 208
    IM_USED = 226
    MULTIPLE_CHOICES = 300
    MOVED_PERMANENTLY = 301
    FOUND = 302
    SEE_OTHER = 303
    NOT_MODIFIED = 304
    USE_PROXY = 305
    TEMPORARY_REDIRECT = 307
    PERMANENT_REDIRECT = 308
    BAD_REQUEST = 400
    UNAUTHORIZED = 401
    PAYMENT_REQUIRED = 402
    FORBIDDEN = 403
    NOT_FOUND = 404
    METHOD_NOT_ALLOWED = 405
    NOT_ACCEPTABLE = 406
    PROXY_AUTHENTICATION_REQUIRED = 407
    REQUEST_TIMEOUT = 408
    CONFLICT = 409
    GONE = 410
    LENGTH_REQUIRED = 411
    PRECONDITION_FAILED = 412
    CONTENT_TOO_LARGE = 413
    URI_TOO_LONG = 414
    UNSUPPORTED_MEDIA_TYPE = 415
    RANGE_NOT_SATISFIABLE = 416
    EXPECTATION_FAILED = 417
    IM_A_TEAPOT = 418
    MISDIRECTED_REQUEST = 421
    UNPROCESSABLE_CONTENT = 422
    LOCKED = 423
    FAILED_DEPENDENCY = 424
    TOO_EARLY = 425
    UPGRADE_REQUIRED = 426
    PRECONDITION_REQUIRED = 428
    TOO_MANY_REQUESTS = 429
    REQUEST_HEADER_FIELDS_TOO_LARGE = 431
    UNAVAILABLE_FOR_LEGAL_REASONS = 451
    INTERNAL_SERVER_ERROR = 500
    NOT_IMPLEMENTED = 501
    BAD_GATEWAY = 502
    SERVICE_UNAVAILABLE = 503
    GATEWAY_TIMEOUT = 504
    HTTP_VERSION_NOT_SUPPORTED = 505
    VARIANT_ALSO_NEGOTIATES = 506
    INSUFFICIENT_STORAGE = 507
    LOOP_DETECTED = 508
    NOT_EXTENDED = 510
    NETWORK_AUTHENTICATION_REQUIRED = 511


_PHRASES = {
    100: "Continue", 101: "Switching Protocols", 102: "Processing",
    103: "Early Hints", 200: "OK", 201: "Created", 202: "Accepted",
    203: "Non Authoritative Information", 204: "No Content",
    205: "Reset Content", 206: "Partial Content", 207: "Multi-Status",
    208: "Already Reported", 226: "IM Used", 300: "Multiple Choices",
    301: "Moved Permanently", 302: "Found", 303: "See Other",
    304: "Not Modified", 305: "Use Proxy", 307: "Temporary Redirect",
    308: "Permanent Redirect", 400: "Bad Request", 401: "Unauthorized",
    402: "Payment Required", 403: "Forbidden", 404: "Not Found",
    405: "Method Not Allowed", 406: "Not Acceptable",
    407: "Proxy Authentication Required", 408: "Request Timeout",
    409: "Conflict", 410: "Gone", 411: "Length Required",
    412: "Precondition Failed", 413: "Content Too Large",
    414: "URI Too Long", 415: "Unsupported Media Type",
    416: "Range Not Satisfiable", 417: "Expectation Failed",
    418: "I'm a Teapot", 421: "Misdirected Request",
    422: "Unprocessable Content", 423: "Locked",
    424: "Failed Dependency", 425: "Too Early", 426: "Upgrade Required",
    428: "Precondition Required", 429: "Too Many Requests",
    431: "Request Header Fields Too Large",
    451: "Unavailable For Legal Reasons", 500: "Internal Server Error",
    501: "Not Implemented", 502: "Bad Gateway",
    503: "Service Unavailable", 504: "Gateway Timeout",
    505: "HTTP Version Not Supported", 506: "Variant Also Negotiates",
    507: "Insufficient Storage", 508: "Loop Detected",
    510: "Not Extended", 511: "Network Authentication Required",
}

_DESCRIPTIONS = {
    100: "Request received, please continue",
    101: "Switching to new protocol; upgrade in header",
    200: "Standard response for successful HTTP requests",
    201: "Request has been fulfilled; new resource created",
    202: "Request accepted, processing not yet complete",
    203: "Request processed; information may be from another source",
    204: "Request fulfilled; nothing to send",
    205: "Ask the sender to reset its content window",
    206: "Partial resource",
    300: "The URL has multiple alternatives; the user must choose one",
    301: "The URL has changed permanently; the new URL is in the Location header",
    302: "The URL has changed temporarily; the new URL is in the Location header",
    303: "The response to the request can be found under another URI",
    304: "The resource has not been modified since the last request",
    305: "Content should be accessed through a proxy",
    307: "The request should be repeated with another URI",
    308: "The request and all future requests should be repeated with another URI",
    400: "The request cannot be fulfilled due to bad syntax",
    401: "Authentication is possible but has failed",
    402: "Payment required",
    403: "The request was a legal request, but the server is refusing to respond",
    404: "Nothing matches the given URI",
    405: "Specified method is invalid for this resource",
    406: "URI not acceptable; the server cannot satisfy the Accept headers",
    407: "Proxy authentication required",
    408: "The client did not produce a request within the expected time",
    409: "The request could not be completed due to a conflict",
    410: "The requested resource is no longer available",
    411: "The server refuses to accept the request without a Content-Length",
    412: "The server does not meet one of the preconditions",
    413: "The request is too large to process",
    414: "The URI provided was too long for the server to process",
    415: "The request entity has an unsupported media type",
    416: "The client has asked for a portion of the file; the server cannot supply that portion",
    417: "The expectation given could not be met",
    418: "The server refuses to brew coffee because it is a teapot",
    421: "The request was directed at a server that is not able to produce a response",
    422: "The request was well-formed but could not be processed",
    423: "The requested resource is locked",
    424: "The request failed due to failure of a previous request",
    425: "Too early to process the request",
    426: "The client should switch to a different protocol",
    428: "The origin server requires the request to be conditional",
    429: "The user has sent too many requests in a given amount of time",
    431: "The server refuses to process the request because of header fields",
    451: "Unavailable for legal reasons",
    500: "Internal server error",
    501: "The server does not recognize the request method",
    502: "The server received an invalid response from upstream",
    503: "The server is currently unavailable",
    504: "The server did not receive a timely response from upstream",
    505: "The server does not support the HTTP protocol version",
    506: "Content negotiation resulted in a circular reference",
    507: "The server cannot store the representation",
    508: "The server detected an infinite loop while processing",
    510: "Further extensions are required",
    511: "Network authentication is required",
}
