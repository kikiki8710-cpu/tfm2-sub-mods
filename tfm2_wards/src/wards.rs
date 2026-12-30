//! 와드 엔진 — 원본 = 전투 재생기 `tfm2_battle_lab/lab/src/wards.rs`(12-10 · 설치 규칙·충전·수명 그대로 · 미니언 와드 시험 코드는 뺌).
//! 메커니즘 = 게임 시야판(World 안 칸별 카운터)에 「칸에서 보이는 칸 목록」(게임이 맵 생성 때 만든 캐시)대로 +1 · 만료 때 −1.
//!   게임은 시야판을 매 틱 새로 만들지 않고 증분만 하므로(유닛이 칸에 들어오면 +1 · 나가면 −1) 우리 몫과 섞이지 않는다.
//!   개체 시야 상태(보임/모름)는 게임이 이 판으로 다시 계산 → 양 팀 AI 가 저절로 와드 시야를 쓴다. 부시 규칙도 캐시 그대로.
//! 오프셋(0.8.1 정적 디스어셈 — REPORT tfm2_wards RE\\2026-12-30_0.8.1-마이그.md): 아래 VIS·MASK·CACHE (0.8.0 은 World+0x10ba0 · 캐시 +0xb280 이고 비트판이 없었다).
//!   경기마다 자체 점검(선수가 선 칸의 자기 팀 시야판 > 0 · 캐시 모양)이 실패하면 그 경기는 와드를 끈다.
//!   읽기·쓰기는 전부 Read/WriteProcessMemory(mem.rs) — 주소가 틀려도 죽지 않는다.
//! 판단 = 그 팀이 아는 것만(적 실제 위치 X · 시야로 본 마지막 위치·틱만). 용도:
//!   bush  = 부시 속 적에게 일방적으로 딜교 당하는 상황(사라진 적 · 안 보이는 적에게 맞음) → 가까이 있는 우리 선수가 그 부시에
//!   gank  = 안 보이는 적이 갈 수 있는 칸(마지막 위치에서 걸어서) × 우리 선수 근처 → 새로 밝혀지는 몫이 큰 칸
//!   obj   = 용·서펜트(살아 있음) 주변
//!   split = 혼자 떨어진 우리 선수 근처 위협에 가중
use crate::{mem, sim::Sim};
use std::fmt::Write;

/// 칸마다 「이 칸을 보는 우리 팀 칸 수」 i32[2][900](y*30+x)
const VIS: usize = 0xda0;
/// 0.8.1 신설 — 위 수가 0 보다 큰 칸의 비트판: [칸/64][팀] u64 (게임은 개체 시야를 이 비트로 정한다 → 수와 함께 고친다)
const MASK: usize = 0x2c0;
/// 「칸에서 보이는 칸 목록」 자료 포인터 — +0x18/+0x20 u32 끝 위치 표(칸마다 · 시작 = 앞 칸 끝) · +0x30/+0x38 u16 칸 번호들
const CACHE: usize = 0xef30;
/// 칸 크기는 게임 코드에서 읽는다(v0.2.0 · crate::visor) — 바닐라 32000 · 협곡 64581.8
/// 와드를 박은 이유 · 앞 4개 = 자동 규칙(설정 `use.<이름>` · modes) · 5번째 = 다른 모드가 부른 수동 설치(v0.2.5 · place_manual)
const WHY: [&str; 5] = ["bush", "gank", "obj", "split", "manual"];
const WHY_MANUAL: usize = 4;

fn cell_of(x: i64, y: i64) -> usize { crate::visor::axis(y) * 30 + crate::visor::axis(x) }
fn cxy(c: usize) -> (i64, i64) { ((c % 30) as i64, (c / 30) as i64) }
fn cheb(a: usize, b: usize) -> i64 { let (ax, ay) = cxy(a); let (bx, by) = cxy(b); (ax - bx).abs().max((ay - by).abs()) }
pub fn center(c: usize) -> (i64, i64) { let (x, y) = cxy(c); (crate::visor::mid(x), crate::visor::mid(y)) }

/// v0.2.1 (12-12 유저 「와드를 벽에다 꽂고 있다 — 챔피언이 드나들 수 있는 곳에만」): 와드 자리 = 선수 챔피언이 실제로 서 봤던 점 중 칸 가운데에 가장 가까운 것.
///   칸 가운데(v0.2.0 까지의 그림 자리)는 협곡처럼 칸이 큰 맵에서 바위·나무 위가 되기 쉽다. 서 본 점이 없는 칸엔 와드를 안 박는다.
///   맵(칸 상수 + 벽 모양)별로 게임을 켜 둔 동안 모든 경기(배경 경기 포함)에서 모은다 → 경기가 쌓일수록 고를 칸이 는다.
/// (x, y, 칸 가운데까지 거리²) · 거리² = i64::MAX 면 아직 없음
static SPOTS: std::sync::Mutex<Vec<(u64, Vec<(i64, i64, i64)>)>> = std::sync::Mutex::new(Vec::new());
const NOSPOT: (i64, i64, i64) = (0, 0, i64::MAX);

/// fx_next = 그림을 다시 띄울 틱(matchhook 이 1초마다 — 설치 틱부터)
pub struct Ward { pub team: usize, pub cell: usize, until: usize, why: usize, pub owner: usize, revealed: u64, pub fx_next: usize, hid: usize, pub pos: (i64, i64) }

