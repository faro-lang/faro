//! Only included by the disposable M10 producer census.
use std::io::Write;

#[track_caller]
pub(crate) fn observe(site: &str, data: &[u8]) {
    static FILE: std::sync::OnceLock<std::sync::Mutex<std::fs::File>> = std::sync::OnceLock::new();
    let file = FILE.get_or_init(|| {
        let root = std::env::var_os("M10_CAPTURE").unwrap();
        let name = format!(
            "{}-{}.frames",
            module_path!().replace("::", "-"),
            std::process::id()
        );
        std::sync::Mutex::new(
            std::fs::File::create_new(std::path::PathBuf::from(root).join(name)).unwrap(),
        )
    });
    let mut out = file.lock().unwrap();
    let thread = std::thread::current();
    let scenario = std::env::var("M10_SCENARIO")
        .unwrap_or_else(|_| thread.name().unwrap_or("worker").to_owned());
    let location = std::panic::Location::caller();
    for field in [
        site.as_bytes(),
        scenario.as_bytes(),
        location.to_string().as_bytes(),
        data,
    ] {
        out.write_all(&field.len().to_le_bytes()).unwrap();
        out.write_all(field).unwrap();
    }
}
