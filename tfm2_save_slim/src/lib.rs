//! 0.8.1: 설정이 바뀔 때마다 게임이 모든 패치에 수치 전체를 한 벌씩 붙이는 것(0x161ff60)을 필요한 만큼으로 줄인다.
//!
//! 경기는 (패치, 번호)로 수치를 가리킨다. 번호 k < 개수 = 기록 k, k == 개수 = 지금 값.
//!  1) 서버 틱 한 번 안에서 이어지는 쓰기는 그 사이에 경기가 없으므로 첫 기록만 필요하다 → 나머지는 부르지 않는다.
//!  2) 지금 패치가 아닌 패치는 새 경기가 없으므로, 지나간 뒤 한 번만 남기면 된다 → 그다음부터 붙은 것은 도로 뺀다.
mod hook;
use mod_api_stable::{declare_stable_mod, StableHost, StableMod, StableServerCtx, StableServerExtension, ServerCtxV1};
use std::collections::BTreeSet;
use std::sync::{atomic::{AtomicUsize, Ordering::SeqCst}, Mutex};

const PUSH: usize = 0x161ff60; // (DB, 지도 바뀜, 아이템 바뀜)
/// 앞 12바이트(push 8개)만 옮긴다. 그 뒤 mov eax 는 스택 크기라 되돌아가는 점프(rax 사용)보다 뒤에 있어야 한다.
const PUSH_HEAD: [u8; 17] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0xb8, 0xd8, 0xb2, 0x01, 0x00];
const DROP: usize = 0x155bb00; // 기록 한 줄 해제
const DROP_HEAD: [u8; 16] = [0x55, 0x56, 0x48, 0x83, 0xec, 0x38, 0x48, 0x8d, 0x6c, 0x24, 0x30, 0x48, 0xc7, 0x45, 0x00, 0xfe];
const DB_CTRL: usize = 0x199e8; const DB_ITEMS: usize = 0x19a00; const DB_VER: usize = 105800;
const ROW: usize = 37016; const REC: usize = 49392;
const KEY: &str = "closed_versions";

type Push = unsafe extern "system" fn(usize, u8, u8) -> u8;
type Drop1 = unsafe extern "system" fn(usize);
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct St { burst: Option<(usize, String, u8, u8)>, pending: Option<(usize, Vec<(String, usize)>)>, closed: BTreeSet<String>, dirty: bool, seen: u32, skipped: u32, popped: u32 }
static ST: Mutex<St> = Mutex::new(St { burst: None, pending: None, closed: BTreeSet::new(), dirty: false, seen: 0, skipped: 0, popped: 0 });
fn st() -> std::sync::MutexGuard<'static, St> { ST.lock().unwrap_or_else(|e| e.into_inner()) }

unsafe fn rd(p: usize) -> usize { (p as *const usize).read_unaligned() }

/// 패치 표의 (버전, 줄 끝 주소)
unsafe fn rows(db: usize) -> Vec<(String, usize)> {
    let (ctrl, n) = (rd(db + DB_CTRL), rd(db + DB_ITEMS));
    let mut v = Vec::with_capacity(n.min(4096)); let mut i = 0;
    while v.len() < n && n < 4096 {
        if *((ctrl + i) as *const u8) & 0x80 == 0 {
            let end = ctrl - i * ROW; let (p, l) = (rd(end - 37008), rd(end - 37000));
            if l > 64 { return vec![]; }
            v.push((String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, l)).into_owned(), end));
        }
        i += 1;
    }
    v
}

