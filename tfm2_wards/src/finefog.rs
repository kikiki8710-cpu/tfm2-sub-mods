//! v0.2.2 (12-12 · 게임 0.8.0 정식) 협곡 세밀 안개에 와드 시야 넣기 — 유저 「그 협곡이 와드를 밝히는 지점 한번 봐갖고 우리 와드도 끼워 넣을 수 있게 하자」.
//! 근거(REPORT tfm2_wards\RE\2026-12-12_협곡-세밀안개-경로.md · 1호기 실행 중 메모리 + 협곡 dll 디스어셈):
//!   게임 화면 안개 = 격자 함수(0x3540d00)가 만든 30×30 표를 「안개 그리기 명령」(태그 0x800000000000000b · 넓이 +0x30 · 높이 +0x34 ·
//!   자료 Vec cap +0x08 / ptr +0x10 / len +0x18 · 화면 사각형 +0x38/+0x3c/+0x40)에 복사해 그리기 목록에 넣는다
//!   (본화면 0x3541fa2 = memcpy(목록[rbp+0x9d0] + i*0xd0, 명령, 0xd0) · 미니맵 0x3545e95 = 목록[rbp+0xad8] + i*0xe8 · 명령은 그 +0x18).
//!   협곡은 그 두 call 을 자기 함수(fine_fog_main/mini)로 바꿔, 넣은 직후 명령의 30×30 자료를 297×296 세밀 자료로 갈아 끼운다
//!   (한 화소 = 지도 1,937,454/296 = 6545.45 · 가로는 반 화소 왼쪽으로 · 자료는 협곡 자체 세밀 시야) → 30×30 표에 넣은 와드(fog.rs)가 버려진다.
//! 그래서 협곡이 세밀 시야를 만들 때 쓰는 「시야원 목록」에 와드를 넣는다(v0.2.3~ · 부시·벽은 협곡이 직접 막음).
//!   그 call 바로 뒤(0x396b053 · 0x396f1b3 — 협곡이 안 건드리는 자리)에 거는 훅은 이제 「협곡 안개를 만드는 스레드에서 한 번 설치」하는 방아쇠로만 쓴다.
//! ⚠v0.2.8(12-31): 협곡 dll 안 자리는 주소를 박지 않고 켤 때마다 명령 모양으로 찾는다(협곡이 갱신될 때마다 주소가 밀림:
//!   12월 중순 판 0x7841a → 12-29 판 0x68d3a → 0.8.1 판(0.1.107) 0x67b6a). 못 찾으면 화면 안개는 협곡 그대로 둔다 —
//!   v0.2.7 까지의 폴백(칸 단위로 세밀 자료에 칠하기)은 안개가 네모나게 뚫려 「맵이 깨진다」는 제보를 받아 없앴다.
use std::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed};

const SITE_MAIN: usize = 0x396b053;
const SITE_MINI: usize = 0x396f1b3;
/// 본화면: inc rsi ; mov [rbp+0x9e8],rsi — 덮는 건 이 10바이트뿐.
///   ⚠v0.2.7: 자리+10 은 게임이 안개를 건너뛸 때(데스매치 [GameView+0x158]==2 · 전부 보임 +0x15a) 바로 뛰어드는 곳이다
///   (0x396acbf·0x396accd → 0x396b05d · 0x396f04a·0x396f057 → 0x396f1bd). v0.2.6 까지는 17바이트를 덮어 그 점프가 우리 주소 한가운데로 떨어졌다.
const ORIG_MAIN: [u8; 10] = [0x48, 0xff, 0xc6, 0x48, 0x89, 0xb5, 0xe8, 0x09, 0x00, 0x00];
/// 미니맵: inc rsi ; mov [rbp+0xaf0],rsi
const ORIG_MINI: [u8; 10] = [0x48, 0xff, 0xc6, 0x48, 0x89, 0xb5, 0xf0, 0x0a, 0x00, 0x00];
const TAG: usize = 0x8000_0000_0000_000b;

pub static HOOKED: AtomicU8 = AtomicU8::new(0);

