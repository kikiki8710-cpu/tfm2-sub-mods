//! 와드 (2026-12-10 · v0.1.0 · 지금 게임 0.8.1): 양 팀 선수가 경기 중에 시야 와드를 박는다.
//! 원본 = 전투 재생기 계산기 `tfm2_battle_lab/lab/src/wards.rs`(설치 규칙·충전·수명 — 계산기에서 대량 시험한 W0 기본값).
//! 시야 = 게임 시야판(World 안 칸별 카운터)에 와드 칸에서 보이는 칸 목록대로 +1 · 만료 때 −1 → 양 팀 AI 가 저절로 와드 시야를 쓴다.
//! 와드는 적이 공격해 부술 수 없다(유저 결정 12-10) — 수명이 끝나거나 한 선수 한도를 넘으면 오래된 것부터 사라진다.
//! 그림 = 게임 view effect(`ward_blue_at`·`ward_red_at`)를 와드 자리에 1초마다 다시 띄운다(소환사 주문 텔레포트 표시와 같은 방식).
//! 화면 안개 = 시뮬 시야판과 별개(화면 쪽이 렌더마다 따로 계산) → fog 가 그 격자 함수에 걸어 화면 경기의 와드 칸을 밝힌다(v0.1.2).
//! 모듈: sim(SDK 어댑터) · wards(와드 엔진) · matchhook(경기마다 엔진·그림) · fog(화면 안개) · spcfg(설정 파일 문법)
#![allow(dead_code)]
mod sim; mod wards; mod matchhook; mod spcfg; mod mem; mod fog; mod visor; mod finefog;
#[path = "../../common/log_dir.rs"] mod log_dir;
use mod_api_stable::{declare_stable_mod, LogLevel, StableHost, StableMod};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub const MOD_ID: &str = "tfm2_wards";
static LOG: OnceLock<PathBuf> = OnceLock::new();
static MOD_DIR: OnceLock<PathBuf> = OnceLock::new();
static LOGLOCK: Mutex<()> = Mutex::new(());
pub fn log(s: &str) {
    use std::io::Write;
    let _g = LOGLOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = LOG.get() { if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) { let _ = writeln!(f, "{s}"); } }
}
pub fn mod_file(name: &str) -> Option<PathBuf> { MOD_DIR.get().map(|d| d.join(name)) }

/// 이 dll 이 있는 폴더(= mods\<MOD_ID>)
fn own_dir() -> Option<PathBuf> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleExW(flags: u32, addr: usize, out: *mut usize) -> i32;
        fn GetModuleFileNameW(h: usize, buf: *mut u16, n: u32) -> u32;
    }
    unsafe {
        let mut h = 0usize;
        if GetModuleHandleExW(0x4 | 0x2, own_dir as usize, &mut h) == 0 { return None; }
        let mut buf = vec![0u16; 1024];
        let n = GetModuleFileNameW(h, buf.as_mut_ptr(), buf.len() as u32) as usize;
        if n == 0 { return None; }
        PathBuf::from(String::from_utf16_lossy(&buf[..n])).parent().map(|p| p.to_path_buf())
    }
}
/// 이 dll 을 올린 프로세스가 rundll32 인가 — 다른 모드(POV 조종 모드 tft2_pov 등)가 켜진 모드 dll 마다
/// `rundll32 <자기 dll>,<함수>` 로 따로 띄워 `tfm2_mod_entry_stable` 을 불러 아이템 목록만 읽어 간다(12-13 IDA 확인).
/// 그 프로세스엔 게임이 없으니 로그 정리·훅 설치를 하면 안 된다(게임 쪽 로그가 .prev 로 밀린다).
fn host_is_rundll32() -> bool {
    #[link(name = "kernel32")]
    extern "system" { fn GetModuleFileNameW(h: usize, buf: *mut u16, n: u32) -> u32; }
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetModuleFileNameW(0, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 { return false; }
    let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    p.file_name().map_or(false, |f| f.to_string_lossy().eq_ignore_ascii_case("rundll32.exe"))
}
fn init(host: &StableHost) -> StableMod {
    // v0.2.5: 게임이 아닌 프로세스(rundll32)에선 아무것도 하지 않고 빈 모드만 돌려준다
    if host_is_rundll32() { return StableMod::new(MOD_ID); }
    if let Some(dir) = own_dir() {
        let _ = MOD_DIR.set(dir.clone());
        let out = log_dir::log_dir_path(&dir);
        let _ = std::fs::create_dir_all(&out);
        // 게임을 켤 때마다 지난 기록은 .prev 로 한 벌만(계속 이어 쓰면 끝없이 커짐)
        let p = out.join("tfm2_wards.log");
        if p.exists() { let _ = std::fs::rename(&p, out.join("tfm2_wards.prev.log")); }
        let _ = LOG.set(p);
    }
    log("시작: 와드 v0.2.8 (데스매치에선 쉼 · 다른 모드용 수동 와드 API · rundll32 에선 쉼 ·경기마다 와드 엔진 + 화면 안개 + 맵 동적 인식·개체 시야 OR + 선수가 서 본 자리에만 와드 + 협곡 세밀 안개 = 협곡 시야원으로 넣어(자리는 켤 때 찾음) 부시·벽 가림 · 반지름 = 롤 와드 900 ÷ 롤 맵 크기 비율 · 화면·AI 같은 반지름)");
    log(&fog::install());
    log(&visor::read_grid());
    log(&visor::install());
    log(&finefog::install());
    host.log(LogLevel::Info, "wards: vision wards for both teams");
    let mut m = StableMod::new(MOD_ID);
    m.set_match_hook(matchhook::Match);
    m
}
declare_stable_mod!(init);
