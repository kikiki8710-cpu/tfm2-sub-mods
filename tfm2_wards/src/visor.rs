//! v0.2.0 (12-12 · 게임 0.8.0 정식) 맵 동적 인식 + 개체 시야 OR 훅 — 협곡(Summoner's Rift) 같은 맵 모드에서도 와드가 돌게.
//! 근거 = REPORT tfm2_wards\RE\2026-12-12_0.8.0-개체시야-칸변환-협곡대응.md + 1호기 실행 중 메모리 대조(12-12):
//!   협곡 0.8.0 판은 좌표→칸 변환 상수 271곳 중 259곳을 자기 축척(M=0x0103C8479676A2EB · 한 칸 64,581.8)으로 바꾸고,
//!   시야 함수 0x1ba9f30 안의 팀0·팀1 시야판 검사 블록(0x1baa96f·0x1baa9bc)을 자기 엔진 점프로 덮는다
//!   → 시야판 +1 만으로는 협곡에서 개체가 안 보이게 된다 + 칸 크기 32000 가정이 틀린다.
//! ⚠위 주소는 0.8.0 것. 0.8.1 = 시야 함수 0x18a9c40 · 칸 변환 0x18aa104 · 판정 0x18aa4b1~0x18aa4bf(보는 팀 비트를 한 바이트로 모은다).
//!   협곡 0.8.1 판(0.1.107 · 12-31 실행 중 메모리)은 0x18aa4b5 8B 를 자기 판정으로 덮고 0x18aa4bd 로 돌아온다.
//! ① 칸 크기: 게임 코드의 변환 명령 자체(0x18aa104 `shr rax,s ; movabs rcx,M ; mul rcx`)를 읽어 게임과 같은 식으로 칸을 계산한다.
//!   cell = min(((x >> s) as u128 * M) >> 64, 29) · 한 칸(실수) = 2^(64+s)/M. 모양이 다르면 바닐라 값(32000)을 쓴다.
//! ② 개체 시야 OR: 시야판 판정이 끝난 자리(0x18aa4c0 · v0.2.8 · 협곡이 덮는 곳 바로 뒤라 서로 안 겹침)에 걸어,
//!   그 개체 칸(게임이 이미 바꾼 칸 번호)이 그 팀 와드 시야 칸이면 그 팀 비트를 켠다. 은신 개체도 이 자리로 오므로 스텁이 거른다.
//!   경기(World)마다 칸 표가 따로 — 여러 스레드가 경기를 동시에 돌린다.
use std::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed};

const RVA_CELL: usize = 0x18aa104;
const RVA_MERGE: usize = 0x18aa4c0;
/// 0x18aa4c0 원래 5B = or r13b,[r11+r12+0xf] (r13b = 이 개체를 보는 팀 비트 · 복귀 0x18aa4c5)
///   은신(개체 표 +0x10 비트 2)인 개체는 게임이 0x18aa477 에서 판정을 건너뛰고 바로 여기로 온다 → 스텁이 같은 비트를 보고 와드를 안 센다.
const MERGE_ORIG: [u8; 5] = [0x47, 0x0a, 0x6c, 0x23, 0x0f];
/// 시야 함수가 쥔 World 포인터(rcx)는 SDK state 의 world 보다 0x2c0 안쪽이다(게임 0.8.1 부터)
const WORLD_INNER: usize = 0x2c0;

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

/// 훅 스텁이 개체마다 부른다(inner = 게임이 쥔 안쪽 World · cell = 게임이 구한 칸 번호 y*30+x) — 반환 비트0 = 팀0 이 와드로 봄 · 비트1 = 팀1. 패닉·잠금 없음.
unsafe extern "win64" fn ward_vis(inner: usize, cell: u64) -> u32 {
    if cell >= 900 { return 0; }
    let (c, world) = (cell as usize, inner.wrapping_sub(WORLD_INNER));
    for i in 0..NSLOT {
        if WORLD[i].load(Relaxed) != world { continue; }
        let m = (GRID[i][c].load(Relaxed) != 0) as u32 | (((GRID[i][900 + c].load(Relaxed) != 0) as u32) << 1);
        if m != 0 { OR_HITS.fetch_add(1, Relaxed); }
        return m;
    }
    0
}

