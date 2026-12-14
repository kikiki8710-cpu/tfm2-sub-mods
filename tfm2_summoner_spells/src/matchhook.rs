//! 경기 훅: 경기마다 엔진(engine.rs = 계산기 엔진 사본)을 만들고 매 틱 돌린다. 쓴 주문은 기록 파일에 남긴다(캡처 장면 찾기용).
//! 엔진과 공개 API 상태는 개별 World에 귀속된다. 같은 스레드에서 여러 World를 번갈아 계산할 수 있다.
//! 기록 한 줄 = "<출처 종류>/<match_id>/<set> t=<틱> <분:초> <엔진 JSON>" · 출처 종류 1 = 서버 미리 계산 · 2 = 화면 재생 · 3 관전 · 4 다시보기.
use crate::{engine, hooks, sim::Sim};
use mod_api_stable::{StableMatchHook, StableSim};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::io::Write;
use std::sync::OnceLock;

pub const TPS: usize = 60;
/// 화면에 보이는 경기의 주문 상태(경기 화면 쿨타임 표시용): 틱 · 선수별 (팀, 포지션, [(주문 id, 다시 쓸 수 있는 틱)])
/// ⚠화면 재생 계산은 화면보다 미리 끝까지 돈다(12-02 1호기: 숫자가 경기 끝 값으로 멈춤) → 엔진 상태가 아니라 「누가 몇 틱에 무엇을 썼나」를 모으고, 화면 시계로 남은 초를 계산한다(hud).
pub struct ViewSt { pub key: String, pub players: Vec<(u64, u64, Vec<String>)>, pub casts: Vec<(usize, String, usize)> }
pub static VIEW: std::sync::Mutex<Option<ViewSt>> = std::sync::Mutex::new(None);
static CAST_LOG: OnceLock<std::path::PathBuf> = OnceLock::new();
pub fn set_cast_log(p: std::path::PathBuf) { let _ = CAST_LOG.set(p); }
static LOGLOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn write_lines(prefix: &str, body: &str) {
    let Some(p) = CAST_LOG.get() else { return };
    let _g = LOGLOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        for l in body.lines() { let _ = writeln!(f, "{prefix} {l}"); }
    }
}

pub(crate) struct Run {
    pub(crate) eng: engine::Eng,
    pub(crate) ps: Vec<u64>,
    pub(crate) pov: crate::pov::MatchState,
    last_tick: usize,
    origin: String,
    champs_set: bool,
    verified: bool,
    later: Vec<(usize, u64, usize, &'static str)>,
    marks: Vec<TpMark>,
}
/// 12-09 텔레포트 채널 중 그림: 시전자(표시용 버프 ssp_teleport_vis) · 목적지 = 아군·미니언 개체(ssp_tp_mark_vis) 또는 좌표(ssp_tp_mark_at 을 1초마다 다시)
struct TpMark { i: usize, me: u64, mark_e: u64, pt: Option<(u64, u64)>, until: usize, next: usize }
const MAX_RUNS: usize = 128;
#[derive(Default)]
struct Runs {
    worlds: HashMap<usize, Arc<Mutex<Run>>>,
    order: VecDeque<usize>,
}
static RUNS: OnceLock<Mutex<Runs>> = OnceLock::new();

fn get_run(key: usize) -> Option<Arc<Mutex<Run>>> {
    RUNS.get()?.lock().unwrap_or_else(|e| e.into_inner()).worlds.get(&key).cloned()
}

fn start_run(key: usize, run: Run) {
    let mut runs = RUNS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    runs.order.retain(|&k| k != key);
    runs.order.push_back(key);
    runs.worlds.insert(key, Arc::new(Mutex::new(run)));
    while runs.order.len() > MAX_RUNS {
        let old = runs.order.pop_front().unwrap();
        runs.worlds.remove(&old);
        hooks::forget_world(old);
    }
}

pub(crate) fn with_pov_run(tick: u64, f: impl FnOnce(&mut Run, usize) -> isize) -> isize {
    use crate::pov::UNAVAILABLE;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(run) = get_run(hooks::current_world()) else { return UNAVAILABLE; };
        let Ok(mut run) = run.try_lock() else { return UNAVAILABLE; };
        let Ok(tick) = usize::try_from(tick) else { return UNAVAILABLE; };
        if tick != run.last_tick && tick != run.last_tick.saturating_add(1) {
            return UNAVAILABLE;
        }
        f(&mut run, tick)
    })).unwrap_or(UNAVAILABLE)
}

fn origin_text(s: &Sim) -> String {
    s.origin().map(|o| format!("{}/{}/{}", o.kind, o.match_id as i64, o.set_index as i64)).unwrap_or_else(|| "?".into())
}

