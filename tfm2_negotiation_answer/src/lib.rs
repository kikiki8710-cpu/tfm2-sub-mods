// tfm2_negotiation_answer (협상 답지) — 선수 연봉·이적료 협상의 「수락선」을 그대로 보여 준다 (v0.1.0 · 게임 0.8.0)
// =====================================================================================
// 근거(정적 RE · 0.8.0b 분석 → 0.8.0 정식 RVA · 2026-12-11 · 런타임 미검증):
//   REPORT\tfm2_negotiation_answer\RE\2026-12-11_0.8.0_연봉_수락선_UI범위.md
//   REPORT\tfm2_negotiation_answer\RE\2026-12-11_0.8.0_이적료_바닥가_수락선.md
//
// [1] 연봉 — 선수 응답 판정(0x1dd0250)의 첫 분기 = 「제안(주급×52 + 인센티브 기대가치) ≥ 요구액」 이면 수락.
//     요구액 = 0x1dcda10(out, db, market, athlete, team*, 위상, 연수) 의 out+0x38 그대로.
//     게임 창 「최소 X~Y」 = 같은 값 × (1 ∓ w), w = 폭 함수 0x30e9bb0(스카우트 정보 충분도) → w 를 0 으로 돌려 한 값으로.
//     표(연수 1~5 × 위상 0~4) = 창 응답을 만드는 서버 생산자 0x30f39c0 반환 직후, 같은 스레드에서 요구액 함수를 25번 불러 만든다.
//       · 요구액 함수 「입구」로 부른다 → 다른 모드(tfm2_salary_rework)가 요구액을 바꾸고 있어도 실제 판정과 같은 값.
//       · team* 는 게임이 방금 같은 스레드에서 요구액 함수를 부를 때 넘긴 값을 관찰해 얻는다(관찰 전용 입구 훅, 체인 지원).
// [2] 이적료 — AI 판매 구단 판정(비교기 0x1dd0590): 바닥 F' · 첫 호가 C = max(e^s·B, F') ·
//     수락선 Y = F'·(max(start,F')/F')^{1−1/(q+1)}, q = ⌊(6−n−1)/2⌋, n = 협상 문서 수(내 다음 제안 포함), start = 직전 판매측 역제안(없으면 C).
//     ⟹ 첫 제안 C^{2/3}F^{1/3} · 둘째 C^{1/3}F^{2/3} · 셋째부터 F. 마감 2일 전이면 바로 F(모드는 마감일을 몰라 반영 못 함 — README).
//     F = 0x1852a90(RosterIndex, db, db+0x18b90, 판매팀, 선수 id, 구매팀) (게임 「스카우터 추정」 경로가 부르는 바닥 함수).
//     생산자 out: +0x08/+0x10/+0x18 예상 이적료 하·중·상 ← Y / +0x30 태그 · +0x38/+0x40 스카우터 추정 하·상 ← F.
//     F 가 중앙의 0.95 이상이면 클라가 숫자 대신 「거의 물러서지 않을 것」 문구를 띄운다 → 클라 0x309edf8 `73 1a` → `66 90`.
//
// 안전 규칙
//   · 모든 패치·훅은 입구/주변 바이트를 대조하고 다르면 그 부분만 걸지 않는다(바닐라).
//   · 입구가 이미 외부 훅(48 b8 <tgt> ff e0)이면 그 대상으로 체인한다.
//   · detour 본문은 catch_unwind, 포인터는 VirtualQuery 로 읽기 가능 확인 후 읽는다.
// =====================================================================================

use mod_api_stable::{declare_stable_mod, ClientSceneKindV1, LogLevel, StableClient, StableExtension, StableHost, StableMod};
use std::cell::Cell;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MOD_ID: &str = "tfm2_negotiation_answer";
const CFG_NAME: &str = "tfm2_negotiation_answer.cfg";
const LOG_NAME: &str = "tfm2_negotiation_answer.txt";
const GAME_VER: &str = "0.8.0";

mod lang;
mod currency;
use lang::l;

// ── 게임 지점 (0.8.0 정식 · exe sha256 7AA5B130… · 2026-12-11) ──
const PUSH8_A: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53]; // push r15…rbx (rbp 가 7번째)
const PUSH8_B: [u8; 12] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53]; // push rbp, r15…rbx
const RVA_DEMAND: usize = 0x1dcda10;   // 선수 연간 요구액 (out, db, market, athlete, team*, status, years) → out+0x38
const RVA_WIDTH: usize = 0x30e9bb0;    // 연봉·이적료 표시 범위 폭 w : (db, team_id, athlete*) → f64
const RVA_PRODUCER: usize = 0x30f39c0; // 협상 정보 서버 생산자 : (out 0x68B, db, RosterIndex, 유저팀 id 목록, len, 내 팀 id, 선수 id)
const RVA_FLOOR: usize = 0x1852a90;    // 판매 바닥가 Option<f64> : (RosterIndex, db, market, 판매팀 id, 선수 id, 구매팀 id) → rax=1, xmm0
const RVA_FIRM_CMP: usize = 0x309edf4; // 클라: ucomisd xmm0,xmm1 ; jae → deal_firm
const ORIG_FIRM_CMP: [u8; 8] = [0x66, 0x0f, 0x2e, 0xc1, 0x73, 0x1a, 0x31, 0xc0];
const OUT_DEMAND: usize = 0x38;

// ── 구조체 오프셋 (0.8.0) ──
const ATH_CONTRACT_TAG: usize = 0x548; // i64, −1 = 무계약(FA)
const ATH_TREQ_PTR: usize = 0x568;     // 이적 요청 Vec ptr (64B 행)
const ATH_TREQ_LEN: usize = 0x570;
const ATH_CONTRACT_TEAM: usize = 0x590;// u64 계약 팀 id
const ATH_ID: usize = 0x748;           // u64 선수 id
const TEAM_ID: usize = 0x610;          // u64 팀 id
const DB_MARKET: usize = 0x18b90;      // 시장 (db + )
const ROW_DOCS_PTR: usize = 0x08; const ROW_DOCS_LEN: usize = 0x10; const ROW_TEAM: usize = 0x18; const ROW_SIZE: usize = 0x40;
const DOC_FEE: usize = 0x18; const DOC_DRAFT: usize = 0x24; const DOC_SIDE: usize = 0x25; const DOC_SIZE: usize = 0x28;
// 생산자 out
const O_FEE_TAG: usize = 0x00; const O_FEE_LO: usize = 0x08; const O_FEE_MID: usize = 0x10; const O_FEE_HI: usize = 0x18;
const O_DEAL_TAG: usize = 0x30; const O_DEAL_LO: usize = 0x38; const O_DEAL_HI: usize = 0x40;
const O_SAL_MID: usize = 0x50;

type DemandFn = unsafe extern "win64" fn(usize, usize, usize, usize, usize, usize, usize) -> usize;
type WidthFn = unsafe extern "win64" fn(usize, usize, usize) -> f64;
type ProducerFn = unsafe extern "win64" fn(usize, usize, usize, usize, usize, usize, usize, usize, usize) -> usize;
type VWrapFn = unsafe extern "win64" fn(usize, usize, usize, usize, usize) -> f64;
const RVA_VWRAP: usize = 0x1dcdd70;   // 연봉 환산 x = 주급×52 + 보너스 V (0.8.0 정식 · RE 12-11)
const PRO_VWRAP: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83];
static P_VWRAP: AtomicUsize = AtomicUsize::new(0);

static T_DEMAND: AtomicUsize = AtomicUsize::new(0);
static T_WIDTH: AtomicUsize = AtomicUsize::new(0);
static T_PRODUCER: AtomicUsize = AtomicUsize::new(0);
static P_DEMAND_ENTRY: AtomicUsize = AtomicUsize::new(0);
static P_FLOOR: AtomicUsize = AtomicUsize::new(0);
static CFG: OnceLock<Cfg> = OnceLock::new();
static N_WIDTH: AtomicU64 = AtomicU64::new(0);
static N_PROD: AtomicU64 = AtomicU64::new(0);
static N_TABLE: AtomicU64 = AtomicU64::new(0);
static N_FEE: AtomicU64 = AtomicU64::new(0);
static N_NOREC: AtomicU64 = AtomicU64::new(0);
static S_TABLE: AtomicU64 = AtomicU64::new(0);
static S_FEE: AtomicU64 = AtomicU64::new(0);

type BOOL = i32; type DWORD = u32; type HMODULE = usize;
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> usize;
    fn GetModuleHandleExW(flags: u32, addr: *const u16, h: *mut HMODULE) -> BOOL;
    fn GetModuleFileNameW(h: HMODULE, buf: *mut u16, sz: DWORD) -> DWORD;
    fn VirtualProtect(addr: usize, size: usize, new_protect: u32, old: *mut u32) -> BOOL;
    fn VirtualQuery(addr: *const core::ffi::c_void, buf: *mut MemBasicInfo, len: usize) -> usize;
    fn VirtualAlloc(addr: usize, size: usize, alloc_type: u32, protect: u32) -> usize;
    fn FlushInstructionCache(proc: usize, addr: usize, sz: usize) -> BOOL;
    fn GetCurrentProcess() -> usize;
}
#[repr(C)] #[derive(Default)]
struct MemBasicInfo { base: usize, alloc_base: usize, alloc_protect: u32, _p0: u32,
    region_size: usize, state: u32, protect: u32, typ: u32, _p1: u32 }

