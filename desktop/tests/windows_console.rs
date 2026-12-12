#![cfg(windows)]

#[test]
fn desktop_helpers_run_without_a_visible_console() {
    const PROBE: &str = "SNOUT_TEST_CONSOLE_PROBE";
    if std::env::var_os(PROBE).is_some() {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetConsoleWindow() -> *mut c_void;
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn IsWindowVisible(window: *mut c_void) -> i32;
        }
        let window = unsafe { GetConsoleWindow() };
        assert!(window.is_null() || unsafe { IsWindowVisible(window) } == 0);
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
