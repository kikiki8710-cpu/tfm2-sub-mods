//! 세이브(0.8.1) 안의 "바꾸기 전 수치 기록" 중 어떤 경기도 가리키지 않는 것을 지운다.
//!
//! 패치 표: [개수][버전 글자][u64 2][지금 값][기록 개수 n][기록 0..n] ...
//! 경기   : [버전][번호][버전][번호] — 번호 k < n 이면 기록 k, k == n 이면 지금 값.
//! 형식이 조금이라도 예상과 다르면 그 버전은 건드리지 않거나 통째로 거절한다.
use flate2::{read::GzDecoder, write::GzEncoder, Compression, Crc};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};

pub struct Save { pub head: Vec<u8>, pub body: Vec<u8> }

fn q(b: &[u8], p: usize) -> Option<u64> { b.get(p..p + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap())) }

pub fn open(d: &[u8]) -> Result<Save, String> {
    if d.len() < 40 || &d[..4] != b"TFM2" || d[4] != 5 { return Err("not a 0.8.1 save (header)".into()); }
    let g = d.windows(3).take(1 << 16).position(|w| w == [0x1f, 0x8b, 8]).ok_or("no compressed data")?;
    if q(d, 13) != Some((d.len() - g) as u64) { return Err("length field does not match".into()); }
    let mut c = Crc::new(); c.update(&d[g..]);
    if c.sum().to_le_bytes() != d[21..25] { return Err("checksum does not match (broken file?)".into()); }
    let mut body = Vec::new();
    GzDecoder::new(&d[g..]).read_to_end(&mut body).map_err(|e| format!("decompress: {e}"))?;
    Ok(Save { head: d[..g].to_vec(), body })
}

struct Hit { at: usize, end: usize, ver: String, val: u64 }

fn version_at(b: &[u8], p: usize) -> Option<usize> {
    let n = *b.get(p)? as usize;
    if !(8..=12).contains(&n) || b.get(p + 1..p + 8)? != [0; 7] { return None; }
    let s = b.get(p + 8..p + 8 + n)?;
    if &s[..2] != b"20" || s[4] != b'.' { return None; }
    let mut it = s.split(|c| *c == b'.');
    let ok = it.clone().count() == 3 && it.all(|t| !t.is_empty() && t.iter().all(u8::is_ascii_digit));
    ok.then_some(p + 8 + n)
}

fn hits(b: &[u8]) -> Vec<Hit> {
    let mut v = Vec::new(); let mut p = 0;
    while p + 24 < b.len() {
        if b[p + 8] == b'2' { if let Some(e) = version_at(b, p) {
            if let Some(val) = q(b, e) { v.push(Hit { at: p, end: e, ver: String::from_utf8_lossy(&b[p + 8..e]).into(), val }); }
            p = e; continue;
        } }
        p += 1;
    }
    v
}

/// 버전 글자 바로 뒤의 수가 "번호"가 아니라 글자 길이이거나 글자 목록의 개수인가
fn is_text(b: &[u8], at: usize, val: u64) -> bool {
    let pr = |s: &[u8]| s.iter().all(|c| (0x20..0x7f).contains(c) || *c >= 0x80);
    if b.get(at + 8..at + 8 + val as usize).map_or(false, |s| pr(s)) { return true; }
    match q(b, at + 8) {
        Some(l @ 1..=64) => version_at(b, at + 8).is_none() && b.get(at + 16..at + 16 + l as usize).map_or(false, |s| pr(s)),
        _ => false,
    }
}

/// 지금 값에만 있고 기록에는 없는 챔피언 명단(글자 목록)의 길이
fn roster(b: &[u8], from: usize, to: usize) -> usize {
    let mut best = (0, 0);
    let mut p = from;
    while p + 8 <= to {
        let n = q(b, p).unwrap();
        if (5..=5000).contains(&n) {
            let mut e = p + 8; let mut i = 0;
            while i < n {
                let Some(l @ 1..=64) = q(b, e) else { break };
                let z = e + 8 + l as usize;
                if z > to || !b[e + 8..z].iter().all(|c| c.is_ascii_graphic()) { break; }
                e = z; i += 1;
            }
            if i == n && n > best.0 { best = (n, e - p); }
        }
        p += 1;
    }
    best.1
}

struct Entry { ver: String, count_at: usize, rows: Vec<(usize, usize)>, data: usize }

