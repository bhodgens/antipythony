/* mphase.c — committed minimal PEP 489 multiphase extension (gh #444 repro
 * battery). Header-free: the PyModuleDef is hand-laid to the CPython 3.14
 * LP64 layout (base 40: refcnt@0 type@8 m_init@16 m_index@24 m_copy@32;
 * m_name@40 m_doc@48 m_size@56 m_methods@64 m_slots@72; 104 bytes total;
 * PyModuleDef_Slot = {int slot; pad; void *value} 16B stride) so the SAME
 * source compiles under real CPython (oracle twin, -undefined
 * dynamic_lookup resolving PyModuleDef_Init against libpython) and under
 * antipythony (same symbol resolves against OUR exported PyModuleDef_Init).
 *
 * Variants (each PyInit_* is one .so-importable module in the same image):
 *  mphase        — exec-only (no create slot), one Py_mod_exec; the exec fn
 *                  RECORDS argc-shape evidence: arg1 == the module passed.
 *  mphase2x      — TWO Py_mod_exec rows (CPython: every exec runs, in order).
 *  mphasece      — create slot + exec slot; create returns NULL (spec-less
 *                  consult) unless g_create_returns, then returns the module.
 *  mphasebad     — an unknown slot id (9) before the exec slot.
 *  mphasedup     — duplicate Py_mod_create rows.
 *  mphasegil     — duplicate Py_mod_gil (slot 4) rows.
 *  mphazemi      — Py_mod_multiple_interpreters = 0 (NOT_SUPPORTED) + exec.
 *  mphasemi      — m_size = -1 WITH an m_slots table (illegal multiphase).
 *  mphasneg      — Py_mod_multiple_interpreters = -1 (negative sentinel).
 *
 * Counter getters (dlsym-able) prove what ran:
 *  mphase_exec_n(), mphase_exec_lastarg_eqmod(), mphase_create_n().
 */
#include <stddef.h>
#include <stdio.h>

typedef struct { int slot; void *value; } RawSlot;
typedef struct {
    void *refcnt_placeholder; /* +0  (written via the raw pointer below) */
} *DefPtr;

/* Full 104-byte def, zero-init, filled at PyInit time via memcpy. */
typedef struct {
    unsigned long m_base[5];      /* 0 refcnt, 8 type, 16 m_init, 24 m_index, 32 m_copy */
    const char *m_name;           /* 40 */
    const char *m_doc;            /* 48 */
    long m_size;                  /* 56 */
    void *m_methods;              /* 64 */
    RawSlot *m_slots;             /* 72 */
    void *m_traverse, *m_clear, *m_free; /* 80/88/96 */
} RawDef; /* == 104 bytes on LP64 */

extern void *PyModuleDef_Init(void *def); /* host libpython OR our export */
extern void PyErr_SetString(void *type, const char *msg);
extern void *PyExc_RuntimeError;

static int g_exec_n = 0;
static int g_exec_order_seen = 0; /* bitmask: exec A sets 1, exec B sets 2 */
static int g_exec_arg_ok = 0;     /* last exec saw a plausible module arg */
static int g_create_n = 0;

static int is_moduleish(void *m) {
    if (!m) return 0;
    unsigned long *w = (unsigned long *)m;
    /* a PyModuleObject: non-null ob_type pointer word */
    return w[1] != 0;
}

static int exec_a(void *mod) {
    g_exec_n++;
    g_exec_order_seen |= 1;
    g_exec_arg_ok = is_moduleish(mod);
    printf("MPHASE EXEC-A\n");
    /* gh #444 (a): dump what the exec slot RECEIVES as the module — on
     * CPython this is a real PyModuleObject (w1 = &PyModule_Type in the
     * host image, w2 = md_dict); against antipythony it is the seam's
     * layout-backed mint block. Non-null w1+w2 = layout-compatible. */
    if (mod) {
        unsigned long *w = (unsigned long *)mod;
        printf("MPHASERECV w0=%lx w1_nonnull=%d w2_nonnull=%d\n",
               w[0], w[1] != 0, w[2] != 0);
    } else {
        printf("MPHASERECV null\n");
    }
    return 0;
}
static int exec_b(void *mod) {
    (void)mod;
    g_exec_n++;
    g_exec_order_seen |= 2;
    printf("MPHASE EXEC-B\n");
    return 0;
}
static int exec_fail(void *mod) {
    (void)mod;
    g_exec_n++;
    return -1;
}
static void *create_mod(void *spec, void *def) {
    (void)spec; (void)def;
    g_create_n++;
    printf("MPHASE CREATE\n");
    return 0; /* NULL: "no own object, use caller's" (we mint) */
}
static int failexec(void *mod) { (void)mod; g_exec_n++; return -1; }

