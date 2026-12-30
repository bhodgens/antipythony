/*
 * apx_shim.c — the C-side half of the S0 C-API: the pieces that cannot live
 * in Rust (varargs PyArg_ParseTuple) plus the spec-walker that normalizes a
 * C PyType_Slot table into the apx_PyType_FromSpec call.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#include "apx_python.h"
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <limits.h>

/* ------------------------------------------------------------------ */
/* PyErr_Format: the ONE C varargs symbol (Rust cannot declare varargs */
/* fns) — reads the format string, fetches va_args, renders the        */
/* message, and routes to the fixed-arity Rust backend in              */
/* exports_errtb.rs. Supported conversions (the S1 proof band):        */
/*   %S (repr of an object arg), %s/%A (str of an object arg),         */
/*   %d/%i/%l (integer args), %zd/%zu (ssize_t/size_t), %u (unsigned), */
/*   %f/%g (double), %c (int as char), %% (literal), %N (repr, the     */
/*   CPython-with-limit spelling). NULL object args render "NULL"      */
/*   exactly like CPython's PyErr_Format.                              */
/* ------------------------------------------------------------------ */

extern void apx_PyErr_Format_s(PyObject *exc, const char *msg);

extern int apx_errtb_classified(size_t h);
extern const char *apx_errtb_foreign_text(size_t h);

static void apx_render_obj(char *out, size_t cap, size_t *n, PyObject *o,
                           int use_repr) {
    if (!o) {
        *n += (size_t)snprintf(out + *n, cap - *n, "NULL");
        return;
    }
    /* R73 THE SPLIT: ask before walking. Classified handles keep the
       exact to_value str()/repr() contract; unclassified (foreign)
       blocks take the fault-free tp_name text. */
    const char *s;
    if (apx_errtb_classified((size_t)o)) {
        extern const char *apx_errtb_obj_text(PyObject *, int);
        s = apx_errtb_obj_text(o, use_repr);
        if (!s) s = "<str failed>";
    } else {
        s = apx_errtb_foreign_text((size_t)o);
    }
    *n += (size_t)snprintf(out + *n, cap - *n, "%s", s);
}

/* gh #600 R101 — THE WHOLE WALK IN ONE FRAME (the va_list by-value fix).
   Darwin/arm64 `va_list` is a VALUE type (the tag rides in registers/
   stack as a copy per call), so the old apx_fmt_walk -> apx_fmt_one
   helper-call shape advanced a THROWAWAY COPY of the va cursor inside
   the helper: every conversion of a multi-conversion format read
   vararg #1 AGAIN (numpy's 'Cannot cast array data from %R to %R
   according to the rule %s' rendered <foreign>/<foreign>/<str-bad>
   for exactly that reason; single-conversion formats never exposed
   it — which is why it survived R73's A/B). CPython's own walker
   consumes ALL conversions in ONE frame from ONE va_list; this walk
   now does the same. The per-conversion body is the R73 one, verbatim,
   only re-homed into the loop. */
static size_t apx_fmt_walk(char *buf, size_t cap, const char *fmt, va_list ap) {
    size_t n = 0;
    const char *p = fmt;
    int diag = getenv("APX_CE_R101_FMTDIAG") != NULL;
    while (*p) {
        if (*p != '%') {
            if (n < cap - 1) buf[n] = *p;
            n++;
            p++;
            continue;
        }
        p++;
        if (*p == '%') {
            p++;
            if (n < cap - 1) { buf[n] = '%'; n++; }
            else n = cap - 1;
            continue;
        }
        /* field width: '*' (int arg) or digits */
        size_t width = 0;
        if (*p == '*') { p++; int v = va_arg(ap, int); if (v > 0) width = (size_t)v; }
        else while (*p >= '0' && *p <= '9') { width = width * 10 + (size_t)(*p - '0'); p++; }
        /* precision: '.' then '*' (int arg) or digits */
        size_t prec = 0; int have_prec = 0;
        if (*p == '.') {
            have_prec = 1;
            p++;
            if (*p == '*') { p++; int v = va_arg(ap, int); if (v > 0) prec = (size_t)v; }
            else while (*p >= '0' && *p <= '9') { prec = prec * 10 + (size_t)(*p - '0'); p++; }
        }
        /* length modifiers: l / ll / z */
        int zflag = 0;
        while (*p == 'l') { p++; }
        if (*p == 'z') { zflag = 1; p++; }
        char conv = *p;
        if (conv == 0) break;
        p++;
        if (diag) fprintf(stderr, "[r101walk] conv='%c' pre\n", conv);
        size_t remaining = cap - n - 1;
        char *dst = buf + n;
        switch (conv) {
        case 'S': /* str() of an object */
        case 'R': /* repr() of an object */
        case 'A': /* ascii(): pre-face str posture (the R72 repr-band pricing) */
        case 'N': /* repr+steal: pre-face str posture */
            apx_render_obj(buf, cap, &n, va_arg(ap, PyObject *), conv == 'R' ? 1 : 0);
            break;
        case 's': { /* CPython do_signtable: 's' takes a C STRING */
            const char *cs = va_arg(ap, const char *);
            /* R101 DIAG (env-gated): dump the raw %s pointer so the
               render can be attributed without a guessing loop. */
            if (diag) {
                fprintf(stderr, "[r101fmt] %%s ptr=%p bytes=%.24s\n", (void*)cs, cs ? cs : "(null)");
            }
            if (!cs) cs = "NULL";
            /* R73b: strlen/copy via the fault-free shim probe. numpy's own
               error sites pass type-name words (arr_add_docstring "%s method
               %s" reads [x19] which our half-minted blocks leave as a
               PLAUSIBLE-but-unmapped word). A raw strlen here faults the
               whole process (.ips 05-46-13 _platform_strlen <- apx_fmt_walk
               <- PyErr_Format <- arr_add_docstring). CPython would crash
               identically on a garbage char*; the fence forbids that, so a
               non-plausible word renders as the "<str-bad>" text. */
            extern int apx_cstr_plausible_shim(const char *s);
            if (!apx_cstr_plausible_shim(cs)) cs = "<str-bad>";
            size_t slen = strlen(cs);
            if (have_prec && prec < slen) slen = prec;
            if (slen > remaining) slen = remaining;
            memcpy(dst, cs, slen);
            n += slen;
            while (slen < width && n < cap - 1) { buf[n] = ' '; n++; slen++; }
            break;
        }
        case 'd': case 'i': {
            int v = va_arg(ap, int);
            int w = snprintf(dst, remaining + 1, "%d", v);
            if (w < 0) break;
            n += (size_t)w < remaining ? (size_t)w : remaining;
            break;
        }
        case 'u': { /* CPython parses %u as LONG */
            long v = va_arg(ap, long);
            int w = snprintf(dst, remaining + 1, "%ld", v);
            if (w < 0) break;
            n += (size_t)w < remaining ? (size_t)w : remaining;
            break;
        }
        case 'l': { /* modifiers consumed above; 'll'/'l' both read long long */
            long long v = va_arg(ap, long long);
            int w = snprintf(dst, remaining + 1, "%lld", v);
            if (w < 0) break;
            n += (size_t)w < remaining ? (size_t)w : remaining;
            break;
        }
        case 'z':
            if (zflag && (*p == 'd' || *p == 'u')) {
                char c2 = *p;
                p++;
                if (c2 == 'd') {
                    long long v = va_arg(ap, long long);
                    int w = snprintf(dst, remaining + 1, "%lld", v);
                    if (w < 0) break;
                    n += (size_t)w < remaining ? (size_t)w : remaining;
                } else {
                    unsigned long long v = va_arg(ap, unsigned long long);
                    int w = snprintf(dst, remaining + 1, "%llu", v);
                    if (w < 0) break;
                    n += (size_t)w < remaining ? (size_t)w : remaining;
                }
            }
            /* unknown z-conversion: no arg consumed */
            break;
        case 'f': case 'g': {
            double v = va_arg(ap, double);
            int w = snprintf(dst, remaining + 1, conv == 'f' ? "%f" : "%g", v);
            if (w < 0) break;
            n += (size_t)w < remaining ? (size_t)w : remaining;
            break;
        }
        case 'c': {
            int v = va_arg(ap, int);
            if (n < cap - 1) { buf[n] = (char)v; n++; }
            break;
        }
        default:
            /* Unknown conversion: literal % + char (documented divergence;
               no va_arg consumed). */
            if (n < cap - 1) buf[n++] = '%';
            if (conv && n < cap - 1) buf[n++] = conv;
            break;
        }
        if (n > cap - 1) n = cap - 1;
    }
    if (cap > 0) buf[n < cap - 1 ? n : cap - 1] = 0;
    return n;
}