// ── v0.2.3 협곡 시야원 목록에 와드 넣기 (근거 = REPORT RE\2026-12-12_협곡-세밀안개-부시.md) ──
// 협곡 0x783a0 이 0x78660(&out, view, camera, map) 으로 시야원 목록 out = {cap, ptr, len, map, camera:u8} 을 받아 세밀 안개를 만든다.
// 시야원 한 개 0x30B: +0 x · +8 y (i64 지도 좌표) · +0x10 개체/효과 번호 · +0x18 반지름 · +0x20/+0x24 f32 x/1000·y/1000 · +0x28 종류 · +0x29 팀.
// 종류 1(강 성소) = 반지름 원 + 시야선(벽·부시) 검사(협곡 0x75e70 → 0x4dff0) → 와드를 종류 1 로 넣으면 협곡이 부시를 직접 막는다.
const SR_DLL: &str = "Summoner's Rift.dll";
/// 부르는 쪽(목록을 만드는 자리) 모양: mov rdi,rcx ; [lea rcx,[rsp+0x28] ; call 모으기 ; mov rbx,[rsp+0x28]] ; cmp rbx,-1 — 대괄호 15B 를 덮는다
const SR_HEAD: [u8; 9] = [0x48, 0x89, 0xcf, 0x48, 0x8d, 0x4c, 0x24, 0x28, 0xe8];
const SR_TAIL: [u8; 9] = [0x48, 0x8b, 0x5c, 0x24, 0x28, 0x48, 0x83, 0xfb, 0xff];
/// 모으는 함수 앞 0xa00 바이트 안에 있어야 하는 값: 지도 끝 0x1d902d · 강 성소 반지름 57273 · 개체 원소 0x298 · 개체 배열 +0x190
const SR_MARKS: [u32; 4] = [0x1d902d, 0xdfb9, 0x298, 0x190];

/// 협곡 dll 코드(text · 시작 RVA va)에서 (덮을 자리, 모으는 함수) RVA 를 찾는다. 딱 하나일 때만.
fn sr_find(text: &[u8], va: usize) -> Option<(usize, usize)> {
    let mut hit = None;
    for i in 0..text.len().saturating_sub(22) {
        if text[i..i + 9] != SR_HEAD || text[i + 13..i + 22] != SR_TAIL { continue; }
        let rel = i32::from_le_bytes(text[i + 9..i + 13].try_into().ok()?) as i64;
        let g = i as i64 + 13 + rel;
        if g < 0 || g as usize >= text.len() { continue; }
        let g = g as usize;
        let body = &text[g..(g + 0xa00).min(text.len())];
        if !SR_MARKS.iter().all(|m| body.windows(4).any(|w| w == &m.to_le_bytes()[..])) { continue; }
        if hit.is_some() { return None; }
        hit = Some((va + i + 3, va + g));
    }
    hit
}
/// 올라와 있는 dll 의 .text 를 (시작 RVA, 바이트) 로 읽는다
fn sr_text(base: usize) -> Option<(usize, Vec<u8>)> {
    let mut h = [0u8; 0x1000];
    if !crate::mem::read_buf(base, &mut h) { return None; }
    let d = |o: usize| h.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let pe = d(0x3c)?;
    let (n, opt) = (d(pe + 6)? & 0xffff, d(pe + 20)? & 0xffff);
    for k in 0..n {
        let s = pe + 24 + opt + k * 40;
        if h.get(s..s + 6)? != b".text\0" { continue; }
        let (size, va) = (d(s + 8)?, d(s + 12)?);
        if size == 0 || size > 0x400_0000 { return None; }
        let mut t = vec![0u8; size];
        return crate::mem::read_buf(base + va, &mut t).then_some((va, t));
    }
    None
}
/// 0 = 아직 · 1 = 설치됨 · 2 = 실패(화면 안개는 협곡 그대로)
pub static SR_HOOK: AtomicU8 = AtomicU8::new(0);
pub static SR_ADDED: AtomicU64 = AtomicU64::new(0);
static SR_LOGGED: AtomicUsize = AtomicUsize::new(0);
pub static SR_SIGHT: AtomicUsize = AtomicUsize::new(0);
/// 실제 롤: 투명 와드 시야 반지름 900 · 소환사의 협곡 한 변 약 14,870 (단위 = 롤 거리)
const LOL_WARD: f64 = 900.0;
const LOL_MAP: f64 = 14870.0;
/// 롤 비율 와드 반지름(칸) = 900 / 14,870 × 30칸 ≈ 1.816 — 화면(협곡 시야원)과 AI(칸 시야) 둘 다 이 값(wards.rs Eng::new)
pub fn lol_ward_cells() -> f64 { LOL_WARD / LOL_MAP * 30.0 }
/// 지금 맵이 협곡인가 = 협곡 dll 이 올라와 있고 칸 크기가 바닐라(32000)가 아님(경기 준비 때 read_grid 뒤에 부를 것)
pub fn sr_map() -> bool {
    let name: Vec<u16> = SR_DLL.encode_utf16().chain(std::iter::once(0)).collect();
    let loaded = unsafe { GetModuleHandleW(name.as_ptr()) } != 0;
    loaded && (crate::visor::cell_f() - 32000.0).abs() > 1.0
}

