// ⚠자동 생성(tools/port_engine.py) — 원본 = tfm2_battle_lab/lab/src/mid.rs. 여기서 고치지 말고 원본을 고친 뒤 다시 돌릴 것.
//! 끝내기 텔레포트 주입 — 넥서스 마무리 시뮬 안의 「걸어서 도착할 틱」을 가로챈다(0.8.1 부터).
//! 0.8.0 까지는 도착틱이 따로 떨어진 함수(0x1086140)라 입구에서 출발 좌표만 바꾸면 됐다. 0.8.1 은 그 계산이 시뮬 0x129b970 안에 펼쳐져 있어
//! 결과가 나오는 세 자리를 5바이트 점프로 돌려, 주입 중이고 그 개체가 「나」면 착지점에서 다시 잰 값 + 채널 틱으로 바꾼다.
//! 다시 재는 식이 게임과 같은지 매번 먼저 확인한다(내 실제 좌표로 잰 값 = 게임 결과). 다르면 손대지 않고 BAD 만 센다.
//! 주입 중이 아니면(GATE 0) 비교 한 번 하고 바로 지나간다. 계산기 probe.rs 와 소환사 주문 hooks.rs 가 같이 쓴다(port_engine.py 가 복사).
//! 근거 = REPORT tfm2_battle_lab\RE\2026-12-30_0.8.1-마이그.md
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// 지금 주입 시뮬을 돌리는 스레드 수
pub static GATE: AtomicUsize = AtomicUsize::new(0);
/// 바꾼 횟수 · 식이 안 맞아 손대지 않은 횟수
pub static DONE: AtomicUsize = AtomicUsize::new(0);
pub static BAD: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);

/// (자리, 원래 바이트 — 통째로 옮겨 실행하므로 위치와 무관한 명령이어야 한다)
const SITES: [(usize, &[u8]); 3] = [
    (0x129c7fc, &[0x48, 0x89, 0x8b, 0x00, 0x02, 0x00, 0x00]),                   // mov [rbx+0x200], rcx         결과 rcx
    (0x129faaa, &[0x48, 0xb8, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x3f]), // mov rax, 0x3ffffffffffffffe  결과 rdi
    (0x12a5e41, &[0x4c, 0x89, 0xe0, 0x4d, 0x39, 0xc4]),                         // mov rax, r12 ; cmp r12, r8   결과 r8
];
const SLOT_RANGE: usize = 0x187be90; // (칸, 개체) → 사거리 + 성장 + 버프 + 추가 사거리
const NOPATH: usize = 0x3fff_ffff_ffff_ffff;
// 개체 칸
const E_BODY: usize = 0x38; const E_SPEED: usize = 0x230; const E_BODY_PCT: usize = 0x358; const E_SLOT0: usize = 0x580; const E_SLOT0_KIND: usize = 0x5b0;

// push 순서대로: r15 r14 r13 r12 r11 r10 r9 r8 rdi rsi rbp rbx rdx rcx · 복귀 주소 · rax · 자리 번호 · 플래그
const R14: usize = 1; const R13: usize = 2; const R12: usize = 3; const R9: usize = 6; const R8: usize = 7; const RDI: usize = 8; const RBX: usize = 11; const RCX: usize = 13;
const SITE: usize = 16;