unsafe extern "system" fn push(db: usize, map: u8, item: u8) -> u8 {
    let next: Push = std::mem::transmute(NEXT.load(SeqCst));
    let cur = format!("{}.{}.{}", rd(db + DB_VER), rd(db + DB_VER + 8), rd(db + DB_VER + 16));
    {
        let mut s = st(); s.seen += 1;
        if let Some((d, v, m, i)) = &s.burst {
            if *d == db && *v == cur && *m >= map && *i >= item { s.skipped += 1; return 1; }
        }
    }
    let before = rows(db);
    let r = next(db, map, item);
    // 지금 패치를 표에서 못 찾으면 읽는 자리가 틀린 것이므로 아무것도 줄이지 않는다
    if !before.iter().any(|x| x.0 == cur) { return r; }
    let mut s = st();
    if item != 0 && map == 0 { // 지나간 패치에 붙은 줄은 다음 틱에서 남길지 뺄지 정한다(저장된 목록을 읽은 뒤)
        let l = rows(db).into_iter().filter(|x| x.0 != cur).map(|(v, end)| (v, rd(end - 56))).collect();
        s.pending = Some((db, l));
    }
    if s.closed.remove(&cur) { s.dirty = true; }
    let (m, i) = match &s.burst { Some((d, v, m, i)) if *d == db && *v == cur => (*m, *i), _ => (0, 0) };
    s.burst = Some((db, cur, m | map, i | item));
    r
}

/// 이 콜백이 다루는 DB 주소 (서버 문맥 +16)
unsafe fn db_of(c: &StableServerCtx<'_>) -> usize {
    let raw = *(c as *const _ as *const *const ServerCtxV1);
    let p = (*raw).state as usize; if p == 0 { 0 } else { rd(p + 16) }
}

/// 지나간 패치: 이미 남긴 적이 있으면 방금 붙은 줄을 빼고, 처음이면 남기고 적어 둔다
unsafe fn settle(s: &mut St, now: usize) {
    let Some((db, l)) = s.pending.take() else { return };
    if db != now { return; } // 끝난 세션의 것
    let drop1: Drop1 = std::mem::transmute(hook::exe_base() + DROP);
    let table = rows(db);
    for (v, n) in l {
        let Some(&(_, end)) = table.iter().find(|x| x.0 == v) else { continue };
        if n == 0 || rd(end - 56) != n { continue; }
        if n >= 2 && s.closed.contains(&v) {
            ((end - 56) as *mut usize).write_unaligned(n - 1);
            drop1(rd(end - 64) + (n - 1) * REC); s.popped += 1;
        } else if s.closed.insert(v) { s.dirty = true; }
    }
}

struct Srv;
impl Srv {
    fn tick(&self, c: &mut StableServerCtx<'_>) {
        let mut s = st(); s.burst = None; unsafe { settle(&mut s, db_of(c)); }
        if s.dirty { let t = s.closed.iter().cloned().collect::<Vec<_>>().join(","); s.dirty = !c.save_set_string(KEY, &t); }
        if s.seen > 0 { eprintln!("[save_slim] changes={} skipped={} removed={}", s.seen, s.skipped, s.popped); s.seen = 0; s.skipped = 0; s.popped = 0; }
    }
}
impl StableServerExtension for Srv {
    fn on_server_start(&self, c: &mut StableServerCtx<'_>) {
        let t = c.save_get_string(KEY).unwrap_or_default();
        { let mut s = st(); s.closed = t.split(',').filter(|x| !x.is_empty()).map(Into::into).collect(); s.dirty = false; }
        self.tick(c);
    }
    fn before_management_tick(&self, c: &mut StableServerCtx<'_>) { self.tick(c); }
    fn after_management_tick(&self, c: &mut StableServerCtx<'_>) { self.tick(c); }
}

fn init(_: &StableHost) -> StableMod {
    unsafe {
        let ok = std::slice::from_raw_parts((hook::exe_base() + DROP) as *const u8, 16) == DROP_HEAD
            && std::slice::from_raw_parts((hook::exe_base() + PUSH + 12) as *const u8, 5) == &PUSH_HEAD[12..];
        if !ok { eprintln!("[save_slim] off: game code differs"); }
        else { match hook::install(PUSH, &PUSH_HEAD[..12], push as *const () as usize) {
            Ok((n, how)) => { NEXT.store(n, SeqCst); eprintln!("[save_slim] on ({how})"); }
            Err(e) => eprintln!("[save_slim] off: {e}"),
        } }
    }
    let mut d = StableMod::new("tfm2_save_slim"); d.set_server_extension(Srv); d
}
declare_stable_mod!(init);