pub struct Eng {
    pub on: bool, pub show: bool, pub log_wards: bool, team: Option<u64>, tps: usize, ready: bool, pub bad: bool,
    modes: [bool; 4],
    life: usize, recharge: usize, max_charges: u32, range: i64, thresh: f64, gap: usize, max_own: usize,
    cache: Vec<Vec<usize>>, wall: Vec<bool>, bush: Vec<u16>,
    /// 와드 시야 칸 목록 = 칸 시야(cache)에서 반지름 안만(12-10 유저: 챔피언 시야 그대로면 와드가 다 깔렸을 때 지도 거의 전부가 보인다 → 반지름 2칸)
    wview: Vec<Vec<usize>>, wradius: f64,
    teams: Vec<usize>, home: Vec<(i64, i64)>,
    charges: Vec<u32>, next_charge: Vec<usize>, next_ok: Vec<usize>, next_strat: Vec<usize>,
    pub wards: Vec<Ward>, wgrid: [Vec<u16>; 2],
    /// 와드 이력(팀, 칸, 박은 틱, 사라진 틱 — 살아 있으면 usize::MAX) · 화면 안개가 화면 재생 틱으로 고른다
    pub hist: Vec<(usize, usize, usize, usize)>, pub hist_ver: u64,
    /// hist 와 같은 순서의 와드 자리(v0.2.1 · 그림·화면 안개 그림 끄기가 같은 자리를 찾는다)
    pub hist_pos: Vec<(i64, i64)>,
    /// 칸별 와드 자리(SPOTS 사본 + 이 경기에서 배운 것) · map_key = 맵 구분 · spot_dirty = SPOTS 에 아직 안 넣은 게 있음
    spot: Vec<(i64, i64, i64)>, map_key: u64, spot_dirty: bool,
    seen: [Vec<(usize, i64, i64)>; 2], seen2: [Vec<(i64, i64)>; 2], prev_vis: [Vec<bool>; 2], prev_pos: Vec<(i64, i64)>, vmax: [i64; 2],
    weight: [Vec<f64>; 2],
    objs: Vec<u64>,
    placed: [[u64; 5]; 2], revealed: [[u64; 5]; 2], vis_ticks: [u64; 2],
    /// v0.2.5 다른 모드(POV 조종 모드 등)용: manual[i] = 이 선수는 자동 와드를 안 박음 ·
    /// world·last_st = 마지막 틱의 World 포인터와 선수 (살아 있음, x, y) — 틱 밖에서 부르는 수동 설치가 쓴다
    manual: Vec<bool>, world: usize, last_st: Vec<(bool, i64, i64)>,
    bstat: [[u64; 4]; 2], // 부시: [① 적이 부시 옆에서 사라짐 · ② 안 보이는 적에게 맞음 · ①로 설치 · ②로 설치]
    bush_near: i64, bush_mem: usize, bush_range: i64, hurt_mode: u8,
    suspect: Vec<(usize, u16, usize, usize)>, // (팀, 부시 번호, 의심 끝 틱, 출처 0=사라짐 1=맞음)
    prev_hp: Vec<i64>, hurt_cd: Vec<usize>,
    min_gap: usize,
    /// 12-10(유저 「와드 설정을 설정 파일로 이것저것」): 그동안 박혀 있던 값 — 기본값 = 그 전 값(결과 비트 동일)
    think: usize, base_bush: f64, base_other: f64, spread_w: f64, lost_lead: i64,
    s_start: usize, s_min_hp: i64, s_no_enemy: i64, s_keep_bush: bool, s_mem: usize,
    s_near: i64, s_lone: i64, s_w_near: f64, s_w_lone: f64, s_w_far: f64, s_obj_r: i64, s_obj_w: f64,
    b_lost_r: i64, b_hurt_vis: i64, b_hurt_lost_r: i64, b_hurt_mem: usize, b_hurt_bush_r: i64, b_hurt_cd: usize,
    pub cfgline: String, pub write_fail: u64,
    /// v0.2.0 개체 시야 OR 훅의 경기(World)별 칸 표 번호(crate::visor) — 자체 점검 통과 때 잡고 엔진이 사라질 때 놓는다
    slot: Option<usize>,
}
impl Drop for Eng { fn drop(&mut self) { if let Some(i) = self.slot.take() { crate::visor::release(i); } self.flush_spots(); } }

/// 설정 읽기(모드 폴더 wards_config.jsonc · JSON + 주석) — 게임을 켠 뒤 처음 한 번 읽고 그 값을 계속 쓴다
struct Cr { map: std::collections::BTreeMap<String, crate::spcfg::Val>, used: std::collections::BTreeMap<String, String> }
impl Cr {
    fn f(&mut self, key: &str, d: f64) -> f64 {
        use crate::spcfg::Val;
        let v = match self.map.get(key) { Some(Val::Num(x)) => *x, Some(Val::Bool(b)) => if *b { 1.0 } else { 0.0 }, _ => d };
        self.used.insert(key.into(), format!("{v}")); v
    }
    fn b(&mut self, key: &str, d: bool) -> bool { self.f(key, if d { 1.0 } else { 0.0 }) != 0.0 }
}
type CfgSrc = (std::collections::BTreeMap<String, crate::spcfg::Val>, String, Option<String>);
static CFG: std::sync::OnceLock<CfgSrc> = std::sync::OnceLock::new();
fn cfg_src() -> &'static CfgSrc {
    CFG.get_or_init(|| {
        let p = crate::mod_file("wards_config.jsonc");
        let ps = p.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let (m, e) = match p.as_ref().map(std::fs::read_to_string) {
            None => (Default::default(), Some("모드 폴더 모름 — 기본값".to_string())),
            Some(Err(e)) => (Default::default(), Some(format!("못 읽음({e}) — 기본값"))),
            Some(Ok(t)) => match crate::spcfg::parse(&t) { Ok(m) => (m, None), Err(e) => (Default::default(), Some(format!("{e} — 기본값"))) },
        };
        (m, ps, e)
    })
}

