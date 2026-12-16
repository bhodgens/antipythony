//! gh #268 wall 4 — the counter leg: HOT list/tuple/set loops (tier-1
//! compiled via the adaptive driver) must advance their family's raw
//! selection counter (the [TIER1-RAW*-STEPS] stats counters); the kill
//! switch keeps those counters flat while stdout stays byte-identical
//! (the pure path-selection-delta A/B proof the bench artifact cites).
//!
//! NOTE (documented, pre-existing): a `range` workload body does NOT
//! install a typed region today (the finder leaves the range loop boxed;
//! verified identical on BASE @ 7fbd7e53) — so the RANGE family claim is
//! exercised by the helper-level pins (tier1_rawpull_nondict.rs) and the
//! differential's byte-exactness, not by this E2E counter leg. The dict
//! families' D7 pins carry the same convention.
//!
//! The probe mirrors tests/bench/tier1/probes/gh268_rawpull_probe.py
//! (the bench artifact's counter evidence source).

mod common;

fn workload_src(n: usize, reps: usize) -> String {
    format!(
        r#"
def work_list():
    t = 0
    for v in _LIST:
        t += v
    return t


def work_tuple():
    t = 0
    for v in _TUPLE:
        t += v
    return t


def work_set():
    t = 0
    for v in _SET:
        t += v
    return t


_LIST = [i % 97 + 1 for i in range({n})]
_TUPLE = tuple(_LIST)
_SET = set(range(1, {n} + 1))
r = 0
for _ in range({reps}):
    r += work_list()
    r += work_tuple()
    r += work_set()
print("counters", r)
"#
    )
}

fn run_probe(extra_env: &[(&str, &str)]) -> (String, String, i32) {
    let dir = std::env::temp_dir().join(format!("w268_counter_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let probe = dir.join("rawpull_counter_probe.py");
    std::fs::write(&probe, workload_src(4096, 40)).expect("write probe");
    let bin = env!("CARGO_BIN_EXE_ap-run-probe");
    let mut cmd = std::process::Command::new(bin);
    cmd.arg(&probe)
        .env("APX_TIER", "adaptive")
        .env("APX_TIER_STATS", "1")
        .env("APX_TIER1_STATS", "1");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let out = common::fenced_output(&mut cmd);
    let _ = std::fs::remove_dir_all(&dir);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

fn parse_steps(err: &str, prefix: &str) -> u64 {
    for line in err.lines() {
        if line.starts_with(prefix) {
            for tok in line.split_whitespace() {
                if let Some(v) = tok.strip_prefix("steps=") {
                    if let Ok(n) = v.parse() {
                        return n;
                    }
                }
            }
        }
    }
    0
}

#[test]
fn rawpull_counter_leg() {
    common::interpreter_gate();

    // ON: adaptive, raw seam wired.
    let (out_on, err_on, rc_on) = run_probe(&[]);
    assert_eq!(rc_on, 0, "counter probe rc (ON)");
    assert!(
        out_on.contains("counters"),
        "counter probe produced no output (ON): {out_on}"
    );
    let list_on = parse_steps(&err_on, "[TIER1-RAWLIST-STEPS]");
    let tuple_on = parse_steps(&err_on, "[TIER1-RAWTUPLE-STEPS]");
    let set_on = parse_steps(&err_on, "[TIER1-RAWSET-STEPS]");
    let elem_on = parse_steps(&err_on, "[TIER1-ELEM-STEPS]");

    // OFF: the kill switch — family counters flat, output identical.
    let (out_off, err_off, rc_off) = run_probe(&[("APX_NO_RAW_ITER", "1")]);
    assert_eq!(rc_off, 0, "counter probe rc (OFF)");
    let list_off = parse_steps(&err_off, "[TIER1-RAWLIST-STEPS]");
    let tuple_off = parse_steps(&err_off, "[TIER1-RAWTUPLE-STEPS]");
    let set_off = parse_steps(&err_off, "[TIER1-RAWSET-STEPS]");

    let claimed = list_on + tuple_on + set_on;
    assert!(
        claimed > 0,
        "no family counter advanced under the wired seam \
         (list={list_on} tuple={tuple_on} set={set_on}) — the claim never fired"
    );
    assert!(
        list_on > 0 && tuple_on > 0,
        "the list and tuple families must both claim \
         (list={list_on} tuple={tuple_on}; set={set_on})"
    );
    assert_eq!(
        list_off + tuple_off + set_off,
        0,
        "family counters must stay flat under APX_NO_RAW_ITER=1"
    );
    assert!(
        elem_on >= claimed,
        "ELEM_STEPS must cover at least the claimed elements \
         (elem={elem_on}, claimed={claimed})"
    );
    assert_eq!(
        out_on, out_off,
        "stdout must be byte-identical ON vs OFF (path-selection delta only)"
    );
}