/// 주문 이펙트(게임 view effect · 등록 = setting/ssp_view.data_champion). 점화·유체화는 엔진이 붙인 버프 이름으로 게임이 알아서 그린다(view_buffs).
/// 정화(12-02 2차)도 같음: ssp_cleanse_in → ssp_cleanse_vis(비눗방울).
/// 탈진(12-02) = 시작 애니 ssp_exhaust_in(한 번) → 0.5초 뒤 표시용 버프 ssp_exhaust_vis(반복 그림) — 수치 버프 summoner_exhaust 엔 그림을 안 붙인다(겹쳐 그려져서).
fn fx(s: &Sim, out: &str, t: usize, later: &mut Vec<(usize, u64, usize, &'static str)>) {
    for l in out.lines() {
        if !l.starts_with("{\"t\":\"spell\"") { continue; }
        let Ok(o) = serde_json::from_str::<serde_json::Value>(l) else { continue };
        let i = o["i"].as_u64().unwrap_or(99);
        let me = unsafe { s.ent(i) };
        let xy = |k: &str| o[k].as_array().and_then(|a| Some((a.first()?.as_u64()?, a.get(1)?.as_u64()?)));
        match o["s"].as_str().unwrap_or("") {
            "Flash" => {
                if let Some((x, y)) = xy("from") { s.fx_at("ssp_flash_at", me, x, y, 0); }
                if let Some((x, y)) = xy("at").or_else(|| xy("to")) { s.fx_at("ssp_flash_at", me, x, y, 0); }
            }
            "Heal" => { for k in o["to"].as_array().cloned().unwrap_or_default() { if let Some(j) = k.as_u64() { s.fx_on("ssp_heal", me, unsafe { s.ent(j) }, 0); } } }
            "Cleanse" => {
                // 12-02 2차: 비눗방울 — 시작 애니(작게 → 부풀어 오름, 0.5초) 뒤 반복 그림(표시용 버프 ssp_cleanse_vis)을 정화 시간만큼
                s.fx_on("ssp_cleanse_in", me, me, 0);
                let (intro, all) = (TPS / 2, crate::spcfg::tk(crate::spcfg::c().cleanse_s, TPS));
                if all > intro { later.push((t + intro, me, all - intro, "ssp_cleanse_vis")); }
            }
            "Exhaust" => {
                // 12-02: 시작 애니(넓은 고리 → 기둥, 6프레임 12fps = 0.5초) 뒤에 반복 그림(표시용 버프 ssp_exhaust_vis)을 남은 시간만큼
                let Some(j) = o["tgt"].as_u64() else { continue };
                let te = unsafe { s.ent(j) };
                s.fx_on("ssp_exhaust_in", me, te, 0);
                let (intro, all) = (TPS / 2, crate::spcfg::tk(crate::spcfg::c().exhaust_s, TPS));
                if all > intro { later.push((t + intro, te, all - intro, "ssp_exhaust_vis")); }
            }
            "Barrier" => {
                s.fx_on("ssp_barrier", me, me, 0);
                // 보호막은 버프가 아니라 반복 이펙트가 안 붙는다 → 수치 없는 표시용 버프(summoner_barrier)를 보호막 시간만큼
                let ticks = crate::spcfg::tk(crate::spcfg::c().barrier_s, TPS);
                unsafe { s.sp_buff(me, &engine::BuffV1::timed("summoner_barrier", ticks)); }
            }
            _ => {}
        }
    }
}

/// 12-09 텔레포트 그림(계산기 앱 drawTp 와 같은 장면): 시작 = 시전자 발밑 반복 + 목적지 표시 · 도착 = 떠난 자리·도착 자리 섬광 · 취소 = 표시 지움
fn tp_fx(s: &Sim, out: &str, t: usize, marks: &mut Vec<TpMark>) {
    for l in out.lines() {
        if !l.starts_with("{\"t\":\"tp\"") { continue; }
        let Ok(o) = serde_json::from_str::<serde_json::Value>(l) else { continue };
        let Some(i) = o["i"].as_u64().map(|x| x as usize) else { continue };
        let me = unsafe { s.ent(i as u64) };
        let xy = |k: &str| o[k].as_array().and_then(|a| Some((a.first()?.as_i64()?.max(0) as u64, a.get(1)?.as_i64()?.max(0) as u64)));
        let clear = |marks: &mut Vec<TpMark>| { for m in marks.iter().filter(|m| m.i == i) { unsafe { s.sp_unbuff(m.me, "ssp_teleport_vis"); if m.mark_e != 0 { s.sp_unbuff(m.mark_e, "ssp_tp_mark_vis"); } } } marks.retain(|m| m.i != i); };
        match o["ph"].as_str().unwrap_or("") {
            "start" => {
                clear(marks);
                let ch = crate::spcfg::tk(crate::spcfg::c().tp_channel_s, TPS).max(1);
                unsafe { s.sp_buff(me, &engine::BuffV1::timed("ssp_teleport_vis", ch)); }
                let ally = o["ally"].as_i64().unwrap_or(-1); let minion = o["minion"].as_i64().unwrap_or(-1);
                // 12-10 와드 목적지 = 좌표 표시(아군에게 붙이지 않음)
                let ward = o["ward"].as_bool().unwrap_or(false);
                let mark_e = if ward { 0 } else if ally >= 0 { unsafe { s.ent(ally as u64) } } else if minion >= 0 { minion as u64 + 1 } else { 0 };
                let pt = if mark_e == 0 { xy("pt") } else { None };
                if mark_e != 0 { unsafe { s.sp_buff(mark_e, &engine::BuffV1::timed("ssp_tp_mark_vis", ch)); } }
                if let Some((x, y)) = pt { s.fx_at("ssp_tp_mark_at", me, x, y, 0); }
                marks.push(TpMark { i, me, mark_e, pt, until: t + ch, next: t + TPS });
            }
            "land" => {
                clear(marks);
                if let Some((x, y)) = xy("from") { s.fx_at("ssp_tp_land_at", me, x, y, 0); }
                if let Some((x, y)) = xy("at") { s.fx_at("ssp_tp_land_at", me, x, y, 0); }
            }
            "cancel" => clear(marks),
            _ => {}
        }
    }
}

pub struct Match;
impl StableMatchHook for Match {
    fn on_match_start(&self, sim: &mut StableSim<'_>) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let s = Sim::new(sim);
            let n = s.n_players().min(16);
            let key = s.key();
            if key == 0 { return; }
            hooks::with_world(key, hooks::clear);
            let ps: Vec<u64> = (0..n as u64).collect();
            let mut eng = engine::Eng::new(n, TPS);
            let mut out = String::new();
            unsafe { eng.setup(&s, &ps, &mut out); }
            let origin = origin_text(&s);
            // 12-10 와드 텔레포트: 와드 모드 내보내기 함수(없으면 와드 텔레포트 없음)
            out.push_str(&format!("{{\"t\":\"wardlink\",\"found\":{}}}\n", crate::wardlink::resolve()));
            write_lines(&format!("{origin} start"), &out);
            start_run(key, Run { eng, ps, pov: Default::default(), last_tick: s.tick_no(), origin, champs_set: false, verified: false, later: vec![], marks: vec![] });
        }));
    }
    fn on_match_tick(&self, sim: &mut StableSim<'_>, _seed: u64) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let s = Sim::new(sim);
            let t = s.tick_no();
            let key = s.key();
            let Some(run) = get_run(key) else { return; };
            hooks::with_world(key, || {
                let mut run = run.lock().unwrap_or_else(|e| e.into_inner());
                let run = &mut *run;
                let n = run.ps.len();
                run.eng.gmap.prepare(s.world().map(|(world, _)| world), hooks::map_bounds());
                unsafe { run.pov.settle_damage(&s, t); }
                // 선수·개체 포인터 표(AI 판단 함수 인자 대조 · 사거리 계산)
                let (mut ptrs, mut ents) = ([0usize; 16], [0usize; 16]);
                for i in 0..n { unsafe { ptrs[i] = s.player_ptr(i as u64); ents[i] = s.ent_ptr(s.ent(i as u64)); } }
                if !run.verified {
                    // world 포인터 배치 검증: 개체 포인터의 HP(+0x6f0) == SDK 가 준 HP 인 선수가 있어야 한다
                    let mut ok = 0; let mut seen = 0;
                    for i in 0..n { let e = unsafe { s.ent(i as u64) }; if ents[i] == 0 || e == 0 { continue; } seen += 1;
                        let hp_api = unsafe { s.hp(e) }.map(|x| x.0).unwrap_or(usize::MAX);
                        if unsafe { hooks::rd::<usize>(ents[i] + 0x6f0) } == hp_api { ok += 1; } }
                    // 0.8.0 진단: 선수 팀 칸(+0x940 · 0.8.0b +0x880) = SDK 팀인가 · 선수 포인터 == 개체 포인터인가(끝내기 텔레포트 팀 대조 근거)
                    let (mut tok, mut same) = (0, 0);
                    for i in 0..n { if ptrs[i] != 0 && ptrs[i] == ents[i] { same += 1; }
                        if ptrs[i] != 0 && hooks::read_word(ptrs[i] + hooks::PLAYER_TEAM).map(|v| v as u64) == Some(unsafe { s.team_of(i as u64) }) { tok += 1; } }
                    if seen > 0 { run.verified = true; write_lines(&format!("{} t={t}", run.origin), &format!("{{\"t\":\"verify\",\"ent_hp_match\":{ok},\"of\":{seen},\"player_team_match\":{tok},\"player_eq_ent\":{same}}}")); if ok == 0 { for e in ents.iter_mut() { *e = 0; } } }
                }
                if !run.champs_set { let c: Vec<String> = (0..n).map(|i| s.champ_name(i as u64)).collect(); if c.iter().all(|x| !x.is_empty()) {
                    // 12-02 2차: 우리 팀 = (포지션, 챔피언) 표 → 없으면 포지션 기본값(setup 이 이미 넣음)
                    // Match origin can still be unknown during on_match_start.
                    let side = s.origin().and_then(|o| crate::picks::our_side(o.kind, o.match_id, o.replay_id));
                    run.origin = origin_text(&s);
                    let side_value = side.map_or("null".to_string(), |x| x.to_string());
                    write_lines(&format!("{} t={t}", run.origin), &format!("{{\"t\":\"our_side\",\"side\":{side_value}}}"));
                    if let Some(side) = side {
                        let mut a = String::new();
                        for i in 0..n { if unsafe { s.team_of(i as u64) } != side { continue; }
                            let ln = unsafe { s.lane(i as u64) } as usize;
                            let (p, hit) = crate::picks::lookup(ln, Some(&c[i]));
                            run.eng.assign(i, &[crate::spells::id(p[0]).to_string(), crate::spells::id(p[1]).to_string()], if hit { "table" } else { "default" }, &mut a);
                        }
                        write_lines(&format!("{} t={t}", run.origin), &a);
                        let mut g = VIEW.lock().unwrap_or_else(|e| e.into_inner()); if g.as_ref().map_or(false, |v| v.key == run.origin) { *g = None; } // 화면 쪽 배정도 새로
                    }
                    run.eng.champs = c; run.champs_set = true; } }
                hooks::set_tick(t, ptrs, ents);
                // 12-10 와드 텔레포트: 와드 모드의 이 경기 와드 목록(못 읽으면 앞 목록 그대로)
                if let Some(w) = crate::wardlink::points(t) { run.eng.wards = w; }
                let mut out = String::new();
                unsafe { engine::tick(&mut run.eng, &mut run.pov, &s, &run.ps, t, &mut out); }
                run.last_tick = t;
                // 화면에 보이는 경기(출처 2 화면 재생 · 3 관전 · 4 다시보기)면 주문 상태를 화면 쪽(hud)에 넘긴다
                if let Some(o) = s.origin() { if (2..=4).contains(&o.kind) {
                    let mut g = VIEW.lock().unwrap_or_else(|e| e.into_inner());
                    if g.as_ref().map(|v| v.key != run.origin).unwrap_or(true) {
                        let players = (0..n).map(|i| (unsafe { s.team_of(i as u64) }, unsafe { s.lane(i as u64) }, run.eng.slot_view(i).into_iter().map(|(sp, _)| format!("{sp:?}").to_lowercase()).collect())).collect();
                        *g = Some(ViewSt { key: run.origin.clone(), players, casts: vec![] });
                    }
                    if let Some(v) = g.as_mut() {
                        for l in out.lines().filter(|l| l.contains("\"t\":\"spell\"")) {
                            let Ok(o) = serde_json::from_str::<serde_json::Value>(l) else { continue };
                            if let (Some(i), Some(sp), Some(tk)) = (o["i"].as_u64(), o["s"].as_str(), o["tick"].as_u64()) { v.casts.push((i as usize, sp.to_lowercase(), tk as usize)); }
                        }
                    }
                } }
                // 늦게 붙일 표시용 버프(탈진 반복 그림) — 그 사이 죽었으면 버림
                run.later.retain(|&(at, e, dur, nm)| { if t < at { return true; } if unsafe { s.alive(e) } { unsafe { s.sp_buff(e, &engine::BuffV1::timed(nm, dur)); } } false });
                // 12-09 텔레포트 목적지가 좌표면 표시를 1초마다 다시 띄운다
                for m in run.marks.iter_mut() { if let Some((x, y)) = m.pt { if t >= m.next && t < m.until { s.fx_at("ssp_tp_mark_at", m.me, x, y, 0); m.next = t + TPS; } } }
                run.marks.retain(|m| t < m.until + TPS);
                if !out.is_empty() {
                    fx(&s, &out, t, &mut run.later);
                    tp_fx(&s, &out, t, &mut run.marks);
                    let sec = t / TPS;
                    write_lines(&format!("{} t={t} {:02}:{:02}", run.origin, sec / 60, sec % 60), &out);
                }
            });
        }));
    }
}

#[cfg(test)]
#[path = "pov_tests.rs"]
mod pov_tests;