unsafe extern "win64" fn sr_inject(out: usize) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inject(out)));
}

static SR_OFF: AtomicU8 = AtomicU8::new(0);
static SR_TICK: AtomicUsize = AtomicUsize::new(0);
fn inject(out: usize) {
    // 시험 스위치: 모드 폴더에 srtest_off 파일이 있으면 넣지 않는다(같은 프레임 넣음/안 넣음 대조용 · 약 0.5초마다 확인)
    if SR_TICK.fetch_add(1, Relaxed) % 30 == 0 {
        let off = crate::mod_file("srtest_off").map_or(false, |p| p.exists()) as u8;
        if SR_OFF.swap(off, Relaxed) != off { crate::log(&format!("{{\"t\":\"srtest\",\"off\":{off}}}")); }
    }
    if SR_OFF.load(Relaxed) == 1 { return; }
    let mut h = [0u8; 0x28];
    if !crate::mem::read_buf(out, &mut h) { return; }
    let q = |o: usize| usize::from_le_bytes(h[o..o + 8].try_into().unwrap_or([0; 8]));
    let (cap, len, camera) = (q(0), q(0x10), h[0x20] as usize);
    if cap == usize::MAX || cap > 0x10000 || len > cap || camera > 2 { return; }
    let played = crate::fog::PLAYED_NOW.load(Relaxed);
    if played == usize::MAX { return; }
    let Ok(g) = crate::fog::VIEW.try_lock() else { return };
    let Some(v) = g.as_ref() else { return };
    let cell = crate::visor::cell_f();
    // v0.2.4 반지름 = 실제 롤 비율(협곡 = 롤 맵을 옮긴 것): 와드 시야 900 ÷ 롤 맵 한 변 약 14,870 × 이 맵 한 변(30칸 × 칸 크기)
    //   협곡 0.8.0 = 900/14870 × 1,937,454 ≈ 117,263(약 1.8칸). 대조: 협곡 챔피언 시야 = out+0x18 130,000 을 칸 맨해튼 3칸 마름모로 그림
    //   → 넓이 같은 원 ≈ 182,000 ≈ 롤 1350 의 맵 비율 175,895 — 챔피언·와드 비율도 롤과 비슷(12-12 RE §6).
    let sight = q(0x18);
    //   v0.2.4 이후: 반지름은 와드 엔진이 정한 값(협곡 + ward.sr_lol_ratio 면 롤 비율 1.816칸 · 아니면 설정 칸) × 칸 크기 — AI 칸 시야와 같은 반지름
    let r = (if v.radius < 0.0 { 3.3 } else { v.radius }) * cell;
    SR_SIGHT.store(sight, Relaxed);
    let mut add: Vec<[u8; 0x30]> = vec![];
    for i in 0..v.hist.len() {
        let (team, wc, s, e) = v.hist[i];
        if !(played >= s && played < e && team < 2 && (camera == 0 || team == camera - 1)) { continue; }
        let (x, y) = v.hist_pos.get(i).copied().unwrap_or_else(|| crate::wards::center(wc));
        if x < 4000 || y < 0 || x >= 0x1d902e || y >= 0x1d902e { continue; }
        let mut rec = [0u8; 0x30];
        rec[0..8].copy_from_slice(&(x as u64).to_le_bytes());
        rec[8..16].copy_from_slice(&(y as u64).to_le_bytes());
        rec[0x10..0x18].copy_from_slice(&(0x5741_5244_0000_0000u64 | i as u64).to_le_bytes()); // "WARD" + 번호(캐시 비교용)
        rec[0x18..0x20].copy_from_slice(&(r as u64).to_le_bytes());
        rec[0x20..0x24].copy_from_slice(&((x as f32) / 1000.0).to_le_bytes());
        rec[0x24..0x28].copy_from_slice(&((y as f32) / 1000.0).to_le_bytes());
        rec[0x28] = 1; rec[0x29] = team as u8;
        add.push(rec);
        if add.len() >= 64 { break; }
    }
    drop(g);
    if SR_LOGGED.fetch_add(1, Relaxed) < 2 || (!add.is_empty() && SR_LOGGED.load(Relaxed) < 6) {
        if !add.is_empty() { SR_LOGGED.fetch_add(1, Relaxed); }
        crate::log(&format!("{{\"t\":\"srview\",\"camera\":{camera},\"len\":{len},\"cap\":{cap},\"add\":{},\"champ_sight\":{sight},\"radius\":{},\"map_ratio_radius\":{}}}", add.len(), r as i64, (LOL_WARD / LOL_MAP * 1937454.0) as i64));
    }
    if add.is_empty() { return; }
    // 자리가 모자라면 늘린다: 협곡의 목록은 프로세스 힙에서 온다(Rust 기본 할당기) — 그 힙 것이 맞을 때만
    let need = len + add.len();
    let Some(mut p) = crate::mem::word(out + 8) else { return };
    if cap == 0 || p < 0x10000 { return; }
    if need > cap {
        let grown = unsafe {
            let heap = GetProcessHeap();
            if HeapValidate(heap, 0, p) == 0 { return; }
            HeapReAlloc(heap, 0, p, (need + 16) * 0x30)
        };
        if grown == 0 { return; }
        p = grown;
        if !crate::mem::write_buf(out + 8, &p.to_le_bytes()) || !crate::mem::write_buf(out, &(need + 16).to_le_bytes()) { return; }
    }
    if !crate::mem::write_buf(p + len * 0x30, &add.concat()) || !crate::mem::write_buf(out + 0x10, &need.to_le_bytes()) { return; }
    SR_ADDED.fetch_add(add.len() as u64, Relaxed);
}

