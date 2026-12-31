//! transfer — 고른 단계(기본/낮게/높게)를 파일로 내보내고 다른 세이브에서 가져온다(2026-12-31 · 유저 요청).
//! 파일 = 모드 폴더 `detail_tactics_export.txt`(전 세이브 공통 · BOM 없는 UTF-8). 본문은 세이브 저장 형식과 같다
//! (`v1` 다음 줄마다 "<전술 id> <칸 6개>"). `#` 줄은 설명. 낮게/높게의 실제 숫자는 detail_tactics_values.cfg 몫이라 넣지 않는다.
//! 덮어쓰기 전 파일은 `.bak` 으로 한 벌 남긴다.
use crate::tactics::{self, N, TACTICS};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const FILE_NAME: &str = "detail_tactics_export.txt";
const HEADER: &str = "v1";
const MAX_BYTES: u64 = 256 * 1024;
static DIR: OnceLock<PathBuf> = OnceLock::new();

pub type Draft = [[u8; 6]; N];
#[derive(Debug, PartialEq)]
pub enum Error { Missing, Format, Io }
#[derive(Debug)]
pub struct Parsed { pub draft: Draft, pub count: usize, pub skipped: usize }

pub fn init(mod_dir: &Path) { let _ = DIR.set(mod_dir.to_path_buf()); }

/// 기본이 아닌 전술만 적는다. 반환 = (본문, 적은 전술 수).
fn write_text(draft: &Draft) -> (String, usize) {
    let mut s = format!("# Detail Tactics export. Columns: Top Jungle Mid Bottom Support Team / 0 = Default, 1 = Low (or Off), 2 = High\n{HEADER}\n");
    let mut n = 0;
    for (d, cols) in TACTICS.iter().zip(draft) {
        if cols.iter().all(|c| *c == 0) { continue; }
        s.push_str(d.id);
        for c in cols { s.push_str(&format!(" {c}")); }
        s.push('\n');
        n += 1;
    }
    (s, n)
}

/// 적히지 않은 전술은 기본. 모르는 전술·잘못된 줄은 건너뛰고 센다. `v1` 줄이 없으면 이 모드 파일이 아니다.
fn parse(txt: &str) -> Result<Parsed, Error> {
    let mut lines = txt.trim_start_matches('\u{feff}').lines()
        .map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty());
    if lines.next() != Some(HEADER) { return Err(Error::Format); }
    let mut out = Parsed { draft: [[0; 6]; N], count: 0, skipped: 0 };
    for line in lines {
        let mut it = line.split_whitespace();
        let t = it.next().and_then(tactics::index_of);
        let cols: Option<Vec<u8>> = it.map(|x| x.parse().ok()).collect();
        match (t, cols) {
            (Some(t), Some(cols)) if cols.len() == 6 && cols.iter().all(|c| *c <= tactics::max_level(t)) => {
                if out.draft[t] == [0; 6] { out.count += 1; }
                out.draft[t].copy_from_slice(&cols);
            }
            _ => out.skipped += 1,
        }
    }
    Ok(out)
}

fn export_to(dir: &Path, draft: &Draft) -> Result<usize, Error> {
    let path = dir.join(FILE_NAME);
    let (body, n) = write_text(draft);
    let tmp = dir.join(format!("{FILE_NAME}.tmp"));
    std::fs::write(&tmp, body).map_err(|_| Error::Io)?;
    if path.exists() { std::fs::copy(&path, dir.join(format!("{FILE_NAME}.bak"))).map_err(|_| Error::Io)?; }
    std::fs::rename(&tmp, &path).map_err(|_| Error::Io)?;
    Ok(n)
}
fn import_from(dir: &Path) -> Result<Parsed, Error> {
    let path = dir.join(FILE_NAME);
    let meta = std::fs::metadata(&path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Error::Missing } else { Error::Io })?;
    if meta.len() > MAX_BYTES { return Err(Error::Format); }
    let bytes = std::fs::read(&path).map_err(|_| Error::Io)?;
    parse(&String::from_utf8(bytes).map_err(|_| Error::Format)?)
}
pub fn export(draft: &Draft) -> Result<usize, Error> { export_to(DIR.get().ok_or(Error::Io)?, draft) }
pub fn import() -> Result<Parsed, Error> { import_from(DIR.get().ok_or(Error::Io)?) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_level_round_trips_through_the_file() {
        let dir = std::env::temp_dir().join(format!("dt_transfer_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(import_from(&dir).unwrap_err(), Error::Missing);
        let mut draft: Draft = [[0; 6]; N];
        for t in 0..N { for c in 0..6 { draft[t][c] = ((t + c) % 3) as u8 % (tactics::max_level(t) + 1); } }
        let n = export_to(&dir, &draft).unwrap();
        let p = import_from(&dir).unwrap();
        assert_eq!((p.draft, p.count, p.skipped), (draft, n, 0));
        // 전부 기본도 정상 파일이고, 앞 파일은 .bak 으로 남는다
        assert_eq!(export_to(&dir, &[[0; 6]; N]).unwrap(), 0);
        let p = import_from(&dir).unwrap();
        assert_eq!((p.draft, p.count), ([[0; 6]; N], 0));
        let bak = dir.join(format!("{FILE_NAME}.bak"));
        assert_eq!(parse(&std::fs::read_to_string(&bak).unwrap()).unwrap().draft, draft);
        for f in [dir.join(FILE_NAME), bak] { std::fs::remove_file(f).unwrap(); }
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn bad_input_is_skipped_or_refused() {
        let hp = tactics::index_of("combat_retreat_hp").unwrap();
        let p = parse("\u{feff}# note\r\nv1\r\ncombat_retreat_hp 1 2 0 0 0 0\r\nnope 1 0 0 0 0 0\r\nbot_duo_partner 0 0 0 2 2 0\r\ncombat_retreat_hp 1 0\r\n").unwrap();
        assert_eq!((p.draft[hp], p.count, p.skipped), ([1, 2, 0, 0, 0, 0], 1, 3));
        assert_eq!(parse("").unwrap_err(), Error::Format);
        assert_eq!(parse("combat_retreat_hp 1 0 0 0 0 0").unwrap_err(), Error::Format);
        assert_eq!(parse(&format!("v1\n{} 1 0 0 0 0 0", tactics::RETIRED[0])).unwrap().skipped, 1);
    }
}
