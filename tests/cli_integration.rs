use std::process::Command;

#[test]
fn cli_version_and_self_test_flags_exit_cleanly() {
    let bin = env!("CARGO_BIN_EXE_khc-boot");

    let ver = Command::new(bin)
        .arg("--version")
        .output()
        .expect("spawn khc-boot --version");
    assert!(ver.status.success());
    let ver_out = String::from_utf8_lossy(&ver.stdout);
    assert!(ver_out.contains("KHC Boot v"), "got: {ver_out}");

    let st = Command::new(bin)
        .arg("--self-test")
        .output()
        .expect("spawn khc-boot --self-test");
    assert!(
        st.status.success(),
        "self-test failed: {}",
        String::from_utf8_lossy(&st.stderr)
    );
    let st_out = String::from_utf8_lossy(&st.stdout);
    assert!(st_out.contains("KHC BOOT SELF-TEST PASS"), "got: {st_out}");

    let rep_dir = std::env::temp_dir().join(format!("khc_cli_rep_{}", std::process::id()));
    let rep = Command::new(bin)
        .args(["--diag-report", &rep_dir.to_string_lossy()])
        .output()
        .expect("spawn khc-boot --diag-report");
    assert!(
        rep.status.success(),
        "diag-report failed: {}",
        String::from_utf8_lossy(&rep.stderr)
    );
    let rep_out = String::from_utf8_lossy(&rep.stdout);
    assert!(
        rep_out.contains("KHC BOOT DIAG REPORT OK"),
        "got: {rep_out}"
    );
    let _ = std::fs::remove_dir_all(&rep_dir);
}