PyObject *PyErr_Format(PyObject *exc, const char *fmt, ...) {
    /* R73c: ONE walk, ever. The R73a re-render re-ran every object walk
       (to_value str() of foreign handles MINTS/parks registry state) on
       the same args — the double-walk is an allocation/registry-age
       author in the import band (default-posture flake 5/30 vs clone
       0/30, .ips 05-51-41 in GC collect paths). CPython itself caps the
       message at ~500 fixed-size stack bytes; a 16KB single-pass buffer
       with an honest clamp is CPython-superset and walk-once. */
    char sbuf[1024];   /* frame-layout parity with the pre-R73 walker */
    va_list ap;
    va_start(ap, fmt);
    if (getenv("APX_CE_R101_FMTDIAG") && strstr(fmt, "Cannot cast") == fmt) {
        /* R105 CENSUS (read-only, fault-free word probes): name WHICH input
           of 'Cannot cast array data from %R to %R according to the rule %s'
           reads foreign-shaped. p1 = the FROM descr, p2 = the TO descr.
           Dump each block's words 0/1/2 (+0x18 packed kind/type/byteorder,
           +0x1c type_num, +0x28 elsize for descr-shaped blocks) plus the
           image base so in-image words decode to offsets. vm_read-backed
           probes only (never deref a non-mapped word inline). */
        extern unsigned long long apx_np_image_base(void);
        extern int apx_word_readable(unsigned long long addr);
        extern int apx_is_minted_probe(void *);
        void *p1 = va_arg(ap, void*);
        void *p2 = va_arg(ap, void*);
        const char *p3 = va_arg(ap, const char*);
        unsigned long long base = apx_np_image_base();
        unsigned long long w[6][3];
        void *pp[2] = {p1, p2};
        for (int b = 0; b < 2; b++)
            for (int i = 0; i < 6; i++)
                w[b][i] = (pp[b] && apx_word_readable((unsigned long long)pp[b] + (unsigned long long)i * 8))
                    ? *(unsigned long long *)((char *)pp[b] + (unsigned long long)i * 8)
                    : 0xdeadULL;
        fprintf(stderr,
                "[r105cast] base=%llx from=%p to=%p rule=%s\n"
                "[r105cast] from w0-5=[%llx %llx %llx %llx %llx %llx]\n"
                "[r105cast] to   w0-5=[%llx %llx %llx %llx %llx %llx]\n",
                base, p1, p2, p3 ? p3 : "(null)",
                w[0][0], w[0][1], w[0][2], w[0][3], w[0][4], w[0][5],
                w[1][0], w[1][1], w[1][2], w[1][3], w[1][4], w[1][5]);
        /* R105d: the full 0x78 struct side-by-side (15 words each). */
        {
            unsigned long long fw[15], tw[15];
            for (int i = 0; i < 15; i++) {
                fw[i] = (p1 && apx_word_readable((unsigned long long)p1 + (unsigned long long)i * 8))
                    ? *(unsigned long long *)((char *)p1 + (unsigned long long)i * 8) : 0xdeadULL;
                tw[i] = (p2 && apx_word_readable((unsigned long long)p2 + (unsigned long long)i * 8))
                    ? *(unsigned long long *)((char *)p2 + (unsigned long long)i * 8) : 0xdeadULL;
            }
            fprintf(stderr,
                    "[r105d] from0-14=[%llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx]\n",
                    fw[0], fw[1], fw[2], fw[3], fw[4], fw[5], fw[6], fw[7], fw[8], fw[9], fw[10], fw[11], fw[12], fw[13], fw[14]);
            fprintf(stderr,
                    "[r105d] to0-14  =[%llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx]\n",
                    tw[0], tw[1], tw[2], tw[3], tw[4], tw[5], tw[6], tw[7], tw[8], tw[9], tw[10], tw[11], tw[12], tw[13], tw[14]);
        }
        /* R105c: the FROM block deep census — words 6..29, mint-origin,
           tp_name (if the block is type-shaped), and the +0x18 packed
           descr bytes. Names WHICH descr/meta word reads foreign-shaped. */
        {
            unsigned long long d[24];
            for (int i = 0; i < 24; i++)
                d[i] = (p1 && apx_word_readable((unsigned long long)p1 + (unsigned long long)(6 + i) * 8))
                    ? *(unsigned long long *)((char *)p1 + (unsigned long long)(6 + i) * 8)
                    : 0xdeadULL;
            fprintf(stderr,
                    "[r105c] from=%p minted=%d words6-29=[%llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx]\n",
                    p1, p1 ? apx_is_minted_probe(p1) : -1,
                    d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7],
                    d[8], d[9], d[10], d[11], d[12], d[13], d[14], d[15],
                    d[16], d[17], d[18], d[19], d[20], d[21], d[22], d[23]);
            if (p2 && apx_word_readable((unsigned long long)p2)) {
                unsigned long long t1 = *(unsigned long long *)((char *)p2 + 0x8);
                fprintf(stderr,
                        "[r105c] to=%p minted=%d ob_type=%llx\n",
                        p2, apx_is_minted_probe(p2), t1);
            }
            /* p1's ob_type block + the wrapped-meta block: word0, +0x3c0
               flags byte, +0x3b0 type_num, +0x3c8 dt_slots, +0x3a8
               singleton — names WHICH meta each descr carries and which
               word is unwired/foreign. */
            for (int b = 0; b < 2; b++) {
                unsigned long long ob = w[b][1];
                if (ob > 0x1000 && apx_word_readable(ob + 0x3c8)) {
                    unsigned long long ow0 = *(unsigned long long *)ob;
                    unsigned long long ow38 = *(unsigned long long *)(ob + 0x38);
                    unsigned char flb = *(unsigned char *)(ob + 0x3c0);
                    unsigned long long ob0 = *(unsigned long long *)(ob + 0x3b0);
                    unsigned long long oc8 = *(unsigned long long *)(ob + 0x3c8);
                    unsigned long long oa8 = *(unsigned long long *)(ob + 0x3a8);
                    unsigned long long oc860 = (oc8 > 0x1000 && apx_word_readable(oc8 + 0x60))
                        ? *(unsigned long long *)(oc8 + 0x60) : 0;
                    unsigned long long oc868 = (oc8 > 0x1000 && apx_word_readable(oc8 + 0x68))
                        ? *(unsigned long long *)(oc8 + 0x68) : 0;
                    fprintf(stderr,
                            "[r105m] block%d ob_type=%llx w0=%llx +0x3c0=%x +0x3b0=%llx dt_slots=%llx +0x3a8=%llx ds60=%llx ds68=%llx\n",
                            b, ob, ow0, flb, ob0, oc8, oa8, oc860, oc868);
                } else {
                    fprintf(stderr, "[r105m] block%d ob_type=%llx unreadable\n", b, ob);
                }
            }
        }
        va_start(ap, fmt);
    }
    if (getenv("APX_CE_R101_FMTDIAG") && strstr(fmt, "Cannot interpret") == fmt) {
        /* R102 CENSUS (read-only): the %R arg's first words + the image base
           so the decline names its block shape and the ob_type resolves to
           an in-image static (descr-copy vs scalar-type meta vs mint). */
        extern unsigned long long apx_np_image_base(void);
        void *p1 = va_arg(ap, void*);
        unsigned long long b0 = p1 ? *(unsigned long long *)p1 : 0ULL;
        unsigned long long b1 = p1 ? *((unsigned long long *)p1 + 1) : 0ULL;
        unsigned long long b3 = p1 ? *((unsigned long long *)p1 + 3) : 0ULL;
        unsigned long long base = apx_np_image_base();
        /* the ob_type block's own words (name the TYPE the arg carries) */
        unsigned long long ot0 = b1 > 0x1000 ? *(unsigned long long *)b1 : 0ULL;
        unsigned long long ot1 = b1 > 0x1000 ? *((unsigned long long *)b1 + 1) : 0ULL;
        unsigned long long ot3 = b1 > 0x1000 ? *((unsigned long long *)b1 + 3) : 0ULL;
        fprintf(stderr,
                "[r102fmt] Cannot-interpret arg=%p words=[%llx %llx .. %llx] base=%llx "
                "ob_off=%llx w3_off=%llx ob=[%llx %llx .. %llx]\n",
                p1, b0, b1, b3, base,
                (base && b1 > base) ? (unsigned long long)(b1 - base) : 0ULL,
                (base && b3 > base) ? (unsigned long long)(b3 - base) : 0ULL,
                ot0, ot1, ot3);
        va_start(ap, fmt);
    }
    if (getenv("APX_CE_R103_FMTDIAG") && strstr(fmt, "Cannot interpret") == fmt) {
        /* R103 CENSUS (read-only): name WHO minted the %R arg — is_minted
           probes our registry; the tp_name text names the family. */
        extern int apx_is_minted_probe(void *);
        void *p1 = va_arg(ap, void*);
        const char *tp = p1 ? *(const char **)((char *)p1 + 0x18) : NULL;
        fprintf(stderr, "[r103fmt] Cannot-interpret arg=%p minted=%d tp_name=%s\n",
                p1, p1 ? apx_is_minted_probe(p1) : -1,
                (tp && (unsigned long)tp > 0x1000) ? tp : "(none)");
        va_start(ap, fmt);
    }
    size_t n = apx_fmt_walk(sbuf, sizeof(sbuf), fmt, ap);
    va_end(ap);
    apx_PyErr_Format_s(exc, sbuf);
    return NULL;
}

/* PyArg_ParseTuple (minimal S0 formats)                               */
/* ------------------------------------------------------------------ */

/* R45 THE FACE — CPython getargs.c fmt semantics: the fmt string is
   SPECIFIERS + optional markers + a ':'/';' FUNCTION-NAME SUFFIX. The old
   shim counted strlen(fmt) as the arity, so numpy's
   PyArg_ParseTuple(args, "O:set_typeDict", &d) — ONE specifier, name
   suffix inflating the string to 14 chars — manufactured
   `TypeError: function takes exactly 14 arguments (1 given)` at the
   first numerictypes-tail module_fn call (the R45 named stop).
   Ground truth (BUILT cc extension on live 3.14.7, the f6b48d67
   discipline): PyArg_ParseTuple("O:probe_parse") accepts 0/2/3 args; the
   name suffix never participates in the arity check. apx_spec_count
   walks the fmt with CPython's scan semantics: '|' marks the required/
   optional boundary (positions after it still count as specifiers),
   ':' ';' '$' terminate the fmt (name markers / keyword-only marker),
   O!/O& consume their trailing char, and group punctuation is skipped. */
static Py_ssize_t apx_spec_count(const char *fmt) {
    Py_ssize_t n = 0;
    const char *p = fmt;
    if (!p) return 0;
    while (*p) {
        if (*p == ':' || *p == ';' || *p == '$') {
            return n; /* the fn-name suffix starts here (or kwonly marker) */
        }
        switch (*p) {
        case '|':
        case '(':
        case ')':
        case '!':
        case '&':
        case ',':
        case ' ':
            /* markers and specifier punctuation: not positions */
            break;
        case 'O':
            ++n;
            if (p[1] == '!' || p[1] == '&') ++p; /* O! / O& two-char units */
            break;
        case 'w': case 's': case 'S': case 'U': case 't': case 'z':
        case 'y': case 'Y': case 'i': case 'b': case 'c': case 'C':
        case 'h': case 'l': case 'n': case 'L': case 'k': case 'K':
        case 'I': case 'H': case 'f': case 'd': case 'D': case 'e':
        case 'E':
            ++n;
            break;
        default:
            /* Unknown char: count it (defensive; the S0 surface never
               emits exotic formats). */
            ++n;
            break;
        }
        ++p;
    }
    return n;
}