/// 0x18aa4c0 에 거는 스텁: 원래 5B 를 먼저 하고 → 은신이 아니고 와드면 r13b(이 개체를 보는 팀 비트)에 OR.
/// 스택 16 정렬 · 플래그·휘발 레지스터 보존. 개체 표 원소 = r11+r12 (칸 번호 u16 +0xc) · [rbp+0x48] = 안쪽 World.
fn stub(func: usize, ret: usize) -> Vec<u8> {
    let mut c: Vec<u8> = vec![];
    c.extend_from_slice(&MERGE_ORIG);
    c.push(0x9c); // pushfq
    c.extend_from_slice(&[0x43, 0xf6, 0x44, 0x23, 0x10, 0x04]); // test byte [r11+r12+0x10],4 (은신)
    c.extend_from_slice(&[0x0f, 0x85, 0, 0, 0, 0]); // jne → popfq
    let body = c.len();
    c.extend_from_slice(&[0x48, 0x81, 0xec, 0xc8, 0, 0, 0]); // sub rsp,0xc8
    c.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x20, 0x48, 0x89, 0x4c, 0x24, 0x28, 0x48, 0x89, 0x54, 0x24, 0x30]); // rax rcx rdx
    c.extend_from_slice(&[0x4c, 0x89, 0x44, 0x24, 0x38, 0x4c, 0x89, 0x4c, 0x24, 0x40, 0x4c, 0x89, 0x54, 0x24, 0x48, 0x4c, 0x89, 0x5c, 0x24, 0x50]); // r8 r9 r10 r11
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0x44, 0x24, 0x60, 0xf3, 0x0f, 0x7f, 0x4c, 0x24, 0x70]); // xmm0 xmm1
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0x94, 0x24, 0x80, 0, 0, 0, 0xf3, 0x0f, 0x7f, 0x9c, 0x24, 0x90, 0, 0, 0]); // xmm2 xmm3
    c.extend_from_slice(&[0xf3, 0x0f, 0x7f, 0xa4, 0x24, 0xa0, 0, 0, 0, 0xf3, 0x0f, 0x7f, 0xac, 0x24, 0xb0, 0, 0, 0]); // xmm4 xmm5
    c.extend_from_slice(&[0x48, 0x8b, 0x4d, 0x48]); // mov rcx,[rbp+0x48] (안쪽 World)
    c.extend_from_slice(&[0x43, 0x0f, 0xb7, 0x54, 0x23, 0x0c]); // movzx edx, word [r11+r12+0xc] (칸 번호)
    c.extend_from_slice(&[0x48, 0xb8]); c.extend_from_slice(&func.to_le_bytes()); c.extend_from_slice(&[0xff, 0xd0]); // call
    c.extend_from_slice(&[0x41, 0x08, 0xc5]); // or r13b,al
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0x44, 0x24, 0x60, 0xf3, 0x0f, 0x6f, 0x4c, 0x24, 0x70]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0x94, 0x24, 0x80, 0, 0, 0, 0xf3, 0x0f, 0x6f, 0x9c, 0x24, 0x90, 0, 0, 0]);
    c.extend_from_slice(&[0xf3, 0x0f, 0x6f, 0xa4, 0x24, 0xa0, 0, 0, 0, 0xf3, 0x0f, 0x6f, 0xac, 0x24, 0xb0, 0, 0, 0]);
    c.extend_from_slice(&[0x48, 0x8b, 0x44, 0x24, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28, 0x48, 0x8b, 0x54, 0x24, 0x30]); // rax rcx rdx
    c.extend_from_slice(&[0x4c, 0x8b, 0x44, 0x24, 0x38, 0x4c, 0x8b, 0x4c, 0x24, 0x40, 0x4c, 0x8b, 0x54, 0x24, 0x48, 0x4c, 0x8b, 0x5c, 0x24, 0x50]); // r8 r9 r10 r11
    c.extend_from_slice(&[0x48, 0x81, 0xc4, 0xc8, 0, 0, 0]); // add rsp,0xc8
    let skip = (c.len() - body) as i32; c[body - 4..body].copy_from_slice(&skip.to_le_bytes());
    c.push(0x9d); // popfq
    c.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0]); c.extend_from_slice(&ret.to_le_bytes());
    c
}
#[cfg(test)]
mod tests {
    #[test] fn stub_bytes() { let c = super::stub(0x1122_3344_5566, 0x7788_99aa_bbcc); assert!(c.len() < 512); println!("STUB {}", c.iter().map(|b| format!("{b:02x}")).collect::<String>()); }
}

/// 설치(게임 시작 때 한 번) — 결과 한 줄
pub fn install() -> String {
    unsafe {
        let base = GetModuleHandleW(std::ptr::null());
        if base == 0 { return "시야 OR 훅: 게임 모듈 없음".into(); }
        let at = base + RVA_MERGE;
        let mut cur = [0u8; 5];
        if !crate::mem::read_buf(at, &mut cur) { return "시야 OR 훅: 못 읽음".into(); }
        if cur != MERGE_ORIG { return format!("시야 OR 훅: 자리가 다름(버전이 다르거나 다른 모드가 걸었음) {:02x?} — 안 걺(시야판 방식만)", cur); }
        let code = stub(ward_vis as usize, at + 5);
        let tr = crate::finefog::alloc_near(at);
        let Some(rel) = (if tr == 0 { None } else { crate::finefog::rel32(at, tr) }) else { return "시야 OR 훅: 가까운 메모리 할당 실패".into() };
        std::ptr::copy_nonoverlapping(code.as_ptr(), tr as *mut u8, code.len());
        let mut patch = [0xe9u8, 0, 0, 0, 0]; patch[1..].copy_from_slice(&rel.to_le_bytes());
        let mut old = 0u32;
        if VirtualProtect(at, 5, 0x40, &mut old) == 0 { return "시야 OR 훅: 보호 해제 실패".into(); }
        std::ptr::copy_nonoverlapping(patch.as_ptr(), at as *mut u8, 5);
        VirtualProtect(at, 5, old, &mut old);
        FlushInstructionCache(-1, at, 5);
        HOOKED.store(1, Relaxed);
        format!("시야 OR 훅: 설치 RVA {RVA_MERGE:#x} (스텁 {} B)", code.len())
    }
}
