//! v0.2.2 (12-12 · 게임 0.8.0 정식) 협곡 세밀 안개에 와드 시야 넣기 — 유저 「그 협곡이 와드를 밝히는 지점 한번 봐갖고 우리 와드도 끼워 넣을 수 있게 하자」.
//! 근거(REPORT tfm2_wards\RE\2026-12-12_협곡-세밀안개-경로.md · 1호기 실행 중 메모리 + 협곡 dll 디스어셈):
//!   게임 화면 안개 = 격자 함수(0x3540d00)가 만든 30×30 표를 「안개 그리기 명령」(태그 0x800000000000000b · 넓이 +0x30 · 높이 +0x34 ·
//!   자료 Vec cap +0x08 / ptr +0x10 / len +0x18 · 화면 사각형 +0x38/+0x3c/+0x40)에 복사해 그리기 목록에 넣는다
//!   (본화면 0x3541fa2 = memcpy(목록[rbp+0x9d0] + i*0xd0, 명령, 0xd0) · 미니맵 0x3545e95 = 목록[rbp+0xad8] + i*0xe8 · 명령은 그 +0x18).
//!   협곡은 그 두 call 을 자기 함수(fine_fog_main/mini)로 바꿔, 넣은 직후 명령의 30×30 자료를 297×296 세밀 자료로 갈아 끼운다
//!   (한 화소 = 지도 1,937,454/296 = 6545.45 · 가로는 반 화소 왼쪽으로 · 자료는 협곡 자체 세밀 시야) → 30×30 표에 넣은 와드(fog.rs)가 버려진다.
//! 그래서 그 call 바로 뒤(게임 코드 0x3541fa7 · 0x3545e9a — 협곡이 안 건드리는 자리)에 걸어, 방금 넣은 명령의 자료가 30×30 이 아니면
//!   와드 시야(칸 시야 목록 안 + 와드 자리에서 반지름 안)를 그 자료에 「보임」 값으로 칠한다. 30×30(바닐라)이면 손대지 않는다(fog.rs 가 이미 넣음).
//! ⚠위 주소·칸은 0.8.0 것. 0.8.1 = 본화면 0x396b053(목록 [rbp+0x9e0]) · 미니맵 0x396f1b3(목록 [rbp+0xae8]) — 짜임새는 같다.
//!   협곡 dll 안 자리(SR_*)는 협곡 0.8.0 판 것 그대로(바이트가 다르면 안 건다 · 협곡 0.8.1 판은 미확인).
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
pub static PAINTS: AtomicU64 = AtomicU64::new(0);
static LOGGED: AtomicUsize = AtomicUsize::new(0);
static LOGGED_LIVE: AtomicUsize = AtomicUsize::new(0);
/// 협곡 세밀 자료 값 = 안개 진하기(12-12 실측: 경기 첫 프레임 전부 102 = 안개 · 낮을수록 보임) → 와드 자리는 0(보임)으로 낮춘다

// ── v0.2.3 협곡 시야원 목록에 와드 넣기 (근거 = REPORT RE\2026-12-12_협곡-세밀안개-부시.md) ──
// 협곡 0x783a0 이 0x78660(&out, view, camera, map) 으로 시야원 목록 out = {cap, ptr, len, map, camera:u8} 을 받아 세밀 안개를 만든다.
// 시야원 한 개 0x30B: +0 x · +8 y (i64 지도 좌표) · +0x10 개체/효과 번호 · +0x18 반지름 · +0x20/+0x24 f32 x/1000·y/1000 · +0x28 종류 · +0x29 팀.
// 종류 1(강 성소) = 반지름 원 + 시야선(벽·부시) 검사(협곡 0x75e70 → 0x4dff0) → 와드를 종류 1 로 넣으면 협곡이 부시를 직접 막는다.
const SR_DLL: &str = "Summoner's Rift.dll";
const SR_SITE: usize = 0x7841a; // lea rcx,[rsp+0x28] ; call 0x78660 ; mov rbx,[rsp+0x28]
const SR_ORIG: [u8; 15] = [0x48, 0x8d, 0x4c, 0x24, 0x28, 0xe8, 0x3c, 0x02, 0x00, 0x00, 0x48, 0x8b, 0x5c, 0x24, 0x28];
const SR_GATHER: usize = 0x78660;
const SR_GROW: usize = 0x2f6d70; // RawVec<0x30B>::grow_one(&{cap, ptr})
/// 0 = 아직 · 1 = 설치됨(칠하기 끔) · 2 = 실패(칠하기로)
pub static SR_HOOK: AtomicU8 = AtomicU8::new(0);
pub static SR_ADDED: AtomicU64 = AtomicU64::new(0);
static SR_BASE: AtomicUsize = AtomicUsize::new(0);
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
    let base = SR_BASE.load(Relaxed);
    let grow: unsafe extern "win64" fn(usize) = unsafe { std::mem::transmute(base + SR_GROW) };
    let mut n = len;
    for rec in &add {
        let (Some(c), Some(p)) = (crate::mem::word(out), crate::mem::word(out + 8)) else { return };
        if n >= c { unsafe { grow(out) }; continue_after_grow(out, n, rec); } else if p >= 0x10000 { crate::mem::write_buf(p + n * 0x30, rec); }
        n += 1;
        let mut lb = [0u8; 8]; lb.copy_from_slice(&n.to_le_bytes());
        if !crate::mem::write_buf(out + 0x10, &lb) { return; }
    }
    SR_ADDED.fetch_add(add.len() as u64, Relaxed);
}