#[inline] fn ptr_ok(a: usize) -> bool { a >= 0x10000 && a < (1usize << 48) }
unsafe fn readable(addr: usize, len: usize) -> bool {
    if !ptr_ok(addr) || len == 0 { return false; }
    let mut mbi = MemBasicInfo::default();
    if VirtualQuery(addr as *const _, &mut mbi, core::mem::size_of::<MemBasicInfo>()) == 0 { return false; }
    const COMMIT: u32 = 0x1000; const RD: u32 = 0x02|0x04|0x20|0x40; const GUARD: u32 = 0x01|0x100;
    if mbi.state != COMMIT || mbi.protect & GUARD != 0 || mbi.protect & RD == 0 { return false; }
    addr + len <= mbi.base + mbi.region_size
}
#[inline] unsafe fn rd_u64(a: usize) -> u64 { core::ptr::read_unaligned(a as *const u64) }
#[inline] unsafe fn rd_f64(a: usize) -> f64 { core::ptr::read_unaligned(a as *const f64) }
#[inline] unsafe fn rd_u8(a: usize) -> u8 { core::ptr::read_unaligned(a as *const u8) }
#[inline] unsafe fn wr_u64(a: usize, v: u64) { core::ptr::write_unaligned(a as *mut u64, v) }
#[inline] unsafe fn wr_f64(a: usize, v: f64) { core::ptr::write_unaligned(a as *mut f64, v) }

fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }
fn dir() -> Option<PathBuf> { unsafe {
    let mut h: HMODULE = 0;
    if GetModuleHandleExW(0x4|0x2, dir as *const () as *const u16, &mut h) == 0 || h == 0 { return None; }
    let mut b = [0u16; 4096];
    let n = GetModuleFileNameW(h, b.as_mut_ptr(), b.len() as DWORD);
    if n == 0 { return None; }
    let mut p = PathBuf::from(String::from_utf16_lossy(&b[..n as usize])); p.pop(); Some(p)
}}
fn log(s: &str) {
    if let Some(mut p) = dir() {
        p.push(LOG_NAME);
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
            let _ = write!(f, "{}", s); let _ = f.flush();
        }
    }
}

// ───────────────────────────── 설정 ─────────────────────────────

#[derive(Clone)]
struct Cfg { enabled: bool, salary_exact: bool, salary_table: bool, fee_answer: bool, firm_patch: bool, log_samples: u64 }
impl Default for Cfg {
    fn default() -> Self { Cfg { enabled: true, salary_exact: true, salary_table: true, fee_answer: true, firm_patch: true, log_samples: 20 } }
}
const CFG_TEMPLATE: &str = "\
# ============================================================================
#  협상 답지 설정 (tfm2_negotiation_answer · 게임 0.8.0)
# ============================================================================
#  형식: 키 = 값    # 로 시작하는 줄은 무시합니다.
#  고친 뒤 게임을 다시 켜야 적용됩니다. 이 파일을 지우면 다음 실행 때 기본값으로 다시 만들어집니다.
# ============================================================================

# 모드 전체 (1 = 켬, 0 = 끔 → 완전히 바닐라)
enabled = 1

# 연봉 협상 창의 「최소 X~Y 이상의 연봉을 원합니다」를 정확한 수락선 하나로 바꾸기 (1 = 켬)
salary_exact = 1

# 연봉 협상 창에 지금 조건의 수락선 한 줄과 「협상 답 보기」 창(1~5년 × 위상 수락표 · 보너스 환산) 띄우기 (1 = 켬)
salary_table = 1

# 이적 협상 창에 이번 제안 수락선과 하한 보이기 (예상 이적료 자리 = 수락선, 스카우터 추정 자리 = 하한 · 조항 반영 한 줄과 「협상 답 보기」 창 포함) (1 = 켬)
fee_answer = 1

# 하한이 예상 이적료에 가까울 때(95% 이상)도 「거의 물러서지 않을 것」 대신 금액 보이기 (1 = 켬)
deal_firm_number = 1

# 로그에 남길 계산 표본 수 (표·이적료 각각)
log_samples = 20
";

fn load_config() -> (Cfg, Vec<String>) {
    let mut c = Cfg::default();
    let mut notes = Vec::new();
    let Some(mut p) = dir() else { return (c, notes); };
    p.push(CFG_NAME);
    let text = match fs::read(&p) {
        Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string(),
        Err(_) => {
            match fs::write(&p, CFG_TEMPLATE.as_bytes()) { Ok(_) => notes.push("cfg 새로 만듦(기본값)".into()), Err(e) => notes.push(format!("cfg 만들기 실패 {}", e)) }
            return (c, notes);
        }
    };
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') { continue; }
        let Some((k, v)) = l.split_once('=') else { continue; };
        let (k, v) = (k.trim(), v.split('#').next().unwrap_or("").trim());
        let b = v == "1" || v.eq_ignore_ascii_case("true");
        match k {
            "enabled" => c.enabled = b,
            "salary_exact" => c.salary_exact = b,
            "salary_table" => c.salary_table = b,
            "fee_answer" => c.fee_answer = b,
            "deal_firm_number" => c.firm_patch = b,
            "log_samples" => if let Ok(n) = v.parse() { c.log_samples = n },
            _ => notes.push(format!("모르는 키 무시: {}", k)),
        }
    }
    (c, notes)
}

// ───────────────────────────── 서버 ↔ 클라 공유 ─────────────────────────────

/// 선수 id → 수락선 표. cells[위상 0..5][연수 1..=5 → 0..5] (연간 원, 실패 칸 = NaN)
#[derive(Clone)]
struct Table {
    cells: [[f64; 5]; 5], team: u64, t_ms: u64, seq: u64,
    /// 보너스 1원 = 연봉 몇 원 (게임 0x1dcdd70 V 를 조항 1개·bonus 1원으로 불러 얻음 · NaN = 못 구함)
    /// bonus[0 출전 / 1 승리 / 2 POG][위상], rank[우승·준우승·4위 이내·6위 이내] (위상 무관)
    bonus: [[f64; 5]; 3], rank: [f64; 4],
}
static TABLES: Mutex<Option<HashMap<u64, Table>>> = Mutex::new(None);
static TABLE_SEQ: AtomicU64 = AtomicU64::new(0);

/// 선수 id → 이적료 답(이번 제안 수락선 + 거절될 때마다 이어질 수락선 + 바닥가). 2차 이후 창은 게임이
/// 「예상 이적료」 줄을 안 그리므로(1호기 12-11) 클라 패널로 보여 준다.
#[derive(Clone)]
struct FeeInfo { chain: Vec<f64>, f: f64, n: u64, seq: u64 }
static FEES: Mutex<Option<HashMap<u64, FeeInfo>>> = Mutex::new(None);
/// 선수 id → 창에서 지금 고른 (위상 0..5, 연수 index 0..5). 게임 협상 정보 생산자가 요구액 함수를 부를 때 넘긴 값
/// (클라 드롭다운 index 는 목록 구성이 창마다 달라 위상으로 못 쓴다 — 1호기 12-11: sel 2 가 주전일 때도 주요일 때도 있음)
static SELS: Mutex<Option<HashMap<u64, (usize, usize)>>> = Mutex::new(None);
static S_SEL: AtomicU64 = AtomicU64::new(0);

// 요구액 함수 관찰 기록(스레드별 링) — 같은 스레드에서 게임이 방금 넘긴 athlete*·team*·market 을 찾는다
#[derive(Clone, Copy)]
struct Rec { db: usize, market: usize, ath: usize, team: usize, st: usize, yrs: usize, v: f64 }
const RING: usize = 8;
thread_local! {
    static RECS: Cell<[Rec; RING]> = const { Cell::new([Rec { db: 0, market: 0, ath: 0, team: 0, st: 9, yrs: 0, v: 0.0 }; RING]) };
    static REC_I: Cell<usize> = const { Cell::new(0) };
    static IN_TABLE: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "win64" fn demand_detour(out: usize, db: usize, market: usize, ath: usize, team: usize, st: usize, yrs: usize) -> usize {
    let tr: DemandFn = core::mem::transmute(T_DEMAND.load(Ordering::Relaxed));
    let r = tr(out, db, market, ath, team, st, yrs);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if IN_TABLE.with(|c| c.get()) { return; }
        let i = REC_I.with(|c| { let i = c.get(); c.set((i + 1) % RING); i });
        let v = if readable(out, OUT_DEMAND + 8) { rd_f64(out + OUT_DEMAND) } else { f64::NAN };
        // 위상·연수는 작은 정수 인자라 스택 슬롯의 위쪽 바이트가 쓰레기일 수 있다(1호기 12-11: yrs 0x1aa1ced0001 → 선택 못 읽음) → 아래 바이트만
        RECS.with(|c| { let mut a = c.get(); a[i] = Rec { db, market, ath, team, st: st & 0xff, yrs: yrs & 0xff, v }; c.set(a); });
    }));
    r
}

/// 같은 스레드 링에서 (선수 id, 팀 id) 가 맞는 최근 기록
unsafe fn find_rec(ath_id: u64, team_id: Option<u64>) -> Option<Rec> {
    let a = RECS.with(|c| c.get());
    let i0 = REC_I.with(|c| c.get());
    for k in 1..=RING {
        let r = a[(i0 + RING - k) % RING];
        if !readable(r.ath, ATH_ID + 8) || !ptr_ok(r.db) || !ptr_ok(r.market) { continue; }
        if rd_u64(r.ath + ATH_ID) != ath_id { continue; }
        if let Some(t) = team_id {
            if !readable(r.team, TEAM_ID + 8) || rd_u64(r.team + TEAM_ID) != t { continue; }
        }
        return Some(r);
    }
    None
}

unsafe extern "win64" fn width_detour(db: usize, tid: usize, ath: usize) -> f64 {
    N_WIDTH.fetch_add(1, Ordering::Relaxed);
    let exact = CFG.get().map(|c| c.salary_exact).unwrap_or(false);
    if exact { return 0.0; }
    let tr: WidthFn = core::mem::transmute(T_WIDTH.load(Ordering::Relaxed));
    tr(db, tid, ath)
}