/// 찾은 자리 15B → 스텁(lea rcx ; call 모으기 ; lea rcx ; call sr_inject ; mov rbx,[rsp+0x28] ; 자리+15 로 복귀)
unsafe fn install_sr() -> String {
    let name: Vec<u16> = SR_DLL.encode_utf16().chain(std::iter::once(0)).collect();
    let base = GetModuleHandleW(name.as_ptr());
    let fail = |why: &str| { SR_HOOK.store(2, Relaxed); format!("협곡 시야원 훅: {why} → 화면 안개는 협곡 그대로") };
    if base == 0 { return fail("협곡 dll 없음"); }
    let Some((va, text)) = sr_text(base) else { return fail("코드 못 읽음") };
    let Some((site, gather)) = sr_find(&text, va) else { return fail("자리를 못 찾음(협곡 판이 달라짐)") };
    drop(text);
    let at = base + site;
    let mut c: Vec<u8> = vec![0x48, 0x8d, 0x4c, 0x24, 0x28, 0x48, 0xb8];
    c.extend_from_slice(&(base + gather).to_le_bytes()); c.extend_from_slice(&[0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x8d, 0x4c, 0x24, 0x28, 0x48, 0xb8]);
    c.extend_from_slice(&(sr_inject as *const () as usize).to_le_bytes()); c.extend_from_slice(&[0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x8b, 0x5c, 0x24, 0x28]);
    c.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0]); c.extend_from_slice(&(at + 15).to_le_bytes());
    let tr = VirtualAlloc(0, 256, 0x3000, 0x40);
    if tr == 0 { return fail("할당 실패"); }
    std::ptr::copy_nonoverlapping(c.as_ptr(), tr as *mut u8, c.len());
    let mut patch = vec![0xffu8, 0x25, 0, 0, 0, 0]; patch.extend_from_slice(&tr.to_le_bytes()); patch.push(0x90);
    let mut old = 0u32;
    if VirtualProtect(at, 15, 0x40, &mut old) == 0 { return fail("보호 해제 실패"); }
    std::ptr::copy_nonoverlapping(patch.as_ptr(), at as *mut u8, 15);
    VirtualProtect(at, 15, old, &mut old);
    FlushInstructionCache(-1, at, 15);
    SR_HOOK.store(1, Relaxed);
    format!("협곡 시야원 훅: 설치 {SR_DLL}+{site:#x} · 모으기 {gather:#x} (스텁 {} B) — 와드를 협곡 시야원(종류 1)으로 넣음", c.len())
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> usize;
    fn VirtualAlloc(addr: usize, size: usize, t: u32, p: u32) -> usize;
    fn VirtualFree(addr: usize, size: usize, t: u32) -> i32;
    fn VirtualProtect(addr: usize, size: usize, p: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(h: isize, addr: usize, size: usize) -> i32;
    fn GetProcessHeap() -> usize;
    fn HeapValidate(heap: usize, flags: u32, p: usize) -> i32;
    fn HeapReAlloc(heap: usize, flags: u32, p: usize, size: usize) -> usize;
}

