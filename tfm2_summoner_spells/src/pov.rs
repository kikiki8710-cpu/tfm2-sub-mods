//! Control POV 연동. 입력·결과는 경기 시뮬레이션별로 보관한다.
use crate::{engine::Sp, matchhook::with_pov_run, sim::Sim, spcfg};
use std::collections::VecDeque;

pub(crate) const UNAVAILABLE: isize = -1;
pub(crate) const BAD_PLAYER: isize = -2;
pub(crate) const BAD_SLOT: isize = -3;
pub(crate) const NOT_READY: isize = -4;
pub(crate) const BAD_TARGET: isize = -5;
pub(crate) const OUT_OF_RANGE: isize = -6;
const DUPLICATE: isize = -7;
const MISSED: isize = -8;
pub(crate) const GAME_REJECTED: isize = -9;

pub(crate) const SELF: u32 = 0;
pub(crate) const PLAYER: u32 = 1;
pub(crate) const POINT: u32 = 2;
pub(crate) const WARD: u32 = 3;
pub(crate) const MINION: u32 = 4;
pub(crate) const TOWER: u32 = 5;
const MAX_PLAYERS: usize = 16;
const DAMAGE_HISTORY: usize = 2048;

#[derive(Clone, Copy)]
pub(crate) struct Cast {
    pub player: usize,
    pub slot: usize,
    pub kind: u32,
    pub a: i64,
    pub b: i64,
}

struct PendingDamage {
    tick: usize,
    source: u64,
    target: u64,
    amount: u64,
    hp_before: u64,
    shield_before: u64,
}

#[derive(Default)]
pub(crate) struct MatchState {
    controls: Vec<(usize, usize, bool)>,
    casts: Vec<(usize, Cast)>,
    results: [Option<(usize, isize)>; MAX_PLAYERS],
    damage: VecDeque<[u64; 7]>,
    last_damage_id: u64,
    queued_damage: VecDeque<[u64; 6]>,
    last_queued_id: u64,
    pending_damage: Vec<PendingDamage>,
}

impl MatchState {
    fn set_manual(&mut self, tick: usize, player: usize, manual: bool) {
        if let Some(entry) = self
            .controls
            .iter_mut()
            .find(|x| x.0 == tick && x.1 == player)
        {
            entry.2 = manual;
        } else {
            self.controls.push((tick, player, manual));
        }
    }

    fn queue(&mut self, tick: usize, cast: Cast) -> isize {
        if self
            .casts
            .iter()
            .any(|(due, queued)| *due == tick && queued.player == cast.player)
        {
            return DUPLICATE;
        }
        self.casts.push((tick, cast));
        1
    }

    pub fn apply_controls(&mut self, tick: usize, manual: &mut u16) {
        self.controls.retain(|&(due, player, enabled)| {
            if due > tick {
                return true;
            }
            let bit = 1 << player;
            if enabled {
                *manual |= bit;
            } else {
                *manual &= !bit;
            }
            false
        });
    }

    pub fn take_casts(&mut self, tick: usize) -> Vec<Cast> {
        let mut due = Vec::new();
        self.casts.retain(|&(at, cast)| {
            if at == tick {
                due.push(cast);
            } else if at < tick {
                self.results[cast.player] = Some((at - 1, MISSED));
            }
            at > tick
        });
        due.sort_unstable_by_key(|cast| cast.player);
        due
    }

    pub fn finish(&mut self, tick: usize, player: usize, result: isize) {
        self.results[player] = Some((tick - 1, result));
    }

    fn record_damage(
        &mut self,
        tick: usize,
        spell: Sp,
        src: u64,
        target: u64,
        hp: u64,
        shield: u64,
    ) {
        if hp == 0 && shield == 0 {
            return;
        }
        self.last_damage_id += 1;
        if self.damage.len() == DAMAGE_HISTORY {
            self.damage.pop_front();
        }
        self.damage.push_back([
            self.last_damage_id,
            tick as u64,
            spell_id(spell) as u64,
            src - 1,
            target - 1,
            hp,
            shield,
        ]);
    }

    /// Reconcile deferred effects on the following simulation tick. Other damage
    /// or healing can share the interval, so this stream is an observation.
    pub unsafe fn settle_damage(&mut self, sim: &Sim, now: usize) {
        let pending = std::mem::take(&mut self.pending_damage);
        let mut available = std::collections::HashMap::new();
        for pulse in pending {
            if pulse.tick.saturating_add(1) != now {
                continue;
            }
            let (hp, shield) = available.entry(pulse.target).or_insert_with(|| {
                let hp_now = sim.hp(pulse.target).map_or(0, |(hp, _)| hp as u64);
                let shield_now = sim.pget(136, pulse.target);
                (
                    pulse.hp_before.saturating_sub(hp_now),
                    pulse.shield_before.saturating_sub(shield_now),
                )
            });
            let shield_loss = (*shield).min(pulse.amount);
            let hp_loss = (*hp).min(pulse.amount - shield_loss);
            *shield -= shield_loss;
            *hp -= hp_loss;
            self.record_damage(
                pulse.tick,
                Sp::Ignite,
                pulse.source,
                pulse.target,
                hp_loss,
                shield_loss,
            );
        }
    }