int PyArg_ParseTuple(PyObject *args, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);

    Py_ssize_t n = PyTuple_Size(args);
    if (n < 0) {
        va_end(ap);
        return 0;
    }

    Py_ssize_t want = apx_spec_count(fmt);
    if (n != want) {
        /* CPython-matching arity error text (PyArg_ParseTuple). The fn
           name isn't plumbed to the shim on S0; CPython uses "function"
           for PyCFunctions without module context too. */
        char msg[128];
        snprintf(msg, sizeof(msg),
                 "function takes exactly %lld argument%s (%lld given)",
                 (long long)want, want == 1 ? "" : "s", (long long)n);
        PyErr_SetString(PyExc_TypeError, msg);
        va_end(ap);
        return 0;
    }

    for (Py_ssize_t i = 0; i < want; i++) {
        char c = fmt[i];
        PyObject *item = PyTuple_GetItem(args, i);
        if (!item) {
            va_end(ap);
            return 0;
        }
        switch (c) {
        case 'i': {
            /* CPython ABI: "i" writes an INT (4 bytes) with long-range
               overflow checking (argstyulong -> int narrowing; cpython/
               Python/getargs.c f_i). Pre-10.03 the shim wrote a full long
               here — a silent ABI divergence that corrupts the caller's
               stack when the C side declares `int` (the CPython-faithful
               spelling). The 1004 merge dropped the store entirely
               (va_arg was consumed but *out never written) — that was
               the spike add_two -> 0 regression. */
            int *out = va_arg(ap, int *);
            long v = PyLong_AsLong(item);
            if (v == -1 && PyErr_Occurred()) {
                va_end(ap);
                return 0;
            }
            if (v < INT_MIN || v > INT_MAX) {
                PyErr_SetString(PyExc_OverflowError,
                                "Python int too large to convert to C int");
                va_end(ap);
                return 0;
            }
            *out = (int)v;
            break;
        }
        case 'l': {
            /* CPython ABI: "l" writes a C long, no range check on LP64
               (CPython raises OverflowError only beyond the long range,
               which PyLong_AsLong itself signals). */
            long *out = va_arg(ap, long *);
            long v = PyLong_AsLong(item);
            if (v == -1 && PyErr_Occurred()) {
                va_end(ap);
                return 0;
            }
            *out = v;
            break;
        }
        case 'd': {
            double *out = va_arg(ap, double *);
            double v = PyFloat_AsDouble(item);
            if (v != v /* NaN sentinel */ && PyErr_Occurred()) {
                va_end(ap);
                return 0;
            }
            *out = v;
            break;
        }
        case 's': {
            const char **out = va_arg(ap, const char **);
            Py_ssize_t size = 0;
            const char *s = PyUnicode_AsUTF8AndSize(item, &size);
            if (!s) {
                va_end(ap);
                return 0;
            }
            *out = s;
            break;
        }
        case 'n': {
            /* CPython ABI: "n" writes a Py_ssize_t. */
            Py_ssize_t *out = va_arg(ap, Py_ssize_t *);
            long long v = PyLong_AsLongLong(item);
            if (v == -1 && PyErr_Occurred()) {
                va_end(ap);
                return 0;
            }
            *out = (Py_ssize_t)v;
            break;
        }
        case 'O': {
            PyObject **out = va_arg(ap, PyObject **);
            *out = item;
            break;
        }
        default:
            PyErr_SetString(PyExc_SystemError, "PyArg_ParseTuple: unsupported format char");
            va_end(ap);
            return 0;
        }
    }
    va_end(ap);
    return 1;
}

/* ------------------------------------------------------------------ */
/* Module function-table walk                                          */
/* ------------------------------------------------------------------ */

int apx_PyModule_AddFunctions(PyObject *m, PyMethodDef *table) {
    for (PyMethodDef *md = table; md && md->ml_name; md++) {
        /* The Rust dispatcher reads the REGISTRY by (module, name); the ns
           marker entries were installed by module_create's add route — call
           it once per entry through the exported add-object surface. */
        extern int apx_method_register(PyObject *m, const char *name, int flags,
                                       apx_PyObject *(*meth)(PyObject *, PyObject *));
        if (apx_method_register(m, md->ml_name, md->ml_flags, md->ml_meth) != 0) {
            return -1;
        }
    }
    return 0;
}

/* ------------------------------------------------------------------ */
/* PyType_FromSpec: walk the C slot table into the normalized call     */
/* ------------------------------------------------------------------ */

long apx_PyType_FromSpec(PyType_Spec *spec, PyType_Slot *slots) {
    if (!spec || !spec->name) {
        PyErr_SetString(PyExc_SystemError, "PyType_FromSpec: NULL spec");
        return -1;
    }
    /* Normalize: pull tp_new/tp_init/tp_dealloc/methods/getsets/doc/getattr
       out (GH #93: the full slot walk — doc -> __doc__, getattr -> the
       block's tp_getattro word). */
    void *tp_new = 0, *tp_init = 0, *tp_dealloc = 0, *tp_getattr = 0;
    /* --- leaf slice-A --- the bf_getbuffer/bf_releasebuffer pair (gh #439
       residual): carried to the registry AND seeded into the minted type
       block's tp_as_buffer suite (exports.rs apx_type_register). */
    void *bf_getbuffer = 0, *bf_releasebuffer = 0;
    const char *tp_doc = 0;
    PyMethodDef *methods = 0;
    PyGetSetDef *getsets = 0;
    for (PyType_Slot *s = slots; s && s->pfunc; s++) {
        switch (s->slot) {
        case Py_tp_new: tp_new = s->pfunc; break;
        case Py_tp_init: tp_init = s->pfunc; break;
        case Py_tp_dealloc: tp_dealloc = s->pfunc; break;
        case Py_tp_methods: methods = (PyMethodDef *)s->pfunc; break;
        case Py_tp_getset: getsets = (PyGetSetDef *)s->pfunc; break;
        case Py_tp_doc: tp_doc = (const char *)s->pfunc; break;
        case Py_tp_getattr: tp_getattr = s->pfunc; break;
        case Py_bf_getbuffer: bf_getbuffer = s->pfunc; break;
        case Py_bf_releasebuffer: bf_releasebuffer = s->pfunc; break;
        default: break; /* unhandled slots fail loud below */
        }
    }
    extern long apx_type_register(const char *name, void *tp_new, void *tp_init,
                                  void *tp_dealloc, PyMethodDef *methods,
                                  PyGetSetDef *getsets, long basicsize,
                                  const char *tp_doc, void *tp_getattr,
                                  void *bf_getbuffer, void *bf_releasebuffer);
    return apx_type_register(spec->name, tp_new, tp_init, tp_dealloc, methods,
                             getsets, (long)spec->basicsize, tp_doc,
                             tp_getattr, bf_getbuffer, bf_releasebuffer);
}

/* ------------------------------------------------------------------ */
/* Leaf 1005a: PyTuple_Pack varargs route (n PyObject* -> new tuple).  */
/* ------------------------------------------------------------------ */

/* The ONE worker: walks an ALREADY-STARTED va_list. CE-03: the variadic
   faces used to re-enter apx_PyTuple_PackV(n) forwarding only `n`, so the
   walk read varargs that were never passed. Each face now starts its OWN
   va_list and hands it here; only the starting face va_end()s it. */
static PyObject *apx_PyTuple_PackV_va(Py_ssize_t n, va_list ap) {
    PyObject *items[64];
    if (n < 0 || n > 64) {
        PyErr_SetString(PyExc_SystemError,
                        "Objects/tupleobject.c:207: bad argument to internal function");
        return 0;
    }
    for (Py_ssize_t i = 0; i < n; i++) {
        items[i] = va_arg(ap, PyObject *);
    }
    extern PyObject *apx_PyTuple_Pack(Py_ssize_t n, PyObject *const *args);
    return apx_PyTuple_Pack(n, items);
}

PyObject *apx_PyTuple_PackV(Py_ssize_t n, ...) {
    va_list ap;
    va_start(ap, n);
    PyObject *r = apx_PyTuple_PackV_va(n, ap);
    va_end(ap);
    return r;
}

/* ------------------------------------------------------------------ */
/* T5 R3 alias band: PyTuple_Pack's UNPREFIXED varargs face forwards    */
/* here from exports_alias.rs (Rust cannot walk a va_list). Same walk   */
/* + owner as apx_PyTuple_PackV.                                        */
/* ------------------------------------------------------------------ */

PyObject *apx_tuple_pack_trampoline(Py_ssize_t n, ...) {
    va_list ap;
    va_start(ap, n);
    PyObject *r = apx_PyTuple_PackV_va(n, ap);
    va_end(ap);
    return r;
}

/* ------------------------------------------------------------------ */
/* T5 R3 alias band: PyTuple_Pack's UNPREFIXED CPython varargs symbol. */
/* Rust cannot declare C-variadic fns on stable (c_variadic is         */
/* nightly-only), so the exported face lives here: same va_list walk   */
/* as apx_PyTuple_PackV, same owner (apx_PyTuple_Pack).                */
/* ------------------------------------------------------------------ */

/* T5 R3: the header spells PyTuple_Pack as a macro routing to the V face;
   the exported alias below IS the real symbol, so retire the macro first. */
#undef PyTuple_Pack

PyObject *PyTuple_Pack(Py_ssize_t n, ...) {
    va_list ap;
    va_start(ap, n);
    PyObject *r = apx_PyTuple_PackV_va(n, ap);
    va_end(ap);
    return r;
}

/* ------------------------------------------------------------------ */
/* Issue #42: the fault-free C-string probe for the PyModuleDef dialect */
/* discriminator. module_create must decide between OUR header layout   */
/* (m_name at +0) and the CPython full layout (m_name at +40); probing  */
/* a bogus candidate pointer with a plain load SEGVs the process (the   */
/* fault address IS the immortal ob_refcnt word reused as a pointer).   */
/* vm_read_overwrite answers KERN_INVALID_ADDRESS instead of faulting.  */
/* Returns 1 when addr holds a printable NUL-terminated C string within */
/* 256 bytes, 0 otherwise (unreadable page or non-printable bytes).     */
/*                                                                      */
/* gh #89: mach is Apple-only. The whole probe band below is wrapped in */
/* #if defined(__APPLE__); other platforms get conservative stubs that  */
/* always return 0. The callers' contract (0 = unreadable) makes that   */
/* correct: the module_create / foreign-object dialect discriminators   */
/* take their safe fallback path, so behavior stays correct on Linux —  */
/* only module_create pays a small constant fallback cost per call.     */
/* The Apple face is BYTE-IDENTICAL to the pre-#89 code.                */
/* ------------------------------------------------------------------ */
#if defined(__APPLE__)
#include <mach/mach.h>

