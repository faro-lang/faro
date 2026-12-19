//! Optional fresh observations from the public Rust integrations.
use faro_engine::candidate::Inspection;
use std::{cell::Cell, fs::File, io::Write, path::Path};

pub fn observation(text: &str, full: &Inspection, public: &Inspection) {
    let Some(dir) = std::env::var_os("M10_PUBLIC") else {
        return;
    };
    thread_local! { static ORDINAL:Cell<usize>=const{Cell::new(0)}; }
    let thread = std::thread::current();
    let owner = thread.name().unwrap().rsplit("::").next().unwrap();
    let n = ORDINAL.get();
    ORDINAL.set(n + 1);
    let key = format!("{owner}.{n}");
    let mut out = File::create_new(Path::new(&dir).join(&key)).unwrap();
    for (name, value) in [
        ("run", std::env::var("M10_RUN").unwrap()),
        ("case", key),
        ("input", text.to_owned()),
        ("Full", format!("{full:?}")),
        ("Public", format!("{public:?}")),
    ] {
        for s in [name, &value] {
            out.write_all(&s.len().to_le_bytes()).unwrap();
            out.write_all(s.as_bytes()).unwrap();
        }
    }
}