/// 요구액 함수 입구로 (위상, 연수) 하나를 계산
unsafe fn demand_at(rec: &Rec, st: usize, yrs: usize) -> f64 {
    let f: DemandFn = core::mem::transmute(P_DEMAND_ENTRY.load(Ordering::Relaxed));
    let mut buf = [0u64; 32];
    let p = buf.as_mut_ptr() as usize;
    f(p, rec.db, rec.market, rec.ath, rec.team, st, yrs);
    let v = rd_f64(p + OUT_DEMAND);
    if v.is_finite() && v > 0.0 { v } else { f64::NAN }
}

/// 보너스 조항 1개(bonus 1원)의 연봉 환산액 = 게임 래퍼 0x1dcdd70(db, market, athlete*, team*, doc*) = doc주급×52 + V.
/// 합성 doc: +0x00 cap / +0x08 조항 ptr / +0x10 len / +0x18 주급 0.0 / +0x34 위상. 조항 24B = 태그 u64 · bonus f64 · rank u64.
/// (RE 2026-12-11 보너스V_직접호출_규약 — RNG·전역 쓰기 없음, 서버 스레드 요구액 직후 = 게임 자기 호출 위치와 같은 조건)
unsafe fn bonus_rate(rec: &Rec, tag: u64, rank: u64, st: u8) -> f64 {
    let fp = P_VWRAP.load(Ordering::Relaxed);
    if fp == 0 || tag > 3 || st > 4 || !readable(rec.team, TEAM_ID + 0x10) { return f64::NAN; }
    let f: VWrapFn = core::mem::transmute(fp);
    let clause: [u64; 3] = [tag, 1.0f64.to_bits(), rank];
    let mut doc = [0u64; 16];
    doc[0] = 1;
    doc[1] = clause.as_ptr() as u64;
    doc[2] = 1;
    doc[3] = 0.0f64.to_bits();
    let d = doc.as_mut_ptr() as *mut u8;
    *d.add(0x34) = st;
    let v = f(rec.db, rec.market, rec.ath, rec.team, doc.as_ptr() as usize);
    if v.is_finite() && v >= 0.0 { v } else { f64::NAN }
}

unsafe fn make_table(rec: &Rec, ath_id: u64, team_id: u64) {
    // 같은 선수를 2초 안에 다시 만들지 않는다(일괄 생산 대비)
    {
        let g = TABLES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = g.as_ref().and_then(|m| m.get(&ath_id)) {
            if t.team == team_id && now_ms().saturating_sub(t.t_ms) < 2000 { return; }
        }
    }
    let mut cells = [[f64::NAN; 5]; 5];
    IN_TABLE.with(|c| c.set(true));
    for st in 0..5 { for y in 0..5 { cells[st][y] = demand_at(rec, st, y + 1); } }
    IN_TABLE.with(|c| c.set(false));
    let mut bonus = [[f64::NAN; 5]; 3];
    let mut rank = [f64::NAN; 4];
    if P_VWRAP.load(Ordering::Relaxed) != 0 {
        // 조항 태그: 0 POG · 1 리그 순위 · 2 경기 출전 · 3 경기 승리 (범위 밖 = 게임 점프테이블 크래시 → 상수만 넣는다)
        for st in 0..5u8 {
            bonus[0][st as usize] = bonus_rate(rec, 2, 0, st);
            bonus[1][st as usize] = bonus_rate(rec, 3, 0, st);
            bonus[2][st as usize] = bonus_rate(rec, 0, 0, st);
        }
        for (i, r) in [1u64, 2, 4, 6].iter().enumerate() { rank[i] = bonus_rate(rec, 1, *r, 2); }
    }
    let seq = TABLE_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    {
        let mut g = TABLES.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() > 256 {
            let cut = now_ms().saturating_sub(10 * 60 * 1000);
            m.retain(|_, t| t.t_ms > cut);
        }
        m.insert(ath_id, Table { cells, team: team_id, t_ms: now_ms(), seq, bonus, rank });
    }
    N_TABLE.fetch_add(1, Ordering::Relaxed);
    let lim = CFG.get().map(|c| c.log_samples).unwrap_or(0);
    if S_TABLE.fetch_add(1, Ordering::Relaxed) < lim {
        let mut s = format!("[표] 선수 {} 팀 {} (억/년, 행=위상 핵심·주요·주전·후보·유망주, 열=1~5년)\n", ath_id, team_id);
        for st in 0..5 {
            s.push_str("      ");
            for y in 0..5 { s.push_str(&format!("{:>8.3}", cells[st][y] / 1e8)); }
            s.push('\n');
        }
        s.push_str(&format!("      보너스 1원=연봉(위상별) 출전 {:.3?} · 승리 {:.3?} · POG {:.3?} · 순위(1·2·4·6) {:.3?}\n", bonus[0], bonus[1], bonus[2], rank));
        log(&s);
    }
}

/// 바닥가 F (게임 0x1852a90). Option<f64> 를 rax(태그)·xmm0(값)으로 돌려주므로 asm 으로 부른다.
unsafe fn call_floor(ri: usize, db: usize, market: usize, sell: u64, ath_id: u64, buy: u64) -> Option<f64> {
    let fp = P_FLOOR.load(Ordering::Relaxed);
    if fp == 0 { return None; }
    let ok: u64;
    let f: f64;
    core::arch::asm!(
        "mov r12, rsp",
        "and rsp, -16",
        "sub rsp, 0x40",
        "mov [rsp+0x20], r10",
        "mov [rsp+0x28], r11",
        "call rax",
        "mov rsp, r12",
        inout("rax") fp => ok,
        in("rcx") ri, in("rdx") db, in("r8") market, in("r9") sell,
        in("r10") ath_id, in("r11") buy,
        out("r12") _,
        lateout("xmm0") f,
        clobber_abi("win64"),
    );
    if ok & 0xff == 1 && f.is_finite() && f > 0.0 { Some(f) } else { None }
}

struct FeeCalc { f: f64, c: f64, n: u64, prev: Option<f64>, y: f64, mid0: f64, docs: String }

unsafe fn fee_compute(out: usize, db: usize, ri: usize, list: usize, len: usize, my: u64, ath_id: u64, ath: usize) -> Option<FeeCalc> {
    if rd_u64(out + O_FEE_TAG) & 0xff != 1 { return None; }          // 판매 의사 없음·창 밖
    if !readable(ath, ATH_ID + 8) { return None; }
    if rd_u64(ath + ATH_CONTRACT_TAG) as i64 == -1 { return None; }  // FA = 이적료 없음
    let sell = rd_u64(ath + ATH_CONTRACT_TEAM);
    if sell == my { return None; }
    if len > 0 && len < 64 && readable(list, len * 8) {               // 판매 구단이 사람 팀이면 손대지 않음
        for i in 0..len { if rd_u64(list + 8 * i) == sell { return None; } }
    }
    let mid0 = rd_f64(out + O_FEE_MID);                                // 바닐라 중앙 = max(호가 e^s·B, 경쟁 최고액)
    if !mid0.is_finite() || mid0 <= 0.0 { return None; }
    let f = call_floor(ri, db, db + DB_MARKET, sell, ath_id, my)?;
    let c = mid0.max(f);                                               // C = max(A', F) (02 §2-2 · 경쟁 반영 근사)
    // 내 협상 행: n = 초안 아닌 문서 수 + 1(지금 낼 제안), prev = 판매측(+0x25 == 0) 마지막 초안 아닌 문서 fee
    // 초안(+0x24 != 0)은 창에서 고른 「지금 낼 제안」 자체라 세지 않는다 — 세면 첫 제안이 2번째로 잡혀 수락선이 낮아진다(03 · 12-11)
    let mut n = 1u64;
    let mut prev = None;
    let mut docs = String::new();
    let rp = rd_u64(ath + ATH_TREQ_PTR) as usize;
    let rl = rd_u64(ath + ATH_TREQ_LEN) as usize;
    if rl > 0 && rl < 256 && readable(rp, rl * ROW_SIZE) {
        for i in 0..rl {
            let row = rp + i * ROW_SIZE;
            if rd_u64(row + ROW_TEAM) != my { continue; }
            let dp = rd_u64(row + ROW_DOCS_PTR) as usize;
            let dl = rd_u64(row + ROW_DOCS_LEN) as usize;
            if dl > 0 && dl < 256 && readable(dp, dl * DOC_SIZE) {
                let mut real = 0u64;
                for j in 0..dl {
                    let d = dp + j * DOC_SIZE;
                    let (dr, sd, fi, st) = (rd_u8(d + DOC_DRAFT), rd_u8(d + DOC_SIDE), rd_u8(d + DOC_SIDE + 1), rd_u8(d + DOC_SIDE + 2));
                    docs.push_str(&format!(" [초안{} 측{} 최종{} 상태{} {:.3}억]", dr, sd, fi, st, rd_f64(d + DOC_FEE) / 1e8));
                    if dr != 0 { continue; }
                    real += 1;
                    if sd == 0 { let v = rd_f64(d + DOC_FEE); prev = if v.is_finite() && v > 0.0 { Some(v) } else { None }; }
                }
                n = real + 1;
            }
            break;
        }
    }
    let y = accept_line(f, n, prev.unwrap_or(c));
    if !y.is_finite() { return None; }
    Some(FeeCalc { f, c, n, prev, y, mid0, docs })
}

/// 판매 비교기 수락선(RE 이적료 §2): n = 이번 제안까지 문서 수, start = 직전 판매측 역제안(없으면 C)
fn accept_line(f: f64, n: u64, start: f64) -> f64 {
    if n + 1 >= 6 { return f; }
    let q = ((6 - (n + 1)) >> 1) as f64;
    f * (start.max(f) / f).powf(1.0 - 1.0 / (q + 1.0))
}