/* Issue #42 follow-on: is `obj` a CPython-layout STATIC type object
 * (a foreign image laid out with the real CPython ABI) rather than one of
 * OUR minted CeObject handles? Reads two words through vm_read_overwrite
 * (fault-free): a minted handle's ob_type (CeKind) is a tiny byte at +8
 * with zero padding; a static PyTypeObject's ob_type points at PyType_Type
 * (a real address) and ob_refcnt is 1 or the immortal sentinel. Returns
 * 1 = foreign CPython-layout object, 0 = our handle / unreadable.       */
int apx_foreign_cpython_object(const void *obj) {
    if ((uintptr_t)obj < 4096) {
        return 0;
    }
    unsigned char buf[32];
    vm_size_t got = 0;
    kern_return_t kr = vm_read_overwrite(
        mach_task_self(), (vm_address_t)(uintptr_t)obj,
        (vm_size_t)sizeof(buf), (vm_address_t)(uintptr_t)buf, &got);
    if (kr != KERN_SUCCESS || got < 32) {
        return 0;
    }
    unsigned long refcnt, ob_type;
    __builtin_memcpy(&refcnt, buf, 8);
    __builtin_memcpy(&ob_type, buf + 8, 8);
    /* OUR handle: ob_type is a CeKind discriminant byte (0..17) with the
     * rest of the word uninitialized-but-typically-zero; refcnt 1.
     * FOREIGN static object: ob_type a real pointer (> 4096, and NOT a
     * small discriminant), refcnt 1 or immortal (0xffffffff / 2^63-ish).
     * A CeKind byte is at most 0x11, so ob_type <= 0x11 means ours. */
    if (ob_type <= 0x11) {
        return 0;
    }
    if (ob_type < 4096) {
        return 0;
    }
    /* gh #330: a MINTED CeObject (T5-RELSGV onward) carries a layout-cell
     * address in ob_type — a large pointer-shaped word that passed every
     * gate below and misclassified the mint as FOREIGN. PyModule_AddType
     * then ran foreign_type_ready_and_add over a 152-byte allocation,
     * reading/writing at +0xe8/+0x100/+0x108/+0x150 (heap corruption; the
     * parallel-run SIGSEGV). The cell table is exact: a foreign image's
     * ob_type points into ITS OWN image, never at our exported cells.
     * Fault-free: pure table lookup on the already-read word. */
    extern int apx_cell_word_is_ours(unsigned long);
    if (apx_cell_word_is_ours(ob_type) == 1) {
        return 0;
    }
    if (refcnt == 1 || refcnt == 0xffffffffUL || (refcnt >> 56) != 0) {
        return 1;
    }
    return 0;
}

/* T5-mint (issue #42 THPDtype_init wall): the TYPE-shaped foreign probe.
 * torch's static PyTypeObjects (THPDtypeType et al) are UNREADY at image
 * time: ob_type is NULL/0 and ob_refcnt is a packed header blob — the
 * object-shaped probe above classifies them as OUR handles (ob_type <=
 * 0x11). But their tp_name (+0x18) IS set statically (CPython's static-
 * type dialect: tp_name is the one field the image always carries). So:
 * foreign TYPE iff (the object probe fires) OR (tp_name resolves to a
 * plausible printable C string through the fault-free cstr probe). */
/* t5-scalar R31: fault-free 4-word read for the far-page word dump inside
 * the fault handler (ce_bridge.rs). The dump must not fault the handler —
 * one vm_read_overwrite covers the whole 32-byte window; *ok stays 0 on
 * any unreadable target. Async-signal-safe (a syscall wrapper, no locks,
 * no allocation). Byte value semantics: *ok = 1 iff ALL 4 words were read;
 * words beyond a short read are left zero and *got reports the bytes read.
 */
void apx_read_words(unsigned long addr, unsigned long *out, unsigned long *got, int *ok);

void apx_read_words(unsigned long addr, unsigned long *out, unsigned long *got, int *ok) {
    *ok = 0;
    if (got) {
        *got = 0;
    }
    if (addr < 4096 || !out) {
        return;
    }
    unsigned char buf[32];
    vm_size_t nbytes = 0;
    kern_return_t kr = vm_read_overwrite(
        mach_task_self(), (vm_address_t)addr, (vm_size_t)sizeof(buf),
        (vm_address_t)(uintptr_t)buf, &nbytes);
    if (kr != KERN_SUCCESS || nbytes == 0) {
        return;
    }
    __builtin_memcpy(out, buf, nbytes < 32 ? (size_t)nbytes : 32);
    if (got) {
        *got = (unsigned long)nbytes;
    }
    *ok = (nbytes >= 32);
}

int apx_cstr_plausible(const void *addr);
int apx_foreign_cpython_type(const void *obj) {
    if ((uintptr_t)obj < 4096) {
        return 0;
    }
    if (apx_foreign_cpython_object(obj) == 1) {
        return 1;
    }
    unsigned char buf[296];
    vm_size_t got = 0;
    kern_return_t kr = vm_read_overwrite(
        mach_task_self(), (vm_address_t)(uintptr_t)obj,
        (vm_size_t)sizeof(buf), (vm_address_t)(uintptr_t)buf, &got);
    if (kr != KERN_SUCCESS || got < sizeof(buf)) {
        return 0;
    }
    unsigned long tp_name;
    __builtin_memcpy(&tp_name, buf + 0x18, 8);
    if (tp_name < 4096) {
        return 0;
    }
    if (apx_cstr_plausible((const void *)(uintptr_t)tp_name) == 1) {
        return 1;
    }
    return 0;
}

/* t5-scalar R18: fault-free single-byte read for the foreign_type_name
 * tp_name byte walk (exports_pyfunc.rs). The walk used a raw deref after
 * only a >=0x1000 range gate; the fix-t5-r17 A/B matrix caught a
 * plausible-but-UNMAPPED tp_name word (0x73fa06e90) faulting 3/3 during
 * PyErr_Format %S in PyArray_InitializeCasts. vm_read_overwrite answers
 * KERN_INVALID_ADDRESS instead of faulting: *ok = 1 on a readable byte,
 * 0 otherwise, and the byte rides back through the pointer out-param
 * (a struct return would cross a Rust-extern ABI shape; the pointer
 * form is plain and unambiguous). Byte value unspecified when *ok = 0. */
void apx_read_byte(unsigned long addr, int *ok, unsigned char *out);

/* gh #600 R105 — the fault-free single-WORD readability probe for the
 * PyErr_Format census arms (the [r105cast] arm above). vm_read_overwrite
 * answers KERN_INVALID_ADDRESS instead of faulting; 1 = the 8-byte word
 * at addr is mapped-readable, 0 otherwise. */
int apx_word_readable(unsigned long long addr);

#if defined(__APPLE__)
int apx_word_readable(unsigned long long addr) {
    if (addr < 4096) {
        return 0;
    }
    unsigned char buf[8];
    vm_size_t got = 0;
    kern_return_t kr = vm_read_overwrite(
        mach_task_self(), (vm_address_t)(uintptr_t)addr, (vm_size_t)8,
        (vm_address_t)(uintptr_t)buf, &got);
    return (kr == KERN_SUCCESS && got >= 8) ? 1 : 0;
}
#endif /* __APPLE__ — the linux face lives in the gh #89 !__APPLE__ band
        * below, next to apx_read_byte's; the PyErr_Format census arms
        * compile on both platforms (the arm is env-gated, platform-
        * neutral diagnostics), so the probe must resolve there too —
        * c084843f5 added only the Apple face and linux CI link-redded
        * (rust-lld undefined symbol). */

void apx_read_byte(unsigned long addr, int *ok, unsigned char *out) {
    *ok = 0;
    if (addr < 4096) {
        return;
    }
    unsigned char buf[1];
    vm_size_t got = 0;
    kern_return_t kr = vm_read_overwrite(
        mach_task_self(), (vm_address_t)addr, (vm_size_t)1,
        (vm_address_t)(uintptr_t)buf, &got);
    if (kr != KERN_SUCCESS || got < 1) {
        return;
    }
    if (out) {
        *out = buf[0];
    }
    *ok = 1;
}

int apx_cstr_plausible(const void *addr) {
    if ((uintptr_t)addr < 4096) {
        return 0;
    }
    unsigned char buf[256];
    vm_size_t got = 0;
    kern_return_t kr = vm_read_overwrite(
        mach_task_self(), (vm_address_t)(uintptr_t)addr,
        (vm_size_t)sizeof(buf), (vm_address_t)(uintptr_t)buf, &got);
    if (kr != KERN_SUCCESS || got == 0) {
        return 0;
    }
    unsigned char first = buf[0];
    if (first < 0x20 || first > 0x7E) {
        return 0;
    }
    for (vm_size_t i = 0; i < got && i < 255; i++) {
        unsigned char b = buf[i];
        if (b == 0) {
            return 1;
        }
        if (b < 0x20 || b > 0x7E) {
            return 0;
        }
    }
    return 0;
}

#else /* !__APPLE__ (gh #89) */

/* ------------------------------------------------------------------ */
/* gh #394: Linux faces for the fault-free foreign-object probe band.  */
/* The gh #89 stubs below always answered 0 ("unreadable"), which made */
/* apx_foreign_cpython_type classify EVERY candidate — including torch */
/* THPDtypeType-shape foreign static type images — as NOT foreign on   */
/* Linux. PyModule_AddType then skipped foreign_type_ready_and_add     */
/* entirely: tp_dict (+0x108) stayed 0 and                            */
/* addtype_foreign_static_populates_tp_dict failed deterministically   */
/* on the ubuntu x86_64 runner (left: 0, right: 0; zero macOS repro).  */
/* The Linux equivalent of vm_read_overwrite is process_vm_readv(2) —  */
/* same process (vm self-read), EFAULT/ESRCH on unmapped ranges        */
/* instead of a fault. build.rs defines _GNU_SOURCE so glibc's         */
/* <sys/uio.h> declares it (clang >= 16 hard-errors on the implicit    */
/* declaration under -std=c11 otherwise; the define is a no-op on      */
/* Apple per the existing build.rs lineage audit).                     */
/* ------------------------------------------------------------------ */
#include <sys/uio.h>
#include <sys/types.h>
#include <unistd.h>
/* gh #182 follow-up: the /proc/self/mem read-only-page fallback in
 * apx_linux_range_readable (open/pread/close). */
