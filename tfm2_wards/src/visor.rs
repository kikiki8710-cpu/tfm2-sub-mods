//! v0.2.0 (12-12 · 게임 0.8.0 정식) 맵 동적 인식 + 개체 시야 OR 훅 — 협곡(Summoner's Rift) 같은 맵 모드에서도 와드가 돌게.
//! 근거 = REPORT tfm2_wards\RE\2026-12-12_0.8.0-개체시야-칸변환-협곡대응.md + 1호기 실행 중 메모리 대조(12-12):
//!   협곡 0.8.0 판은 좌표→칸 변환 상수 271곳 중 259곳을 자기 축척(M=0x0103C8479676A2EB · 한 칸 64,581.8)으로 바꾸고,
//!   시야 함수 0x1ba9f30 안의 팀0·팀1 시야판 검사 블록(0x1baa96f·0x1baa9bc)을 자기 엔진 점프로 덮는다
//!   → 시야판 +1 만으로는 협곡에서 개체가 안 보이게 된다 + 칸 크기 32000 가정이 틀린다.
//! ① 칸 크기: 게임 코드의 변환 명령 자체(0x1baa2ac `shr rax,s ; movabs rcx,M ; mul rcx`)를 읽어 게임과 같은 식으로 칸을 계산한다.
//!   cell = min(((x >> s) as u128 * M) >> 64, 29) · 한 칸(실수) = 2^(64+s)/M. 모양이 다르면 바닐라 값(32000)을 쓴다.
//! ② 개체 시야 OR: 두 팀 시야 태그가 정해진 직후(0x1baa9e0 · 협곡 판정도 여기로 모인다)에 걸어,
//!   그 개체 칸(게임이 이미 바꾼 칸 바이트)이 그 팀 와드 시야 칸이면 태그를 0(보임)으로 바꾼다. 은신 플래그 [ent+0x748] 가 켜진 개체는 그대로.
//!   경기(World)마다 칸 표가 따로 — 여러 스레드가 경기를 동시에 돌린다.
use std::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed};

const RVA_CELL: usize = 0x1baa2ac;
const RVA_MERGE: usize = 0x1baa9e0;
/// 0x1baa9e0 원래 15B = mov [r14],rsi ; mov rcx,[rbp+0x30] ; mov [r14+8],rcx ; mov rcx,[rbp+0x50]
const MERGE_ORIG: [u8; 15] = [0x49, 0x89, 0x36, 0x48, 0x8b, 0x4d, 0x30, 0x49, 0x89, 0x4e, 0x08, 0x48, 0x8b, 0x4d, 0x50];
const ENT_HIDDEN: usize = 0x748;

static M: AtomicU64 = AtomicU64::new(0x020C_49BA_5E35_3F7D);
static S: AtomicU8 = AtomicU8::new(8);
static CELL_BITS: AtomicU64 = AtomicU64::new(0);
pub static HOOKED: AtomicU8 = AtomicU8::new(0);
pub static OR_HITS: AtomicU64 = AtomicU64::new(0);

/// 한 축 좌표 → 칸(게임과 같은 식)
pub fn axis(v: i64) -> usize {
    let v = v.max(0) as u64;
    let c = (((v >> S.load(Relaxed)) as u128 * M.load(Relaxed) as u128) >> 64) as u64;
    c.min(29) as usize
}
/// 한 칸 크기(실수 · 지도 좌표)
pub fn cell_f() -> f64 { let b = CELL_BITS.load(Relaxed); if b == 0 { 32000.0 } else { f64::from_bits(b) } }
/// 맵 구분용(칸 상수) — 와드 자리 표 열쇠
pub fn grid_key() -> u64 { M.load(Relaxed) ^ ((S.load(Relaxed) as u64) << 56) }
pub fn cell_size() -> i64 { cell_f().round() as i64 }
/// 칸 번호(0..29) 가운데 좌표
pub fn mid(k: i64) -> i64 { ((k as f64 + 0.5) * cell_f()) as i64 }

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> usize;
    fn VirtualAlloc(addr: usize, size: usize, t: u32, p: u32) -> usize;
    fn VirtualProtect(addr: usize, size: usize, p: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(h: isize, addr: usize, size: usize) -> i32;
}

