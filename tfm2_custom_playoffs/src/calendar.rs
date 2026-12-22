use crate::format::{self, Format, Slot};
use crate::season::{Day, Start};
use crate::tournament::PlayIn;
use serde::Serialize;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum Choice {
    #[default]
    Automatic,
    Legacy,
    Manual {
        competition: usize,
        dates: Vec<Day>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    PlayIn,
    Opening,
    Knockout,
}

impl Stage {
    fn title(self, format: &Format) -> &'static str {
        match self {
            Self::PlayIn => crate::lang::l("플레이인", "Play-in"),
            Self::Opening if matches!(format, Format::Swiss { .. }) => {
                crate::lang::l("스위스", "Swiss")
            }
            Self::Opening => crate::lang::l("조별 리그", "Group stage"),
            Self::Knockout => crate::lang::l("녹아웃", "Knockout"),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Fixture {
    pub(crate) title: String,
    pub(crate) teams: String,
    pub(crate) before: Vec<usize>,
    #[serde(skip)]
    stage: Stage,
}

#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub(crate) fixtures: Vec<Fixture>,
    rounds: Vec<Stage>,
    fixture_rounds: Vec<usize>,
}

impl Layout {
    pub(crate) fn new(format: &Format, play_in: Option<&PlayIn>) -> Self {
        let mut layout = Self {
            fixtures: Vec::new(),
            rounds: Vec::new(),
            fixture_rounds: Vec::new(),
        };
        if let Some(stage) = play_in {
            layout.add_bracket(format, Stage::PlayIn, stage.played(), stage.rounds());
        }
        let lead = format.lead_match_counts();
        let group_pairs = match format {
            Format::Groups {
                groups,
                cycles,
                best_of,
                ..
            } => format::group_rounds(groups, *cycles, *best_of),
            _ => vec![],
        };
        let offset = layout.rounds.len();
        layout
            .rounds
            .extend(std::iter::repeat_n(Stage::Opening, lead.len()));
        let mut previous = layout.last_stage();
        for (i, &count) in lead.iter().enumerate() {
            let start = layout.fixtures.len();
            for match_index in 0..count {
                let teams = group_pairs
                    .get(i)
                    .and_then(|round| round.get(match_index))
                    .map(|pair| pair.teams)
                    .or_else(|| match format {
                        Format::Swiss { first_round, .. } if i == 0 => {
                            first_round.get(match_index).copied()
                        }
                        _ => None,
                    })
                    .map_or_else(
                        || {
                            crate::lang::l("이전 라운드 결과로 결정", "Set by earlier results")
                                .to_owned()
                        },
                        |[a, b]| crate::tr!("시드 {a} vs 시드 {b}", "Seed {a} vs Seed {b}"),
                    );
                layout.push(
                    format,
                    Stage::Opening,
                    offset,
                    i + 1,
                    match_index + 1,
                    false,
                    teams,
                    previous.clone(),
                );
            }
            previous = (start..layout.fixtures.len()).collect();
        }
        let bracket = format.bracket();
        layout.add_bracket(format, Stage::Knockout, &bracket.matches, bracket.rounds());
        layout
    }

    fn last_stage(&self) -> Vec<usize> {
        self.fixtures.last().map_or_else(Vec::new, |last| {
            self.fixtures
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, fixture)| fixture.stage == last.stage)
                .map(|(index, _)| index)
                .collect()
        })
    }

    fn add_bracket(
        &mut self,
        format: &Format,
        stage: Stage,
        fixtures: &[format::Fixture],
        rounds: usize,
    ) {
        let offset = self.rounds.len();
        self.rounds.extend(std::iter::repeat_n(stage, rounds));
        let initial = self.last_stage();
        let first = self.fixtures.len();
        for (index, fixture) in fixtures.iter().enumerate() {
            let mut before: Vec<_> = fixture
                .slots
                .iter()
                .filter_map(|slot| match slot {
                    Slot::Seed(_) => None,
                    Slot::Winner(source) | Slot::Loser(source) => Some(first + source - 1),
                })
                .collect();
            if before.is_empty()
                || fixture
                    .slots
                    .iter()
                    .any(|slot| matches!(slot, Slot::Seed(_)))
            {
                before.extend_from_slice(&initial);
            }
            let caption = |slot| match slot {
                Slot::Seed(seed) => crate::tr!("시드 {seed}", "Seed {seed}"),
                Slot::Winner(index) => crate::tr!("{index}경기 승자", "Winner of match {index}"),
                Slot::Loser(index) => crate::tr!("{index}경기 패자", "Loser of match {index}"),
            };
            let teams = format!(
                "{} vs {}",
                caption(fixture.slots[0]),
                caption(fixture.slots[1])
            );
            self.push(
                format,
                stage,
                offset,
                usize::from(fixture.round),
                index + 1,
                stage == Stage::Knockout && index + 1 == fixtures.len(),
                teams,
                before,
            );
        }
    }

    fn push(
        &mut self,
        format: &Format,
        stage: Stage,
        offset: usize,
        round: usize,
        game: usize,
        final_match: bool,
        teams: String,
        mut before: Vec<usize>,
    ) {
        let phase = stage.title(format);
        let title = if final_match {
            crate::lang::l("결승", "Final").to_owned()
        } else {
            crate::tr!(
                "{phase} · {round}R {game}경기",
                "{phase} · R{round} Match {game}"
            )
        };
        before.sort_unstable();
        before.dedup();
        self.fixture_rounds.push(offset + round - 1);
        self.fixtures.push(Fixture {
            title,
            teams,
            before,
            stage,
        });
    }

    fn validates_fixture(&self, dates: &[Day], index: usize) -> Result<(), String> {
        let fixture = &self.fixtures[index];
        for &before in &fixture.before {
            if dates[before] >= dates[index] {
                let prior = &self.fixtures[before].title;
                let current = &fixture.title;
                return Err(crate::tr!(
                    "「{current}」은(는) 「{prior}」 다음 날 이후에 열려야 합니다.",
                    "“{current}” must take place on a later day than “{prior}”."
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn check(&self, allowed: &[Day], dates: &[Day]) -> Result<(), String> {
        if dates.len() != self.fixtures.len()
            || dates
                .iter()
                .any(|date| allowed.binary_search(date).is_err())
        {
            return Err(crate::lang::l(
                "모든 경기를 대회에서 사용할 수 있는 날짜에 배정하세요.",
                "Place every match on an available date for this competition.",
            )
            .into());
        }
        for index in 0..dates.len() {
            self.validates_fixture(dates, index)?;
        }
        Ok(())
    }

    pub(crate) fn move_fixture(
        &self,
        allowed: &[Day],
        dates: &mut [Day],
        index: usize,
        day: Day,
    ) -> Result<(), String> {
        if allowed.binary_search(&day).is_err()
            || dates.len() != self.fixtures.len()
            || index >= dates.len()
        {
            return Err(crate::lang::l(
                "이 날짜에는 경기를 배정할 수 없습니다.",
                "This match cannot be placed on that date.",
            )
            .into());
        }
        let original = std::mem::replace(&mut dates[index], day);
        let result = self.validates_fixture(dates, index).and_then(|_| {
            for (next, fixture) in self.fixtures.iter().enumerate() {
                if fixture.before.contains(&index) {
                    self.validates_fixture(dates, next)?;
                }
            }
            Ok(())
        });
        if result.is_err() {
            dates[index] = original;
        }
        result
    }

    pub(crate) fn automatic(&self, allowed: &[Day]) -> Result<Vec<Day>, String> {
        let need = self.rounds.len();
        let have = allowed.len();
        if need == 0 || have < need {
            return Err(crate::tr!(
                "자동 분산에 {need}일이 필요하지만 사용할 수 있는 날짜는 {have}일입니다.",
                "Automatic spacing needs {need} match days. {have} days are available."
            ));
        }
        let ordinals: Vec<_> = allowed.iter().map(|day| day.serial()).collect();
        let rounds = evenly_spaced(&ordinals, &self.rounds);
        let dates: Vec<_> = self
            .fixture_rounds
            .iter()
            .map(|&round| allowed[rounds[round]])
            .collect();
        self.check(allowed, &dates)?;
        Ok(dates)
    }

    pub(crate) fn legacy(&self, days: &[Day], swiss: bool) -> Result<Vec<Start>, String> {
        let play_in = self.rounds.iter().filter(|&&s| s == Stage::PlayIn).count();
        let lead = self.rounds.iter().filter(|&&s| s == Stage::Opening).count();
        let knockout = self.rounds.len() - play_in - lead;
        let lead_days = if swiss { lead } else { lead.div_ceil(2) };
        let play_in_days = play_in.div_ceil(2);
        let minimum = play_in_days + lead_days + knockout.div_ceil(2);
        if minimum > days.len() {
            return Err(crate::tr!(
                "압축 일정은 최소 {minimum}일이 필요합니다.",
                "The compact schedule needs at least {minimum} days."
            ));
        }
        fn starts(days: &[Day], count: usize, compact: bool) -> Vec<Start> {
            let mut result = Vec::new();
            for (index, &day) in days.iter().enumerate() {
                if result.len() == count {
                    break;
                }
                let twice = compact && count - result.len() > days.len() - index;
                result.push(Start {
                    day,
                    hour: if twice { 9 } else { 15 },
                });
                if twice {
                    result.push(Start { day, hour: 17 });
                }
            }
            result
        }
        let reserve = knockout.min(days.len() - lead_days - play_in_days);
        let (head, tail) = days.split_at(days.len() - reserve);
        let (qualifying, head) = head.split_at(play_in.min(head.len() - lead_days));
        let rounds: Vec<_> = starts(qualifying, play_in, true)
            .into_iter()
            .chain(starts(head, lead, !swiss))
            .chain(starts(tail, knockout, true))
            .collect();
        Ok(self
            .fixture_rounds
            .iter()
            .map(|&round| rounds[round])
            .collect())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
struct Cost {
    final_without_break: u32,
    transition_without_break: u32,
    spacing_error: i64,
    consecutive_penalty: usize,
}

/// Minimum achievable longest run. A non-adjacent predecessor resets the run,
/// so its best prefix can be reused for all candidate days that follow it.
fn shortest_run(days: &[i64], rounds: usize) -> usize {
    let mut previous = vec![vec![usize::MAX; rounds + 1]; days.len()];
    for row in &mut previous {
        row[1] = 1;
    }
    let mut next = previous.clone();
    for round in 1..rounds {
        let mut best = usize::MAX;
        let mut older = 0;
        for end in 0..days.len() {
            while older < end && days[older] + 1 < days[end] {
                best = best.min(previous[older][1..=round].iter().copied().min().unwrap());
                older += 1;
            }
            next[end].fill(usize::MAX);
            next[end][1] = best;
            if older < end {
                for (streak, &longest) in previous[end - 1][1..=round].iter().enumerate() {
                    next[end][streak + 2] = longest.max(streak + 2);
                }
            }
        }
        std::mem::swap(&mut previous, &mut next);
    }
    previous.last().unwrap().iter().copied().min().unwrap()
}

fn evenly_spaced(days: &[i64], stages: &[Stage]) -> Vec<usize> {
    let count = stages.len();
    let limit = shortest_run(days, count);
    let last = days.len() - 1;
    let mut parents = vec![vec![vec![(0, 0); limit + 1]; days.len()]; count];
    let mut previous = vec![vec![None; limit + 1]; days.len()];
    for row in &mut previous {
        row[1] = Some(Cost::default());
    }
    for round in 1..count {
        let best: Vec<_> = previous
            .iter()
            .map(|row| {
                row.iter()
                    .enumerate()
                    .rev()
                    .filter_map(|(run, &score)| score.map(|score| (score, run)))
                    .min_by_key(|&(score, _)| score)
            })
            .collect();
        let mut next = vec![vec![None; limit + 1]; days.len()];
        for end in round..=days.len() - (count - round) {
            let grade = |mut cost: Cost, gap: i64, run: usize| {
                cost.final_without_break += u32::from(round + 1 == count && gap == 1);
                cost.transition_without_break +=
                    u32::from(stages[round] != stages[round - 1] && gap == 1);
                cost.spacing_error += (gap - 2).pow(2);
                cost.consecutive_penalty += run - 1;
                cost
            };
            for start in (round - 1..end).rev() {
                let gap = days[end] - days[start];
                if gap == 1 {
                    for (run, score) in previous[start].iter().enumerate().take(limit).skip(1) {
                        let Some(score) = score else { continue };
                        next[end][run + 1] = Some(grade(*score, gap, run + 1));
                        parents[round][end][run + 1] = (start, run);
                    }
                } else if let Some((score, run)) = best[start] {
                    let score = grade(score, gap, 1);
                    if next[end][1].is_none_or(|old| score < old) {
                        next[end][1] = Some(score);
                        parents[round][end][1] = (start, run);
                    }
                }
            }
        }
        previous = next;
    }
    let mut end = last;
    let (_, mut run) = previous[end]
        .iter()
        .enumerate()
        .filter_map(|(run, score)| score.map(|score| (score, run)))
        .min()
        .unwrap();
    let mut picks = vec![end];
    for round in (1..count).rev() {
        (end, run) = parents[round][end][run];
        picks.push(end);
    }
    picks.reverse();
    picks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Preset;

    #[test]
    fn distributes_msi_and_preserves_its_last_day() {
        let days: Vec<_> = (3..=20)
            .map(|day| Day::read(&format!("2027-06-{day:02}")).unwrap())
            .collect();
        let layout = Layout::new(&Preset::Msi.format(), None);
        let dates = layout.automatic(&days).unwrap();
        assert_eq!(dates.last(), days.last());
        let unique: std::collections::BTreeSet<_> =
            dates.iter().map(|date| date.date_string()).collect();
        assert_eq!(
            unique.into_iter().collect::<Vec<_>>(),
            [6, 8, 10, 12, 14, 16, 18, 20].map(|day| format!("2027-06-{day:02}"))
        );
    }

    #[test]
    fn preserves_the_one_rest_day_without_a_fifteen_day_streak() {
        let days: Vec<_> = (1..=17).collect();
        let stages: Vec<_> = (0..16)
            .map(|i| {
                if i < 8 {
                    Stage::PlayIn
                } else {
                    Stage::Knockout
                }
            })
            .collect();
        let picks: Vec<_> = evenly_spaced(&days, &stages)
            .into_iter()
            .map(|index| days[index])
            .collect();
        assert_eq!(picks, (1..=17).filter(|&day| day != 9).collect::<Vec<_>>());
    }

    #[test]
    fn same_round_fixtures_can_move_independently_but_play_in_must_come_first() {
        let days: Vec<_> = (1..=20)
            .map(|day| Day::read(&format!("2027-06-{day:02}")).unwrap())
            .collect();
        let play_in = PlayIn {
            bracket: format::seeded_bracket(4, 3, false),
            main_seed: 5,
            second_seed: Some(6),
            more_seeds: vec![],
        };
        let layout = Layout::new(&Preset::Knockout6.format(), Some(&play_in));
        let mut dates = layout.automatic(&days).unwrap();
        let first_main = play_in.played().len();
        let original = dates.clone();
        assert!(layout
            .move_fixture(&days, &mut dates, first_main, original[0])
            .is_err());
        assert_eq!(dates, original);
        let move_to = days[days
            .iter()
            .position(|date| *date == dates[first_main])
            .unwrap()
            - 1];
        assert!(layout
            .move_fixture(&days, &mut dates, first_main, move_to)
            .is_ok());
        assert_eq!(dates[first_main + 1], original[first_main + 1]);
        assert!(layout.check(&days, &dates).is_ok());
        let blocked: Vec<_> = days.iter().copied().filter(|day| *day != move_to).collect();
        assert!(layout.check(&blocked, &dates).is_err());
    }

    #[test]
    fn automatic_rejects_an_eight_day_worlds_group_window_and_compact_remains_available() {
        let days: Vec<_> = (1..=8)
            .map(|day| Day::read(&format!("2027-10-{day:02}")).unwrap())
            .collect();
        let layout = Layout::new(&Preset::WorldsGroups.format(), None);
        assert!(layout.automatic(&days).is_err());
        let compact = layout.legacy(&days, false).unwrap();
        assert_eq!(compact.last().map(|start| start.day), days.last().copied());
        assert!(compact.iter().any(|start| start.hour == 9));
    }

    #[test]
    fn manual_moves_reject_a_final_before_its_feeder_and_keep_the_old_date() {
        let days: Vec<_> = (3..=20)
            .map(|day| Day::read(&format!("2027-06-{day:02}")).unwrap())
            .collect();
        let layout = Layout::new(&Preset::Msi.format(), None);
        let mut dates = layout.automatic(&days).unwrap();
        let final_match = dates.len() - 1;
        let before = dates.clone();
        assert!(layout
            .move_fixture(&days, &mut dates, final_match, days[0])
            .is_err());
        assert_eq!(dates, before);
        assert!(layout
            .move_fixture(&days, &mut dates, final_match, days[days.len() - 2])
            .is_ok());
        assert!(layout.check(&days, &dates).is_ok());
    }
}