#include <fcntl.h>

/* apx_cstr_plausible is defined later in this band (same layout as the
   Apple band's forward declaration before apx_foreign_cpython_type). */
int apx_cstr_plausible(const void *addr);

/* 1 = the whole [addr, addr+len) range is readable (fault-free),
 * 0 = any part is unmapped/unreadable. Same contract shape as the
 * Apple band's vm_read_overwrite usage.
 *
 * gh #182 follow-up (the alloc-family red's true root): process_vm_readv
 * ALONE does NOT satisfy this contract on modern kernels. The remote-iove
 * self-read pins the remote pages with pin_user_pages_remote, and kernels
 * refuse FOLL_FORCE without FOLL_WRITE for pinned GUP — a private
 * READ-ONLY mapping (the program's rodata, where Rust byte-string
 * literals like a foreign type's tp_name live) answers EFAULT even though
 * the bytes are perfectly readable (verified live on linux/x86_64 6.x:
 * rodata EFAULT 1..512B, stack/bss full success). macOS never sees this:
 * vm_read_overwrite reads rodata like any mapped page. The divergence
 * made apx_cstr_plausible answer 0 for rodata tp_names on Linux, so
 * apx_foreign_cpython_type classified zero-family UNREADY static type
 * images (ob_type == 0 -> the object probe already missed) as NOT
 * foreign, PyModule_AddType fell to the in-process name route (which
 * still returns 0!), and foreign_type_ready_and_add — the only writer
 * of the tp_alloc@0x130 slot family — never ran:
 * foreign_static_type_ready_seeds_alloc_family panicked tp_alloc == 0
 * 3/3 on the ubuntu x86_64 runner while the sibling tp_dict pin passed
 * (its image's ob_type is a large pointer -> the object probe fires on
 * the writable stack image; it never walks rodata).
 *
 * Fallback: pread(2) on /proc/self/mem. The kernel services that read
 * through access_remote_vm in the ptrace posture, which reads private
 * read-only pages fault-free (unmapped ranges answer EIO/ENODEV, never
 * fault). Open/close per call: the fallback fires only when the
 * process_vm_readv fast path EFAULTed (rodata-shaped reads on the
 * AddType/attr walks — tens of calls per classification), so the two
 * extra syscalls are noise, and a per-call fd keeps the helper free of
 * first-call static-init races under the parallel test binaries. */
static int apx_linux_range_readable(const void *addr, size_t len) {
    if ((uintptr_t)addr < 4096) {
        return 0;
    }
    /* Fast path: remote-I/O form with riov = NULL-local — EFAULT on any
     * unmapped byte of the range, full length on writable/shared memory.
     * Covers the whole span with one remote iovec. */
    struct iovec liov;
    struct iovec riov;
    liov.iov_base = (void *)(uintptr_t)addr;
    liov.iov_len = len;
    riov.iov_base = (void *)(uintptr_t)addr;
    riov.iov_len = len;
    ssize_t n = process_vm_readv(getpid(), &liov, 1, &riov, 1, 0);
    if (n == (ssize_t)len) {
        return 1;
    }
    /* Read-only-page fallback (see block comment): /proc/self/mem pread
     * at the address-as-offset. Verdict byte-identical to the Apple
     * face: full readable span -> 1, anything the kernel refuses -> 0. */
    int fd = open("/proc/self/mem", O_RDONLY);
    if (fd < 0) {
        return 0;
    }
    unsigned char sink[512];
    if (len > sizeof(sink)) {
        /* Bounded callers pass <= 296; refuse absurd spans rather than
         * grow an unbounded stack buffer. */
        close(fd);
        return 0;
    }
    ssize_t got = pread(fd, sink, len, (off_t)(uintptr_t)addr);
    close(fd);
    /* gh #435 note (2026-12-18 hang triage): the true root cause of the flaky
     * CE-faces battery hang is NOT here — it is the aliased payload borrow on
     * the capsule BLOCK base in ap-ce/src/exports_capsule.rs capsule_state
     * ((&*h).payload over a CPython-layout head, not a CeObject; gdb-proven
     * wedged in std RwLock read_contended). This pread site is contract-clean
     * (full-span->1, anything else->0) and is left unchanged apart from this
     * note so the next triager does not re-derive the same dead end. */
    return got == (ssize_t)len ? 1 : 0;
}

/* gh #600 R105/R106/R112 census-band support (the APX_CE_R101_FMTDIAG
 * R105 CENSUS + R106/R112 trace arms call apx_word_readable
 * unconditionally at the PyErr_Format seam): the Linux equivalent of the
 * Apple band's vm_read-backed apx_word_readable — one word (8 bytes)
 * through apx_linux_range_readable's fault-free probe. Same contract:
 * 1 = the 8 bytes at addr are readable, 0 = any part is not. */
int apx_word_readable(unsigned long long addr) {
    return apx_linux_range_readable((const void *)(uintptr_t)addr, 8);
}

/* gh #89 contract (byte-identical verdicts to the Apple face): reads
 * two words through the fault-free probe — a minted handle's ob_type
 * is a tiny CeKind byte; a foreign static PyTypeObject's ob_type points
 * at PyType_Type (a real address). */
int apx_foreign_cpython_object(const void *obj) {
    if ((uintptr_t)obj < 4096) {
        return 0;
    }
    unsigned char buf[32];
    if (apx_linux_range_readable(obj, sizeof(buf)) != 1) {
        return 0;
    }
    __builtin_memcpy(buf, obj, sizeof(buf));
    unsigned long refcnt, ob_type;
    __builtin_memcpy(&refcnt, buf, 8);
    __builtin_memcpy(&ob_type, buf + 8, 8);
    if (ob_type <= 0x11) {
        return 0;
    }
    if (ob_type < 4096) {
        return 0;
    }
    extern int apx_cell_word_is_ours(unsigned long);
    if (apx_cell_word_is_ours(ob_type) == 1) {
        return 0;
    }
    if (refcnt == 1 || refcnt == 0xffffffffUL || (refcnt >> 56) != 0) {
        return 1;
    }
    return 0;
}

/* The TYPE-shaped foreign probe: foreign TYPE iff (the object probe
 * fires) OR (tp_name (+0x18) resolves to a plausible printable C
 * string through the fault-free cstr probe). */
int apx_foreign_cpython_type(const void *obj) {
    if ((uintptr_t)obj < 4096) {
        return 0;
    }
    if (apx_foreign_cpython_object(obj) == 1) {
        return 1;
    }
    unsigned char buf[296];
    if (apx_linux_range_readable(obj, sizeof(buf)) != 1) {
        return 0;
    }
    unsigned long tp_name;
    __builtin_memcpy(&tp_name, (const unsigned char *)obj + 0x18, 8);
    if (tp_name < 4096) {
        return 0;
    }
    if (apx_cstr_plausible((const void *)(uintptr_t)tp_name) == 1) {
        return 1;
    }
    return 0;
}

int apx_cstr_plausible(const void *addr) {
    if ((uintptr_t)addr < 4096) {
        return 0;
    }
    unsigned char buf[256];
    if (apx_linux_range_readable(addr, sizeof(buf)) != 1) {
        return 0;
    }
    __builtin_memcpy(buf, addr, sizeof(buf));
    unsigned char first = buf[0];
    if (first < 0x20 || first > 0x7E) {
        return 0;
    }
    for (size_t i = 0; i < sizeof(buf) && i < 255; i++) {
        unsigned char b = buf[i];
        if (b == 0) {
            return 1;
        }
        if (b < 0x20 || b > 0x7E) {
            return 0;
        }
    }
    return 0;
}

void apx_read_byte(unsigned long addr, int *ok, unsigned char *out) {
    *ok = 0;
    if (addr < 4096) {
        return;
    }
    unsigned char b = 0;
    if (apx_linux_range_readable((const void *)(uintptr_t)addr, 1) != 1) {
        return;
    }
    b = *(const unsigned char *)(uintptr_t)addr;
    if (out) {
        *out = b;
    }
    *ok = 1;
}

/* gh #600 R105 linux face (gh #394 class): the word probe the PyErr_Format
 * census arms call, byte-identical verdict contract to the Apple face
 * above. apx_linux_range_readable already carries the process_vm_readv
 * fast path + the /proc/self/mem pread fallback for read-only/rodata
 * pages; 1 = the full 8-byte word is mapped-readable, 0 otherwise. */
int apx_word_readable(unsigned long long addr) {
    if (addr < 4096) {
        return 0;
    }
    return apx_linux_range_readable((const void *)(uintptr_t)addr, 8);
}

/* ------------------------------------------------------------------ */
/* gh #600 T5 R77 — THE DESTINATION-WRITABILITY PROBE                  */
/* (probe-before-STORE, the store half of the R52 probe rule —          */
/* platform-neutral, AFTER the __APPLE__ probe band above).             */
/*                                                                      */
/* READ probes (vm_read_overwrite / process_vm_readv /                  */
/* range_readable) cannot classify a __DATA_CONST page: the page        */
/* READS fine and the write that follows faults (EXC_BAD_ACCESS on      */
/* the store — the R76 in-image early-stop class: the R76 faces store   */
/* into metas/descrs that can sit in numpy's read-only __DATA_CONST     */
/* band, where the plain store is the faulting instruction). The        */
/* verdict a store needs is WRITABILITY of the destination page,        */
/* answered fault-free:                                                 */
/*                                                                      */
/* Apple: mach_vm_region walks the vm map to the region containing      */
/* `addr` and reports its CURRENT protection; VM_PROT_WRITE set = the   */
/* destination accepts stores. mach_vm_region is a syscall-class map    */
/* query on the self task port — it never faults for any addr value     */
/* (KERN_INVALID_ADDRESS on a miss = the decline contract).             */
/*                                                                      */
/* Linux: parse /proc/self/maps for the region containing `addr` and    */
/* check the +w permission flag. /proc/self/maps is the kernel's own    */
/* map walk — fault-free for any addr value (a miss answers "not        */
/* writable", the safe contract; an unmapped/garbage addr never         */
/* appears in the file and takes the decline, which only ever means     */
/* one skipped store, never a behavior change on writable pages).       */
/*                                                                      */
/* Contract: 1 = the range is mapped AND writable (the store is safe);  */
/* 0 = unmapped, read-only, region-straddling, or any query failure     */
/* (the caller SKIPS the store — never clobbers, never faults).         */
/* No locks beyond libc's own stdio (Linux arm), no allocation.         */
/* ------------------------------------------------------------------ */
#endif /* __APPLE__ — the gh #89 probe band above */