/// 이번 수락선부터, 거절될 때마다(판매측 역제안 = 그때 수락선, 문서 +2) 이어지는 수락선 — 바닥가에서 끝
fn accept_chain(f: f64, n: u64, y: f64) -> Vec<f64> {
    let mut v = vec![y];
    let (mut n, mut last) = (n, y);
    while n + 1 < 6 && v.len() < 6 {
        n += 2;
        last = accept_line(f, n, last);
        if !last.is_finite() { break; }
        v.push(last);
    }
    v
}

unsafe extern "win64" fn producer_detour(out: usize, db: usize, ri: usize, list: usize, len: usize, my: usize, aid: usize, a8: usize, a9: usize) -> usize {
    let tr: ProducerFn = core::mem::transmute(T_PRODUCER.load(Ordering::Relaxed));
    let r = tr(out, db, ri, list, len, my, aid, a8, a9);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(c) = CFG.get() else { return; };
        N_PROD.fetch_add(1, Ordering::Relaxed);
        if !readable(out, 0x68) || !ptr_ok(db) { return; }
        let (my, aid) = (my as u64, aid as u64);
        if my > u32::MAX as u64 || aid > u32::MAX as u64 { return; }  // id 가 아니면(인자 해석 어긋남) 손대지 않음
        let Some(rec) = find_rec(aid, Some(my)).or_else(|| find_rec(aid, None)) else { N_NOREC.fetch_add(1, Ordering::Relaxed); return; };
        if S_SEL.load(Ordering::Relaxed) < 8 {
            let a = RECS.with(|c| c.get()); let i0 = REC_I.with(|c| c.get());
            let mut s = String::new();
            for k in 1..=4 { let r = a[(i0 + RING - k) % RING]; s.push_str(&format!(" [{}] ath {:x} st {:#x} yrs {:#x} v {:.4}", k, r.ath, r.st, r.yrs, r.v / 1e8)); }
            log(&format!("[선택 원자료] 선수 {} 생산자 연봉 중앙 {:.4}억 ·{}\n", aid, rd_f64(out + O_SAL_MID) / 1e8, s));
        }
        if rec.st < 5 && (1..=5).contains(&rec.yrs) {
            let mut g = SELS.lock().unwrap_or_else(|e| e.into_inner());
            let m = g.get_or_insert_with(HashMap::new);
            if m.len() > 256 { m.clear(); }
            m.insert(aid, (rec.st, rec.yrs - 1));
            if S_SEL.fetch_add(1, Ordering::Relaxed) < 8 {
                log(&format!("[선택] 선수 {} 위상 {} 연수 {} 요구액 {:.4}억 · 생산자 연봉 중앙 {:.4}억\n", aid, rec.st, rec.yrs, rec.v / 1e8, rd_f64(out + O_SAL_MID) / 1e8));
            }
        }
        // [1] 표
        if c.salary_table && readable(rec.team, TEAM_ID + 8) && rd_u64(rec.team + TEAM_ID) == my && P_DEMAND_ENTRY.load(Ordering::Relaxed) != 0 {
            make_table(&rec, aid, my);
        }
        // [2] 이적료
        if c.fee_answer {
            let got = fee_compute(out, db, ri, list, len, my, aid, rec.ath);
            {
                let mut g = FEES.lock().unwrap_or_else(|e| e.into_inner());
                let m = g.get_or_insert_with(HashMap::new);
                match &got {
                    Some(k) => {
                        if m.len() > 256 { m.clear(); }
                        let seq = TABLE_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
                        m.insert(aid, FeeInfo { chain: accept_chain(k.f, k.n, k.y), f: k.f, n: k.n, seq });
                    }
                    None => { m.remove(&aid); }   // 팔 생각 없음·FA·사람 팀 → 옛 답을 보이지 않게
                }
            }
            if let Some(k) = got {
                // 게임이 이 값을 통화 환산 후 반올림해 그리므로, 표시 통화 자리에서 올린 값을 쓴다(RE 통화_환산 · 12-11)
                let y = currency::ceil_krw(k.y); let f = currency::ceil_krw(k.f);
                wr_f64(out + O_FEE_LO, y); wr_f64(out + O_FEE_MID, y); wr_f64(out + O_FEE_HI, y);
                wr_u64(out + O_DEAL_TAG, 1); wr_f64(out + O_DEAL_LO, f); wr_f64(out + O_DEAL_HI, f);
                N_FEE.fetch_add(1, Ordering::Relaxed);
                if S_FEE.fetch_add(1, Ordering::Relaxed) < c.log_samples {
                    log(&format!("[이적료] 선수 {} 내팀 {} | 바닐라 중앙 {:.3}억 · C {:.3}억 · 바닥 F {:.3}억 · n {} · 직전 역제안 {} → 이번 수락선 {:.3}억 (표시 {:.2}억 / 바닥 {:.2}억) · 연봉 중앙 {:.3}억 · 문서{}\n",
                        aid, my, k.mid0 / 1e8, k.c / 1e8, k.f / 1e8, k.n,
                        k.prev.map(|v| format!("{:.3}억", v / 1e8)).unwrap_or_else(|| "없음".into()),
                        k.y / 1e8, y / 1e8, f / 1e8, rd_f64(out + O_SAL_MID) / 1e8,
                        if k.docs.is_empty() { " 없음".to_string() } else { k.docs.clone() }));
                }
            }
        }
    }));
    r
}

// ───────────────────────────── 클라: 표 패널 ─────────────────────────────

const OFFER: &str = "main.top.right.offer";
const SALARY_ROW: &str = "main.top.right.offer.data.row2.condition_list.salary";
const NAME_LABEL: &str = "main.top.right.offer.data.row1.info.header.name";
const FEE_ROW: &str = "main.top.right.offer.data.row2.condition_list.transfer_fee";
const STATUS_KEYS: [&str; 5] = ["core", "important", "general", "sub", "prospect"];

static FRAME: AtomicU64 = AtomicU64::new(0);
static UI_ERR_LOGGED: AtomicBool = AtomicBool::new(false);
static LANG_SHOWN: AtomicU64 = AtomicU64::new(0);

/// 금액(원) → 표 칸용 짧은 꼴(게임 통화·언어 · 올림): 「1.17억」「5381만」「₩117 M」「$97.8 K」
fn money(v: f64) -> String { currency::fmt(v, true) }
/// 게임 문구와 같은 꼴(올림): 「1.02 억원」「5381 만원」「₩117 M」「$97.8 K」
fn money_won(v: f64) -> String { currency::fmt(v, false) }

const COND_LIST: &str = "main.top.right.offer.data.row2.condition_list";
// 「협상 답 보기」 버튼(협상 정보 상자 오른쪽 위) → 창 가운데 모달. 표·보너스 환산율·조항별 필요 이적료는 모달에만 둔다
// (유저 지시 12-11: 조건 목록 아래에 표를 깔면 조항 줄을 가리고 자리도 모자람).
const BTN_ID: &str = "na_btn";
const MODAL_ID: &str = "na_modal";
static MODAL_OPEN: AtomicBool = AtomicBool::new(false);
static CLICKS_REG: AtomicBool = AtomicBool::new(false);
static SHOWN_MODAL: Mutex<Option<u64>> = Mutex::new(None);
static BTN_TEXT_OPEN: Mutex<Option<bool>> = Mutex::new(None);

/// 보너스 환산 표시: 원 = 「보너스 1만원당 연봉 X」 의 X, 그 밖 통화 = 배수 「×34.5」
fn per_man(k: f64) -> String { currency::per_bonus(k) }

fn sep() -> &'static str { l(" · ", "  |  ") }
fn sep2() -> &'static str { l("  ·  ", "  |  ") }
fn arrow() -> &'static str { l(" → ", " -> ") }

fn yrs(n: usize) -> String {
    if lang::ko() { format!("{}년", n) } else if n == 1 { "1 yr".into() } else { format!("{} yrs", n) }
}

/// 위상 이름 = 게임 문구(언어 따라감). 언어 세대별로 한 번만 읽는다
static STATUS_NAMES: Mutex<Option<(u64, Vec<String>)>> = Mutex::new(None);
fn status_names(ctx: &mut StableClient<'_>) -> Vec<String> {
    let g = lang::gen();
    if let Some((gg, v)) = STATUS_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if *gg == g { return v.clone(); }
    }
    let v: Vec<String> = (0..5).map(|i| {
        ctx.i18n(&format!("#asset/base/text/athlete?squad_status.{}", STATUS_KEYS[i]))
            .filter(|t| !t.is_empty() && !t.starts_with('#'))
            .unwrap_or_else(|| if lang::ko() { STATUS_KO[i] } else { STATUS_EN[i] }.to_string())
    }).collect();
    *STATUS_NAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some((g, v.clone()));
    v
}

/// 넣은 보너스 조항의 연봉 환산 합 (위상 st 기준)
fn bonus_total(t: &Table, cl: &Clauses, st: usize) -> f64 {
    let mut v = 0.0;
    for (kind, amt, rk) in &cl.inc {
        let k = if *kind < 3 { t.bonus[*kind][st] } else { t.rank.get(*rk).copied().unwrap_or(f64::NAN) };
        if k.is_finite() && amt.is_finite() { v += k * amt; }
    }
    v
}

fn lab(id: &str, x: i32, y: i32, w: i32, h: i32, size: i32, center: bool, color: &str, text: &str) -> String {
    format!("  #{}:label {{ @\"asset/base/style/main#label\"; x: {}px; y: {}px; width: {}px; height: {}px; size: {}; {}align_y: Center; ignore_event: true; color: {}; text: \"{}\"; }}\n",
        id, x, y, w, h, size, if center { "align_x: Center; " } else { "" }, color, text.replace('"', "'"))
}