/// 스텁이 부른다: rbp = 게임 함수 프레임 · idx = 방금 넣은 명령 번호(rsi) · kind 0 = 본화면 · 1 = 미니맵
unsafe extern "win64" fn on_push(rbp: usize, idx: usize, kind: usize) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| first_fine(rbp, idx, kind)));
}

/// 세밀 자료(30×30 아님)를 처음 보면 협곡 시야원 훅을 한 번 설치한다(이 스레드 = 협곡 안개를 만드는 스레드)
fn first_fine(rbp: usize, idx: usize, kind: usize) {
    if SR_HOOK.load(Relaxed) != 0 { return; }
    let (vec_at, stride, off) = if kind == 0 { (0x9e0, 0xd0, 0) } else { (0xae8, 0xe8, 0x18) };
    let Some(list) = crate::mem::word(rbp + vec_at) else { return };
    if list < 0x10000 || idx > 100_000 { return; }
    let cmd = list + idx * stride + off;
    let mut h = [0u8; 0x48];
    if !crate::mem::read_buf(cmd, &mut h) { return; }
    let q = |o: usize| usize::from_le_bytes(h[o..o + 8].try_into().unwrap_or([0; 8]));
    let d = |o: usize| u32::from_le_bytes(h[o..o + 4].try_into().unwrap_or([0; 4])) as usize;
    if q(0) != TAG { return; }
    let (w, hh, ptr, len) = (d(0x30), d(0x34), q(0x10), q(0x18));
    if w < 31 || hh < 31 || w > 4096 || hh > 4096 || len != w * hh || ptr < 0x10000 { return; }
    crate::log(&unsafe { install_sr() });
}

/// 스텁: pushfq · 휘발 레지스터·xmm0~5 저장 → on_push(rbp, rsi, kind) → 복원 → 원래 명령 → 복귀
fn stub(func: usize, kind: u8, tail: &[u8], ret: usize) -> Vec<u8> {
    let mut c: Vec<u8> = vec![0x9c];
    c.extend_from_slice(&[0x48, 0x81, 0xec, 0xc8, 0, 0, 0]);
    c.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x20, 0x48, 0x89, 0x4c, 0x24, 0x28, 0x48, 0x89, 0x54, 0x24, 0x30]);
    c.extend_from_slice(&[0x4c, 0x89, 0x44, 0x24, 0x38, 0x4c, 0x89, 0x4c, 0x24, 0x40, 0x4c, 0x89, 0x54, 0x24, 0x48, 0x4c, 0x89, 0x5c, 0x24, 0x50]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0x44, 0x24, 0x60, 0xf3, 0x0f, 0x7f, 0x4c, 0x24, 0x70]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0x94, 0x24, 0x80, 0, 0, 0, 0xf3, 0x0f, 0x7f, 0x9c, 0x24, 0x90, 0, 0, 0]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0xa4, 0x24, 0xa0, 0, 0, 0, 0xf3, 0x0f, 0x7f, 0xac, 0x24, 0xb0, 0, 0, 0]);
    c.extend_from_slice(&[0x48, 0x89, 0xe9]); // mov rcx,rbp
    c.extend_from_slice(&[0x48, 0x89, 0xf2]); // mov rdx,rsi
    c.extend_from_slice(&[0x41, 0xb8, kind, 0, 0, 0]); // mov r8d,kind
    c.extend_from_slice(&[0x48, 0xb8]); c.extend_from_slice(&func.to_le_bytes()); c.extend_from_slice(&[0xff, 0xd0]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0x44, 0x24, 0x60, 0xf3, 0x0f, 0x6f, 0x4c, 0x24, 0x70]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0x94, 0x24, 0x80, 0, 0, 0, 0xf3, 0x0f, 0x6f, 0x9c, 0x24, 0x90, 0, 0, 0]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0xa4, 0x24, 0xa0, 0, 0, 0, 0xf3, 0x0f, 0x6f, 0xac, 0x24, 0xb0, 0, 0, 0]);
    c.extend_from_slice(&[0x48, 0x8b, 0x44, 0x24, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28, 0x48, 0x8b, 0x54, 0x24, 0x30]);
    c.extend_from_slice(&[0x4c, 0x8b, 0x44, 0x24, 0x38, 0x4c, 0x8b, 0x4c, 0x24, 0x40, 0x4c, 0x8b, 0x54, 0x24, 0x48, 0x4c, 0x8b, 0x5c, 0x24, 0x50]);
    c.extend_from_slice(&[0x48, 0x81, 0xc4, 0xc8, 0, 0, 0]);
    c.push(0x9d);
    c.extend_from_slice(tail);
    c.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0]); c.extend_from_slice(&ret.to_le_bytes());
    c
}