int apx_dest_writable(unsigned long addr, unsigned long len);

#if defined(__APPLE__)
#include <mach/mach_vm.h>

int apx_dest_writable(unsigned long addr, unsigned long len) {
    if (addr < 4096 || len == 0) {
        return 0;
    }
    mach_vm_address_t address = (mach_vm_address_t)addr;
    vm_size_t size = 0;
    struct vm_region_basic_info_64 info;
    mach_msg_type_number_t count = VM_REGION_BASIC_INFO_COUNT_64;
    mach_port_t object_name = MACH_PORT_NULL;
    kern_return_t kr = mach_vm_region(
        mach_task_self(), &address, &size, VM_REGION_BASIC_INFO_64,
        (vm_region_info_t)&info, &count, &object_name);
    if (kr != KERN_SUCCESS) {
        return 0;
    }
    if (object_name != MACH_PORT_NULL) {
        mach_port_deallocate(mach_task_self(), object_name);
    }
    /* `address` is now the region BASE; the region is
     * [address, address+size). The queried addr must fall inside it and
     * the range must not run past the region end (a store straddling a
     * region boundary could write half into a read-only neighbor —
     * decline). */
    unsigned long region_base = (unsigned long)address;
    unsigned long region_end = region_base + (unsigned long)size;
    if (addr < region_base || addr + len > region_end) {
        return 0;
    }
    return (info.protection & VM_PROT_WRITE) == VM_PROT_WRITE ? 1 : 0;
}

#else /* !__APPLE__ */

#include <stdio.h>
#include <string.h>

int apx_dest_writable(unsigned long addr, unsigned long len) {
    if (addr < 4096 || len == 0) {
        return 0;
    }
    FILE *f = fopen("/proc/self/maps", "r");
    if (!f) {
        return 0;
    }
    int answer = 0;
    char line[512];
    while (fgets(line, sizeof(line), f) != NULL) {
        unsigned long lo = 0;
        unsigned long hi = 0;
        char perms[8] = {0};
        /* The canonical maps line: lo-hi perms offset dev inode path. */
        if (sscanf(line, "%lx-%lx %7s", &lo, &hi, perms) != 3) {
            continue;
        }
        if (addr >= lo && addr + len <= hi) {
            answer = (strchr(perms, 'w') != NULL) ? 1 : 0;
            break;
        }
        if (lo > addr) {
            break; /* lines are ascending; the addr fell in a gap */
        }
    }
    fclose(f);
    return answer;
}

#endif /* __APPLE__ */



/* ------------------------------------------------------------------ */
/* Module-init registration (the PyInit_<mod> seam)                    */
/* ------------------------------------------------------------------ */

typedef struct {
    char name[128];
    PyObject *(*init)(void);
} ApxInitEntry;

static ApxInitEntry apx_inits[64];
static int apx_ninits = 0;

void apx_register_module_init(const char *name, PyObject *(*init)(void)) {
    if (apx_ninits < 64 && name && strlen(name) < 128) {
        ApxInitEntry *e = &apx_inits[apx_ninits++];
        strncpy(e->name, name, 127);
        e->name[127] = 0;
        e->init = init;
    }
}

/* The runtime calls this per module name at import time. */
PyObject *apx_run_module_init(const char *name) {
    for (int i = 0; i < apx_ninits; i++) {
        if (strcmp(apx_inits[i].name, name) == 0) {
            return apx_inits[i].init();
        }
    }
    return 0;
}

int apx_c_init_count(void) {
    return apx_ninits;
}

/* ------------------------------------------------------------------ */
/* T5 R4 W4: the call-family variadic faces + the format-string        */
/* parser band. Stable Rust cannot declare C-variadics, so the         */
/* exported symbols live here; the fixed-arity backends are the W2/W4  */
/* Rust exports (one owner per C symbol preserved).                    */
/* ------------------------------------------------------------------ */

/* Rust backends (exports_t5r4.rs / exports.rs / containers). */
extern PyObject *apx_PyTuple_Pack(Py_ssize_t n, PyObject *const *args);
extern int apx_method_register(PyObject *m, const char *name, int flags,
                               apx_PyObject *(*meth)(PyObject *, PyObject *));

/* ------------------------------------------------------------------ */
/* PyObject_CallFunction(callable, fmt, ...): parse the fmt args into  */
/* a tuple, then the PyObject_Call owner. Formats: O (object), i/l/n   */
/* (ints), d (double), s (str), S (str). Empty fmt = no-arg call.      */
/* ------------------------------------------------------------------ */
PyObject *PyArg_ParseTupleAndKeywords(PyObject *args, PyObject *kw,
                                      const char *fmt, char **keywords,
                                      ...);

static PyObject *apx_parse_one(char code, PyObject *item, va_list ap) {
    switch (code) {
    case 'O': {
        PyObject **out = va_arg(ap, PyObject **);
        *out = item;
        Py_RETURN_NONE;
    }
    case 'i':
    case 'l': {
        long *out = va_arg(ap, long *);
        long v = PyLong_AsLong(item);
        if (v == -1 && PyErr_Occurred()) return NULL;
        *out = v;
        Py_RETURN_NONE;
    }
    case 'n': {
        Py_ssize_t *out = va_arg(ap, Py_ssize_t *);
        long long v = PyLong_AsLongLong(item);
        if (v == -1 && PyErr_Occurred()) return NULL;
        *out = (Py_ssize_t)v;
        Py_RETURN_NONE;
    }
    case 'd': {
        double *out = va_arg(ap, double *);
        double v = PyFloat_AsDouble(item);
        if (v != v && PyErr_Occurred()) return NULL;
        *out = v;
        Py_RETURN_NONE;
    }
    case 's':
    case 'S':
    case 'U': {
        char **out = va_arg(ap, char **);
        Py_ssize_t size = 0;
        const char *s = PyUnicode_AsUTF8AndSize(item, &size);
        if (!s) return NULL;
        *out = (char *)s;
        Py_RETURN_NONE;
    }
    default:
        PyErr_Format(PyExc_SystemError,
                     "apx_ParseTuple: unsupported format char '%c'", code);
        return NULL;
    }
}

/* The shared fmt walk (PyArg_ParseTuple family). Returns 1 ok / 0 err. */
static int apx_parse_fmt(PyObject *args, const char *fmt, va_list ap) {
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 0) return 0;
    /* R45: specifier-count semantics (see apx_spec_count above) — the
       ':'-suffixed fn name never counts toward the arity. */
    Py_ssize_t want = apx_spec_count(fmt);
    if (n != want) {
        char msg[160];
        snprintf(msg, sizeof(msg),
                 "function takes exactly %lld argument%s (%lld given)",
                 (long long)want, want == 1 ? "" : "s", (long long)n);
        PyErr_SetString(PyExc_TypeError, msg);
        return 0;
    }
    for (Py_ssize_t i = 0; i < n; i++) {
        char c = fmt[i];
        if (c == '|' || c == '(' || c == ')' || c == '!' || c == '&' ||
            c == ',' || c == ' ') {
            /* marker/punctuation: not a va position; the position index
               still advances (specifiers count 1:1 with args). */
            n++; want++; /* keep the loop over the raw fmt positions */
            continue;
        }
        if (c == ':' || c == ';' || c == '$') break;
        if (c == 'O' && (fmt[i+1] == '!' || fmt[i+1] == '&')) {
            /* O!/O& unit: parse the ONE item, consume both fmt chars. */
            PyObject *item = PyTuple_GetItem(args, i);
            if (!item) return 0;
            if (!apx_parse_one('O', item, ap)) return 0;
            i++; /* skip the trailing !/& */
            continue;
        }
        PyObject *item = PyTuple_GetItem(args, i);
        if (!item) return 0;
        /* apx_parse_one consumes from the va_list (by-value copy;
           the walk advances monotonically so caller copies suffice). */
        if (!apx_parse_one(c, item, ap)) return 0;
    }
    return 1;
}

PyObject *PyArg_ParseTupleAndKeywords(PyObject *args, PyObject *kw,
                                      const char *fmt, char **keywords,
                                      ...) {
    va_list ap;
    va_start(ap, keywords);
    /* Positional-only parse over the args tuple (kw merging is the S2
       kwds surface — the torch demand passes positionals through this
       face). */
    int rc = apx_parse_fmt(args, fmt, ap);
    va_end(ap);
    (void)kw;
    return rc ? Py_None /* dummy non-NULL success marker */ : NULL;
}

PyObject *PyObject_CallFunction(PyObject *callable, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    PyObject *items[32];
    Py_ssize_t n = 0;
    for (const char *p = fmt; *p && n < 32; p++) {
        PyObject *v = NULL;
        switch (*p) {
        case 'O': {
            v = va_arg(ap, PyObject *);
            break;
        }
        case 's':
        case 'U': {
            /* CPython's CallFunction "s" takes a UTF-8 char*. NULL maps to
               None (the va 's' contract: a NULL C string converts to the
               None singleton — numpy's dtypemeta_wrap passes alias=NULL for
               every dtype without an alias and _add_dtype_helper(alias=None)
               is a legal call; probed CPython 3.14.7 with a built extension:
               CallFunction(fn, "Os", obj, NULL) hands None to the callee
               and returns the fn's result). The pre-fix face returned NULL
               SILENTLY here (no error state set) — the dtypemeta stop. */
            const char *s = va_arg(ap, const char *);
            if (s) {
                v = PyUnicode_FromString(s);
                if (!v) { va_end(ap); return NULL; }
            } else {
                v = Py_None;
                Py_INCREF(v);
            }
            break;
        }
        case 'i':
        case 'l':
            v = PyLong_FromLong(va_arg(ap, long));
            break;
        case 'n':
            v = PyLong_FromSsize_t(va_arg(ap, Py_ssize_t));
            break;
        case 'd':
            v = PyFloat_FromDouble(va_arg(ap, double));
            break;
        case '\0':
        case '|':
        case ':':
            p--; /* end-of-format sentinel: break the outer loop */
            continue;
        default:
            PyErr_Format(PyExc_SystemError,
                         "PyObject_CallFunction: bad format char '%c'", *p);
            va_end(ap);
            return NULL;
        }
        items[n++] = v;
    }
    va_end(ap);
    PyObject *args = apx_PyTuple_Pack(n, (PyObject *const *)items);
    if (!args) return NULL;
    PyObject *r = PyObject_Call(callable, args, NULL);
    Py_DECREF(args);
    return r;
}