std::arch::global_asm!(
    ".globl tfm2_mid_common",
    "tfm2_mid_common:",
    "push rcx", "push rdx", "push rbx", "push rbp", "push rsi", "push rdi", "push r8",
    "push r9", "push r10", "push r11", "push r12", "push r13", "push r14", "push r15",
    "mov rcx, rsp",
    "mov rbp, rsp",
    "sub rsp, 0x80",
    "and rsp, -16",
    "movdqu xmmword ptr [rsp+0x20], xmm0",
    "movdqu xmmword ptr [rsp+0x30], xmm1",
    "movdqu xmmword ptr [rsp+0x40], xmm2",
    "movdqu xmmword ptr [rsp+0x50], xmm3",
    "movdqu xmmword ptr [rsp+0x60], xmm4",
    "movdqu xmmword ptr [rsp+0x70], xmm5",
    "call {f}",
    "movdqu xmm0, xmmword ptr [rsp+0x20]",
    "movdqu xmm1, xmmword ptr [rsp+0x30]",
    "movdqu xmm2, xmmword ptr [rsp+0x40]",
    "movdqu xmm3, xmmword ptr [rsp+0x50]",
    "movdqu xmm4, xmmword ptr [rsp+0x60]",
    "movdqu xmm5, xmmword ptr [rsp+0x70]",
    "mov rsp, rbp",
    "pop r15", "pop r14", "pop r13", "pop r12", "pop r11", "pop r10", "pop r9",
    "pop r8", "pop rdi", "pop rsi", "pop rbp", "pop rbx", "pop rdx", "pop rcx",
    "ret",
    f = sym tfm2_mid_enter,
);
extern "C" { fn tfm2_mid_common(); }

unsafe fn rd<T: Copy>(a: usize) -> T { std::ptr::read_unaligned(a as *const T) }
fn ok(p: usize) -> bool { (0x10000..1 << 47).contains(&p) }

fn cell(v: usize) -> usize { (v / 32000).min(29) }
/// (sx, sy) 에서 걸어 tgt 를 칠 수 있는 거리까지 가는 틱 — 게임이 펼쳐 둔 식 그대로
unsafe fn walk_ticks(tbl: usize, len: usize, ent: usize, tgt: usize, sx: usize, sy: usize) -> Option<usize> {
    let body = |e: usize| { let (r, m) = (rd::<usize>(e + E_BODY), rd::<i32>(e + E_BODY_PCT) as i64); if m == 0 { r } else { ((m + 100) as usize).wrapping_mul(r) / 100 } };
    let reach = if rd::<i32>(ent + E_SLOT0_KIND) == -1 { 0 } else {
        let range: extern "win64" fn(usize, usize) -> usize = std::mem::transmute(BASE.load(Relaxed) + SLOT_RANGE);
        range(ent + E_SLOT0, ent).wrapping_add(body(ent)).wrapping_add(body(tgt))
    };
    let (tx, ty): (usize, usize) = (rd(tgt), rd(tgt + 8));
    let k = (cell(sy) * 30 + cell(sx)) * 900 + cell(ty) * 30 + cell(tx);
    if k >= len || !ok(tbl) { return None; }
    let speed = rd::<usize>(ent + E_SPEED).max(1);
    let d = rd::<u16>(tbl + k * 2) as usize;
    let t = if d == 0xffff { NOPATH } else { d * 0x1900 / speed };
    Some(t.saturating_sub(reach / speed))
}

#[no_mangle]
extern "C" fn tfm2_mid_enter(regs: *mut usize) {
    let _ = std::panic::catch_unwind(|| unsafe {
        let r = |i: usize| *regs.add(i);
        // [켜짐, 나, 내 x, 내 y, 목적지 x, 목적지 y, 채널 틱] — 이 스레드 것
        let inj = super::mid_inj();
        if inj[0] == 0 || !ok(inj[1]) { return; }
        let rbx = r(RBX);
        let (ent, tgt, table, out) = match r(SITE) {
            0 => (rd::<usize>(rbx + 0xc0), rd::<usize>(rbx + 0x110), r(R12) + 0x18, RCX),
            1 => (rd::<usize>(rbx + 0x60), rd::<usize>(rd::<usize>(rbx + 0xd8) + 8 * rd::<usize>(rd::<usize>(rbx + 0x210) + r(R14) * 0x140)), rd::<usize>(rbx + 0x200) + 0x18, RDI),
            _ => (rd::<usize>(r(R13)), rd::<usize>(rd::<usize>(rbx + 0x98) + 8 * r(R9)), rd::<usize>(rbx + 0x90) + 8, R8),
        };
        if ent != inj[1] || !ok(tgt) || !ok(table) { return; }
        let (tbl, len): (usize, usize) = (rd(table), rd(table + 8));
        if walk_ticks(tbl, len, ent, tgt, inj[2], inj[3]) != Some(r(out)) { BAD.fetch_add(1, Relaxed); return; }
        let Some(t) = walk_ticks(tbl, len, ent, tgt, inj[4], inj[5]) else { return };
        *regs.add(out) = if t < NOPATH { t.saturating_add(inj[6]).min(NOPATH - 1) } else { t };
        DONE.fetch_add(1, Relaxed);
    });
}