/// 게임 코드에서 칸 변환 상수를 읽는다(게임 시작 때 한 번 · 맵 모드가 상수를 고친 뒤여야 하므로 경기 준비 때 다시 부른다)
pub fn read_grid() -> String {
    unsafe {
        let base = GetModuleHandleW(std::ptr::null());
        if base == 0 { return "칸 크기: 게임 모듈 없음 → 32000".into(); }
        let at = base + RVA_CELL;
        let mut b = [0u8; 17];
        if !crate::mem::read_buf(at, &mut b) { return "칸 크기: 못 읽음 → 32000".into(); }
        if !(b[0] == 0x48 && b[1] == 0xc1 && b[2] == 0xe8 && b[4] == 0x48 && b[5] == 0xb9 && b[14] == 0x48 && b[15] == 0xf7 && b[16] == 0xe1) {
            return format!("칸 크기: 변환 명령 모양이 다름 {:02x?} → 32000", &b);
        }
        let s = b[3];
        let m = u64::from_le_bytes(b[6..14].try_into().unwrap_or([0; 8]));
        if m == 0 || s > 32 { return format!("칸 크기: 값 이상(s={s} M={m:#x}) → 32000"); }
        let c = 2f64.powi(64 + s as i32) / m as f64;
        if !(1000.0..1_000_000.0).contains(&c) { return format!("칸 크기: 범위 밖 {c} → 32000"); }
        M.store(m, Relaxed); S.store(s, Relaxed); CELL_BITS.store(c.to_bits(), Relaxed);
        format!("칸 크기: {c:.1} (s={s} M={m:#018x})")
    }
}

// ── 경기(World)별 와드 시야 칸 표 ──
const NSLOT: usize = 16;
const ZU: AtomicUsize = AtomicUsize::new(0);
const Z8: AtomicU8 = AtomicU8::new(0);
const ROW: [AtomicU8; 1800] = [Z8; 1800];
static WORLD: [AtomicUsize; NSLOT] = [ZU; NSLOT];
static GRID: [[AtomicU8; 1800]; NSLOT] = [ROW; NSLOT];

pub fn claim(world: usize) -> Option<usize> {
    if world == 0 { return None; }
    for i in 0..NSLOT { if WORLD[i].load(Relaxed) == world { clear(i); return Some(i); } }
    for i in 0..NSLOT {
        if WORLD[i].load(Relaxed) == 0 { clear(i); if WORLD[i].compare_exchange(0, world, Relaxed, Relaxed).is_ok() { return Some(i); } }
    }
    None
}
fn clear(i: usize) { for g in GRID[i].iter() { g.store(0, Relaxed); } }
pub fn release(i: usize) { WORLD[i].store(0, Relaxed); clear(i); }
/// side 팀 와드 시야 칸 c 가 켜졌나(count>0)
pub fn set(i: usize, side: usize, c: usize, on: bool) { if i < NSLOT && side < 2 && c < 900 { GRID[i][side * 900 + c].store(on as u8, Relaxed); } }

/// 훅 스텁이 개체마다 부른다 — 반환 비트0 = 팀0 이 와드로 봄 · 비트1 = 팀1. 패닉·잠금 없음.
unsafe extern "win64" fn ward_vis(world: usize, ent: usize, x: u64, y: u64) -> u32 {
    if x >= 30 || y >= 30 { return 0; }
    let c = (y * 30 + x) as usize;
    for i in 0..NSLOT {
        if WORLD[i].load(Relaxed) != world { continue; }
        let m = (GRID[i][c].load(Relaxed) != 0) as u32 | (((GRID[i][900 + c].load(Relaxed) != 0) as u32) << 1);
        if m == 0 { return 0; }
        if crate::mem::byte(ent + ENT_HIDDEN).unwrap_or(1) != 0 { return 0; }
        OR_HITS.fetch_add(1, Relaxed);
        return m;
    }
    0
}

