use std::{fs, process::Command};
#[test]
fn native_cli_checks_rust_and_python_and_honors_scoped_allowlist() {
    let temp = std::env::temp_dir().join(format!("hiob-audit-test-{}", std::process::id()));
    fs::create_dir_all(temp.join("src")).unwrap();
    for file in ["legacy.py", "worker.rs"] {
        fs::write(
            temp.join("src").join(file),
            "client.table(\"run\").update(data)",
        )
        .unwrap();
    }
    let list = temp.join("allow.txt");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_hiob-audit-writes"))
            .args(["--strict", "--root"])
            .arg(&temp)
            .arg("--allowlist")
            .arg(&list)
            .arg(&temp)
            .output()
            .unwrap()
    };
    fs::write(&list, "src/legacy.py:1:run:update\n").unwrap();
    let result = run();
    assert_eq!(result.status.code(), Some(1));
    let report = String::from_utf8(result.stdout).unwrap();
    assert!(report.contains("worker.rs:1") && report.contains("hits=1"));
    fs::write(&list, "src/legacy.py:1:run:update\nsrc/worker.rs:1\n").unwrap();
    assert!(run().status.success());
    fs::remove_dir_all(temp).unwrap();
}
