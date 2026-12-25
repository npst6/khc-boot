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
}
