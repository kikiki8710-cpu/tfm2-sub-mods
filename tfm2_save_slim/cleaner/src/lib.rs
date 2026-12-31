pub mod slim;
use std::path::{Path, PathBuf};
use slim::Report;

pub struct Info { pub team: String, pub date: String, pub size: u64 }
pub struct Done { pub before: u64, pub after: u64, pub backup: PathBuf }

pub fn save_dir() -> PathBuf { PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("TeamSamoyed").join("TeamfightManager2").join("data") }

/// 앞머리만 읽는다: 팀 이름·게임 날짜
pub fn info(p: &Path) -> Option<Info> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?; let size = f.metadata().ok()?.len();
    let mut h = vec![0u8; 512.min(size as usize)]; f.read_exact(&mut h).ok()?;
    if h.len() < 40 || &h[..4] != b"TFM2" { return None; }
    let n = h[34] as usize;
    let team = h.get(35..35 + n).and_then(|s| std::str::from_utf8(s).ok()).filter(|s| !s.is_empty() && !s.chars().any(char::is_control)).unwrap_or("?").to_string();
    let (y, m, d) = (u16::from_le_bytes([h[25], h[26]]), h[27], h[28]);
    let date = if (1..=12).contains(&m) && (1..=31).contains(&d) { format!("{y}.{m:02}.{d:02}") } else { "?".into() };
    Some(Info { team, date, size })
}

/// 저장한 때 (이 컴퓨터 시각)
pub fn saved_at(p: &Path) -> String {
    use std::os::windows::fs::MetadataExt;
    #[link(name = "kernel32")] extern "system" { fn FileTimeToSystemTime(f: *const u64, s: *mut [u16; 8]) -> i32; fn SystemTimeToTzSpecificLocalTime(z: *const u8, u: *const [u16; 8], l: *mut [u16; 8]) -> i32; }
    let Ok(m) = std::fs::metadata(p) else { return "-".into() };
    let (t, mut u, mut l) = (m.last_write_time(), [0u16; 8], [0u16; 8]);
    unsafe { if FileTimeToSystemTime(&t, &mut u) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) == 0 { return "-".into(); } }
    format!("{}-{:02}-{:02} {:02}:{:02}", l[0], l[1], l[3], l[4], l[5])
}

pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut l: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter(|e| { let n = e.file_name().to_string_lossy().to_string(); n.starts_with("save_") && n.ends_with(".data") })
        .map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path())).collect();
    l.sort_by(|a, b| b.0.cmp(&a.0)); l.into_iter().map(|x| x.1).collect()
}

pub fn game_running() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("tasklist").args(["/FI", "IMAGENAME eq TeamfightManager2.exe", "/NH"]).creation_flags(0x0800_0000).output()
        .map_or(false, |o| String::from_utf8_lossy(&o.stdout).contains("TeamfightManager2"))
}

/// 풀어 놓을 메모리가 있는지 (gzip 끝 4바이트 = 풀린 크기)
fn room(raw: &[u8]) -> Result<(), String> {
    #[repr(C)] struct M { len: u32, load: u32, v: [u64; 7] }
    #[link(name = "kernel32")] extern "system" { fn GlobalMemoryStatusEx(m: *mut M) -> i32; }
    let mut m = M { len: 64, load: 0, v: [0; 7] };
    if raw.len() < 40 || unsafe { GlobalMemoryStatusEx(&mut m) } == 0 { return Ok(()); }
    let mut n = u32::from_le_bytes(raw[raw.len() - 4..].try_into().unwrap()) as u64;
    while n < raw.len() as u64 { n += 1 << 32; }
    // Vec 가 커질 때 옛것과 새것이 함께 있으므로 넉넉히 3배
    if n * 3 > m.v[3] { return Err(format!("NOMEM {}", (n * 3) >> 20)); }
    Ok(())
}

pub fn check(p: &Path) -> Result<Report, String> {
    let raw = std::fs::read(p).map_err(|e| e.to_string())?; room(&raw)?;
    let s = slim::open(&raw)?; drop(raw); Ok(slim::plan(&s.body)?.report)
}

/// 정리한다. 정리본을 다시 열어 검사하고 원본을 백업한 다음에만 바꿔 넣는다. Ok(None) = 정리할 것 없음
pub fn clean(p: &Path) -> Result<Option<Done>, String> {
    let e = |e: std::io::Error| e.to_string();
    let raw = std::fs::read(p).map_err(e)?; room(&raw)?;
    let time = std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let s = slim::open(&raw)?; let pl = slim::plan(&s.body)?;
    if pl.report.removed == 0 { return Ok(None); }
    let new = slim::pack(&s, &pl).map_err(e)?; let r = pl.report; drop(s.body);
    let s2 = slim::open(&new).map_err(|x| format!("CHECK {x}"))?; let r2 = slim::plan(&s2.body).map_err(|x| format!("CHECK {x}"))?.report;
    if s2.body.len() != r.after || r2.removed != 0 || r2.refs != r.refs || r2.rows != r.rows - r.removed || r2.skipped != r.skipped { return Err(format!("CHECK result {r:?} -> {r2:?} len {}", s2.body.len())); }
    let dir = p.parent().unwrap_or(Path::new(".")).join("cleaner_backup"); std::fs::create_dir_all(&dir).map_err(e)?;
    let name = p.file_name().ok_or("name")?.to_string_lossy().to_string();
    let backup = (0..).map(|i| dir.join(if i == 0 { format!("{name}.original") } else { format!("{name}.original{i}") })).find(|b| !b.exists()).unwrap();
    std::fs::copy(p, &backup).map_err(e)?;
    if std::fs::read(&backup).map_err(e)? != raw { let _ = std::fs::remove_file(&backup); return Err("CHANGED".into()); }
    let tmp = p.with_extension("cleaning"); std::fs::write(&tmp, &new).map_err(e)?;
    if let (Some(t), Ok(f)) = (time, std::fs::File::options().write(true).open(&tmp)) { let _ = f.set_modified(t); }
    if game_running() || std::fs::read(p).map_err(e)? != raw { let _ = std::fs::remove_file(&tmp); return Err("CHANGED".into()); }
    std::fs::rename(&tmp, p).map_err(e)?;
    Ok(Some(Done { before: raw.len() as u64, after: new.len() as u64, backup }))
}