const MODAL_W: i32 = 1240;
const MODAL_END: &str = "}}";
/// 모달 껍데기. ★루트를 color 로 두면 자식이 가려진다(custom_tier_assignment 0.6.0 실측) → 루트 empty.
/// 루트(오퍼 영역 전체) ─ #shade: 화면 전체를 덮는 반투명 버튼(누르면 닫힘 · custom_playoffs 와 같은 방식)
///                    └ #panel: 가운데 창. 배경을 버튼으로 둬서 창 안을 눌러도 뒤 shade 로 클릭이 새지 않게.
/// ⚠끝은 MODAL_END("}}") 로 닫는다.
fn modal_shell(title: &str, h: i32) -> String {
    let mut s = format!("{}:empty {{ z: 1200; width: 100%; height: 100%;\n", MODAL_ID);
    s.push_str("  #shade:color_icon_button { x: -3000px; y: -3000px; width: 8000px; height: 8000px; btn: { color: #00000080; } }\n");
    s.push_str(&format!("  #panel:empty {{ anchor_x: 0.5; pivot_x: 0.5; anchor_y: 0.5; pivot_y: 0.5; width: {}px; height: {}px;\n", MODAL_W, h));
    s.push_str("  #bg:color_icon_button { width: 100%; height: 100%; btn: { color: #161721ff; rounding: Uniform { rounding: 12; } } }\n");
    s.push_str(&format!("  #border:color {{ ignore_event: true; x: 24px; y: 54px; width: {}px; height: 2px; color: #f2c14eff; }}\n", MODAL_W - 48));
    s.push_str(&format!("  #title:label {{ @\"asset/base/style/main#bold_label\"; x: 24px; y: 14px; width: 1000px; height: 34px; size: 20; color: #ffffffff; align_y: Center; ignore_event: true; text: \"{}\"; }}\n", title));
    s.push_str("  #close:color_icon_button { @\"asset/base/style/main#tertiary_button\"; anchor_x: 1; pivot_x: 1; x: -20px; y: 12px; width: 40px; height: 34px; text: { text: \"X\"; size: 16; align_x: Center; align_y: Center; } }\n");
    s
}

/// 연봉 모달: 수락표(지금 고른 칸 강조) + 보너스 1만원당 연봉 환산 + 지금 넣은 보너스 합 — 설명 문장 없이 금액만
fn modal_salary(t: &Table, cl: &Clauses) -> String {
    const X0: i32 = 24; const LW: i32 = 160; const RH: i32 = 30;
    let cw = (MODAL_W - 48 - LW) / 5;
    let sel = cl.status.zip(cl.period);
    // (지금 칸 수락선, 넣은 보너스 연봉 환산, 최종 = 수락선 − 보너스)
    let fin = sel.map(|(st, yr)| { let b = t.cells[st][yr]; let v = bonus_total(t, cl, st); (b, v, (b - v).max(0.0)) });
    let mut s = modal_shell(l("연봉 수락표", "Salary acceptance table"), if fin.is_some() { 494 } else { 452 });
    s.push_str(&lab("sub", X0, 62, 1180, RH, 15, false, "#a3a9b6ff", l("이 금액 이상이면 수락 · 노란 칸 = 지금 조건", "Accepted at or above these amounts | yellow = current terms")));
    let y = 96;
    s.push_str(&lab("hy", X0, y, LW, RH, 14, false, "#a3a9b6ff", l("계약 기간", "Contract")));
    for (i, k) in STATUS_KEYS.iter().enumerate() {
        let c = if sel.map(|p| p.0) == Some(i) { "#fad33eff" } else { "#a3a9b6ff" };
        s.push_str(&lab(&format!("h{}", i), X0 + LW + cw * i as i32, y, cw, RH, 14, true, c, &format!("#asset/base/text/athlete?squad_status.{}", k)));
    }
    for yr in 0..5 {
        let ry = y + RH * (yr as i32 + 1);
        s.push_str(&lab(&format!("r{}", yr), X0, ry, LW, RH, 16, false, "#ffffffff", &yrs(yr + 1)));
        for st in 0..5 {
            let hit = sel == Some((st, yr));
            s.push_str(&lab(&format!("c{}{}", st, yr), X0 + LW + cw * st as i32, ry, cw, RH, if hit { 18 } else { 17 }, true, if hit { "#fad33eff" } else { "#e8e8e8ff" }, &money(t.cells[st][yr])));
        }
    }
    let by = y + RH * 6 + 14;
    s.push_str(&lab("bh", X0, by, 1180, RH, 15, false, "#8fd3a8ff", &if currency::is_krw() {
        if lang::ko() { "보너스 1만원당 연봉 환산 (그만큼 수락선이 내려감)".to_string() } else { format!("Salary value of each {} of bonus (lowers the line by that much)", money_won(1e4)) }
    } else {
        l("보너스 1당 연봉 환산 배수 (보너스 × 배수만큼 수락선이 내려감)", "Salary value per 1 of bonus (the line drops by bonus x this)").to_string()
    }));
    let names = if lang::ko() { ["경기 출전", "경기 승리", "POG 수상"] } else { ["Match played", "Match won", "POG award"] };
    for b in 0..3 {
        let ry = by + RH * (b as i32 + 1);
        s.push_str(&lab(&format!("b{}", b), X0, ry, LW, RH, 15, false, "#8fd3a8ff", names[b]));
        for st in 0..5 {
            let hit = sel.map(|p| p.0) == Some(st);
            s.push_str(&lab(&format!("k{}{}", b, st), X0 + LW + cw * st as i32, ry, cw, RH, 15, true, if hit { "#fad33eff" } else { "#c9ced8ff" }, &per_man(t.bonus[b][st])));
        }
    }
    let ry = by + RH * 4;
    s.push_str(&lab("rk", X0, ry, 1180, RH, 15, false, "#c9ced8ff", &tr!(
        "리그 순위 (위상 무관)   우승 {} · 준우승 {} · 4위 이내 {} · 6위 이내 {}",
        "League rank (any status)   1st {} | 2nd {} | Top 4 {} | Top 6 {}",
        per_man(t.rank[0]), per_man(t.rank[1]), per_man(t.rank[2]), per_man(t.rank[3]))));
    if let Some((b, v, f)) = fin {
        let yb = ry + RH + 12;
        if v > 0.0 {
            s.push_str(&lab("e0", X0, yb, 740, 36, 17, false, "#e8e8e8ff",
                &tr!("수락선 {} − 보너스({}) = {}{}", "Line {} - bonus ({}) = {}{}", money(b), money(v), money(f), unread_note(cl))));
        }
        s.push_str(&format!("  #fin:label {{ @\"asset/base/style/main#bold_label\"; x: {}px; y: {}px; width: 460px; height: 36px; size: 22; align_x: Right; align_y: Center; ignore_event: true; color: #fad33eff; text: \"{}\"; }}\n",
            MODAL_W - 24 - 460, yb, tr!("최종 하한 {}", "Minimum {}", money(f))));
    }
    s.push_str(MODAL_END);
    s
}

/// 조항 반영 계수 m = 1 − 분할 할인 + 재이적% × 0.3 (게임 0x1dceb00 순서)
fn clause_m(cl: &Clauses) -> f64 {
    let d = cl.inst.map(|x| x.1).unwrap_or(0.0);
    let p = cl.resale.unwrap_or(0) as f64;
    1.0 - d + p / 100.0 * 0.3
}
fn clause_desc(cl: &Clauses) -> Option<String> {
    let mut what = Vec::new();
    if let Some((mo, _)) = cl.inst { what.push(tr!("분할 지급 {}개월", "{}-month installments", mo)); }
    if let Some(pc) = cl.resale { what.push(tr!("재이적 {}%", "{}% sell-on", pc)); }
    if what.is_empty() { None } else { Some(what.join(" + ")) }
}
fn next_desc(fi: &FeeInfo) -> String {
    // 화면에 하한과 같은 금액으로 보이는 중간 단계는 뺀다(「다음 2606만 → 하한 2606만」 방지 · 1호기 12-11)
    let fl = money_won(fi.f);
    let rest: Vec<String> = fi.chain.iter().skip(1).map(|v| money_won(*v)).filter(|t| *t != fl).collect();
    if fi.chain.len() <= 1 {
        l("이미 하한입니다", "Already at the floor").to_string()
    } else if rest.is_empty() {
        tr!("거절되면 다음부터 하한 {}", "If rejected: floor {} from the next offer", fl)
    } else {
        tr!("거절되면 다음 {} → 이후 하한 {}", "If rejected: next {} -> then floor {}", rest.join(arrow()), fl)
    }
}

