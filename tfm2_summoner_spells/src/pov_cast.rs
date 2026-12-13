//! 수동 시전은 효과와 쿨다운을 기존 엔진과 공유한다.
use super::*;
use crate::pov::{self, Cast, BAD_SLOT, BAD_TARGET, GAME_REJECTED, NOT_READY, OUT_OF_RANGE};

pub(super) unsafe fn apply(
    eng: &mut Eng,
    sim: &Sim,
    players: &[P],
    tick: usize,
    out: &mut String,
    command: Cast,
) -> isize {
    let i = command.player;
    let Some(&(spell, _)) = eng.slots[i].get(command.slot) else {
        return BAD_SLOT;
    };
    let caster = &players[i];
    if eng.tp[i].is_some()
        || !caster.alive
        || !sim.alive(caster.e)
        || !eng.ready_for_input(i, spell, tick)
    {
        return NOT_READY;
    }
    let (range, mask) = pov::targeting(spell);
    if mask & (1 << command.kind) == 0 {
        return BAD_TARGET;
    }
    let Some(from) = sim.pos(caster.e) else {
        return NOT_READY;
    };
    let in_range = |(x, y): (u64, u64)| {
        let dx = from.0.abs_diff(x) as u128;
        let dy = from.1.abs_diff(y) as u128;
        let r = range.max(0) as u128;
        dx <= r && dy <= r && dx * dx + dy * dy <= r * r
    };
    let player_target = || {
        let j = usize::try_from(command.a).ok()?;
        let target = players.get(j)?;
        if i == j || !target.alive || !sim.alive(target.e) {
            return None;
        }
        Some((j, target, sim.pos(target.e)?))
    };
    let cfg = crate::spcfg::c();
    const WHY: &str = "manual";
    match spell {
        Sp::Flash => {
            let (x, y) = (command.a, command.b);
            if !(0..960_000).contains(&x)
                || !(0..960_000).contains(&y)
                || !walkable(&eng.gmap, x, y)
            {
                return BAD_TARGET;
            }
            if !in_range((x as u64, y as u64)) {
                return OUT_OF_RANGE;
            }
            if !sim.sp_pos(caster.e, x as u64, y as u64) {
                return GAME_REJECTED;
            }
            eng.spend(i, spell, tick);
            eng.fcheck.push((i, tick, from.0 as i64, from.1 as i64));
            let _ = writeln!(out, "{{\"t\":\"spell\",\"tick\":{tick},\"i\":{i},\"s\":\"Flash\",\"why\":\"manual\",\"from\":[{},{}],\"to\":[{x},{y}]}}", from.0, from.1);
        }
        Sp::Heal => {
            let ally = if command.kind == pov::PLAYER {
                let Some((j, target, position)) = player_target() else {
                    return BAD_TARGET;
                };
                if target.team != caster.team {
                    return BAD_TARGET;
                }
                if !in_range(position) {
                    return OUT_OF_RANGE;
                }
                Some(j)
            } else {
                None
            };
            heal(
                eng,
                sim,
                players,
                i,
                ally,
                ally.unwrap_or(i),
                tick,
                out,
                WHY,
            );
        }
        Sp::Ignite | Sp::Exhaust => {
            let Some((j, target, position)) = player_target() else {
                return BAD_TARGET;
            };
            if target.team == caster.team || !sim.vis(caster.team, target.e) {
                return BAD_TARGET;
            }
            if !in_range(position) {
                return OUT_OF_RANGE;
            }
            if spell == Sp::Ignite {
                ignite(eng, sim, players, i, j, tick, out, WHY);
            } else {
                sim.sp_buff(target.e, &exhaust_buff(eng.tps));
                eng.spend(i, spell, tick);
                logs(out, sim, players, tick, i, spell, j, WHY);
            }
        }
        Sp::Barrier => {
            let amount = (caster.mx * cfg.barrier_pct / 100).max(0) as usize;
            if !sim.sp_shield(caster.e, amount, tk(cfg.barrier_s, eng.tps)) {
                return GAME_REJECTED;
            }
            eng.spend(i, spell, tick);
            logs(out, sim, players, tick, i, spell, i, WHY);
        }
        Sp::Ghost => ghost(eng, sim, players, i, i, tick, out, WHY),
        Sp::Cleanse => {
            eng.spend(i, spell, tick);
            cleanse_now(sim, players, i, tick, out, tick, eng.tps, WHY);
        }
        Sp::Teleport => {
            let (ally, x, y, entity) = match command.kind {
                pov::PLAYER => {
                    let Some((j, target, position)) = player_target() else {
                        return BAD_TARGET;
                    };
                    if target.team != caster.team {
                        return BAD_TARGET;
                    }
                    (j, position.0 as i64, position.1 as i64, 0)
                }
                pov::WARD => {
                    let Some(ward) = eng.wards.iter().find(|w| {
                        w.team == caster.team
                            && w.x == command.a
                            && w.y == command.b
                            && tick < w.until
                    }) else {
                        return BAD_TARGET;
                    };
                    (usize::MAX, ward.x, ward.y, 0)
                }
                _ => {
                    let Ok(id) = u64::try_from(command.a) else {
                        return BAD_TARGET;
                    };
                    let entity = id + 1;
                    let kind = if command.kind == pov::MINION { 1 } else { 5 };
                    if !sim.alive(entity)
                        || sim.pget(696, entity) != kind
                        || sim.pget(88, entity) != caster.team
                    {
                        return BAD_TARGET;
                    }
                    let Some((x, y)) = sim.pos(entity) else {
                        return BAD_TARGET;
                    };
                    (usize::MAX, x as i64, y as i64, entity)
                }
            };
            let ward = command.kind == pov::WARD;
            let extra = format!(",\"ward\":{ward},\"manual_target\":{}", command.kind);
            tp_begin(
                eng, sim, players, i, tick, ally, x, y, entity, WHY, out, extra,
            );
            if ward {
                mark_ward(eng, i);
            }
        }
    }
    1
}

pub(super) unsafe fn heal(
    eng: &mut Eng,
    sim: &Sim,
    players: &[P],
    caster: usize,
    ally: Option<usize>,
    log_target: usize,
    tick: usize,
    out: &mut String,
    why: &str,
) {
    let cfg = crate::spcfg::c();
    let targets = std::iter::once(caster).chain(ally);
    for target in targets.clone() {
        let p = &players[target];
        sim.sp_heal(
            players[caster].e,
            p.e,
            (p.mx * cfg.heal_pct / 100).max(0) as usize,
        );
        let mut buff = BuffV1::timed("summoner_heal_ms", tk(cfg.heal_ms_s, eng.tps));
        buff.move_speed_mult = cfg.heal_ms_pct as i32;
        sim.sp_buff(p.e, &buff);
    }
    eng.spend(caster, Sp::Heal, tick);
    logs(out, sim, players, tick, caster, Sp::Heal, log_target, why);
    if out.ends_with("}\n") {
        out.truncate(out.len() - 2);
        let _ = writeln!(
            out,
            ",\"to\":[{}]}}",
            targets.map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        );
    }
}
