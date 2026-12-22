//! ★v0.2.21 게임 기본 방식 읽기 — 편집기가 모드 규칙이 없는 대회를 처음 열 때 게임이 실제로 진행할 방식을 띄운다
//! (seaway 요청 12-18: 처음 열면 모드 고정값 「6팀 싱글 bo5」·「월즈식 16팀 조별」이 떠서 4강·결승만 bo7 로 바꾸려 해도 엉뚱해진다).
//!
//! 근거 = RE 2026-12-18 기본대진_칸별출처(0.8.0 정식 · 정적): 게임은 경기를 만들 때 팀 출처(`CompetitionRank` 정규 순위 ·
//! `WinnerOf`/`LoserOf` 경기 · `GroupRank` 조 순위)를 경기 레코드 team1/team2 에 박아 세이브에 둔다. 그래서 리그는
//! 플레이오프 경기 레코드를 그대로 모드 대진으로 옮긴다(5칸·0.8.0 새 더블 8칸·구형 8칸 전부 같은 방법).
//! 국제대회 녹아웃 대진은 조별이 끝난 뒤 무작위로 짜이므로 조 수·조당 팀 수·녹아웃 경기 수로 모양만 맞춘다.

use crate::format::{self, Bracket, Fixture, Format, Seed, Slot};
use crate::season::get;

type Id = usize;
use mod_api_stable::{RecordKindV1 as Kind, StableServerCtx};
use serde_json::Value;

/// 리그 시즌(LeagueCompetition)의 게임 기본 플레이오프 — 경기 레코드의 팀 출처를 그대로 옮긴다. 못 옮기면 None.
pub fn league(ctx: &StableServerCtx<'_>, competition: Id) -> Option<Format> {
    let ids: Vec<Id> = get(ctx, Kind::LeagueCompetition, competition, "playoffs").ok()?;
    let records: Vec<Value> = ids.iter().map(|&id| get::<Value>(ctx, Kind::Match, id, "").ok()).collect::<Option<_>>()?;
    let bracket = bracket_from(&ids, &records)?;
    let format = Format::Knockout { bracket };
    format.validate().ok()?;
    Some(format)
}

/// 경기 id 목록(게임 칸 순서 = 생성 순서)과 레코드 → 모드 대진. 정규 순위 = 시드, 앞 경기 승자·패자 = 그 경기 번호.
fn bracket_from(ids: &[Id], records: &[Value]) -> Option<Bracket> {
    let mut matches: Vec<Fixture> = vec![];
    let mut seeds: Seed = 0;
    for record in records {
        let mut slots = [Slot::Seed(1); 2];
        let mut round = 1u8;
        for (side, field) in ["team1", "team2"].into_iter().enumerate() {
            let source = record.get(field)?;
            let earlier = |key: &str| -> Option<usize> {
                let id = source.get(key)?.as_u64()? as Id;
                let index = ids.iter().position(|&other| other == id)?;
                (index < matches.len()).then_some(index + 1)
            };
            slots[side] = if let Some(rank) = source.get("CompetitionRank").and_then(|pair| pair.get(1)).and_then(Value::as_u64) {
                let rank = Seed::try_from(rank).ok().filter(|rank| *rank >= 1)?;
                seeds = seeds.max(rank);
                Slot::Seed(rank)
            } else if let Some(number) = earlier("WinnerOf") {
                round = round.max(matches[number - 1].round + 1);
                Slot::Winner(number)
            } else if let Some(number) = earlier("LoserOf") {
                round = round.max(matches[number - 1].round + 1);
                Slot::Loser(number)
            } else {
                return None; // 팀이 이미 박힌 경기(Normal) 등 — 모양을 알 수 없다
            };
        }
        let need_win = record.get("need_win").and_then(Value::as_u64).filter(|n| (1..=4).contains(n))? as u8;
        matches.push(Fixture { round, slots, best_of: need_win * 2 - 1 });
    }
    (seeds >= 2 && !matches.is_empty()).then_some(Bracket { seeds, matches })
}

/// 국제대회(Tournament)의 게임 기본 방식 — 가장 최근에 조·경기가 만들어진 회차의 모양(조 수·조당 팀 수·녹아웃 경기 수).
/// 조별 = 조 1·2위 진출 · 조별 3전 2선승(3팀 조는 두 바퀴) · 녹아웃 5전 3선승 7경기 싱글 / 14경기 더블(RE 2026-12-18 §3).
/// 스위스 = 16팀 3승 진출·3패 탈락. 녹아웃 첫 대진은 게임이 무작위로 짜므로 모드 시드 대진(같은 조끼리 안 만남)으로 둔다.
pub fn cup(ctx: &StableServerCtx<'_>, tournament: Id) -> Option<Format> {
    let competitions: Vec<Id> = get(ctx, Kind::Tournament, tournament, "competitions").ok()?;
    // 녹아웃은 조별이 끝나야 만들어지므로 올해 회차엔 아직 없을 수 있다 — 녹아웃이 있는 가장 최근 회차의 길이를 쓴다
    let knockout = competitions.iter().rev().find_map(|&competition| {
        get::<Vec<Id>>(ctx, Kind::TournamentCompetition, competition, "tournament_matches").ok().filter(|ids| !ids.is_empty()).map(|ids| ids.len())
    });
    competitions.iter().rev().find_map(|&competition| {
        let groups: Vec<serde_json::Map<String, Value>> = get(ctx, Kind::TournamentCompetition, competition, "groups").ok()?;
        let sizes: Vec<usize> = groups.iter().map(serde_json::Map::len).collect();
        cup_shape(&sizes, knockout.unwrap_or(7))
    })
}