/// 이적료 모달: 이번 수락선 · 조항별 필요 이적료 · 다음 제안 · 결렬선 — 금액만
/// (RE 2026-12-11 이적료_분할지급_재이적_조항: 판매 구단은 X = 이적료 × m 으로 보므로 필요한 이적료 = 수락선 ÷ m)
fn modal_fee(fi: &FeeInfo, cl: &Clauses) -> String {
    const X0: i32 = 24; const RH: i32 = 30;
    let k = ((fi.n + 1) / 2).max(1);
    let now = fi.chain.first().copied().unwrap_or(fi.f);
    let mut s = modal_shell(&tr!("이적료 수락선 ({}번째 제안)", "Transfer fee acceptance (offer #{})", k), 330);
    let m = clause_m(cl);
    let mut y = 66;
    let put = |s: &mut String, y: &mut i32, id: &str, size: i32, color: &str, text: String| { s.push_str(&lab(id, X0, *y, 1190, RH, size, false, color, &text)); *y += RH + 2; };
    match clause_desc(cl) {
        Some(d) => {
            put(&mut s, &mut y, "now", 18, "#fad33eff", tr!("수락선 {} 이상  ({} 포함)", "Accepted at {} or more  (with {})", money_won(now / m), d));
            put(&mut s, &mut y, "base", 15, "#c9ced8ff", tr!("조항 없이 {} · 하한 {}", "Without clauses {} | floor {}", money_won(now), money_won(fi.f)));
        }
        None => {
            put(&mut s, &mut y, "now", 18, "#fad33eff", tr!("수락선 {} 이상", "Accepted at {} or more", money_won(now)));
            put(&mut s, &mut y, "base", 15, "#c9ced8ff", tr!("하한 {}", "Floor {}", money_won(fi.f)));
        }
    }
    y += 10;
    put(&mut s, &mut y, "oh", 15, "#8fd3a8ff", l("조항을 넣으면 필요한 이적료", "Fee needed with each clause").into());
    let inst: Vec<String> = INST_OPTS.iter().map(|(mo, d)| tr!("{}개월 {}", "{} mo {}", mo, money_won(now / (1.0 - d)))).collect();
    put(&mut s, &mut y, "inst", 15, "#e8e8e8ff", tr!("분할 지급   {}", "Installments   {}", inst.join(sep2())));
    let resale: Vec<String> = RESALE_OPTS.iter().map(|p| format!("{}% {}", p, money_won(now / (1.0 + 0.003 * *p as f64)))).collect();
    put(&mut s, &mut y, "resale", 15, "#e8e8e8ff", tr!("재이적   {}", "Sell-on   {}", resale.join(sep2())));
    y += 10;
    put(&mut s, &mut y, "next", 15, "#c9ced8ff", next_desc(fi));
    put(&mut s, &mut y, "brk", 14, "#8a909cff", tr!("두 번째 제안부터 {} 미만이면 결렬", "From the 2nd offer, below {} ends the talks", money_won(fi.f * 0.3)));
    s.push_str(MODAL_END);
    s
}

/// 이름이 같은 선수 중 seq 가 가장 큰 항목
fn pick_by_name<T: Clone>(ctx: &mut StableClient<'_>, name: &str, items: Vec<(u64, T, u64)>) -> Option<(u64, T, u64)> {
    let mut best: Option<(u64, T, u64)> = None;
    for (id, t, seq) in items {
        if best.as_ref().map(|b| b.2 >= seq).unwrap_or(false) { continue; }
        if ctx.athlete_name(id as usize).map(|n| n == name).unwrap_or(false) { best = Some((id, t, seq)); }
    }
    best
}

// ── 사용자가 창에 넣은 조항 읽기 (조건 목록 줄 이름 = 1호기 12-11 배치 로그: salary/period/squad_status/incentive_<종류>_<n>) ──
const INFO_PARENT: &str = "main.top.right.offer.data.row1.sub";   // 「협상 정보」 상자 (recruit/transfer_offer.ui #sub 889×341)
const ANS_ID: &str = "na_ans";
const INFO_LABEL: &str = "main.top.right.offer.data.row1.sub.negotiation_info";
static INFO_LOGS: AtomicU64 = AtomicU64::new(0);
const BONUS_OPTS: [f64; 8] = [1e5, 2.5e5, 5e5, 1e6, 2.5e6, 5e6, 1e7, 2.5e7];  // 클라 하드코딩 금액 선택지(RE 보너스조항 §5)
const STATUS_KO: [&str; 5] = ["핵심 선수", "주요 선수", "주전 선수", "후보 선수", "유망주"];
const STATUS_EN: [&str; 5] = ["Core Player", "Key Player", "Starter", "Substitute", "Prospect"];  // 게임 문구를 못 읽을 때만
const INST_OPTS: [(u32, f64); 3] = [(12, 0.03), (24, 0.07), (36, 0.12)];   // 분할 지급 개월 → 판매 구단 할인
const RESALE_OPTS: [u32; 5] = [10, 20, 30, 40, 50];
static SHOWN_ANS: Mutex<Option<u64>> = Mutex::new(None);
static STATE_LOGS: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Clauses {
    inc: Vec<(usize, f64, usize)>,   // (0 출전 · 1 승리 · 2 POG · 3 리그 순위, 금액(NaN = 읽지 못함), 순위 선택 index)
    inst: Option<(u32, f64)>,        // 분할 지급 (개월, 할인)
    resale: Option<u32>,             // 재이적 %
    status: Option<usize>,
    period: Option<usize>,           // 계약 기간 드롭다운 index (= 연수 − 1)
    unread: bool,                    // 직접 입력 등 금액을 못 읽은 조항이 있음
    sig: String,
}

fn sel_of(ctx: &StableClient<'_>, path: &str) -> Option<i64> {
    let s = ctx.ui_dropdown_selected_item(path);
    if s.is_some() && STATE_LOGS.load(Ordering::Relaxed) < 12 && (path.contains("incentive") || path.contains("install") || path.contains("resale")) {
        STATE_LOGS.fetch_add(1, Ordering::Relaxed);
        let j = ctx.ui_state_json(path).unwrap_or_default();
        log(&format!("[{}ms] [조항] {} 상태 {}\n", now_ms(), path, j.chars().take(400).collect::<String>()));
    }
    s
}

fn read_clauses(ctx: &StableClient<'_>) -> Clauses {
    let mut c = Clauses::default();
    for n in ctx.ui_child_names(COND_LIST) {
        let p = format!("{}.{}", COND_LIST, n);
        if !ctx.ui_visible(&p).unwrap_or(true) { continue; }
        let kids = ctx.ui_child_names(&p);
        // 이 줄의 드롭다운들 (이름, 선택 index)
        let sels: Vec<(String, i64)> = kids.iter().filter_map(|g| sel_of(ctx, &format!("{}.{}", p, g)).map(|v| (g.clone(), v))).collect();
        c.sig.push_str(&format!("{}{:?};", n, sels));
        if n == "period" {
            // 기간도 SELS 로 채움 (index = 연수−1 이 맞던 창도 있으나 위상과 같은 이유로 믿지 않는다)
        } else if n == "squad_status" {
            // 위상은 드롭다운 index 로 못 정한다(목록이 창마다 다름) → post_update 에서 SELS 로 채움
        } else if n.starts_with("incentive_") {
            let kind = if n.contains("rank") { 3 } else if n.contains("pog") { 2 } else if n.contains("match") { 0 } else if n.contains("win") { 1 } else { continue };
            let amt = sels.iter().find(|s| s.0 == "bonus").and_then(|s| BONUS_OPTS.get(s.1 as usize).copied()).unwrap_or(f64::NAN);
            if !amt.is_finite() { c.unread = true; }
            let rk = sels.iter().find(|s| s.0 != "bonus").map(|s| s.1).filter(|v| (0..4).contains(v)).unwrap_or(0) as usize;
            c.inc.push((kind, amt, rk));
        } else if n.contains("installment") {
            if let Some(s) = sels.first() { c.inst = INST_OPTS.get(s.1 as usize).copied(); if c.inst.is_none() { c.unread = true; } }
        } else if n.contains("resale") {
            if let Some(s) = sels.first() { c.resale = RESALE_OPTS.get(s.1 as usize).copied(); if c.resale.is_none() { c.unread = true; } }
        }
    }
    c
}

fn key_of(parts: &[&dyn std::fmt::Debug]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in parts { format!("{:?}", p).hash(&mut h); }
    h.finish()
}

/// 「협상 정보」 상자 아래쪽: 지금 고른 위상·기간·보너스로 계산한 연봉 수락선 (조항 줄이 늘어도 가려지지 않는 자리).
/// y0 = 게임 문구 줄 수에서 잡은 시작 y (1차 창 3줄 · 역제안 뒤 5줄 — 1호기 12-11).
fn ans_src(t: &Table, cl: &Clauses, y0: i32, names: &[String]) -> String {
    let Some(st) = cl.status else {
        return format!("{}:empty {{ x: 0px; y: 0px; width: 889px; height: 341px; ignore_event: true; }}", ANS_ID);
    };
    let v = bonus_total(t, cl, st);
    let need = |y: usize| t.cells[st][y] - v;
    let fmt = |x: f64| if !x.is_finite() { "-".to_string() } else if x <= 0.0 { l("보너스만으로 충족", "met by bonus alone").to_string() } else { money(x) };
    let lab = |id: &str, y: i32, size: i32, color: &str, text: &str| format!(
        "  #{}:label {{ @\"asset/base/style/main#label\"; x: 18px; y: {}px; width: 860px; height: 28px; size: {}; align_y: Center; ignore_event: true; color: {}; text: \"{}\"; }}\n",
        id, y, size, color, text.replace('"', "'"));
    let room3 = y0 <= 254;                         // 3줄(84px)이 341 안에 들어가나
    let y0 = y0.min(282);
    let mut s = format!("{}:empty {{ x: 0px; y: 0px; width: 889px; height: 341px; ignore_event: true;\n", ANS_ID);
    let cond = format!("{}{}", names.get(st).cloned().unwrap_or_default(), if v > 0.0 { l(" · 보너스 포함", ", incl. bonus") } else { "" });
    match cl.period.filter(|p| *p < 5) {
        // 계약 기간 드롭다운 index = 연수−1 (첫 값 = 만료+1년 = 「1년」, 02 검증 V3)
        Some(p) => {
            s.push_str(&lab("t", y0, 17, "#fad33eff", &tr!("수락선 {} 이상  ({} · {})", "Accepted at {} or more  ({}, {})", fmt(need(p)), yrs(p + 1), cond)));
            let others: Vec<String> = (0..5).filter(|y| *y != p).map(|y| format!("{} {}", yrs(y + 1), fmt(need(y)))).collect();
            s.push_str(&lab("v", y0 + 28, 15, "#c9ced8ff", &others.join(sep())));
        }
        None => {
            s.push_str(&lab("t", y0, 16, "#fad33eff", &tr!("수락선  ({})", "Acceptance line  ({})", cond)));
            let vals: Vec<String> = (0..5).map(|y| format!("{} {}", yrs(y + 1), fmt(need(y)))).collect();
            s.push_str(&lab("v", y0 + 28, 16, "#e8e8e8ff", &vals.join(sep())));
        }
    }
    if room3 && v > 0.0 {
        let note = match cl.period.filter(|p| *p < 5) {
            Some(p) => tr!("{} − 보너스({}) = {}{}", "{} - bonus ({}) = {}{}", money(t.cells[st][p]), money(v), fmt(need(p)), unread_note(cl)),
            None => tr!("보너스 = 연봉 {}{}", "Bonus = salary {}{}", money(v), unread_note(cl)),
        };
        s.push_str(&lab("n", y0 + 56, 14, "#8fd3a8ff", &note));
    }
    s.push('}');
    s
}