/// at 에서 5바이트 점프(rel32)로 닿는 실행 메모리 한 장(64KB 칸을 가까운 데부터 찾는다)
pub(crate) unsafe fn alloc_near(at: usize) -> usize {
    let g = at & !0xffff;
    for k in 1..0x7000usize {
        for a in [g.wrapping_sub(k << 16), g.wrapping_add(k << 16)] {
            if a < 0x1_0000 || a >= 1 << 47 { continue; }
            let p = VirtualAlloc(a, 4096, 0x3000, 0x40);
            if p != 0 { if rel32(at, p).is_some() { return p; } VirtualFree(p, 0, 0x8000); }
        }
    }
    0
}
/// at 의 5바이트 점프가 to 로 가는 rel32
pub(crate) fn rel32(at: usize, to: usize) -> Option<i32> { i32::try_from(to as i64 - (at as i64 + 5)).ok() }

unsafe fn hook_one(base: usize, site: usize, orig: &[u8; 10], kind: u8) -> String {
    let at = base + site;
    let mut cur = [0u8; 10];
    if !crate::mem::read_buf(at, &mut cur) { return format!("{site:#x} 못 읽음"); }
    if &cur != orig { return format!("{site:#x} 자리 다름 {:02x?}", cur); }
    let code = stub(on_push as *const () as usize, kind, orig, at + 10);
    let tr = alloc_near(at);
    let Some(rel) = (if tr == 0 { None } else { rel32(at, tr) }) else { return format!("{site:#x} 가까운 메모리 할당 실패") };
    std::ptr::copy_nonoverlapping(code.as_ptr(), tr as *mut u8, code.len());
    let mut patch = [0x90u8; 10]; patch[0] = 0xe9; patch[1..5].copy_from_slice(&rel.to_le_bytes());
    let mut old = 0u32;
    if VirtualProtect(at, 10, 0x40, &mut old) == 0 { return format!("{site:#x} 보호 해제 실패"); }
    std::ptr::copy_nonoverlapping(patch.as_ptr(), at as *mut u8, 10);
    VirtualProtect(at, 10, old, &mut old);
    FlushInstructionCache(-1, at, 10);
    HOOKED.fetch_add(1, Relaxed);
    format!("{site:#x} 설치({} B)", code.len())
}

/// 설치(게임 시작 때 한 번) — 두 자리 결과 한 줄
pub fn install() -> String {
    unsafe {
        let base = GetModuleHandleW(std::ptr::null());
        if base == 0 { return "세밀 안개 훅: 게임 모듈 없음".into(); }
        let a = hook_one(base, SITE_MAIN, &ORIG_MAIN, 0);
        let b = hook_one(base, SITE_MINI, &ORIG_MINI, 1);
        format!("세밀 안개 훅: 본화면 {a} · 미니맵 {b}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// SR_DLLS = 협곡 dll 경로들(; 로 나눔) — 판마다 자리를 딱 하나 찾는지
    #[test] fn find_in_dlls() {
        for p in std::env::var("SR_DLLS").unwrap_or_default().split(';').filter(|p| !p.is_empty()) {
            let d = std::fs::read(p).unwrap();
            let u = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) as usize;
            let s = u(0x3c) + 24 + (u(u(0x3c) + 20) & 0xffff); // 첫 구역 = .text
            assert_eq!(&d[s..s + 5], b".text");
            let r = sr_find(&d[u(s + 20)..u(s + 20) + u(s + 16)], u(s + 12));
            println!("FOUND {p} {:x?}", r); assert!(r.is_some());
        }
    }
    #[test] fn near_jump_and_stub() {
        assert_eq!(rel32(0x1000, 0x1005), Some(0)); assert_eq!(rel32(0x1_0000_0000_0000, 0x1000), None);
        let at = near_jump_and_stub as usize; let p = unsafe { alloc_near(at) };
        assert!(p != 0 && rel32(at, p).is_some());
        let c = stub(0x1122_3344_5566, 1, &ORIG_MINI, 0x7788_99aa_bbcc); assert!(c.len() < 4096);
        println!("STUB {}", c.iter().map(|b| format!("{b:02x}")).collect::<String>());
    }
}