/* --- slot tables --- */
static RawSlot slots_exec[]   = { {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_2x[]     = { {2, (void*)exec_a}, {2, (void*)exec_b}, {0, 0} };
static RawSlot slots_ce[]     = { {1, (void*)create_mod}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_bad[]    = { {9, (void*)exec_a}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_dup[]    = { {1, (void*)create_mod}, {1, (void*)create_mod}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_dupgil[] = { {4, (void*)1}, {4, (void*)1}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_zemi[]   = { {3, (void*)0}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_neg[]    = { {4, (void*)-1}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_zdup[]   = { {3, (void*)0}, {3, (void*)1}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_zneg[]   = { {3, (void*)-1}, {2, (void*)exec_a}, {0, 0} };
static RawSlot slots_fail[]   = { {2, (void*)failexec}, {0, 0} };

static RawDef def_exec    = {{0,0,0,0,0}, "mphase",   0, 0, 0, slots_exec,  0,0,0};
static RawDef def_2x      = {{0,0,0,0,0}, "mphase2x", 0, 0, 0, slots_2x,    0,0,0};
static RawDef def_ce      = {{0,0,0,0,0}, "mphasece", 0, 0, 0, slots_ce,    0,0,0};
static RawDef def_bad     = {{0,0,0,0,0}, "mphasebad",0, 0, 0, slots_bad,   0,0,0};
static RawDef def_dup     = {{0,0,0,0,0}, "mphasedup",0, 0, 0, slots_dup,   0,0,0};
static RawDef def_dupgil  = {{0,0,0,0,0}, "mphasegil",0, 0, 0, slots_dupgil,0,0,0};
static RawDef def_zemi    = {{0,0,0,0,0}, "mphasezemi",0,0, 0, slots_zemi,  0,0,0};
static RawDef def_neg     = {{0,0,0,0,0}, "mphasaneg", 0, 0, 0, slots_neg,  0,0,0};
static RawDef def_zdup    = {{0,0,0,0,0}, "mphasezdup",0, 0, 0, slots_zdup, 0,0,0};
static RawDef def_zneg    = {{0,0,0,0,0}, "mphasezneg",0, 0, 0, slots_zneg, 0,0,0};
static RawDef def_semislot = {{0,0,0,0,0},"mphasemi",  0, -1, 0, slots_exec,0,0,0};
static RawDef def_fail    = {{0,0,0,0,0}, "mphasefail",0, 0, 0, slots_fail, 0,0,0};

void *PyInit_mphase(void)     { return PyModuleDef_Init(&def_exec); }
void *PyInit_mphase2x(void)   { return PyModuleDef_Init(&def_2x); }
void *PyInit_mphasece(void)   { return PyModuleDef_Init(&def_ce); }
void *PyInit_mphasebad(void)  { return PyModuleDef_Init(&def_bad); }
void *PyInit_mphasedup(void)  { return PyModuleDef_Init(&def_dup); }
void *PyInit_mphasegil(void)  { return PyModuleDef_Init(&def_dupgil); }
void *PyInit_mphasezemi(void) { return PyModuleDef_Init(&def_zemi); }
void *PyInit_mphasezdup(void) { return PyModuleDef_Init(&def_zdup); }
void *PyInit_mphasezneg(void) { return PyModuleDef_Init(&def_zneg); }
void *PyInit_mphasaneg(void)  { return PyModuleDef_Init(&def_neg); }
void *PyInit_mphasemi(void)   { return PyModuleDef_Init(&def_semislot); }
void *PyInit_mphasefail(void) { return PyModuleDef_Init(&def_fail); }

int mphase_exec_n(void)        { return g_exec_n; }
int mphase_exec_order(void)    { return g_exec_order_seen; }
int mphase_exec_arg_ok(void)   { return g_exec_arg_ok; }
int mphase_create_n(void)      { return g_create_n; }