fn unread_note(cl: &Clauses) -> &'static str {
    if cl.unread { l("  (직접 입력 금액 제외)", "  (typed-in amounts not counted)") } else { "" }
}

/// 협상 정보 문구가 차지한 줄 수 → 우리 줄 시작 y (라벨 y 52 · 줄 간격 30 · 3줄이면 172, 5줄이면 232)
fn ans_y0(ctx: &StableClient<'_>) -> i32 {
    let t = ctx.ui_text(INFO_LABEL).unwrap_or_default();
    let n = t.lines().filter(|l| !l.trim().is_empty()).count().max(t.matches("니다").count()).max(3) as i32;
    if INFO_LOGS.fetch_add(1, Ordering::Relaxed) < 4 {
        log(&format!("[{}ms] [협상 정보] {}줄 {:?}\n", now_ms(), n, t.chars().take(300).collect::<String>()));
    }
    52 + 30 * n + 30   // 1호기 12-11: +8 은 3번째 줄 글자에 겹쳤다(라벨 글자 중심이 상자 y 보다 아래)
}

/// 이적 창 협상 정보 상자 줄: 이번 수락선(조항 반영) + 다음
fn fee_ans_src(fi: &FeeInfo, cl: &Clauses, y0: i32) -> String {
    let now = fi.chain.first().copied().unwrap_or(fi.f);
    let y0 = y0.min(282);
    let mut s = format!("{}:empty {{ x: 0px; y: 0px; width: 889px; height: 341px; ignore_event: true;\n", ANS_ID);
    let t = match clause_desc(cl) {
        Some(d) => tr!("수락선 {} 이상  ({} 포함)", "Accepted at {} or more  (with {})", money_won(now / clause_m(cl)), d),
        None => tr!("수락선 {} 이상 · 하한 {}", "Accepted at {} or more | floor {}", money_won(now), money_won(fi.f)),
    };
    s.push_str(&lab("t", 18, y0, 860, 28, 17, false, "#fad33eff", &t));
    if y0 <= 282 - 28 { s.push_str(&lab("v", 18, y0 + 28, 860, 28, 14, false, "#c9ced8ff", &next_desc(fi))); }
    s.push('}');
    s
}

fn hide_all(ctx: &mut StableClient<'_>) {
    for p in [format!("{}.{}", INFO_PARENT, ANS_ID), format!("{}.{}", INFO_PARENT, BTN_ID), format!("{}.{}", OFFER, MODAL_ID)] {
        if ctx.ui_exists(&p) { ctx.ui_remove_node(&p); }
    }
    *SHOWN_ANS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *SHOWN_MODAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *BTN_TEXT_OPEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    MODAL_OPEN.store(false, Ordering::Relaxed);
}

/// 버튼(없으면 스폰·클릭 1회 등록) · 버튼 글자 · 모달 표시 갱신. modal = 지금 모달 소스(None = 띄울 답 없음)
fn sync_modal(ctx: &mut StableClient<'_>, key: u64, modal: impl FnOnce() -> String) {
    let bp = format!("{}.{}", INFO_PARENT, BTN_ID);
    let mp = format!("{}.{}", OFFER, MODAL_ID);
    let open = MODAL_OPEN.load(Ordering::Relaxed);
    {
        let g = *BTN_TEXT_OPEN.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some() && g != Some(open) && ctx.ui_exists(&bp) { ctx.ui_remove_node(&bp); }
    }
    if !ctx.ui_exists(&bp) {
        let src = format!("{}:color_icon_button {{ @\"asset/base/style/main#tertiary_button\"; anchor_x: 1; pivot_x: 1; x: -16px; y: 8px; width: 170px; height: 34px; text: {{ text: \"{}\"; size: 15; align_x: Center; align_y: Center; }} }}", BTN_ID, if open { l("협상 답 닫기", "Hide answer") } else { l("협상 답 보기", "Show answer") });
        if !ctx.ui_spawn_source(INFO_PARENT, &src) {
            if !UI_ERR_LOGGED.swap(true, Ordering::Relaxed) { log(&format!("[{}ms] 버튼 스폰 실패 (부모 {})\n", now_ms(), INFO_PARENT)); }
            return;
        }
        *BTN_TEXT_OPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(open);
        if !CLICKS_REG.swap(true, Ordering::Relaxed) {
            // 클릭 핸들러는 경로 키라 노드를 지웠다 다시 스폰해도 유효(custom_tier_assignment 와 같은 방식)
            let a = ctx.ui_register_click(&bp, "", |_| { MODAL_OPEN.fetch_xor(true, Ordering::Relaxed); });
            let b = ctx.ui_register_click(&format!("{}.panel.close", mp), "", |_| { MODAL_OPEN.store(false, Ordering::Relaxed); });
            let c = ctx.ui_register_click(&format!("{}.shade", mp), "", |_| { MODAL_OPEN.store(false, Ordering::Relaxed); });
            log(&format!("[{}ms] 클릭 등록 버튼 {} · 닫기 {} · 바깥 {}\n", now_ms(), a, b, c));
        }
    }
    let shown = *SHOWN_MODAL.lock().unwrap_or_else(|e| e.into_inner());
    if open {
        if shown == Some(key) && ctx.ui_exists(&mp) { return; }
        if ctx.ui_exists(&mp) { ctx.ui_remove_node(&mp); }
        if ctx.ui_spawn_source(OFFER, &modal()) {
            *SHOWN_MODAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
        } else if !UI_ERR_LOGGED.swap(true, Ordering::Relaxed) {
            log(&format!("[{}ms] 모달 스폰 실패 (부모 {})\n", now_ms(), OFFER));
        }
    } else if shown.is_some() || ctx.ui_exists(&mp) {
        if ctx.ui_exists(&mp) { ctx.ui_remove_node(&mp); }
        *SHOWN_MODAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn put_ans(ctx: &mut StableClient<'_>, key: u64, src: impl FnOnce() -> String) {
    let pa = format!("{}.{}", INFO_PARENT, ANS_ID);
    let shown = *SHOWN_ANS.lock().unwrap_or_else(|e| e.into_inner());
    if shown == Some(key) && ctx.ui_exists(&pa) { return; }
    if ctx.ui_exists(&pa) { ctx.ui_remove_node(&pa); }
    if ctx.ui_spawn_source(INFO_PARENT, &src()) {
        *SHOWN_ANS.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
    } else if !UI_ERR_LOGGED.swap(true, Ordering::Relaxed) {
        log(&format!("[{}ms] 답 줄 스폰 실패 (부모 {})\n", now_ms(), INFO_PARENT));
    }
}

struct Ext;
impl StableExtension for Ext {
    fn post_update(&self, ctx: &mut StableClient<'_>, _dt: u64) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let f = FRAME.fetch_add(1, Ordering::Relaxed);
            lang::poll(ctx, f);
            currency::poll(ctx, f);
            if f % 6 != 0 { return; }
            let g = lang::gen() * 1_000_000 + currency::gen();
            if LANG_SHOWN.swap(g, Ordering::Relaxed) != g {
                hide_all(ctx);   // 언어·통화가 바뀌면 버튼·줄·모달을 새 문구로
                log(&format!("[{}ms] [표기] 한국어 문구 {} · {}\n", now_ms(), lang::ko(), currency::summary()));
            }   // 언어가 바뀌면 버튼·줄·모달을 새 문구로
            let Some(c) = CFG.get() else { return; };
            if !c.enabled { return; }
            let open = ctx.client_scene_kind() == Some(ClientSceneKindV1::Main) && ctx.ui_exists(OFFER) && ctx.ui_visible(OFFER).unwrap_or(false);
            let salary_win = open && c.salary_table && ctx.ui_exists(SALARY_ROW);
            let fee_win = open && c.fee_answer && !ctx.ui_exists(SALARY_ROW) && ctx.ui_exists(FEE_ROW);
            let any_shown = SHOWN_ANS.lock().unwrap_or_else(|e| e.into_inner()).is_some() || BTN_TEXT_OPEN.lock().unwrap_or_else(|e| e.into_inner()).is_some();
            if !salary_win && !fee_win { if any_shown { hide_all(ctx); } return; }
            let Some(name) = ctx.ui_text(NAME_LABEL) else { return; };
            let mut cl = read_clauses(ctx);
            if salary_win {
                // 열린 창의 선수 = 표가 있는 선수 중 이름이 같은 가장 최근 것
                let cands: Vec<(u64, Table, u64)> = {
                    let g = TABLES.lock().unwrap_or_else(|e| e.into_inner());
                    g.as_ref().map(|m| m.iter().map(|(k, v)| (*k, v.clone(), v.seq)).collect()).unwrap_or_default()
                };
                let Some((id, t, seq)) = pick_by_name(ctx, &name, cands) else { if any_shown { hide_all(ctx); } return; };
                if let Some((st, y)) = SELS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&id).copied()) {
                    cl.status = Some(st); cl.period = Some(y);
                    cl.sig.push_str(&format!("sel{}{};", st, y));
                }
                let y0 = ans_y0(ctx);
                let names = status_names(ctx);
                put_ans(ctx, key_of(&[&1u8, &id, &seq, &cl.sig, &y0, &g]), || ans_src(&t, &cl, y0, &names));
                sync_modal(ctx, key_of(&[&1u8, &id, &seq, &cl.sig, &g]), || modal_salary(&t, &cl));
                return;
            }
            // 이적 창 (1번째 제안 창엔 게임 「예상 이적료」 줄도 같은 값 · 역제안 뒤엔 게임이 그 줄을 안 그림 → 이 줄이 유일한 답)
            let cands: Vec<(u64, FeeInfo, u64)> = {
                let g = FEES.lock().unwrap_or_else(|e| e.into_inner());
                g.as_ref().map(|m| m.iter().map(|(k, v)| (*k, v.clone(), v.seq)).collect()).unwrap_or_default()
            };
            let Some((id, fi, seq)) = pick_by_name(ctx, &name, cands) else { if any_shown { hide_all(ctx); } return; };
            let y0 = ans_y0(ctx);
            put_ans(ctx, key_of(&[&2u8, &id, &seq, &cl.sig, &y0, &g]), || fee_ans_src(&fi, &cl, y0));
            sync_modal(ctx, key_of(&[&2u8, &id, &seq, &cl.sig, &g]), || modal_fee(&fi, &cl));
        }));
    }
}

