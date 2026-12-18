use engine::{
    candidate::*,
    catalog::snapshot::{Snapshot, Source},
};
use std::{fs, io::Write, path::PathBuf};
fn observe(owner: &str, id: &str, outcome: &str) {
    if let Some(dir) = std::env::var_os(REPORT) {
        let mut file = fs::File::create_new(PathBuf::from(dir).join(owner).join(id)).unwrap();
        writeln!(file, "{id}\t{outcome}").unwrap();
    }
}
macro_rules! controls{
    ($owner:ident,$prefix:literal,$expected:literal,$check:expr,$($label:literal),+)=> {
        #[test]
        fn $owner(){
            for label in [$($label),+]{
                ($check)(label);
                observe(stringify!($owner),&format!("{}.{}",$prefix,label),$expected);
            }
        }
    }
}
fn loaded(files: &[Source]) -> Snapshot {
    Snapshot::synthetic(files).unwrap()
}
fn view(a: &Analysis, scope: &Scope) -> Inspection {
    a.inspect(scope, &Selection::All, usize::MAX).unwrap()
}
fn changes(a: &Analysis) -> Details {
    a.inspect(&Scope::Full, &Selection::Changes, usize::MAX)
        .unwrap()
        .details
}
fn proof(a: &Analysis, opts: ProofOptions) -> Inspection {
    a.assess(&Scope::Full, &ClaimRequest::All, opts)
        .unwrap()
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap()
}
fn same(a: &Inspection, b: &Inspection) -> bool {
    a == b
}