impl Eng {
    pub fn new(n: usize, tps: usize) -> Self {
        let (map, path, error) = cfg_src();
        let mut c = Cr { map: map.clone(), used: Default::default() };
        let on = c.b("enabled", true);
        let show = c.b("show", true);
        let log_wards = c.b("log_wards", false);
        let team_f = c.f("team", -1.0);
        let team = if team_f < 0.0 { None } else { Some(team_f.round() as u64) };
        let mut modes = [false; 4];
        for (k, w) in WHY.iter().take(4).enumerate() { modes[k] = c.b(&format!("use.{w}"), true); }
        let tk = |s: f64| (s * tps as f64).round().max(0.0) as usize;
        let cells = |k: f64| (k * crate::visor::cell_f()) as i64;
        let life = tk(c.f("ward.life_s", 60.0)); let recharge = tk(c.f("charge.recharge_s", 40.0));
        let max_charges = c.f("charge.max", 2.0).round().max(0.0) as u32;
        let max_own = c.f("ward.max_per_player", 2.0).round().max(1.0) as usize;
        let min_gap = tk(c.f("ward.min_gap_s", 1.0));
        let think = tk(c.f("strategic.think_every_s", 0.5)).max(1);
        let base_bush = c.f("strategic.base_score_bush", 0.01); let base_other = c.f("strategic.base_score_other", 0.001);
        let spread_w = c.f("strategic.unseen_enemy_weight", 3.0);
        let lost_lead = tk(c.f("bush.lost.lead_s", 0.33)) as i64;
        let wradius_cfg = c.f("ward.vision_radius_cells", 2.0);
        // v0.2.4 협곡(롤 맵을 옮긴 것)이면 실제 롤 비율(와드 900 ÷ 맵 14,870 × 30칸 ≈ 1.816칸) — 화면 안개와 AI 시야가 같은 반지름
        let sr_lol = c.b("ward.sr_lol_ratio", true);
        let wradius = if sr_lol && crate::finefog::sr_map() { crate::finefog::lol_ward_cells() } else { wradius_cfg };
        let range = cells(c.f("strategic.range_cells", 2.5)); let thresh = c.f("strategic.min_score", 0.25);
        let gap = tk(c.f("strategic.gap_s", 8.0));
        let s_start = tk(c.f("strategic.start_after_s", 20.0)); let s_min_hp = c.f("strategic.min_hp_pct", 40.0).round() as i64;
        let s_no_enemy = c.f("strategic.no_visible_enemy_within", 6.0).round() as i64; let s_keep_bush = c.b("strategic.keep_one_for_bush", true);
        let s_mem = tk(c.f("strategic.enemy_memory_s", 25.0));
        let s_near = c.f("strategic.near_ally_cells", 6.0).round() as i64; let s_lone = c.f("strategic.lone_if_no_ally_within", 10.0).round() as i64;
        let s_w_near = c.f("strategic.weight_near_ally", 1.0); let s_w_lone = c.f("strategic.weight_near_lone_ally", 2.0); let s_w_far = c.f("strategic.weight_elsewhere", 0.25);
        let s_obj_r = c.f("strategic.objective_radius", 4.0).round() as i64; let s_obj_w = c.f("strategic.objective_weight", 0.012);
        let bush_near = c.f("bush.ally_within", 3.0).round() as i64; let bush_mem = tk(c.f("bush.suspect_s", 5.0));
        let bush_range = cells(c.f("bush.range_cells", 4.0));
        let b_lost_r = c.f("bush.lost.bush_within", 2.0).round() as i64;
        let hurt_mode = c.f("bush.hurt.mode", 1.0).round().clamp(0.0, 2.0) as u8;
        let b_hurt_vis = c.f("bush.hurt.no_visible_enemy_within", 4.0).round() as i64; let b_hurt_lost_r = c.f("bush.hurt.lost_enemy_within", 6.0).round() as i64;
        let b_hurt_mem = tk(c.f("bush.hurt.lost_enemy_memory_s", 10.0)); let b_hurt_bush_r = c.f("bush.hurt.bush_within", 3.0).round() as i64;
        let b_hurt_cd = tk(c.f("bush.hurt.cooldown_s", 0.5));
        let unknown: Vec<String> = c.map.keys().filter(|k| !c.used.contains_key(*k) && !k.split('.').any(|p| p.starts_with('_'))).cloned().collect();
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let cfgline = format!("{{\"t\":\"wardcfg\",\"path\":\"{}\",\"error\":\"{}\",\"unknown\":[{}],\"v\":{{{}}}}}",
            esc(path), esc(error.as_deref().unwrap_or("")),
            unknown.iter().map(|k| format!("\"{}\"", esc(k))).collect::<Vec<_>>().join(","),
            c.used.iter().map(|(k, v)| format!("\"{}\":\"{}\"", esc(k), esc(v))).collect::<Vec<_>>().join(","));
        Eng {
            on, show, log_wards, team, tps, ready: false, bad: false, modes,
            life, recharge, max_charges, range, thresh, gap, max_own,
            min_gap, think, base_bush, base_other, spread_w, lost_lead, s_start, s_min_hp, s_no_enemy, s_keep_bush, s_mem, s_near, s_lone, s_w_near, s_w_lone, s_w_far, s_obj_r, s_obj_w,
            b_lost_r, b_hurt_vis, b_hurt_lost_r, b_hurt_mem, b_hurt_bush_r, b_hurt_cd, cfgline, write_fail: 0, slot: None, hist_pos: vec![], spot: vec![], map_key: 0, spot_dirty: false,
            cache: vec![], wview: vec![], wradius, wall: vec![], bush: vec![], hist: vec![], hist_ver: 0, teams: vec![], home: vec![(0, 0); n],
            charges: vec![0; n], next_charge: vec![0; n], next_ok: vec![0; n], next_strat: vec![0; n],
            wards: vec![], wgrid: [vec![0; 900], vec![0; 900]],
            seen: [vec![(0, 0, 0); n], vec![(0, 0, 0); n]], seen2: [vec![(0, 0); n], vec![(0, 0); n]], prev_vis: [vec![false; n], vec![false; n]], prev_pos: vec![(0, 0); n], vmax: [0; 2],
            weight: [vec![0.0; 900], vec![0.0; 900]], objs: vec![],
            placed: [[0; 5]; 2], revealed: [[0; 5]; 2], vis_ticks: [0; 2], bstat: [[0; 4]; 2],
            manual: vec![false; n], world: 0, last_st: vec![(false, 0, 0); n],
            bush_near, bush_mem, bush_range, hurt_mode,
            suspect: vec![], prev_hp: vec![0; n], hurt_cd: vec![0; n],
        }
    }
    /// 그 칸이 부시인가(그림을 반투명으로)
    /// 와드 수명(틱)
    pub fn life(&self) -> usize { self.life }
    /// 와드 시야 반지름(칸) — 협곡 세밀 안개에 칠할 때(finefog.rs)
    pub fn wradius(&self) -> f64 { self.wradius }
    /// 12-10 와드 텔레포트(소환사 주문 모드에 내보냄 · matchhook::tfm2_wards_points_v1): 지금 서 있는 와드 (팀, 칸 가운데 x, y, 사라지는 틱)
    pub fn points(&self) -> Vec<(usize, i64, i64, usize)> { self.wards.iter().map(|w| (w.team, w.pos.0, w.pos.1, w.until)).collect() }