#[derive(Default, Debug)]
pub struct Report { pub rows: usize, pub removed: usize, pub refs: usize, pub skipped: Vec<String>, pub before: usize, pub after: usize }

pub struct Plan { cuts: Vec<(usize, usize)>, sets: BTreeMap<usize, u64>, pub report: Report }

/// 기록의 첫머리(경기 규칙 값)처럼 생겼는가: 형식 번호가 같고, 시간 둘은 1초~, 나머지 넷은 작은 수
fn rule_like(b: &[u8], p: usize, key: &[u8]) -> bool {
    b[p..p + 8] == key[..8] && (1..3).all(|i| (1_000..1_000_000_000).contains(&q(b, p + i * 8).unwrap()))
        && (3..7).all(|i| q(b, p + i * 8).unwrap() < 1_000_000)
}

/// [기록 수][0][첫머리]… 를 찾는다. 적힌 기록 수와 찾은 수가 맞을 때만 돌려준다 (마지막 표는 뒤에 딴 것이 더 있을 수 있다)
fn find(b: &[u8], from: usize, lim: usize, last: bool, hit: impl Fn(usize) -> bool) -> Option<(usize, Vec<usize>)> {
    let mut h = Vec::new(); let mut p = from;
    while p + 56 <= lim { if q(b, p - 8) == Some(0) && b[p] != 0 && hit(p) { h.push(p); p += 56 } else { p += 1 } }
    let c = h.first()? - 16; let n = q(b, c)? as usize;
    if c < from || n == 0 || n > h.len() || (!last && n != h.len()) { return None; }
    h.truncate(n);
    h.windows(2).all(|w| w[1] - w[0] >= 50_000).then_some((c, h))
}