PyObject *PyObject_CallFunctionObjArgs(PyObject *callable, ...) {
    va_list ap;
    va_start(ap, callable);
    PyObject *items[32];
    Py_ssize_t n = 0;
    PyObject *o;
    while ((o = va_arg(ap, PyObject *)) != NULL && n < 32) {
        items[n++] = o;
    }
    va_end(ap);
    PyObject *args = apx_PyTuple_Pack(n, (PyObject *const *)items);
    if (!args) return NULL;
    PyObject *r = PyObject_Call(callable, args, NULL);
    Py_DECREF(args);
    return r;
}

PyObject *PyObject_CallMethod(PyObject *o, const char *method,
                              const char *fmt, ...) {
    if (!o || !method) {
        PyErr_SetString(PyExc_SystemError, "PyObject_CallMethod: NULL arg");
        return NULL;
    }
    /* Fetch the bound method, then reuse the CallFunction walk by
       building the args tuple inline. */
    PyObject *name = PyUnicode_FromString(method);
    if (!name) return NULL;
    PyObject *meth = PyObject_GetAttr(o, name);
    Py_DECREF(name);
    if (!meth) return NULL;
    va_list ap;
    va_start(ap, fmt);
    PyObject *items[32];
    Py_ssize_t n = 0;
    /* fmt NULL = no args (CPython's documented NULL-format contract). */
    for (const char *p = fmt ? fmt : ""; *p && n < 32; p++) {
        PyObject *v = NULL;
        switch (*p) {
        case 'O': {
            v = va_arg(ap, PyObject *);
            break;
        }
        case 's':
        case 'U': {
            const char *s = va_arg(ap, const char *);
            v = s ? PyUnicode_FromString(s) : NULL;
            if (!v) { va_end(ap); Py_DECREF(meth); return NULL; }
            break;
        }
        case 'i':
        case 'l':
            v = PyLong_FromLong(va_arg(ap, long));
            break;
        case 'n':
            v = PyLong_FromSsize_t(va_arg(ap, Py_ssize_t));
            break;
        case 'd':
            v = PyFloat_FromDouble(va_arg(ap, double));
            break;
        case '\0':
        case '|':
        case ':':
            p--;
            continue;
        default:
            PyErr_Format(PyExc_SystemError,
                         "PyObject_CallMethod: bad format char '%c'", *p);
            va_end(ap);
            Py_DECREF(meth);
            return NULL;
        }
        items[n++] = v;
    }
    va_end(ap);
    PyObject *args = apx_PyTuple_Pack(n, (PyObject *const *)items);
    if (!args) { Py_DECREF(meth); return NULL; }
    PyObject *r = PyObject_Call(meth, args, NULL);
    Py_DECREF(args);
    Py_DECREF(meth);
    return r;
}

PyObject *PyObject_CallMethodObjArgs(PyObject *o, PyObject *name, ...) {
    if (!o || !name) {
        PyErr_SetString(PyExc_SystemError,
                        "PyObject_CallMethodObjArgs: NULL arg");
        return NULL;
    }
    PyObject *meth = PyObject_GetAttr(o, name);
    if (!meth) return NULL;
    va_list ap;
    va_start(ap, name);
    PyObject *items[32];
    Py_ssize_t n = 0;
    PyObject *arg;
    while ((arg = va_arg(ap, PyObject *)) != NULL && n < 32) {
        items[n++] = arg;
    }
    va_end(ap);
    PyObject *args = apx_PyTuple_Pack(n, (PyObject *const *)items);
    if (!args) { Py_DECREF(meth); return NULL; }
    PyObject *r = PyObject_Call(meth, args, NULL);
    Py_DECREF(args);
    Py_DECREF(meth);
    return r;
}

/* ------------------------------------------------------------------ */
/* PyUnicode_FromFormat: the PyErr_Format walk family (S1 proof band)  */
/* extended with %s/%d/%zd/%u/%ld/%c/%%; object args render via str.   */
/* ------------------------------------------------------------------ */
PyObject *PyUnicode_FromFormat(const char *fmt, ...) {
    char buf[1024];
    size_t n = 0;
    va_list ap;
    va_start(ap, fmt);
    for (const char *p = fmt; *p && n < sizeof(buf) - 1; p++) {
        if (*p != '%') { buf[n++] = *p; continue; }
        p++;
        switch (*p) {
        case 'S':
        case 'R':
        case 'A':
        case 'U': {
            PyObject *o = va_arg(ap, PyObject *);
            if (!o) {
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "NULL");
            } else {
                const char *s = PyUnicode_AsUTF8(PyObject_Str(o));
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%s",
                                      s ? s : "<str failed>");
            }
            break;
        }
        case 's': {
            /* PyUnicode_FromFormat's %s takes a UTF-8 char* (NOT an
               object — the PyErr_Format %s family is the object face). */
            const char *s = va_arg(ap, const char *);
            n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%s",
                                  s ? s : "NULL");
            break;
        }
        case 'd':
        case 'i':
            n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%d",
                                  va_arg(ap, int));
            break;
        case 'u':
            n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%lu",
                                  va_arg(ap, unsigned long));
            break;
        case 'l':
            p++;
            if (*p == 'd')
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%ld",
                                      va_arg(ap, long));
            else if (*p == 'u')
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%lu",
                                      va_arg(ap, unsigned long));
            break;
        case 'z':
            p++;
            if (*p == 'd')
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%lld",
                                      (long long)va_arg(ap, Py_ssize_t));
            else if (*p == 'u')
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%llu",
                                      (unsigned long long)va_arg(ap, size_t));
            break;
        case 'c':
            buf[n++] = (char)va_arg(ap, int);
            break;
        case '%':
            buf[n++] = '%';
            break;
        default:
            buf[n++] = '%';
            if (*p) buf[n++] = *p;
            break;
        }
    }
    va_end(ap);
    buf[n] = 0;
    return PyUnicode_FromString(buf);
}

/* ------------------------------------------------------------------ */
/* Py_BuildValue: the {s:i}/(ii)/s/i/O/[...] family the demand exercises.*/
/* ------------------------------------------------------------------ */
/* t5-scalar R40: numpy's SetNumericOps builds the ufunc signature objects
   via "{s, [(i), (i, i), (i)]}" - a DICT whose value is a LIST of TUPLES
   (the matmul/clip .types). The face now walks the CPython format subset:
   '[' -> list until ']', '(' -> tuple until ')', recursive inside both.   */
static PyObject *apx_build_one(const char **p, va_list *ap);

/* Shared ( ... ) tuple walker: consumes through the matching ')'. */
static PyObject *apx_build_tuple(const char **p, va_list *ap) {
    PyObject *items[32];
    Py_ssize_t n = 0;
    int bad = 0;
    (*p)++; /* past '(' */
    while (**p && **p != ')' && n < 32) {
        if (**p == ',' || **p == ' ') { (*p)++; continue; }
        PyObject *v = apx_build_one(p, ap);
        if (!v) { bad = 1; break; }
        items[n++] = v;
    }
    if (**p == ')') (*p)++;
    if (bad) {
        for (Py_ssize_t i = 0; i < n; i++) Py_DECREF(items[i]);
        return NULL;
    }
    return apx_PyTuple_Pack(n, (PyObject *const *)items);
}

/* Shared [ ... ] list walker: consumes through the matching ']'. */
static PyObject *apx_build_list(const char **p, va_list *ap) {
    PyObject *items[32];
    Py_ssize_t n = 0;
    int bad = 0;
    (*p)++; /* past '[' */
    while (**p && **p != ']' && n < 32) {
        if (**p == ',' || **p == ' ') { (*p)++; continue; }
        PyObject *v;
        if (**p == '(') {
            v = apx_build_tuple(p, ap);
        } else {
            v = apx_build_one(p, ap);
        }
        if (!v) { bad = 1; break; }
        items[n++] = v;
    }
    if (**p == ']') (*p)++;
    if (bad) {
        for (Py_ssize_t i = 0; i < n; i++) Py_DECREF(items[i]);
        return NULL;
    }
    extern PyObject *PyList_New(Py_ssize_t);
    extern int PyList_SetItem(PyObject *, Py_ssize_t, PyObject *);
    PyObject *l = PyList_New(n);
    if (!l) {
        for (Py_ssize_t i = 0; i < n; i++) Py_DECREF(items[i]);
        return NULL;
    }
    for (Py_ssize_t i = 0; i < n; i++) PyList_SetItem(l, i, items[i]); /* steals */
    return l;
}

/* gh #404: `ap` is a POINTER — arm64/Linux pass va_list as a struct, so
   the old by-value form handed every call a COPY of the cursor and the
   va_arg advance was LOST: every tuple item re-read the FIRST vararg
   slot ('(s,i)',"x",5 built Int::Big(low32 of the char* pointer) in the
   %d slot — the uninitialized-looking garbage the issue reports).
   Pointer-passing makes the caller's cursor advance across items. */
static PyObject *apx_build_one(const char **p, va_list *ap) {
    switch (**p) {
    case 'i':
    case 'b':
    case 'h':
        (*p)++;
        return PyLong_FromLong(va_arg(*ap, int));
    case 'l':
        (*p)++;
        return PyLong_FromLong(va_arg(*ap, long));
    case 'n':
        (*p)++;
        return PyLong_FromSsize_t(va_arg(*ap, Py_ssize_t));
    case 'd':
    case 'f':
        (*p)++;
        return PyFloat_FromDouble(va_arg(*ap, double));
    case 's':
        (*p)++;
        return PyUnicode_FromString(va_arg(*ap, const char *));
    case 'O':
        (*p)++;
        return va_arg(*ap, PyObject *);
    case 'N':
        (*p)++;
        return va_arg(*ap, PyObject *); /* steals: same handle face */
    case '#': {
        (*p)++;
        const char *s = va_arg(*ap, const char *);
        Py_ssize_t len = va_arg(*ap, Py_ssize_t);
        return PyUnicode_FromStringAndSize(s, len);
    }
    case '(':
        return apx_build_tuple(p, ap);
    case '[':
        return apx_build_list(p, ap);
    default:
        PyErr_Format(PyExc_SystemError,
                     "Py_BuildValue: bad format char '%c'", **p);
        return NULL;
    }
}