// ───────────────────────────── 설치 ─────────────────────────────

unsafe fn alloc_near(target: usize, size: usize) -> usize {
    const MEM_CR: u32 = 0x1000 | 0x2000; const RWX: u32 = 0x40;
    let base = target & !0xFFFF;
    for step in 1..0x7F00usize {
        for d in [1i64, -1] {
            let addr = (base as i64 + d * (step as i64) * 0x10000) as usize;
            if addr < 0x10000 { continue; }
            let p = VirtualAlloc(addr, size, MEM_CR, RWX);
            if p != 0 {
                let dist = (p as i64) - (target as i64);
                if dist.abs() < 0x7000_0000 { return p; }
            }
        }
    }
    0
}

unsafe fn write_code(addr: usize, bytes: &[u8]) -> Result<(), String> {
    const RWX: u32 = 0x40;
    let mut old: u32 = 0;
    if VirtualProtect(addr, bytes.len(), RWX, &mut old) == 0 { return Err("VirtualProtect 실패".into()); }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len());
    VirtualProtect(addr, bytes.len(), old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), addr, bytes.len());
    let back = core::slice::from_raw_parts(addr as *const u8, bytes.len());
    if back != bytes { return Err(format!("쓰기 미반영 landed={:02x?}", back)); }
    Ok(())
}

fn movabs_jmp(tgt: u64) -> [u8; 12] {
    let mut j = [0u8; 12];
    j[0] = 0x48; j[1] = 0xb8; j[2..10].copy_from_slice(&tgt.to_le_bytes()); j[10] = 0xff; j[11] = 0xe0;
    j
}

/// 함수 입구 훅. 원본이면 입구 12B(위치 무관 push)를 트램폴린에 옮기고, 외부 훅(48 b8 … ff e0)이면 그 대상으로 체인.
unsafe fn hook_entry(site: usize, orig: &[u8; 12], detour: usize, tramp_slot: &AtomicUsize) -> Result<String, String> {
    if !readable(site, 12) { return Err("읽기 불가".into()); }
    let cur = core::slice::from_raw_parts(site as *const u8, 12).to_vec();
    let page = alloc_near(site, 0x1000);
    if page == 0 { return Err("트램폴린 페이지 확보 실패".into()); }
    let mut t: Vec<u8> = Vec::new();
    let how;
    if cur[..] == orig[..] {
        t.extend_from_slice(orig);
        t.extend_from_slice(&movabs_jmp((site + 12) as u64));
        how = "원본 입구".to_string();
    } else if cur[0] == 0x48 && cur[1] == 0xb8 && cur[10] == 0xff && cur[11] == 0xe0 {
        let ext = u64::from_le_bytes(cur[2..10].try_into().unwrap());
        t.extend_from_slice(&movabs_jmp(ext));
        how = format!("외부 훅 체인 → 0x{:x}", ext);
    } else {
        return Err(format!("입구 불일치 {:02x?} (RVA stale?)", cur));
    }
    core::ptr::copy_nonoverlapping(t.as_ptr(), page as *mut u8, t.len());
    FlushInstructionCache(GetCurrentProcess(), page, t.len());
    tramp_slot.store(page, Ordering::Relaxed);
    write_code(site, &movabs_jmp(detour as u64))?;
    Ok(format!("@0x{:x} {} tramp=0x{:x}", site, how, page))
}

/// 입구가 원본 push 이거나 외부 훅이면 부를 수 있는 함수로 본다
unsafe fn callable(site: usize, orig: &[u8; 12]) -> bool {
    if !readable(site, 12) { return false; }
    let cur = core::slice::from_raw_parts(site as *const u8, 12);
    cur == orig || (cur[0] == 0x48 && cur[1] == 0xb8 && cur[10] == 0xff && cur[11] == 0xe0)
}

fn report(host: &StableHost, what: &str, r: Result<String, String>) -> bool {
    match r {
        Ok(m) => { log(&format!("[selfcheck] {} PASS — {}\n", what, m)); true }
        Err(e) => {
            log(&format!("[selfcheck] {} FAIL — {} · 게임 버전이 {} 가 아니면 재핀 필요 · 이 부분은 바닐라\n", what, e, GAME_VER));
            host.log(LogLevel::Warn, &format!("{}: {} not installed", MOD_ID, what));
            false
        }
    }
}

fn init(host: &StableHost) -> StableMod {
    let (cfg, notes) = load_config();
    log(&format!("\n[{}ms] === {} INIT (게임 {}) ===\n", now_ms(), MOD_ID, GAME_VER));
    for n in &notes { log(&format!("[cfg] {}\n", n)); }
    log(&format!("[cfg] 켬={} 연봉 한 값={} 연봉 표={} 이적료 답={} 바닥가 숫자 강제={} 표본={}\n",
        cfg.enabled, cfg.salary_exact, cfg.salary_table, cfg.fee_answer, cfg.firm_patch, cfg.log_samples));
    let mut d = StableMod::new(MOD_ID);
    if !cfg.enabled { log("[selfcheck] 꺼짐(enabled=0) — 아무것도 걸지 않음\n"); return d; }
    let c2 = cfg.clone();
    let _ = CFG.set(cfg);
    let base = unsafe { GetModuleHandleW(core::ptr::null()) };
    if base == 0 { log("[selfcheck] exe base 없음\n"); return d; }
    unsafe {
        // 연봉 폭 w = 0
        if c2.salary_exact {
            report(host, "연봉 한 값(폭 함수)", hook_entry(base + RVA_WIDTH, &PUSH8_A, width_detour as *const () as usize, &T_WIDTH));
        }
        // 요구액 관찰 + 서버 생산자
        let need_prod = c2.salary_table || c2.fee_answer;
        if need_prod {
            let dm = base + RVA_DEMAND;
            let obs = report(host, "요구액 관찰", hook_entry(dm, &PUSH8_B, demand_detour as *const () as usize, &T_DEMAND));
            if obs { P_DEMAND_ENTRY.store(dm, Ordering::Relaxed); }
            let fl = base + RVA_FLOOR;
            if callable(fl, &PUSH8_B) { P_FLOOR.store(fl, Ordering::Relaxed); log(&format!("[selfcheck] 바닥가 함수 PASS — @0x{:x}\n", fl)); }
            else { log("[selfcheck] 바닥가 함수 FAIL — 입구 불일치 · 이적료 답 꺼짐\n"); }
            if c2.salary_table {
                let vw = base + RVA_VWRAP;
                if callable(vw, &PRO_VWRAP) { P_VWRAP.store(vw, Ordering::Relaxed); log(&format!("[selfcheck] 보너스 환산 함수 PASS — @0x{:x}\n", vw)); }
                else { log("[selfcheck] 보너스 환산 함수 FAIL — 입구 불일치 · 보너스 줄 꺼짐\n"); }
            }
            if obs {
                report(host, "협상 정보 생산자", hook_entry(base + RVA_PRODUCER, &PUSH8_A, producer_detour as *const () as usize, &T_PRODUCER));
            } else {
                log("[selfcheck] 협상 정보 생산자 걸지 않음 — 요구액 관찰이 없으면 선수·팀 포인터를 못 얻음\n");
            }
        }
        // 클라: 바닥가 숫자 강제 (jae → 2바이트 NOP)
        if c2.fee_answer && c2.firm_patch {
            let at = base + RVA_FIRM_CMP;
            let r = if !readable(at, 8) { Err("읽기 불가".to_string()) } else {
                let cur = core::slice::from_raw_parts(at as *const u8, 8).to_vec();
                if cur[..] == ORIG_FIRM_CMP[..] { write_code(at + 4, &[0x66, 0x90]).map(|_| format!("@0x{:x} jae → nop", at + 4)) }
                else if cur[..4] == ORIG_FIRM_CMP[..4] && cur[4] == 0x66 && cur[5] == 0x90 { Ok("이미 적용됨".to_string()) }
                else { Err(format!("바이트 불일치 {:02x?}", cur)) }
            };
            report(host, "하한 금액 표시", r);
        }
    }
    std::thread::spawn(|| {
        let mut last = u64::MAX;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            let p = N_PROD.load(Ordering::Relaxed);
            if p != last {
                last = p;
                log(&format!("[{}ms] 생산자 {} · 폭 {} · 표 {} · 이적료 덮음 {} · 포인터 못찾음 {}\n", now_ms(), p,
                    N_WIDTH.load(Ordering::Relaxed), N_TABLE.load(Ordering::Relaxed), N_FEE.load(Ordering::Relaxed), N_NOREC.load(Ordering::Relaxed)));
            }
        }
    });
    host.log(LogLevel::Info, "tfm2_negotiation_answer (stable shell)");
    d.set_extension(Ext);
    d
}
declare_stable_mod!(init);