pub fn plan(b: &[u8]) -> Result<Plan, String> {
    let h = hits(b);
    // 경기의 [버전][번호][버전][번호] 쌍은 번호가 2 여도 패치 표가 아니다
    let pair = |j: usize| h.get(j + 1).map_or(false, |y| y.at == h[j].end + 8) || (j > 0 && h[j - 1].end + 8 == h[j].at);
    let two: Vec<&Hit> = (0..h.len()).filter(|&j| h[j].val == 2 && !pair(j) && h[j].end + 64 <= b.len() && rule_like(b, h[j].end + 8, &b[h[j].end + 8..h[j].end + 16])).map(|j| &h[j]).collect();
    // 패치 소식 글의 [버전][새 챔피언 수]도 같은 꼴이라, 뒤에 경기 규칙이 오는 것만 본다
    // 패치 표 = 앞 칸의 개수만큼 이어지고 간격이 50KB 를 넘는 첫 묶음
    let i = (0..two.len()).find(|&i| {
        let n = q(b, two[i].at.wrapping_sub(8)).unwrap_or(0) as usize;
        n >= 1 && i + n <= two.len() && (n > 1 || b.len() - two[i].at > 50_000)
            && two[i..i + n].windows(2).all(|w| w[1].at - w[0].at > 50_000)
            && two[i..i + n].iter().map(|x| &x.ver).collect::<BTreeSet<_>>().len() == n
    }).ok_or("patch table not found")?;
    let n = q(b, two[i].at - 8).unwrap() as usize;
    let tab = &two[i..i + n];
    let (t0, tlast) = (tab[0].at, tab[n - 1].at);

    let mut es: Vec<Entry> = Vec::new(); let mut skipped = Vec::new();
    for (k, t) in tab.iter().enumerate() {
        let d0 = t.end + 8; let end = tab.get(k + 1).map(|x| x.at);
        let key = &b[d0..d0 + 56]; let lim = end.unwrap_or(b.len());
        let (from, last) = (d0 + 56, end.is_none());
        // 지금 값과 첫머리(경기 규칙)가 같은 자리로 먼저 찾고, 규칙이 도중에 바뀌어 안 맞으면 규칙처럼 생긴 자리로 찾는다
        let Some((c, heads)) = find(b, from, lim, last, |p| &b[p..p + 56] == key).or_else(|| find(b, from, lim, last, |p| rule_like(b, p, key))) else {
            // 기록이 0개면 다음 패치 바로 앞이 그 개수 0 이다
            if end.map_or(false, |e| q(b, e - 8) != Some(0)) { skipped.push(t.ver.clone()); }
            continue;
        };
        let cnt = heads.len();
        // 마지막 표의 마지막 기록은 끝을 모르므로 (s, 0) 으로 두고 늘 남긴다
        let rows = (0..cnt).map(|j| (heads[j] - 8, if j + 1 < cnt { heads[j + 1] - 8 } else { end.unwrap_or(0) })).collect();
        es.push(Entry { ver: t.ver.clone(), count_at: c, rows, data: c - d0 - roster(b, d0, c) });
    }

    let mut plan = Plan { cuts: vec![], sets: BTreeMap::new(), report: Report { skipped, before: b.len(), ..Default::default() } };
    for e in &es {
        let cnt = e.rows.len() as u64;
        // 가리키는 번호 모으기: 표 앞쪽, [버전][번호] 두 쌍이 붙어 있는 것만 번호로 본다
        let mut refs: Vec<(usize, u64)> = Vec::new(); let mut odd = None;
        for (j, x) in h.iter().enumerate() {
            if x.ver != e.ver || x.val > cnt || (x.at >= t0 && x.at <= tlast) { continue; }
            if x.at > tlast { if x.val != 0 && x.val != 2 && !is_text(b, x.end, x.val) { odd = Some(x.at); } continue; }
            if pair(j) { refs.push((x.end, x.val)); } else if x.val != 0 && !is_text(b, x.end, x.val) { odd = Some(x.at); }
        }
        if let Some(at) = odd { plan.report.skipped.push(format!("{} (unknown reference @{at})", e.ver)); continue; }
        // 기록 종류: 아이템 표가 든 것 / 안 든 것 / 모르는 것
        let kind: Vec<u8> = e.rows.iter().map(|&(s, z)| {
            let t = s + 8 + e.data;
            match b.get(t..t + 2) { _ if z == 0 => 9, Some([0, 1]) if t + 1000 < z => 1, Some([0, 0]) if t + 2 == z => 0, _ => 9 }
        }).collect();
        let mut keep = vec![false; e.rows.len()];
        keep[0] = true;
        for k in 0..kind.len() { if kind[k] == 9 { keep[k] = true; } }
        for &(_, v) in &refs { if v < cnt { keep[v as usize] = true; } }
        // 아이템 표가 없는 기록은 게임이 그 뒤쪽 기록에서 찾아 쓰므로 뒤의 첫 이웃도 남긴다
        for k in 0..kind.len() { if keep[k] && kind[k] != 1 {
            if let Some(j) = (k + 1..kind.len()).find(|&j| kind[j] == 1) { keep[j] = true; }
        } }
        let mut idx = Vec::new(); let mut m = 0u64;
        for k in &keep { idx.push(m); if *k { m += 1; } }
        idx.push(m);
        plan.report.rows += keep.len(); plan.report.refs += refs.len(); plan.report.removed += keep.len() - m as usize;
        if m == cnt { continue; }
        plan.sets.insert(e.count_at, m);
        for (at, v) in refs { plan.sets.insert(at, idx[v as usize]); }
        for (k, r) in e.rows.iter().enumerate() { if !keep[k] { plan.cuts.push(*r); } }
    }
    plan.cuts.sort();
    plan.report.after = b.len() - plan.cuts.iter().map(|c| c.1 - c.0).sum::<usize>();
    Ok(plan)
}

/// 고친 본문을 차례로 내보낸다
pub fn emit(b: &[u8], p: &Plan, out: &mut dyn Write) -> std::io::Result<()> {
    let mut ev: Vec<(usize, usize, Option<u64>)> = p.cuts.iter().map(|c| (c.0, c.1, None)).collect();
    ev.extend(p.sets.iter().map(|(a, v)| (*a, a + 8, Some(*v)))); ev.sort();
    let mut at = 0;
    for (s, z, v) in ev {
        assert!(s >= at); out.write_all(&b[at..s])?;
        if let Some(v) = v { out.write_all(&v.to_le_bytes())?; }
        at = z;
    }
    out.write_all(&b[at..])
}

pub fn pack(s: &Save, p: &Plan) -> std::io::Result<Vec<u8>> {
    let mut z = GzEncoder::new(Vec::new(), Compression::new(6));
    emit(&s.body, p, &mut z)?; let z = z.finish()?;
    let mut c = Crc::new(); c.update(&z);
    let mut o = s.head.clone();
    o[13..21].copy_from_slice(&(z.len() as u64).to_le_bytes()); o[21..25].copy_from_slice(&c.sum().to_le_bytes());
    o.extend(z); Ok(o)
}
