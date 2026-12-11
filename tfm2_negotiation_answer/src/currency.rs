//! 금액 표기 = 게임 통화 설정·언어를 따른다 (v0.1.3 · 2026-12-11).
//! 근거 = REPORT\tfm2_negotiation_answer\RE\2026-12-11_통화_환산_금액표기.md (게임 0x150d1a0 money_to_string):
//!   · 표시값 = 원 ÷ RATE[통화]  (KRW 1 · JPY 10 · CNY 180 · TWD 40 · RUB 15 · BRL 250 · TRY 30 · USD 1200 · EUR 1300 · VND 0.05)
//!   · 단위 체계는 언어가 정한다: ko·ja·zh-hans·zh-hant = 1만 단위, 그 밖 = 1천 단위 (i18n common.currency_unit[0..4])
//!   · 숫자 = 유효숫자 3자리(정수부가 3자리 넘으면 정수 그대로) — 게임은 반올림, ★모드는 같은 자리에서 올림
//!     (표시 금액을 그대로 내면 수락되게. 반올림이면 수락선 바로 아래 금액이 보일 수 있다)
//!   · 표기 모드: ko/ja/zh/ru + KRW = 「1.17 억원」, vi + KRW = 「1.17 M₩」 꼴, 그 밖 = 「₩117 M」
//! 설정은 게임 폴더 config\game\view.json "currency"(대문자 코드)·base.json "lang" 을 ~5초마다 다시 읽는다.
//! 서버 스레드(이적료 줄을 게임 칸에 쓸 때)도 같은 값을 쓴다 — 한 프로세스 · 싱글 플레이.
use mod_api_stable::StableClient;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;

pub const CODES: [&str; 10] = ["KRW", "JPY", "CNY", "TWD", "RUB", "BRL", "TRY", "USD", "EUR", "VND"];
const RATE: [f64; 10] = [1.0, 10.0, 180.0, 40.0, 15.0, 250.0, 30.0, 1200.0, 1300.0, 0.05];
const SYM: [&str; 10] = ["\u{20a9}", "\u{a5}", "\u{a5}", "NT$", "\u{20bd}", "R$", "\u{20ba}", "$", "\u{20ac}", "\u{20ab}"];

static CUR: AtomicU8 = AtomicU8::new(0);
/// 언어 묶음: 0 그 밖(1천 단위·모드 0) · 1 ko/ja/zh(1만 단위) · 2 ru(1천 단위 · KRW 면 통화명) · 3 vi(1천 단위 · KRW 면 기호 뒤)
static LGRP: AtomicU8 = AtomicU8::new(1);
static GEN: AtomicU64 = AtomicU64::new(0);
/// (세대, 단위 4개, KRW 통화명) — 게임 i18n 에서 읽음(클라 스레드)
static NAMES: Mutex<Option<(u64, Vec<String>, String)>> = Mutex::new(None);
static LANG: Mutex<String> = Mutex::new(String::new());

pub fn gen() -> u64 { GEN.load(Relaxed) }
pub fn cur() -> usize { (CUR.load(Relaxed) as usize).min(9) }
pub fn is_krw() -> bool { cur() == 0 }
fn base() -> f64 { if LGRP.load(Relaxed) == 1 { 1e4 } else { 1e3 } }
fn mode() -> u8 {
    if !is_krw() { return 0; }
    match LGRP.load(Relaxed) { 1 | 2 => 1, 3 => 2, _ => 0 }
}