/// 조마다 팀 수 · 녹아웃 경기 수 → 모드 형식. 조가 아직 없으면 None.
fn cup_shape(groups: &[usize], knockout: usize) -> Option<Format> {
    let double = knockout == 14;
    let bracket = format::seeded_bracket(8, 5, double);
    match groups {
        [16] => match format::swiss(16, 3, 3)? {
            Format::Swiss { teams, first_round, advance_wins, eliminate_losses, best_of, decisive_best_of, .. } => Some(Format::Swiss {
                teams, first_round, advance_wins, eliminate_losses, best_of, decisive_best_of, bracket,
            }),
            _ => None,
        },
        [first, ..] if groups.len() == 4 && (3..=4).contains(first) && groups.iter().all(|size| size == first) => {
            let size = *first as Seed;
            let cycles = if size == 3 { 2 } else { 1 };
            match format::grouped(4 * size, 4, 2, cycles, 3) {
                Format::Groups { groups, cycles, advance_per_group, best_of, .. } => {
                    Some(Format::Groups { groups, cycles, advance_per_group, best_of, bracket })
                }
                _ => None,
            }
        }
        _ => None,
    }
    .filter(|format| format.validate().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rank(r: u64) -> Value { json!({"CompetitionRank": [5, r]}) }
    fn won(id: u64) -> Value { json!({"WinnerOf": id}) }
    fn lost(id: u64) -> Value { json!({"LoserOf": id}) }

    fn convert(rows: Vec<[Value; 2]>) -> Option<Bracket> {
        let ids: Vec<Id> = (100..100 + rows.len()).collect();
        let records: Vec<Value> = rows.into_iter().map(|[a, b]| json!({"team1": a, "team2": b, "need_win": 3})).collect();
        bracket_from(&ids, &records)
    }

    /// RE 2026-12-18 의 0.8.0 새 더블 8칸(seeded) — 4v5·3v6 먼저, 1·2위는 2라운드
    #[test]
    fn seeded_double_elimination_becomes_a_valid_six_team_bracket() {
        let bracket = convert(vec![
            [rank(4), rank(5)], [rank(3), rank(6)],
            [rank(1), won(100)], [rank(2), won(101)],
            [won(102), won(103)], [lost(102), lost(103)],
            [lost(104), won(105)], [won(104), won(106)],
        ]).unwrap();
        assert_eq!(bracket.seeds, 6);
        assert_eq!(bracket.matches[7].slots, [Slot::Winner(5), Slot::Winner(7)]);
        assert!(bracket.matches.iter().all(|fixture| fixture.best_of == 5));
        Format::Knockout { bracket }.validate().unwrap();
    }

    /// 구형 8칸(seeded=false)과 5칸도 그대로 통과한다
    #[test]
    fn legacy_and_five_match_playoffs_convert() {
        let legacy = convert(vec![
            [rank(1), rank(4)], [rank(2), rank(3)],
            [rank(6), lost(100)], [rank(5), lost(101)],
            [won(100), won(101)], [won(102), won(103)],
            [lost(104), won(105)], [won(104), won(106)],
        ]).unwrap();
        Format::Knockout { bracket: legacy }.validate().unwrap();
        let five = convert(vec![
            [rank(4), rank(5)], [rank(3), rank(6)],
            [rank(1), won(100)], [rank(2), won(101)],
            [won(102), won(103)],
        ]).unwrap();
        assert_eq!((five.seeds, five.matches.len(), five.matches[4].round), (6, 5, 3));
        Format::Knockout { bracket: five }.validate().unwrap();
        // 팀이 이미 박힌 경기는 모양을 모른다
        assert!(convert(vec![[json!({"Normal": 3}), rank(2)]]).is_none());
    }

    #[test]
    fn stock_cup_shapes() {
        crate::lang::set_ko(true);
        let Some(Format::Groups { groups, cycles, best_of, bracket, .. }) = cup_shape(&[4, 4, 4, 4], 14) else { panic!() };
        assert_eq!((groups.len(), cycles, best_of, bracket.matches.len()), (4, 1, 3, 14));
        let Some(Format::Groups { cycles, bracket, .. }) = cup_shape(&[3, 3, 3, 3], 7) else { panic!() };
        assert_eq!((cycles, bracket.matches.len()), (2, 7));
        assert!(matches!(cup_shape(&[16], 7), Some(Format::Swiss { teams: 16, .. })));
        assert!(cup_shape(&[], 0).is_none());
    }
}
