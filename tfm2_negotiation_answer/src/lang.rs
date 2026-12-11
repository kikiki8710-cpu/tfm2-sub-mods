//! 화면 문구 언어 (v0.1.3 · 2026-12-11): 게임 언어가 한국어면 한국어, 그 밖(en·ja·de·vi)은 영어.
//! 판정 = 게임 i18n 샘플 문구에 한글이 있나(tfm2_custom_playoffs·tfm2_summoner_spells 와 같은 방식). ~5초마다 다시 본다.
//! ⚠영어 글꼴에는 한글이 없어 □ 로 깨지므로 우리 문구는 반드시 게임 언어를 따라야 한다.
use mod_api_stable::StableClient;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};

const SAMPLE: &str = "#asset/base/text/ui?main.champion_info.reset_tier";
static KO: AtomicU8 = AtomicU8::new(2); // 0 영어 · 1 한국어 · 2 아직 모름(→ 영어)
static GEN: AtomicU64 = AtomicU64::new(0); // 언어가 바뀔 때마다 +1

pub fn ko() -> bool {
    KO.load(Relaxed) == 1
}

/// 고정 문구 한/영
pub fn l(ko_s: &'static str, en: &'static str) -> &'static str {
    if ko() { ko_s } else { en }
}

pub fn gen() -> u64 {
    GEN.load(Relaxed)
}

/// 클라이언트 post_update 에서 매 프레임 부름(모를 때는 매번, 알면 ~5초마다)
pub fn poll(ctx: &mut StableClient<'_>, frame: u64) {
    if frame % 300 != 1 && KO.load(Relaxed) != 2 {
        return;
    }
    let Some(s) = ctx.i18n(SAMPLE) else { return };
    if s.is_empty() || s.starts_with('#') {
        return;
    }
    let v = if s.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c)) { 1 } else { 0 };
    if KO.swap(v, Relaxed) != v {
        GEN.fetch_add(1, Relaxed);
    }
}

/// 한/영 format!: `tr!("{}년", "{} yr", n)`
#[macro_export]
macro_rules! tr {
    ($ko:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::lang::ko() { format!($ko $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