fn game_dir() -> Option<PathBuf> {
    let mut p = std::env::current_exe().ok()?;
    p.pop();
    Some(p)
}
fn json_str(text: &str, key: &str) -> Option<String> {
    let k = format!("\"{}\"", key);
    let i = text.find(&k)? + k.len();
    let rest = text[i..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// 클라 post_update 에서 매 프레임 부름(처음엔 바로, 그 뒤 ~5초마다)
pub fn poll(ctx: &mut StableClient<'_>, frame: u64) {
    let first = NAMES.lock().unwrap_or_else(|e| e.into_inner()).is_none();
    if frame % 300 != 2 && !first { return; }
    let mut changed = first;
    if let Some(d) = game_dir() {
        let cfg = d.join("config").join("game");
        if let Some(c) = std::fs::read_to_string(cfg.join("view.json")).ok().and_then(|t| json_str(&t, "currency")) {
            let i = CODES.iter().position(|x| x.eq_ignore_ascii_case(&c)).unwrap_or(0) as u8;
            if CUR.swap(i, Relaxed) != i { changed = true; }
        }
        if let Some(l) = std::fs::read_to_string(cfg.join("base.json")).ok().and_then(|t| json_str(&t, "lang")) {
            let g = match l.as_str() { "ko" | "ja" | "zh-hans" | "zh-hant" => 1, "ru" => 2, "vi" => 3, _ => 0 };
            if LGRP.swap(g, Relaxed) != g { changed = true; }
            let mut cur_l = LANG.lock().unwrap_or_else(|e| e.into_inner());
            if *cur_l != l { *cur_l = l; changed = true; }
        }
    }
    if !changed { return; }
    // 단위·통화명 = 게임 i18n (못 읽으면 언어별 기본값)
    let lang = LANG.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let fb: [&str; 4] = match lang.as_str() {
        "ko" => ["\u{b9cc}", "\u{c5b5}", "\u{c870}", "\u{acbd}"],          // 만 억 조 경
        "ja" | "zh-hant" => ["\u{4e07}", "\u{5104}", "\u{5146}", "\u{4eac}"], // 万 億 兆 京
        "zh-hans" => ["\u{4e07}", "\u{4ebf}", "\u{5146}", "\u{4eac}"],        // 万 亿 兆 京
        _ => ["K", "M", "B", "T"],
    };
    let ok = |s: Option<String>| s.filter(|t| !t.is_empty() && !t.starts_with('#'));
    let units: Vec<String> = (0..4).map(|i| ok(ctx.i18n(&format!("#asset/base/text/ui?common.currency_unit[{}]", i))).unwrap_or_else(|| fb[i].to_string())).collect();
    let name = ok(ctx.i18n("#asset/base/text/ui?common.currency_name.krw")).unwrap_or_else(|| if lang == "ko" { "\u{c6d0}".into() } else { String::new() });
    let g = GEN.fetch_add(1, Relaxed) + 1;
    *NAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some((g, units, name));
}

pub fn summary() -> String {
    let n = NAMES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    format!("통화 {} · 언어 {} · 단위 {:?} · 통화명 {:?}", CODES[cur()], LANG.lock().unwrap_or_else(|e| e.into_inner()), n.as_ref().map(|x| x.1.clone()), n.map(|x| x.2))
}

/// 표시 통화 값 x(>0) → (단위 인덱스(-1 = 없음), 단위로 나눈 값)
fn split(x: f64) -> (i32, f64) {
    let b = base();
    let mut k = -1; let mut u = 1.0;
    for i in 0..4 { let d = b.powi(i + 1); if x >= d { k = i; u = d; } }
    (k, x / u)
}
/// 유효숫자 3자리(정수부가 길면 정수) 의 자릿수와 올린 값
fn ceil3(v: f64) -> (i32, f64) {
    if v <= 0.0 { return (0, 0.0); }
    let e = v.log10().floor() as i32;
    let dec = (2 - e).max(0);
    let s = 10f64.powi(dec);
    (dec, (v * s).ceil() / s)
}

/// 원 금액 → 게임이 반올림해 보여도 이 금액 이상이 되도록 표시 자리에서 올린 원 금액 (게임 칸에 써 넣을 값)
pub fn ceil_krw(krw: f64) -> f64 {
    if !krw.is_finite() || krw <= 0.0 { return krw; }
    let r = RATE[cur()];
    let (k, v) = split(krw / r);
    let (_, c) = ceil3(v);
    let u = if k < 0 { 1.0 } else { base().powi(k + 1) };
    c * u * r
}

fn num_str(dec: i32, v: f64) -> String {
    if dec <= 0 { return format!("{}", v.round() as i64); }
    let s = format!("{:.*}", dec as usize, v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// 원 금액 → 화면 문자열(올림). compact = 표 칸용(「1.17 억원」 대신 「1.17억」 · KRW 한국어 꼴에서만 다름)
pub fn fmt(krw: f64, compact: bool) -> String {
    if !krw.is_finite() { return "-".into(); }
    if krw < 0.0 { return format!("-{}", fmt(-krw, compact)); }
    // 올린 값(ceil_krw)을 게임과 똑같이(단위 다시 고르고 반올림) 그린다 — 게임 칸에 써 넣은 값을 게임이 그린 문구와 글자까지 같게.
    // (~~여기서 직접 ceil3~~: 999.06 M → 「₩1000 M」 인데 게임은 같은 값을 「₩1 B」 로 그림 · 12-11 전 통화 대조 테스트)
    // 반올림이라 이중 올림(부동소수 오차로 한 칸 더)도 없다.
    let (k, v) = split(ceil_krw(krw) / RATE[cur()]);
    let dec = if v <= 0.0 { 0 } else { (2 - v.log10().floor() as i32).max(0) };
    let s = 10f64.powi(dec);
    let n = num_str(dec, (v * s).round() / s);
    let names = NAMES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let unit = if k < 0 { String::new() } else { names.as_ref().and_then(|x| x.1.get(k as usize).cloned()).unwrap_or_default() };
    let sym = SYM[cur()];
    match mode() {
        1 if compact => format!("{}{}", n, if unit.is_empty() { names.map(|x| x.2).unwrap_or_default() } else { unit }),
        1 => format!("{} {}{}", n, unit, names.map(|x| x.2).unwrap_or_default()),
        2 => format!("{} {}{}", n, unit, sym),
        _ => if unit.is_empty() { format!("{}{}", sym, n) } else { format!("{}{} {}", sym, n, unit) },
    }
}

/// 보너스 1원당 연봉 환산(비율 k) 표시. KRW = 「보너스 1만원당 연봉 X」 의 X, 그 밖 통화 = 배수 「×34.5」(통화와 무관한 비율)
pub fn per_bonus(k: f64) -> String {
    if !k.is_finite() { return "-".into(); }
    if is_krw() { return fmt(k * 1e4, true); }
    let (dec, _) = ceil3(k.max(1e-9));
    let s = 10f64.powi(dec);
    format!("\u{d7}{}", num_str(dec, (k * s).round() / s))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 두 테스트가 CUR·LGRP·NAMES 전역을 함께 바꾸므로 병렬로 돌면 서로 값을 덮는다(12-11 실측 실패) — 순서대로 돌린다
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn set(cur: u8, grp: u8, units: [&str; 4], name: &str) {
        CUR.store(cur, Relaxed); LGRP.store(grp, Relaxed);
        *NAMES.lock().unwrap() = Some((1, units.iter().map(|s| s.to_string()).collect(), name.into()));
    }
    #[test]
    fn formats() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        set(0, 1, ["\u{b9cc}", "\u{c5b5}", "\u{c870}", "\u{acbd}"], "\u{c6d0}");
        assert_eq!(fmt(117_360_000.0, false), "1.18 \u{c5b5}\u{c6d0}");
        assert_eq!(fmt(117_360_000.0, true), "1.18\u{c5b5}");
        assert_eq!(fmt(53_810_000.0, false), "5381 \u{b9cc}\u{c6d0}");
        assert_eq!(fmt(1_234_000_000.0, true), "12.4\u{c5b5}");
        assert_eq!(ceil_krw(117_360_000.0), 118_000_000.0);
        set(0, 0, ["K", "M", "B", "T"], "Won");
        assert_eq!(fmt(117_360_000.0, false), "\u{20a9}118 M");
        assert_eq!(fmt(1_930_000_000.0, false), "\u{20a9}1.93 B");
        assert_eq!(fmt(26_055_000.0, false), "\u{20a9}26.1 M");
        set(7, 0, ["K", "M", "B", "T"], "Won");
        assert_eq!(fmt(117_360_000.0, false), "$97.8 K");
        let c = ceil_krw(117_360_001.0); assert!(c >= 117_360_001.0 && (c / 1200.0 - 97_900.0).abs() < 1e-6, "{c}");
        assert_eq!(per_bonus(34.485), "\u{d7}34.5");
        set(1, 1, ["\u{4e07}", "\u{5104}", "\u{5146}", "\u{4eac}"], "");
        assert_eq!(fmt(117_360_000.0, false), "\u{a5}1174 \u{4e07}");
    }

    /// 게임 0x150d1a0 의 규칙을 RE 문서 그대로 옮긴 참조(반올림) — 모드 구현과 독립
    fn game_ref(krw: f64) -> (f64, String) {
        let x = krw / RATE[cur()];
        let b = base();
        let mut k = -1; let mut u = 1.0;
        for i in 0..4 { let d = b.powi(i + 1); if x.abs() >= d { k = i; u = d; } }
        let v = x / u;
        let e = v.abs().log10().floor() as i32;
        let d = 3 - 1 - e; let dec = d.max(0);
        let s = 10f64.powi(dec);
        let r = (v * s).round() / s;
        let n = if d <= 0 { format!("{}", r.trunc() as i64) } else { let t = format!("{:.*}", dec as usize, r); t.trim_end_matches('0').trim_end_matches('.').to_string() };
        let names = NAMES.lock().unwrap().clone().unwrap();
        let unit = if k < 0 { String::new() } else { names.1[k as usize].clone() };
        let sym = SYM[cur()];
        let s = match mode() { 1 => format!("{} {}{}", n, unit, names.2), 2 => format!("{} {}{}", n, unit, sym), _ => format!("{}{} {}", sym, n, unit).trim_end().to_string() };
        (r * u, s)
    }

    #[test]
    fn all_currencies_match_game_and_never_below() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let groups: [(u8, [&str; 4], &str); 4] = [
            (0, ["K", "M", "B", "T"], "Won"),
            (1, ["\u{b9cc}", "\u{c5b5}", "\u{c870}", "\u{acbd}"], "\u{c6d0}"),
            (2, ["\u{442}\u{44b}\u{441}.", "\u{43c}\u{43b}\u{43d}", "\u{43c}\u{43b}\u{440}\u{434}", "\u{442}\u{440}\u{43b}\u{43d}"], "\u{432}\u{43e}\u{43d}"),
            (3, ["N", "Tr", "T", "NT"], "Won"),
        ];
        let mut seed: u64 = 0x9e3779b97f4a7c15;
        let mut n_case = 0;
        for (g, units, name) in groups.iter() {
            for c in 0..10u8 {
                set(c, *g, *units, name);
                for _ in 0..4000 {
                    seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
                    // 1만원 ~ 1조원 로그 균등 + 절반은 표시 경계에 딱 맞는 값
                    let mut krw = 10f64.powf(4.0 + 8.0 * ((seed >> 11) as f64 / (1u64 << 53) as f64));
                    if seed & 1 == 0 { let (_, s) = game_ref(krw); let _ = s; let w = ceil_krw(krw); krw = w; }
                    let shown = fmt(krw, false);
                    let w = ceil_krw(krw);
                    // ① 모드가 게임 칸에 써 넣은 값 w 를 게임이 그리면 모드 문구와 같은 문자열
                    let (gv, gs) = game_ref(w);
                    assert_eq!(gs, shown.trim_end(), "cur {} grp {} krw {} w {}", CODES[c as usize], g, krw, w);
                    // ② 보이는 금액(표시 통화) ≥ 실제 수락선 — 그대로 내면 수락
                    assert!(gv * RATE[c as usize] >= krw * (1.0 - 1e-12), "below: cur {} grp {} krw {} shown {}", CODES[c as usize], g, krw, shown);
                    // ③ 게임 칸에 쓴 값 ≥ 원래 값, 그리고 지나치게 올리지 않음(유효숫자 한 칸 이내 = 1% 이내)
                    assert!(w >= krw && w <= krw * 1.0101, "ceil range: cur {} krw {} w {}", CODES[c as usize], krw, w);
                    n_case += 1;
                }
            }
        }
        println!("cases {}", n_case);
    }
}