    // ── v0.2.5 다른 모드용(POV 조종 모드 등 · matchhook 의 tfm2_wards_*_v1 이 부름) ──
    /// 준비가 끝나 와드를 다룰 수 있나(자체 점검 통과 · 끄지 않음)
    pub fn usable(&self) -> bool { self.on && self.ready && !self.bad }
    /// 선수 i 의 자동 와드 켬/끔(on = true 면 자동 규칙이 이 선수 몫으로 와드를 안 박는다) · 반환 0 / −2 선수 번호 밖
    pub fn set_manual(&mut self, i: usize, on: bool) -> isize {
        if i >= self.manual.len() { return -2; }
        self.manual[i] = on; 0
    }
    /// 선수 i 의 와드 상태 = [남은 충전, 최대 충전, 다음 충전 틱(가득이면 −1), 설치 사거리(지도 단위), 수명(틱), 한 선수 최대 와드 수, 지금 서 있는 내 와드 수, 자동 끔(0/1)]
    pub fn charge_info(&self, i: usize) -> Option<[i64; 8]> {
        if i >= self.charges.len() { return None; }
        let nc = if self.charges[i] >= self.max_charges || self.next_charge[i] == 0 { -1 } else { self.next_charge[i] as i64 };
        let own = self.wards.iter().filter(|w| w.owner == i).count() as i64;
        Some([self.charges[i] as i64, self.max_charges as i64, nc, self.range, self.life as i64, self.max_own as i64, own, self.manual[i] as i64])
    }
    /// 선수 i 가 지도 (x, y) 에 와드를 지금 박는다(자동 와드와 같은 충전·사거리·한도 규칙 · 자리 = 고른 점 그대로).
    /// 반환 1 = 박음 · −2 선수 번호 밖/팀 없음 · −3 선수 죽음 · −4 충전 없음 · −5 사거리 밖 · −6 지도 밖/벽 칸
    pub fn place_manual(&mut self, i: usize, x: i64, y: i64, t: usize, out: &mut String) -> isize {
        if i >= self.last_st.len() || i >= self.teams.len() || self.teams[i] > 1 { return -2; }
        let (alive, px, py) = self.last_st[i];
        if !alive { return -3; }
        if self.charges[i] == 0 { return -4; }
        if (x - px).pow(2) + (y - py).pow(2) > self.range * self.range { return -5; }
        let edge = (30.0 * crate::visor::cell_f()) as i64;
        if x < 0 || y < 0 || x >= edge || y >= edge { return -6; }
        let cell = cell_of(x, y);
        if self.wall.get(cell).copied().unwrap_or(true) || self.world == 0 { return -6; }
        let w = self.world;
        self.place(w, i, cell, WHY_MANUAL, 0.0, t, Some((x, y)), out);
        1
    }
    /// 그 칸의 와드 자리(선수가 서 봤던 점 · 없으면 None)
    fn spot_of(&self, c: usize) -> Option<(i64, i64)> { self.spot.get(c).filter(|s| s.2 != i64::MAX).map(|s| (s.0, s.1)) }
    pub fn spots_known(&self) -> usize { self.spot.iter().filter(|s| s.2 != i64::MAX).count() }
    /// 선수가 지금 선 점을 그 칸 와드 자리 후보로
    fn learn(&mut self, x: i64, y: i64) {
        let c = cell_of(x, y);
        if self.wall.get(c).copied().unwrap_or(true) || c >= self.spot.len() { return; }
        let (cx, cy) = center(c); let d2 = (x - cx).pow(2) + (y - cy).pow(2);
        if d2 < self.spot[c].2 { self.spot[c] = (x, y, d2); self.spot_dirty = true; }
    }
    /// 이 경기에서 배운 자리를 게임 전체 표(SPOTS)에 합친다
    fn flush_spots(&mut self) {
        if !self.spot_dirty || self.spot.len() != 900 { return; }
        let mut g = SPOTS.lock().unwrap_or_else(|e| e.into_inner());
        let k = match g.iter().position(|(m, _)| *m == self.map_key) { Some(k) => k, None => { g.push((self.map_key, vec![NOSPOT; 900])); g.len() - 1 } };
        for (a, b) in g[k].1.iter_mut().zip(self.spot.iter()) { if b.2 < a.2 { *a = *b; } }
        self.spot_dirty = false;
    }
    pub fn in_bush(&self, cell: usize) -> bool { self.bush.get(cell).map_or(false, |&b| b != 0) }
    fn uses(&self, team: usize) -> bool { self.team.map_or(true, |t| t as usize == team) }
    fn vis_cell(&self, w: usize, side: usize, c: usize) -> i32 { mem::i32_at(w + VIS + side * 0xe10 + c * 4).unwrap_or(0) }
    /// 게임 비트판의 그 칸 비트(자체 점검용)
    fn mask_bit(&self, w: usize, side: usize, c: usize) -> bool { mem::word(w + MASK + (c / 64) * 0x10 + side * 8).map_or(false, |m| m >> (c % 64) & 1 == 1) }
    fn bump(&mut self, w: usize, side: usize, cell: usize, d: i32) {
        for k in 0..self.wview[cell].len() {
            let v = self.wview[cell][k];
            let a = w + VIS + side * 0xe10 + v * 4;
            match mem::i32_at(a) {
                Some(x) if mem::set_i32(a, x + d) => {
                    // 게임과 같은 규칙: 수가 0 을 넘나들 때만 비트를 바꾼다
                    if (x > 0) != (x + d > 0) {
                        let ma = w + MASK + (v / 64) * 0x10 + side * 8; let bit = 1usize << (v % 64);
                        match mem::word(ma) { Some(m) if mem::write_buf(ma, &(if x + d > 0 { m | bit } else { m & !bit }).to_le_bytes()) => {} _ => self.write_fail += 1 }
                    }
                }
                _ => self.write_fail += 1,
            }
            let g = &mut self.wgrid[side][v]; *g = if d > 0 { *g + 1 } else { g.saturating_sub(1) };
            if let Some(i) = self.slot { crate::visor::set(i, side, v, *g > 0); }
        }
    }