fn continue_after_grow(out: usize, n: usize, rec: &[u8; 0x30]) {
    if let (Some(c), Some(p)) = (crate::mem::word(out), crate::mem::word(out + 8)) {
        if n < c && p >= 0x10000 { crate::mem::write_buf(p + n * 0x30, rec); }
    }
}

/// 협곡 dll 0x7841a 15B → 스텁(lea rcx ; call 0x78660 ; lea rcx ; call sr_inject ; mov rbx,[rsp+0x28] ; 복귀 0x78429)
unsafe fn install_sr() -> String {
    let name: Vec<u16> = SR_DLL.encode_utf16().chain(std::iter::once(0)).collect();
    let base = GetModuleHandleW(name.as_ptr());
    if base == 0 { SR_HOOK.store(2, Relaxed); return "협곡 시야원 훅: 협곡 dll 없음 → 칠하기로".into(); }
    let at = base + SR_SITE;
    let mut cur = [0u8; 15];
    if !crate::mem::read_buf(at, &mut cur) || cur != SR_ORIG { SR_HOOK.store(2, Relaxed); return format!("협곡 시야원 훅: 자리 다름 {:02x?} → 칠하기로", cur); }
    SR_BASE.store(base, Relaxed);
    let mut c: Vec<u8> = vec![0x48, 0x8d, 0x4c, 0x24, 0x28, 0x48, 0xb8];
    c.extend_from_slice(&(base + SR_GATHER).to_le_bytes()); c.extend_from_slice(&[0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x8d, 0x4c, 0x24, 0x28, 0x48, 0xb8]);
    c.extend_from_slice(&(sr_inject as *const () as usize).to_le_bytes()); c.extend_from_slice(&[0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x8b, 0x5c, 0x24, 0x28]);
    c.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0]); c.extend_from_slice(&(at + 15).to_le_bytes());
    let tr = VirtualAlloc(0, 256, 0x3000, 0x40);
    if tr == 0 { SR_HOOK.store(2, Relaxed); return "협곡 시야원 훅: 할당 실패 → 칠하기로".into(); }
    std::ptr::copy_nonoverlapping(c.as_ptr(), tr as *mut u8, c.len());
    let mut patch = vec![0xffu8, 0x25, 0, 0, 0, 0]; patch.extend_from_slice(&tr.to_le_bytes()); patch.push(0x90);
    let mut old = 0u32;
    if VirtualProtect(at, 15, 0x40, &mut old) == 0 { SR_HOOK.store(2, Relaxed); return "협곡 시야원 훅: 보호 해제 실패 → 칠하기로".into(); }
    std::ptr::copy_nonoverlapping(patch.as_ptr(), at as *mut u8, 15);
    VirtualProtect(at, 15, old, &mut old);
    FlushInstructionCache(-1, at, 15);
    SR_HOOK.store(1, Relaxed);
    format!("협곡 시야원 훅: 설치 {SR_DLL}+{SR_SITE:#x} (스텁 {} B) — 와드를 협곡 시야원(종류 1)으로 넣음", c.len())
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> usize;
    fn VirtualAlloc(addr: usize, size: usize, t: u32, p: u32) -> usize;
    fn VirtualFree(addr: usize, size: usize, t: u32) -> i32;
    fn VirtualProtect(addr: usize, size: usize, p: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(h: isize, addr: usize, size: usize) -> i32;
}

/// 스텁이 부른다: rbp = 게임 함수 프레임 · idx = 방금 넣은 명령 번호(rsi) · kind 0 = 본화면 · 1 = 미니맵
unsafe extern "win64" fn on_push(rbp: usize, idx: usize, kind: usize) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| paint(rbp, idx, kind)));
}