    pub unsafe fn ignite_pulse(
        &mut self,
        sim: &Sim,
        tick: usize,
        source: u64,
        target: u64,
        amount: usize,
    ) {
        let hp_before = sim.hp(target).map_or(0, |(hp, _)| hp as u64);
        let shield_before = sim.pget(136, target);
        if !sim.sp_dmg_fixed(source, target, amount) {
            return;
        }
        self.last_queued_id += 1;
        if self.queued_damage.len() == DAMAGE_HISTORY {
            self.queued_damage.pop_front();
        }
        self.queued_damage.push_back([
            self.last_queued_id,
            tick as u64,
            spell_id(Sp::Ignite) as u64,
            source - 1,
            target - 1,
            amount as u64,
        ]);

        let hp_after = sim.hp(target).map_or(0, |(hp, _)| hp as u64);
        let shield_after = sim.pget(136, target);
        let hp_loss = hp_before.saturating_sub(hp_after);
        let shield_loss = shield_before.saturating_sub(shield_after);
        if hp_loss != 0 || shield_loss != 0 {
            self.record_damage(tick, Sp::Ignite, source, target, hp_loss, shield_loss);
        } else {
            self.pending_damage.push(PendingDamage {
                tick,
                source,
                target,
                amount: amount as u64,
                hp_before,
                shield_before,
            });
        }
    }
}

/// ID와 아이콘 순서는 spells::ALL과 같다. 엔진 내부 enum 순서는 별개다.
fn spell_id(spell: Sp) -> i64 {
    match spell {
        Sp::Flash => 0,
        Sp::Ghost => 1,
        Sp::Heal => 2,
        Sp::Barrier => 3,
        Sp::Ignite => 4,
        Sp::Exhaust => 5,
        Sp::Cleanse => 6,
        Sp::Teleport => 7,
    }
}

/// UI와 시전 검증에 같은 사거리 값을 쓴다. -1은 지도 내 거리 제한 없음.
pub(crate) fn targeting(spell: Sp) -> (i64, i64) {
    let cfg = spcfg::c();
    match spell {
        Sp::Flash => (spcfg::un(cfg.flash_dist), 1 << POINT),
        Sp::Heal => (spcfg::un(cfg.heal_ally_range), (1 << SELF) | (1 << PLAYER)),
        Sp::Ignite => (spcfg::un(cfg.lowhp_ignite_range), 1 << PLAYER),
        Sp::Exhaust => (spcfg::un(cfg.exhaust_caster_range), 1 << PLAYER),
        Sp::Teleport => (
            -1,
            (1 << PLAYER) | (1 << WARD) | (1 << MINION) | (1 << TOWER),
        ),
        Sp::Ghost | Sp::Barrier | Sp::Cleanse => (0, 1 << SELF),
    }
}

#[no_mangle]
pub extern "C" fn tfm2_summoner_spells_set_manual(tick: u64, player: u64, on: u32) -> isize {
    with_pov_run(tick, |run, tick| {
        let player = player as usize;
        if player >= run.ps.len() {
            return BAD_PLAYER;
        }
        run.pov.set_manual(tick + 1, player, on != 0);
        0
    })
}

#[no_mangle]
pub extern "C" fn tfm2_summoner_spells_cast(
    tick: u64,
    player: u64,
    slot: u32,
    kind: u32,
    a: i64,
    b: i64,
) -> isize {
    with_pov_run(tick, |run, tick| {
        let player = player as usize;
        if player >= run.ps.len() {
            return BAD_PLAYER;
        }
        if slot >= 2 {
            return BAD_SLOT;
        }
        if kind > TOWER {
            return BAD_TARGET;
        }
        run.pov.queue(
            tick + 1,
            Cast {
                player,
                slot: slot as usize,
                kind,
                a,
                b,
            },
        )
    })
}

#[no_mangle]
pub unsafe extern "C" fn tfm2_summoner_spells_state(
    tick: u64,
    player: u64,
    out: *mut [i64; 12],
) -> isize {
    with_pov_run(tick, |run, _| {
        let player = player as usize;
        if player >= run.ps.len() {
            return BAD_PLAYER;
        }
        if out.is_null() {
            return UNAVAILABLE;
        }

        let (slots, manual, shared_ready, channel_end) = run.eng.pov_state(player);
        let (request_tick, result) =
            run.pov.results[player].map_or((-1, 0), |(t, r)| (t as i64, r as i64));
        let mut values = [
            -1,
            -1,
            -1,
            0,
            -1,
            -1,
            -1,
            0,
            manual as i64,
            channel_end,
            request_tick,
            result,
        ];
        for (i, &(spell, ready)) in slots.iter().take(2).enumerate() {
            let (range, targets) = targeting(spell);
            let offset = i * 4;
            values[offset..offset + 4].copy_from_slice(&[
                spell_id(spell),
                ready.max(shared_ready) as i64,
                range,
                targets,
            ]);
        }
        unsafe {
            out.write(values);
        }
        12
    })
}

#[no_mangle]
pub unsafe extern "C" fn tfm2_summoner_spells_damage_observed(
    tick: u64,
    after_id: u64,
    out: *mut [u64; 7],
    cap: usize,
) -> isize {
    with_pov_run(tick, |run, _| {
        if out.is_null() && cap != 0 {
            return UNAVAILABLE;
        }
        let mut count = 0;
        for row in run
            .pov
            .damage
            .iter()
            .filter(|row| row[0] > after_id)
            .take(cap)
        {
            unsafe {
                out.add(count).write(*row);
            }
            count += 1;
        }
        count as isize
    })
}

/// Successful requests submitted to the game. The amount is the input to the
/// damage pipeline, before shields, mitigation or overkill.
#[no_mangle]
pub unsafe extern "C" fn tfm2_summoner_spells_damage_requested(
    tick: u64,
    after_id: u64,
    out: *mut [u64; 6],
    cap: usize,
) -> isize {
    with_pov_run(tick, |run, _| {
        if out.is_null() && cap != 0 {
            return UNAVAILABLE;
        }
        let mut count = 0;
        for row in run
            .pov
            .queued_damage
            .iter()
            .filter(|row| row[0] > after_id)
            .take(cap)
        {
            unsafe {
                out.add(count).write(*row);
            }
            count += 1;
        }
        count as isize
    })
}