    fn setup(&mut self, sm: &Sim, ps: &[u64], out: &mut String) -> bool {
        let w = sm.world();
        if w == 0 { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"world 포인터 없음\"}}"); return false; }
        if ps.iter().any(|h| sm.ent(*h) == 0) { return false; }
        // v0.2.6 (12-21 외부 제보 「데스매치에서 크래시」): 데스매치는 게임이 모든 개체를 보이게 하는 모드라 와드가 할 일이 없다
        //   → 이 경기는 엔진을 끈다(시야판 쓰기·개체 시야 OR·그림·다른 모드용 API 전부 안 함)
        if sm.no_structures() { let _ = writeln!(out, "{{\"t\":\"wardskip\",\"why\":\"deathmatch\"}}"); return false; }
        // 캐시 읽기(정적 · 맵 생성 때 1회 만들어진 것) — 모양이 이상하면 오프셋이 다른 버전으로 보고 끈다
        let mut cache = vec![vec![]; 900];
        let p = mem::word(w + CACHE).unwrap_or(0);
        let q = |o: usize| mem::word(p + o).unwrap_or(0);
        let (op, on, cp, cn) = (q(0x18), q(0x20), q(0x30), q(0x38));
        if p < 0x10000 || op < 0x10000 || cp < 0x10000 || on != 900 || cn > 900 * 200 { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"캐시 모양 ends={on} cells={cn}\"}}"); return false; }
        let (mut eb, mut cb) = (vec![0u8; on * 4], vec![0u8; cn * 2]);
        if !mem::read_buf(op, &mut eb) || (cn > 0 && !mem::read_buf(cp, &mut cb)) { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"캐시 못 읽음\"}}"); return false; }
        let mut a = 0usize;
        for c in 0..900 {
            let b = u32::from_le_bytes([eb[c * 4], eb[c * 4 + 1], eb[c * 4 + 2], eb[c * 4 + 3]]) as usize;
            if b < a || b > cn || b - a > 200 { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"캐시 칸 {c} {a}..{b}\"}}"); return false; }
            for k in a..b {
                let v = u16::from_le_bytes([cb[k * 2], cb[k * 2 + 1]]) as usize;
                if v >= 900 { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"캐시 원소 {c}/{k}\"}}"); return false; }
                cache[c].push(v);
            }
            a = b;
        }
        self.cache = cache;
        self.wall = self.cache.iter().map(|v| v.is_empty()).collect();
        if self.wall.iter().all(|&b| b) { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"캐시 전부 빔\"}}"); return false; }
        // 부시 = 내가 보는 칸 중 나를 못 보는 칸이 있음 · 부시 번호 = 서로 보이는 이웃끼리 묶음
        let sees = |a: usize, b: usize, ch: &Vec<Vec<usize>>| ch[a].contains(&b);
        let nb = |c: usize| -> Vec<usize> { let (x, y) = cxy(c); [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)].iter().filter_map(|(dx, dy)| { let (nx, ny) = (x + dx, y + dy); if (0..30).contains(&nx) && (0..30).contains(&ny) { Some((ny * 30 + nx) as usize) } else { None } }).collect() };
        let isb: Vec<bool> = (0..900).map(|c| !self.wall[c] && self.cache[c].iter().any(|&n| n != c && !sees(n, c, &self.cache))).collect();
        let mut bush = vec![0u16; 900]; let mut id = 0u16;
        for c in 0..900 {
            if !isb[c] || bush[c] != 0 { continue; }
            id += 1; let mut st = vec![c]; bush[c] = id;
            while let Some(a) = st.pop() { for n in nb(a) { if isb[n] && bush[n] == 0 && sees(a, n, &self.cache) && sees(n, a, &self.cache) { bush[n] = id; st.push(n); } } }
        }
        self.bush = bush;
        // v0.2.1 와드 자리 표: 맵 구분 = 칸 상수 + 벽 모양
        let mut key = crate::visor::grid_key() ^ 0xcbf2_9ce4_8422_2325;
        for (c, &b) in self.wall.iter().enumerate() { if b { key = (key ^ c as u64).wrapping_mul(0x100_0000_01b3); } }
        self.map_key = key;
        self.spot = { let g = SPOTS.lock().unwrap_or_else(|e| e.into_inner()); g.iter().find(|(m, _)| *m == key).map(|(_, v)| v.clone()).unwrap_or_else(|| vec![NOSPOT; 900]) };
        // 와드 시야 = 칸 시야 중 칸 가운데끼리 거리 ≤ 반지름(칸) · 반지름 < 0 이면 칸 시야 그대로(챔피언과 같음)
        let r2 = self.wradius * self.wradius;
        self.wview = (0..900).map(|c| { let (x, y) = cxy(c); self.cache[c].iter().copied().filter(|&v| { let (vx, vy) = cxy(v); self.wradius < 0.0 || (((vx - x) * (vx - x) + (vy - y) * (vy - y)) as f64) <= r2 }).collect() }).collect();
        // 자체 점검: 선수가 서 있는 칸은 자기 팀 시야판 > 0 이어야 한다(시야판 오프셋 검증)
        self.teams = ps.iter().map(|h| sm.team_of(*h) as usize).collect();
        let mut ok = 0; let mut tot = 0;
        for (i, h) in ps.iter().enumerate() {
            let e = sm.ent(*h); if e == 0 { continue; }
            let Some((x, y)) = sm.pos(e) else { continue };
            self.home[i] = (x as i64, y as i64);
            let c = cell_of(x as i64, y as i64);
            tot += 1; if self.teams[i] < 2 && self.vis_cell(w, self.teams[i], c) > 0 && self.mask_bit(w, self.teams[i], c) { ok += 1; }
        }
        let nwall = self.wall.iter().filter(|&&b| b).count(); let nbush = self.bush.iter().filter(|&&b| b != 0).count();
        let avg = self.cache.iter().map(|v| v.len()).sum::<usize>() as f64 / (900 - nwall).max(1) as f64;
        let wavg = self.wview.iter().map(|v| v.len()).sum::<usize>() as f64 / (900 - nwall).max(1) as f64;
        let _ = writeln!(out, "{{\"t\":\"wardsetup\",\"wall\":{nwall},\"bush_cells\":{nbush},\"bush_ids\":{id},\"avg_view\":{avg:.1},\"ward_view\":{wavg:.1},\"ward_radius\":{:.3},\"selfcheck\":[{ok},{tot}],\"modes\":{:?},\"team\":{}}}", self.wradius,
            WHY.iter().take(4).enumerate().filter(|(k, _)| self.modes[*k]).map(|(_, w)| *w).collect::<Vec<_>>(), self.team.map_or(-1, |t| t as i64));
        if tot == 0 || ok != tot { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"자체 점검(시야판 오프셋) {ok}/{tot}\"}}"); return false; }
        for i in 0..ps.len() { self.charges[i] = self.max_charges; }
        self.slot = crate::visor::claim(w);
        let _ = writeln!(out, "{{\"t\":\"wardvis\",\"cell\":{:.1},\"spots\":{},\"or_hook\":{},\"slot\":{}}}", crate::visor::cell_f(), self.spots_known(), crate::visor::HOOKED.load(std::sync::atomic::Ordering::Relaxed), self.slot.map_or(-1, |i| i as i64));
        true
    }

    fn drop_ward(&mut self, w: usize, k: usize, t: usize) -> Ward {
        let wd = self.wards.remove(k); self.bump(w, wd.team, wd.cell, -1);
        if let Some(h) = self.hist.get_mut(wd.hid) { h.3 = t; self.hist_ver += 1; }
        wd
    }
    /// 칸별로 보이는 칸 목록(화면 안개용 — 시뮬 시야판에 더하는 것과 같은 표)
    pub fn cache(&self) -> &Vec<Vec<usize>> { &self.wview }

    /// at = 와드 자리(None 이면 그 칸의 서 본 점 · 없으면 칸 가운데 · 수동 설치는 고른 점 그대로)
    fn place(&mut self, w: usize, i: usize, cell: usize, why: usize, val: f64, t: usize, at: Option<(i64, i64)>, out: &mut String) {
        let team = self.teams[i];
        // 내 와드가 한도면 가장 오래된 것을 지운다
        while self.wards.iter().filter(|wd| wd.owner == i).count() >= self.max_own {
            let Some(k) = self.wards.iter().enumerate().filter(|(_, wd)| wd.owner == i).min_by_key(|(_, wd)| wd.until).map(|(k, _)| k) else { break };
            let wd = self.drop_ward(w, k, t);
            if self.log_wards { let _ = writeln!(out, "{{\"t\":\"wardend\",\"tick\":{t},\"i\":{},\"cell\":[{},{}],\"why\":\"{}\",\"revealed\":{},\"replaced\":true}}", wd.owner, wd.cell % 30, wd.cell / 30, WHY[wd.why], wd.revealed); }
        }
        self.bump(w, team, cell, 1);
        self.charges[i] -= 1; if self.next_charge[i] <= t { self.next_charge[i] = t + self.recharge; }
        self.next_ok[i] = t + self.min_gap;
        let pos = at.or_else(|| self.spot_of(cell)).unwrap_or_else(|| center(cell));
        self.hist.push((team, cell, t, usize::MAX)); self.hist_pos.push(pos); self.hist_ver += 1;
        self.wards.push(Ward { team, cell, until: t + self.life, why, owner: i, revealed: 0, fx_next: t, hid: self.hist.len() - 1, pos });
        self.placed[team][why] += 1;
        if self.log_wards { let (x, y) = cxy(cell); let _ = writeln!(out, "{{\"t\":\"ward\",\"tick\":{t},\"i\":{i},\"team\":{team},\"cell\":[{x},{y}],\"why\":\"{}\",\"val\":{val:.3},\"bush\":{}}}", WHY[why], self.bush[cell]); }
    }

    /// 팀별 칸 가중치(30틱마다) — 그 팀이 아는 것만
    fn weights(&mut self, sm: &Sim, st: &[(bool, i64, i64, i64)], team: usize, t: usize) {
        let n = st.len();
        let mut w = vec![0.0f64; 900];
        for c in 0..900 { if !self.wall[c] { w[c] = if self.bush[c] != 0 { self.base_bush } else { self.base_other }; } }
        let ours: Vec<usize> = (0..n).filter(|&i| self.teams[i] == team && st[i].0).collect();
        let lone: Vec<bool> = (0..n).map(|i| self.teams[i] == team && st[i].0 && !ours.iter().any(|&j| j != i && cheb(cell_of(st[i].1, st[i].2), cell_of(st[j].1, st[j].2)) <= self.s_lone)).collect();
        if self.modes[1] || self.modes[3] {
            let v = self.vmax[team].max(200);
            for j in 0..n {
                if self.teams[j] == team || !st[j].0 || self.prev_vis[team][j] { continue; }
                let (lt, lx, ly) = self.seen[team][j];
                let dt = t.saturating_sub(lt);
                if dt > self.s_mem { continue; }
                let steps = ((v * dt as i64) / crate::visor::cell_size().max(1) + 1).min(30) as usize;
                let s0 = cell_of(lx, ly);
                let mut dist = vec![usize::MAX; 900]; dist[s0] = 0; let mut q = std::collections::VecDeque::from([s0]); let mut reach = vec![];
                while let Some(a) = q.pop_front() {
                    reach.push(a); if dist[a] >= steps { continue; }
                    let (ax, ay) = cxy(a);
                    for dy in -1..=1i64 { for dx in -1..=1i64 { let (nx, ny) = (ax + dx, ay + dy); if !(0..30).contains(&nx) || !(0..30).contains(&ny) { continue; } let b = (ny * 30 + nx) as usize; if self.wall[b] || dist[b] != usize::MAX { continue; } dist[b] = dist[a] + 1; q.push_back(b); } }
                }
                let p = 1.0 / reach.len().max(1) as f64;
                for &c in &reach {
                    let mut near = 0.0f64;
                    for &i in &ours { if cheb(c, cell_of(st[i].1, st[i].2)) <= self.s_near { let f = if self.modes[3] && lone[i] { self.s_w_lone } else if self.modes[1] { self.s_w_near } else { 0.0 }; near = near.max(f); } }
                    if near == 0.0 { if self.modes[1] { near = self.s_w_far; } else { continue; } }
                    w[c] += self.spread_w * p * near;
                }
            }
        }
        if self.modes[2] {
            if t % 300 == 0 || self.objs.is_empty() { self.objs = sm.entities().into_iter().filter(|&h| matches!(sm.kind(h), 3 | 4)).collect(); }
            for &h in &self.objs {
                if !sm.alive(h) { continue; }
                let Some((x, y)) = sm.pos(h) else { continue };
                let oc = cell_of(x as i64, y as i64);
                for c in 0..900 { if !self.wall[c] && cheb(c, oc) <= self.s_obj_r { w[c] += self.s_obj_w; } }
            }
        }
        self.weight[team] = w;
    }

    fn best_cell_in_bush(&self, from: (i64, i64), bid: u16) -> Option<usize> {
        let r = self.bush_range;
        (0..900).filter(|&c| self.bush[c] == bid).filter_map(|c| self.spot_of(c).map(|p| (c, (p.0 - from.0).pow(2) + (p.1 - from.1).pow(2)))).filter(|&(_, d)| d <= r * r).min_by_key(|&(_, d)| d).map(|(c, _)| c)
    }
}