/// 세 자리를 모두 건다(하나라도 바이트가 다르면 아무것도 안 바꾼다)
pub unsafe fn install(base: usize) -> Result<(), String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualAlloc(a: usize, n: usize, t: u32, p: u32) -> usize;
        fn VirtualProtect(a: usize, n: usize, p: u32, o: *mut u32) -> i32;
        fn FlushInstructionCache(h: usize, a: usize, n: usize) -> i32;
    }
    BASE.store(base, Relaxed);
    for (rva, want) in SITES {
        let cur: Vec<u8> = (0..want.len()).map(|k| rd::<u8>(base + rva + k)).collect();
        if cur != want { return Err(format!("game+0x{rva:x} 원래 바이트 다름 {cur:02x?}")); }
    }
    // 5바이트 점프가 닿는 곳(모듈 앞뒤 2GB 안)의 실행 메모리
    let mut mem = 0;
    'find: for k in 1..0x4000usize {
        for a in [base.wrapping_sub(k << 16), base.wrapping_add(0x0800_0000).wrapping_add(k << 16)] {
            mem = VirtualAlloc(a, 4096, 0x3000, 0x40);
            if mem != 0 { break 'find; }
        }
    }
    if mem == 0 || (mem as i64 - base as i64).abs() > 0x7000_0000 { return Err("가까운 실행 메모리 없음".into()); }
    let mut code: Vec<u8> = vec![];
    let mut starts = [0usize; SITES.len()];
    for (site, (rva, orig)) in SITES.iter().enumerate() {
        while code.len() % 16 != 0 { code.push(0xcc); }
        starts[site] = mem + code.len();
        let back = base + rva + orig.len();
        let tail = |c: &mut Vec<u8>| { c.push(0x9d); c.extend_from_slice(orig); c.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0]); c.extend_from_slice(&back.to_le_bytes()); };
        code.extend_from_slice(&[0x9c, 0x50, 0x48, 0xb8]); code.extend_from_slice(&(&GATE as *const AtomicUsize as usize).to_le_bytes()); // pushfq ; push rax ; mov rax, &GATE
        code.extend_from_slice(&[0x48, 0x83, 0x38, 0x00, 0x58]);       // cmp qword [rax], 0 ; pop rax
        code.extend_from_slice(&[0x75, (1 + orig.len() + 14) as u8]);  // jne 느린 길
        tail(&mut code);
        code.extend_from_slice(&[0x6a, site as u8, 0x50, 0x48, 0xb8]); code.extend_from_slice(&(tfm2_mid_common as *const () as usize).to_le_bytes()); // push 자리 ; push rax ; mov rax, 공용
        code.extend_from_slice(&[0xff, 0xd0, 0x58, 0x48, 0x8d, 0x64, 0x24, 0x08]); // call rax ; pop rax ; lea rsp, [rsp+8]
        tail(&mut code);
    }
    std::ptr::copy_nonoverlapping(code.as_ptr(), mem as *mut u8, code.len());
    FlushInstructionCache(usize::MAX, mem, code.len());
    for (site, (rva, orig)) in SITES.iter().enumerate() {
        let at = base + rva;
        let mut old = 0u32;
        if VirtualProtect(at, orig.len(), 0x40, &mut old) == 0 { return Err(format!("game+0x{rva:x} VirtualProtect 실패")); }
        let mut j = vec![0xe9]; j.extend_from_slice(&((starts[site] as i64 - (at + 5) as i64) as i32).to_le_bytes()); j.resize(orig.len(), 0x90);
        std::ptr::copy_nonoverlapping(j.as_ptr(), at as *mut u8, j.len());
        VirtualProtect(at, orig.len(), old, &mut old);
        FlushInstructionCache(usize::MAX, at, orig.len());
    }
    Ok(())
}
