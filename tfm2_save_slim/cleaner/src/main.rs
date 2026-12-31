//! 시험용 명령줄: [--check] 파일...
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect(); let mut bad = 0;
    for f in a.iter().filter(|x| !x.starts_with("--")) {
        let p = std::path::Path::new(f);
        if a[0] == "--check" { let r = cleaner::check(p); bad |= r.is_err() as i32; println!("{f}: {r:?}"); }
        else { match cleaner::clean(p) { Ok(None) => println!("{f}: nothing"), Ok(Some(d)) => println!("{f}: {} -> {} backup {}", d.before, d.after, d.backup.display()), Err(e) => { bad = 1; println!("{f}: ERR {e}") } } }
    }
    std::process::exit(bad);
}