pub fn tick(eng: &mut Eng, sm: &Sim, ps: &[u64], t: usize, out: &mut String) {
    if !eng.on || eng.bad { return; }
    if !eng.ready {
        if ps.iter().any(|h| sm.ent(*h) == 0) { if t > 600 { let _ = writeln!(out, "{{\"t\":\"wardfail\",\"why\":\"10초 지나도 선수 개체 없음\"}}"); eng.bad = true; } return; }
        if !eng.setup(sm, ps, out) { eng.bad = true; return; }
        eng.ready = true;
    }
    let n = ps.len(); let w = sm.world();
    if w == 0 { return; }
    let st: Vec<(bool, i64, i64, i64)> = ps.iter().map(|h| { let e = sm.ent(*h); if e == 0 || !sm.alive(e) { return (false, 0, 0, 0); } let (x, y) = sm.pos(e).unwrap_or((0, 0)); let (hp, mx) = sm.hp(e).unwrap_or((0, 1)); (hp > 0, x as i64, y as i64, hp as i64 * 100 / (mx as i64).max(1)) }).collect();
    let ents: Vec<u64> = ps.iter().map(|h| sm.ent(*h)).collect();
    eng.world = w; eng.last_st = st.iter().map(|s| (s.0, s.1, s.2)).collect();
    for i in 0..n { if st[i].0 { eng.learn(st[i].1, st[i].2); } }
    if t % 600 == 0 { eng.flush_spots(); }
    for i in 0..n { if st[i].0 { let d = (((st[i].1 - eng.prev_pos[i].0).pow(2) + (st[i].2 - eng.prev_pos[i].1).pow(2)) as f64).sqrt() as i64; if t > 0 && d < 3000 && eng.teams[i] < 2 { let v = &mut eng.vmax[eng.teams[i]]; *v = (*v).max(d); } eng.prev_pos[i] = (st[i].1, st[i].2); } }
    // 1) 팀별 앎 갱신 + 와드 덕분에 본 적(통계)
    let mut lost: Vec<(usize, usize)> = vec![];
    for team in 0..2usize {
        for j in 0..n {
            if eng.teams[j] == team { continue; }
            if !st[j].0 { eng.seen[team][j] = (t, eng.home[j].0, eng.home[j].1); eng.prev_vis[team][j] = false; continue; }
            let v = sm.vis(team as u64, ents[j]);
            if v {
                eng.seen2[team][j] = (eng.seen[team][j].1, eng.seen[team][j].2);
                eng.seen[team][j] = (t, st[j].1, st[j].2);
                let c = cell_of(st[j].1, st[j].2);
                let g = eng.wgrid[team][c] as i32;
                if g > 0 && eng.vis_cell(w, team, c) - g <= 0 {
                    eng.vis_ticks[team] += 1;
                    if let Some(k) = eng.wards.iter().position(|wd| wd.team == team && eng.wview[wd.cell].contains(&c)) { eng.wards[k].revealed += 1; let why = eng.wards[k].why; eng.revealed[team][why] += 1; }
                }
            } else if eng.prev_vis[team][j] { lost.push((team, j)); }
            eng.prev_vis[team][j] = v;
        }
    }
    // 2) 만료 · 충전
    let mut k = 0;
    while k < eng.wards.len() {
        if t >= eng.wards[k].until { let wd = eng.drop_ward(w, k, t); if eng.log_wards { let _ = writeln!(out, "{{\"t\":\"wardend\",\"tick\":{t},\"i\":{},\"cell\":[{},{}],\"why\":\"{}\",\"revealed\":{}}}", wd.owner, wd.cell % 30, wd.cell / 30, WHY[wd.why], wd.revealed); } } else { k += 1; }
    }
    for i in 0..n { if eng.charges[i] < eng.max_charges && t >= eng.next_charge[i] && eng.next_charge[i] > 0 { eng.charges[i] += 1; eng.next_charge[i] = if eng.charges[i] < eng.max_charges { t + eng.recharge } else { 0 }; } }
    // 3) bush — 의심 부시 ①(보던 적이 부시 옆에서 사라짐) · ②(안 보이는 적에게 맞음)
    let hpabs: Vec<i64> = ents.iter().map(|&e| if e == 0 { 0 } else { sm.hp(e).map_or(0, |(h, _)| h as i64) }).collect();
    if eng.modes[0] {
        for (team, j) in lost {
            if !eng.uses(team) { continue; }
            let (_, lx, ly) = eng.seen[team][j];
            let (px, py) = eng.seen2[team][j]; let (fx, fy) = (lx + (lx - px) * eng.lost_lead, ly + (ly - py) * eng.lost_lead);
            let lc = cell_of(lx, ly);
            let Some(bc) = (0..900).filter(|&c| eng.bush[c] != 0 && cheb(c, lc) <= eng.b_lost_r).min_by_key(|&c| { let (x, y) = center(c); (x - fx).pow(2) + (y - fy).pow(2) }) else { continue };
            eng.bstat[team][0] += 1;
            eng.suspect.push((team, eng.bush[bc], t + eng.bush_mem, 0));
        }
        if eng.hurt_mode > 0 {
            for i in 0..n {
                let team = eng.teams[i];
                let dropped = st[i].0 && hpabs[i] < eng.prev_hp[i];
                if team > 1 || !eng.uses(team) || !dropped || t < eng.hurt_cd[i] { continue; }
                let me = cell_of(st[i].1, st[i].2);
                if eng.hurt_mode == 1 && (0..n).any(|j| eng.teams[j] != team && st[j].0 && sm.vis(team as u64, ents[j]) && cheb(me, cell_of(st[j].1, st[j].2)) <= eng.b_hurt_vis) { continue; }
                let Some(j) = (0..n).filter(|&j| eng.teams[j] != team && st[j].0 && !eng.prev_vis[team][j] && t.saturating_sub(eng.seen[team][j].0) <= eng.b_hurt_mem)
                    .filter(|&j| cheb(me, cell_of(eng.seen[team][j].1, eng.seen[team][j].2)) <= eng.b_hurt_lost_r)
                    .min_by_key(|&j| t - eng.seen[team][j].0) else { continue };
                let (lx, ly) = (eng.seen[team][j].1, eng.seen[team][j].2);
                let Some(bc) = (0..900).filter(|&c| eng.bush[c] != 0 && cheb(c, me) <= eng.b_hurt_bush_r).min_by_key(|&c| { let (x, y) = center(c); (x - lx).pow(2) + (y - ly).pow(2) }) else { continue };
                eng.hurt_cd[i] = t + eng.b_hurt_cd;
                eng.bstat[team][1] += 1;
                eng.suspect.push((team, eng.bush[bc], t + eng.bush_mem, 1));
            }
        }
        eng.suspect.retain(|s| s.2 > t);
        let mut k = 0;
        while k < eng.suspect.len() {
            let (team, bid, _, src) = eng.suspect[k];
            if (0..900).any(|c| eng.bush[c] == bid && eng.wgrid[team][c] > 0) { eng.suspect.remove(k); continue; }
            let near = |i: usize| (0..900).filter(|&c| eng.bush[c] == bid).map(|c| cheb(c, cell_of(st[i].1, st[i].2))).min().unwrap_or(99);
            let cand = (0..n).filter(|&i| eng.teams[i] == team && !eng.manual[i] && st[i].0 && eng.charges[i] > 0 && t >= eng.next_ok[i] && near(i) <= eng.bush_near)
                .filter_map(|i| eng.best_cell_in_bush((st[i].1, st[i].2), bid).map(|c| (near(i), i, c))).min();
            if let Some((_, i, c)) = cand {
                eng.place(w, i, c, 0, 1.0 + src as f64, t, None, out);
                eng.bstat[team][2 + src] += 1;
                eng.suspect.remove(k);
            } else { k += 1; }
        }
    }
    for i in 0..n { eng.prev_hp[i] = hpabs[i]; }
    // 4) 전략 와드(30틱마다 가중치 · 선수마다 엇갈려 판단)
    if !(eng.modes[1] || eng.modes[2] || eng.modes[3]) || t < eng.s_start { return; }
    if t % eng.think == 0 { for team in 0..2 { if eng.uses(team) { eng.weights(sm, &st, team, t); } } }
    for i in 0..n {
        let team = eng.teams[i];
        if team > 1 || !eng.uses(team) || eng.manual[i] || (t + i * 3) % eng.think != 0 || !st[i].0 { continue; }
        if eng.charges[i] == 0 || t < eng.next_ok[i] || t < eng.next_strat[i] || st[i].3 < eng.s_min_hp { continue; }
        let me = cell_of(st[i].1, st[i].2);
        if (0..n).any(|j| eng.teams[j] != team && st[j].0 && sm.vis(team as u64, ents[j]) && cheb(me, cell_of(st[j].1, st[j].2)) <= eng.s_no_enemy) { continue; }
        if eng.s_keep_bush && eng.modes[0] && eng.charges[i] < 2 && eng.max_charges >= 2 { continue; }
        let mut best: Option<(f64, usize)> = None;
        for c in 0..900 {
            if eng.wall[c] { continue; }
            let Some((x, y)) = eng.spot_of(c) else { continue }; if (x - st[i].1).pow(2) + (y - st[i].2).pow(2) > eng.range * eng.range { continue; }
            if eng.wards.iter().any(|wd| wd.team == team && cheb(wd.cell, c) <= 2) { continue; }
            let mut val = 0.0; for &v in &eng.wview[c] { if eng.vis_cell(w, team, v) == 0 { val += eng.weight[team][v]; } }
            if best.map_or(true, |b| val > b.0) { best = Some((val, c)); }
        }
        let Some((val, c)) = best else { continue };
        if val < eng.thresh { continue; }
        let lone = !(0..n).any(|j| j != i && eng.teams[j] == team && st[j].0 && cheb(me, cell_of(st[j].1, st[j].2)) <= eng.s_lone);
        let why = if eng.modes[2] && eng.objs.iter().any(|&h| sm.alive(h) && sm.pos(h).map_or(false, |(x, y)| cheb(c, cell_of(x as i64, y as i64)) <= 5)) { 2 } else if eng.modes[3] && lone { 3 } else { 1 };
        eng.place(w, i, c, why, val, t, None, out);
        eng.next_strat[i] = t + eng.gap;
    }
}

pub fn summary(eng: &Eng, out: &mut String) {
    if !eng.on { return; }
    let _ = writeln!(out, "{{\"t\":\"wardsum\",\"ok\":{},\"placed\":{:?},\"revealed\":{:?},\"ward_only_vis_ticks\":{:?},\"bush_events\":{:?},\"spots\":{},\"write_fail\":{}}}", eng.ready && !eng.bad, eng.placed, eng.revealed, eng.vis_ticks, eng.bstat, eng.spots_known(), eng.write_fail);
}
