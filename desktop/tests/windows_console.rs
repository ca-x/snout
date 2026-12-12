#![cfg(windows)]

#[test]
fn desktop_helpers_run_without_a_console() {
    const PROBE: &str = "SNOUT_TEST_CONSOLE_PROBE";
    if std::env::var_os(PROBE).is_some() {
        assert!(std::fs::OpenOptions::new()
            .write(true)
            .open("CONOUT$")
            .is_err());
        println!("console probe completed");
        return;
    }

    snout::feedback::enable_desktop_mode();
    let output = snout::feedback::command(std::env::current_exe().unwrap())
        .env(PROBE, "1")
        .arg("--nocapture")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("console probe completed"));
}