fn paint(rbp: usize, idx: usize, kind: usize) {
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
    if w == 30 && hh == 30 { return; } // 바닐라 30×30 = fog.rs 가 이미 넣었다
    if w < 31 || hh < 31 || w > 4096 || hh > 4096 || len != w * hh || ptr < 0x10000 { return; }
    // v0.2.3 협곡 시야원 목록에 와드를 넣는 훅(이 스레드 = 협곡 안개를 만드는 스레드라 여기서 한 번 설치) — 되면 칠하기는 안 한다(부시·벽을 협곡이 직접 막음)
    if SR_HOOK.load(Relaxed) == 0 { let r = unsafe { install_sr() }; crate::log(&r); }
    if SR_HOOK.load(Relaxed) == 1 { return; }
    // 지금 화면 재생 틱·시점(fog.rs 격자 함수 훅이 이 프레임에 남긴 값)
    let played = crate::fog::PLAYED_NOW.load(Relaxed);
    let camera = crate::fog::CAM_NOW.load(Relaxed);
    if camera > 2 || played == usize::MAX { return; }
    let Ok(g) = crate::fog::VIEW.try_lock() else { return };
    let Some(v) = g.as_ref() else { return };
    let live: Vec<usize> = (0..v.hist.len()).filter(|&i| { let (team, _, s, e) = v.hist[i]; played >= s && played < e && (camera == 0 || team == camera - 1) }).collect();
    if live.is_empty() && LOGGED.load(Relaxed) >= 2 { return; } // 칠할 것도 남길 것도 없으면 자료를 읽지 않는다
    let mut buf = vec![0u8; len];
    if !crate::mem::read_buf(ptr, &mut buf) { return; }
    // 처음 한 번: 값 분포를 남긴다(「보임」 값 확인용)
    let mut hist = [0usize; 256];
    for &b in &buf { hist[b as usize] += 1; }
    let vis = 0u8;
    let first = LOGGED.fetch_add(1, Relaxed) < 2;
    let first_live = !live.is_empty() && LOGGED_LIVE.fetch_add(1, Relaxed) < 3;
    if first || first_live {
        let top: Vec<String> = (0..256).filter(|&k| hist[k] > 0).map(|k| format!("\"{k}\":{}", hist[k])).collect();
        crate::log(&format!("{{\"t\":\"finefog\",\"kind\":{kind},\"w\":{w},\"h\":{hh},\"camera\":{camera},\"live\":{},\"vis\":{vis},\"values\":{{{}}}}}", live.len(), top.join(",")));
    }
    if live.is_empty() { return; }
    let cell = crate::visor::cell_f();
    let s = 30.0 * cell / hh as f64; // 한 화소(지도 좌표)
    let shift = (w as f64 - hh as f64) * 0.5; // 협곡 297×296 = 가로 반 화소 왼쪽
    let r = (v.radius.max(0.0) + 0.5) * cell;
    let mut changed = false;
    for &i in &live {
        let (_, wc, _, _) = v.hist[i];
        let (wx, wy) = v.hist_pos.get(i).map(|&(x, y)| (x as f64, y as f64)).unwrap_or_else(|| { let (x, y) = crate::wards::center(wc); (x as f64, y as f64) });
        let Some(cells) = v.cache.get(wc) else { continue };
        let x0 = (((wx - r) / s + shift).floor().max(0.0)) as usize; let x1 = ((((wx + r) / s + shift).ceil()) as usize).min(w - 1);
        let y0 = (((wy - r) / s - 0.5).floor().max(0.0)) as usize; let y1 = ((((wy + r) / s).ceil()) as usize).min(hh - 1);
        for py in y0..=y1 {
            let cy = (py as f64 + 0.5) * s;
            for px in x0..=x1 {
                let cx = (px as f64 + 0.5 - shift) * s;
                if (cx - wx).powi(2) + (cy - wy).powi(2) > r * r { continue; }
                let c = crate::visor::axis(cy as i64) * 30 + crate::visor::axis(cx as i64);
                if !cells.contains(&c) { continue; }
                let k = py * w + px;
                if buf[k] > vis { buf[k] = vis; changed = true; }
            }
        }
    }
    if changed && crate::mem::write_buf(ptr, &buf) { PAINTS.fetch_add(1, Relaxed); }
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
unsafe fn alloc_near(at: usize) -> usize {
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
fn rel32(at: usize, to: usize) -> Option<i32> { i32::try_from(to as i64 - (at as i64 + 5)).ok() }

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
    #[test] fn near_jump_and_stub() {
        assert_eq!(rel32(0x1000, 0x1005), Some(0)); assert_eq!(rel32(0x1_0000_0000_0000, 0x1000), None);
        let at = near_jump_and_stub as usize; let p = unsafe { alloc_near(at) };
        assert!(p != 0 && rel32(at, p).is_some());
        let c = stub(0x1122_3344_5566, 1, &ORIG_MINI, 0x7788_99aa_bbcc); assert!(c.len() < 4096);
        println!("STUB {}", c.iter().map(|b| format!("{b:02x}")).collect::<String>());
    }
}