/// 0x1baa9e0 에 거는 스텁(스택 16 정렬 · 플래그·휘발 레지스터 보존 · rsi=팀0 태그 · rax=팀1 태그를 와드면 0 으로)
fn stub(func: usize, ret: usize) -> Vec<u8> {
    let mut c: Vec<u8> = vec![];
    c.push(0x9c); // pushfq
    c.extend_from_slice(&[0x48, 0x81, 0xec, 0xc8, 0, 0, 0]); // sub rsp,0xc8
    c.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x20, 0x48, 0x89, 0x4c, 0x24, 0x28, 0x48, 0x89, 0x54, 0x24, 0x30]); // rax rcx rdx
    c.extend_from_slice(&[0x4c, 0x89, 0x44, 0x24, 0x38, 0x4c, 0x89, 0x4c, 0x24, 0x40, 0x4c, 0x89, 0x54, 0x24, 0x48, 0x4c, 0x89, 0x5c, 0x24, 0x50]); // r8 r9 r10 r11
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0x44, 0x24, 0x60, 0xf3, 0x0f, 0x7f, 0x4c, 0x24, 0x70]); // xmm0 xmm1
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0x94, 0x24, 0x80, 0, 0, 0, 0xf3, 0x0f, 0x7f, 0x9c, 0x24, 0x90, 0, 0, 0]); // xmm2 xmm3
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0xa4, 0x24, 0xa0, 0, 0, 0, 0xf3, 0x0f, 0x7f, 0xac, 0x24, 0xb0, 0, 0, 0]); // xmm4 xmm5
    c.extend_from_slice(&[0x48, 0x8b, 0x8d, 0x88, 0, 0, 0]); // mov rcx,[rbp+0x88] (World)
    c.extend_from_slice(&[0x49, 0x8d, 0x56, 0x80]); // lea rdx,[r14-0x80] (개체)
    c.extend_from_slice(&[0x46, 0x0f, 0xb6, 0x44, 0x93, 0xfd]); // movzx r8d, byte [rbx+r10*4-3] (x칸)
    c.extend_from_slice(&[0x46, 0x0f, 0xb6, 0x4c, 0x93, 0xfe]); // movzx r9d, byte [rbx+r10*4-2] (y칸)
    c.extend_from_slice(&[0x48, 0xb8]); c.extend_from_slice(&func.to_le_bytes()); c.extend_from_slice(&[0xff, 0xd0]); // call
    c.extend_from_slice(&[0x41, 0x89, 0xc3]); // mov r11d,eax
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0x44, 0x24, 0x60, 0xf3, 0x0f, 0x6f, 0x4c, 0x24, 0x70]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0x94, 0x24, 0x80, 0, 0, 0, 0xf3, 0x0f, 0x6f, 0x9c, 0x24, 0x90, 0, 0, 0]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0xa4, 0x24, 0xa0, 0, 0, 0, 0xf3, 0x0f, 0x6f, 0xac, 0x24, 0xb0, 0, 0, 0]);
    c.extend_from_slice(&[0x48, 0x8b, 0x44, 0x24, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28, 0x48, 0x8b, 0x54, 0x24, 0x30]); // rax rcx rdx
    c.extend_from_slice(&[0x4c, 0x8b, 0x44, 0x24, 0x38, 0x4c, 0x8b, 0x4c, 0x24, 0x40, 0x4c, 0x8b, 0x54, 0x24, 0x48]); // r8 r9 r10
    c.extend_from_slice(&[0x41, 0xf6, 0xc3, 0x01, 0x74, 0x02, 0x31, 0xf6]); // test r11b,1 ; jz +2 ; xor esi,esi
    c.extend_from_slice(&[0x41, 0xf6, 0xc3, 0x02, 0x74, 0x02, 0x31, 0xc0]); // test r11b,2 ; jz +2 ; xor eax,eax
    c.extend_from_slice(&[0x4c, 0x8b, 0x5c, 0x24, 0x50]); // r11
    c.extend_from_slice(&[0x48, 0x81, 0xc4, 0xc8, 0, 0, 0]); // add rsp,0xc8
    c.push(0x9d); // popfq
    c.extend_from_slice(&MERGE_ORIG);
    c.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0]); c.extend_from_slice(&ret.to_le_bytes());
    c
}

/// 설치(게임 시작 때 한 번) — 결과 한 줄
pub fn install() -> String {
    unsafe {
        let base = GetModuleHandleW(std::ptr::null());
        if base == 0 { return "시야 OR 훅: 게임 모듈 없음".into(); }
        let at = base + RVA_MERGE;
        let mut cur = [0u8; 15];
        if !crate::mem::read_buf(at, &mut cur) { return "시야 OR 훅: 못 읽음".into(); }
        if cur != MERGE_ORIG { return format!("시야 OR 훅: 자리가 다름(버전이 다르거나 다른 모드가 걸었음) {:02x?} — 안 걺(시야판 방식만)", cur); }
        let code = stub(ward_vis as usize, at + 15);
        let tr = VirtualAlloc(0, 512, 0x3000, 0x40);
        if tr == 0 { return "시야 OR 훅: 할당 실패".into(); }
        std::ptr::copy_nonoverlapping(code.as_ptr(), tr as *mut u8, code.len());
        let mut patch = vec![0xffu8, 0x25, 0, 0, 0, 0]; patch.extend_from_slice(&tr.to_le_bytes()); patch.push(0x90);
        let mut old = 0u32;
        if VirtualProtect(at, 15, 0x40, &mut old) == 0 { return "시야 OR 훅: 보호 해제 실패".into(); }
        std::ptr::copy_nonoverlapping(patch.as_ptr(), at as *mut u8, 15);
        VirtualProtect(at, 15, old, &mut old);
        FlushInstructionCache(-1, at, 15);
        HOOKED.store(1, Relaxed);
        format!("시야 OR 훅: 설치 RVA {RVA_MERGE:#x} (스텁 {} B)", code.len())
    }
}