PyObject *Py_BuildValue(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    PyObject *r = NULL;
    if (fmt[0] == '(') {
        /* Tuple form: collect until the matching ')'. */
        PyObject *items[32];
        Py_ssize_t n = 0;
        const char *p = fmt + 1;
        int bad = 0;
        while (*p && *p != ')' && n < 32) {
            if (*p == ',' || *p == ' ') { p++; continue; }
            PyObject *v = apx_build_one(&p, &ap);
            if (!v) { bad = 1; break; }
            items[n++] = v;
        }
        if (bad) {
            for (Py_ssize_t i = 0; i < n; i++) Py_DECREF(items[i]);
            va_end(ap);
            return NULL;
        }
        r = apx_PyTuple_Pack(n, (PyObject *const *)items);
    } else if (fmt[0] == '{') {
        /* Dict form: {s:i ...} — key/value char pairs until '}'. */
        PyObject *d = PyDict_New();
        if (!d) { va_end(ap); return NULL; }
        const char *p = fmt + 1;
        int bad = 0;
        while (*p && *p != '}') {
            if (*p == ',' || *p == ' ') { p++; continue; }
            PyObject *k = apx_build_one(&p, &ap);
            if (!k) { bad = 1; break; }
            /* t5-scalar R40: the numpy signature dicts use the {s, [...]}
               shape - a COMMA separates key and value; skip it. */
            while (*p == ',' || *p == ' ') p++;
            PyObject *v = apx_build_one(&p, &ap);
            if (!v) { Py_DECREF(k); bad = 1; break; }
            if (PyDict_SetItem(d, k, v) != 0) {
                Py_DECREF(k); Py_DECREF(v); bad = 1; break;
            }
            Py_DECREF(k);
            Py_DECREF(v);
        }
        if (bad) { Py_DECREF(d); va_end(ap); return NULL; }
        r = d;
    } else {
        r = apx_build_one(&fmt, &ap);
    }
    va_end(ap);
    return r;
}

/* ------------------------------------------------------------------ */
/* gh #189 — the numpy band's varargs faces. Same posture as           */
/* PyErr_Format/PyUnicode_FromFormat: Rust cannot declare C-variadic   */
/* fns, so the symbol lives here and walks va_args with the existing   */
/* renderer family.                                                    */
/* ------------------------------------------------------------------ */

/* _PyErr_FormatV(tstate, exception, format, va_list): the va_list form */
/* of PyErr_Format (numpy/ucnhash calls it through PyErr_Format; the    */
/* tstate is accepted for ABI fidelity and ignored — our runtime keeps  */
/* one error state per thread). Renders with the PyErr_Format walk.     */
PyObject *PyErr_FormatV(PyThreadState *tstate, PyObject *exc,
                         const char *fmt, va_list vargs) {
    (void)tstate;
    /* R73f RESTORED (revert of the R73g apx_fmt_walk port): this va_list
       entry keeps the pre-R73 walker VERBATIM. Live A/B on this round:
       the ported walk-once face measured 8/30 default-posture SIGSEGV vs
       0/60 on the clone and 40/40 consecutive clean on the C09BA5BE
       binary with THIS original body — the %s probe-face changes numpy's
       add_docstring branch flow (strcmp on a half-minted record field,
       .ips 06-26-42 inside numpy's own arr_add_docstring). The n-
       accumulation overshoot here is REAL but bounded in practice by the
       caller formats on this image (<1024B); re-land of a hardened
       FormatV must ship together with the R59-R61 half-minted-record
       band fix, not inside the error-text round. */
    char buf[1024];
    size_t n = 0;
    for (const char *p = fmt; *p && n < sizeof(buf) - 1; p++) {
        if (*p != '%') { buf[n++] = *p; continue; }
        p++;
        switch (*p) {
        case 'S':
        case 'R':
        case 'A':
        case 'U': {
            PyObject *o = va_arg(vargs, PyObject *);
            apx_render_obj(buf, sizeof(buf), &n, o, *p == 'S' || *p == 'R');
            break;
        }
        case 's': {
            const char *s = va_arg(vargs, const char *);
            n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%s",
                                  s ? s : "NULL");
            break;
        }
        case 'd':
        case 'i':
            n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%d",
                                  va_arg(vargs, int));
            break;
        case 'l':
            p++;
            if (*p == 'd' || *p == 'i')
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%ld",
                                      va_arg(vargs, long));
            break;
        case 'z':
            p++;
            if (*p == 'd')
                n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%lld",
                                      (long long)va_arg(vargs, Py_ssize_t));
            break;
        case 'f':
        case 'g':
            n += (size_t)snprintf(buf + n, sizeof(buf) - n, "%f",
                                  va_arg(vargs, double));
            break;
        case 'c':
            buf[n++] = (char)va_arg(vargs, int);
            break;
        case '%':
            buf[n++] = '%';
            break;
        default:
            buf[n++] = '%';
            if (*p) buf[n++] = *p;
            break;
        }
    }
    buf[n] = 0;
    apx_PyErr_Format_s(exc, buf);
    return NULL;
}

/* _PyErr_WarnFormat(category, stack_level, format, ...): the formatted */
/* warning emit. S1 posture: honored-and-suppressed (the PyErr_WarnEx   */
/* contract — 0, args consumed for ABI fidelity).                       */
int PyErr_WarnFormat(PyObject *category, Py_ssize_t stack_level,
                      const char *fmt, ...) {
    (void)category;
    (void)stack_level;
    (void)fmt;
    return 0;
}

/* _PyOS_snprintf(str, size, format, ...): the bounded vsnprintf with   */
/* glibc return semantics (the WOULD-BE length; always NUL-terminated). */
int PyOS_snprintf(char *str, size_t size, const char *format, ...) {
    va_list ap;
    va_start(ap, format);
    int rc = vsnprintf(str, size, format, ap);
    va_end(ap);
    return rc;
}

/* _PyArg_UnpackTuple(args, name, min, max, ...): the VARARG writer —   */
/* pointers after `max` are PyObject** slots filled positionally.       */
/* CPython error texts pinned (requires_at_least / too_many).           */
int PyArg_UnpackTuple(PyObject *args, const char *name, Py_ssize_t min,
                       Py_ssize_t max, ...) {
    extern int apx_PyTuple_Check(PyObject *o);
    if (!apx_PyTuple_Check(args)) {
        PyErr_Format(PyExc_TypeError, "%s() expected a tuple", name ? name : "function");
        return 0;
    }
    Py_ssize_t n = PyTuple_Size(args);
    if (n < min || n > max) {
        char msg[200];
        if (min == max) {
            snprintf(msg, sizeof(msg),
                     "%s() takes exactly %lld argument%s (%lld given)",
                     name ? name : "function", (long long)min,
                     min == 1 ? "" : "s", (long long)n);
        } else {
            snprintf(msg, sizeof(msg),
                     "%s() expected %lld to %lld arguments, got %lld",
                     name ? name : "function", (long long)min,
                     (long long)max, (long long)n);
        }
        PyErr_SetString(PyExc_TypeError, msg);
        return 0;
    }
    va_list ap;
    va_start(ap, max);
    for (Py_ssize_t i = 0; i < n; i++) {
        PyObject **slot = va_arg(ap, PyObject **);
        if (!slot) break;
        *slot = PyTuple_GetItem(args, i); /* borrowed, like CPython */
    }
    va_end(ap);
    return 1;
}

/* _PyArg_VaParseTupleAndKeywords(args, kw, fmt, keywords, va_list):    */
/* the va_list form of ParseTupleAndKeywords — route the positional     */
/* walk through the shared fmt walker (the ParseTupleAndKeywords face). */
int PyArg_VaParseTupleAndKeywords(PyObject *args, PyObject *kw,
                                   const char *fmt, char **keywords,
                                   va_list va) {
    return apx_parse_fmt(args, fmt, va);
}

/* ------------------------------------------------------------------ */
/* t5-scalar R13 face (b) — the dladdr image-base face + the EARLY     */
/* __common cache anchor.                                              */
/*                                                                     */
/* The cache word (numpy's `_global_pytype_to_type_dict`, so+0x32c9c8, */
/* a zero-fill __common word) reads NON-NULL junk on our image by the  */
/* FIRST _PyArray_MapPyTypeToDType — all of which runs INSIDE the      */
/* PyInit exec (R12 ground truth: watchpoint, old 0 -> junk inside     */
/* the first registration; numpy's own lazy PyDict_New at d45e4 never  */
/* fires because the `cbz x0` gate sees the junk). The R12 anchor      */
/* face (leaked mint_layout_dict block into the word) is verified      */
/* working but only fired at the identity-pack band — every pre-anchor */
/* reader saw junk first. THE FIX: anchor between dlopen and PyInit,   */
/* i.e. at exec ENTRY — before the first registration can read it.     */
/*                                                                     */
/* Base derivation: dladdr(&PyObject_SetItem...) against the dlopen'd  */
/* handle is unreliable for data symbols; instead we dladdr the        */
/* PyInit address ITSELF (the `init` fn pointer the caller already     */
/* holds — a code address INSIDE the target image). dli_fbase is the   */
/* slide base the data section offsets (0x32c9c8) are relative to.     */
/* Requires <dlfcn.h> + _GNU_SOURCE dladdr — available on Apple and    */
/* glibc (both define dladdr; Apple in libSystem, glibc behind         */
/* _GNU_SOURCE which build.rs already sets).                           */
/* ------------------------------------------------------------------ */
#include <dlfcn.h>

int apx_image_base_of(const void *addr, unsigned long *base_out) {
    Dl_info info;
    if (!addr || !base_out) {
        return 0;
    }
    if (dladdr(addr, &info) == 0 || info.dli_fbase == 0) {
        return 0;
    }
    *base_out = (unsigned long)(uintptr_t)info.dli_fbase;
    return 1;
}
