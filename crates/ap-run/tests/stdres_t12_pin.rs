// t12 pin: the type-object attr-miss face must carry (a) the class-name
// qualifier `type object 'P'` and (b) the did-you-mean suggestion from the
// type's dir surface (CPython traceback.py _compute_suggestion_error:
// Levenshtein with _MOVE_COST=2, case-insensitive substitution, max
// distance = (len+wrong+3)*2/6 capped by best_distance-1).
mod common;

use std::path::Path;

fn strip_carets(stderr: &str) -> String {
    stderr
        .lines()
        .filter(|l| {
            let t = l.trim();
            !(t.len() >= 2 && t.chars().all(|c| c == '~' || c == '^'))
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

fn normalize(stderr: &str) -> Vec<String> {
    strip_carets(stderr)
        .lines()
        .map(|l| {
            if let Some(pos) = l.find("File \"") {
                let rest = &l[pos + 7..];
                if let Some(end) = rest.find('"') {
                    let path = &rest[..end];
                    let base = Path::new(path)
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string());
                    return format!("File \"{base}\"{}", &rest[end + 1..]);
                }
            }
            l.to_string()
        })
        .collect()
}

#[test]
fn t12_type_object_attr_miss_face() {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let src = r#"
from collections import namedtuple
P = namedtuple('P', ['x'])
print(P.__defaults__)
"#;
    let dir = std::env::temp_dir().join(format!("stdres_t12_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("probe dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("write probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let _ = std::fs::remove_dir_all(&dir);
    let oracle = normalize(&String::from_utf8_lossy(&out.stderr));
    let (_o, e, rc) = common::run_aprun_eval(src);
    let ours = normalize(&String::from_utf8_lossy(&e));
    assert_eq!(out.status.code().unwrap_or(-1), rc, "t12: exit mismatch");
    assert_eq!(
        oracle,
        ours,
        "t12: stderr mismatch\n--- oracle ---\n{}\n--- ours ---\n{}",
        oracle.join("\n"),
        ours.join("\n")
    );
}
