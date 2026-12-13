use super::*;
use crate::pov::{
    tfm2_summoner_spells_cast_v1 as cast, tfm2_summoner_spells_damage_v1 as damage,
    tfm2_summoner_spells_set_manual_v1 as set_manual, tfm2_summoner_spells_state_v1 as state,
};
use mod_api_stable::{EntityHandleV1, PlayerHandleV1, SimCtxV1, SimVtableV1};
use std::{ffi::c_void, mem::size_of, ptr};

#[derive(Clone, Copy)]
struct Entity {
    kind: u32,
    team: usize,
    xy: (u64, u64),
    hp: usize,
    shield: usize,
}

#[repr(C)]
struct Fixture {
    unused_world: [usize; 2],
    tick: usize,
    entities: [Entity; 6],
}

unsafe fn world<'a>(state: *const c_void) -> &'a Fixture {
    &*state.cast()
}
unsafe fn world_mut<'a>(state: *mut c_void) -> &'a mut Fixture {
    &mut *state.cast()
}
unsafe fn entity(state: *const c_void, handle: EntityHandleV1) -> Entity {
    world(state).entities[handle.id().unwrap()]
}

unsafe extern "C" fn tick(state: *const c_void) -> usize {
    world(state).tick
}
unsafe extern "C" fn player_count(_: *const c_void) -> usize {
    3
}
unsafe extern "C" fn player_at(_: *const c_void, i: usize) -> PlayerHandleV1 {
    PlayerHandleV1::from_id(i)
}
unsafe extern "C" fn player_valid(_: *const c_void, h: PlayerHandleV1) -> bool {
    h.id().is_some_and(|i| i < 3)
}
unsafe extern "C" fn champion(_: *const c_void, h: PlayerHandleV1) -> EntityHandleV1 {
    EntityHandleV1::from_id(h.id().unwrap())
}
unsafe extern "C" fn lane(_: *const c_void, h: PlayerHandleV1) -> u32 {
    h.id().unwrap() as u32
}
unsafe extern "C" fn team(state: *const c_void, h: PlayerHandleV1) -> usize {
    world(state).entities[h.id().unwrap()].team
}
unsafe extern "C" fn valid(state: *const c_void, h: EntityHandleV1) -> bool {
    h.id().is_some_and(|i| i < world(state).entities.len())
}
unsafe extern "C" fn alive(state: *const c_void, h: EntityHandleV1) -> bool {
    entity(state, h).hp > 0
}
unsafe extern "C" fn kind(state: *const c_void, h: EntityHandleV1) -> u32 {
    entity(state, h).kind
}
unsafe extern "C" fn entity_team(state: *const c_void, h: EntityHandleV1) -> usize {
    entity(state, h).team
}
unsafe extern "C" fn pos(
    state: *const c_void,
    h: EntityHandleV1,
    x: *mut u64,
    y: *mut u64,
) -> bool {
    let at = entity(state, h).xy;
    x.write(at.0);
    y.write(at.1);
    true
}
unsafe extern "C" fn hp(
    state: *const c_void,
    h: EntityHandleV1,
    out: *mut usize,
    max: *mut usize,
) -> bool {
    out.write(entity(state, h).hp);
    max.write(1000);
    true
}
unsafe extern "C" fn shield(state: *const c_void, h: EntityHandleV1) -> usize {
    entity(state, h).shield
}
unsafe extern "C" fn visible(_: *const c_void, _: usize, _: usize) -> bool {
    true
}
unsafe extern "C" fn tower_count(_: *const c_void) -> usize {
    1
}
unsafe extern "C" fn tower_id(_: *const c_void, _: usize) -> usize {
    5
}
unsafe extern "C" fn move_to(state: *mut c_void, h: EntityHandleV1, x: u64, y: u64) -> bool {
    world_mut(state).entities[h.id().unwrap()].xy = (x, y);
    true
}
unsafe extern "C" fn deal(
    state: *mut c_void,
    _: usize,
    target: usize,
    amount: usize,
    _: u32,
    _: u32,
) -> bool {
    let victim = &mut world_mut(state).entities[target];
    let absorbed = amount.min(victim.shield);
    victim.shield -= absorbed;
    victim.hp = victim.hp.saturating_sub(amount - absorbed);
    true
}

fn with_sim(test: impl FnOnce(*mut Fixture, &mut StableSim<'_>)) {
    let make = |kind, team, x| Entity {
        kind,
        team,
        xy: (x, 100_000),
        hp: 1000,
        shield: 0,
    };
    let mut fixture = Fixture {
        unused_world: [0; 2],
        tick: 100,
        entities: [
            make(0, 0, 80_000),
            make(0, 0, 200_000),
            make(0, 1, 120_000),
            make(1, 0, 210_000),
            make(5, 0, 220_000),
            make(5, 1, 220_000),
        ],
    };
    let mut table: SimVtableV1 = unsafe { std::mem::zeroed() };
    table.size = size_of::<SimVtableV1>();
    table.tick = Some(tick);
    table.player_count = Some(player_count);
    table.player_at = Some(player_at);
    table.player_is_valid = Some(player_valid);
    table.player_champion = Some(champion);
    table.player_lane = Some(lane);
    table.player_team = Some(team);
    table.entity_is_valid = Some(valid);
    table.entity_is_alive = Some(alive);
    table.entity_kind = Some(kind);
    table.entity_team = Some(entity_team);
    table.entity_pos = Some(pos);
    table.entity_hp = Some(hp);
    table.entity_shield = Some(shield);
    table.entity_set_pos = Some(move_to);
    table.is_visible = Some(visible);
    table.tower_count = Some(tower_count);
    table.tower_id_at = Some(tower_id);
    table.deal_damage_typed = Some(deal);
    let fixture = ptr::from_mut(&mut fixture);
    let mut context = SimCtxV1 {
        size: size_of::<SimCtxV1>(),
        sim: &table,
        frame: ptr::null(),
        state: fixture.cast(),
    };
    let mut sim = unsafe { StableSim::from_raw(&mut context).unwrap() };
    Match.on_match_start(&mut sim);
    RUN.with(|r| {
        let mut state = r.borrow_mut();
        let run = state.as_mut().unwrap();
        run.eng.assign(
            0,
            &["teleport".to_string(), "ignite".to_string()],
            "test",
            &mut String::new(),
        );
        run.eng.wards.push(engine::WardPt {
            team: 0,
            x: 230_000,
            y: 100_000,
            until: 800,
        });
    });
    test(fixture, &mut sim);
}

fn read_state(tick: u64) -> [i64; 12] {
    let mut out = [0; 12];
    assert_eq!(unsafe { state(tick, 0, &mut out) }, 12);
    out
}

#[test]
fn manual_teleport_lands_on_all_four_allied_target_types() {
    for (kind, a, b) in [(1, 1, 0), (3, 230_000, 100_000), (4, 3, 0), (5, 4, 0)] {
        with_sim(|fixture, sim| {
            assert_eq!(&read_state(100)[..4], &[7, 0, -1, 58]);
            assert_eq!(set_manual(100, 0, 1), 0);
            assert_eq!(cast(100, 0, 0, kind, a, b), 1);
            assert_eq!(cast(100, 0, 0, kind, a, b), -7);
            Match.on_match_tick(sim, 0);
            assert_eq!(read_state(100)[9], -1);

            unsafe { (*fixture).tick = 101 };
            Match.on_match_tick(sim, 0);
            let observed = read_state(101);
            assert_eq!(observed[8], 1);
            assert_eq!(&observed[10..12], &[100, 1]);
            assert!(observed[9] > 101);

            // 적 포탑 바로 곁도 수동 입력이면 착지한다. 자동 시전의 위험 검사와 별개다.
            unsafe { (*fixture).tick = observed[9] as usize };
            Match.on_match_tick(sim, 0);
            assert!(unsafe { (*fixture).entities[0].xy.0 } > 180_000);
            assert_eq!(read_state(observed[9] as u64)[9], -1);
        });
    }
}

#[test]
fn enemy_tower_and_out_of_range_ignite_do_not_spend_cooldown() {
    with_sim(|fixture, sim| {
        assert_eq!(cast(100, 0, 0, 5, 5, 0), 1);
        unsafe { (*fixture).tick = 101 };
        Match.on_match_tick(sim, 0);
        assert_eq!(&read_state(101)[9..12], &[-1, 100, -5]);
        assert_eq!(read_state(101)[1], 0);

        unsafe { (*fixture).entities[2].xy.0 = 600_000 };
        assert_eq!(cast(101, 0, 1, 1, 2, 0), 1);
        unsafe { (*fixture).tick = 102 };
        Match.on_match_tick(sim, 0);
        assert_eq!(&read_state(102)[10..12], &[101, -6]);
        assert_eq!(read_state(102)[5], 0);
    });
}

#[test]
fn ignite_reports_each_pulse_with_the_resolved_spell_and_actual_loss() {
    with_sim(|fixture, sim| {
        unsafe { (*fixture).entities[2].shield = 10 };
        assert_eq!(cast(100, 0, 1, 1, 2, 0), 1);
        for tick in 101..=162 {
            unsafe { (*fixture).tick = tick };
            Match.on_match_tick(sim, 0);
        }
        let mut rows = [[0; 7]; 3];
        assert_eq!(unsafe { damage(162, 0, rows.as_mut_ptr(), rows.len()) }, 2);
        assert_eq!(rows[0], [1, 102, 4, 0, 2, 14, 10]);
        assert_eq!(rows[1], [2, 162, 4, 0, 2, 24, 0]);
        assert_eq!(unsafe { damage(162, 1, rows.as_mut_ptr(), rows.len()) }, 1);
        assert_eq!(rows[0][0], 2);
    });
}

#[test]
fn manual_mode_suppresses_auto_casts_and_can_be_released() {
    with_sim(|fixture, sim| {
        assert_eq!(set_manual(100, 0, 1), 0);
        Match.on_match_tick(sim, 0);
        unsafe {
            (*fixture).entities[2].hp = 400;
            (*fixture).tick = 101;
        }
        Match.on_match_tick(sim, 0);
        assert_eq!(read_state(101)[8], 1);
        assert_eq!(read_state(101)[5], 0);

        assert_eq!(set_manual(101, 0, 0), 0);
        unsafe { (*fixture).tick = 102 };
        Match.on_match_tick(sim, 0);
        assert_eq!(read_state(102)[8], 0);
        assert!(read_state(102)[5] > 102);
    });
}

#[test]
fn manual_teleport_cancels_when_destination_ward_expires() {
    with_sim(|fixture, sim| {
        assert_eq!(cast(100, 0, 0, 3, 230_000, 100_000), 1);
        unsafe { (*fixture).tick = 101 };
        Match.on_match_tick(sim, 0);
        assert_eq!(read_state(101)[11], 1);
        let end = read_state(101)[9] as usize;

        RUN.with(|r| r.borrow_mut().as_mut().unwrap().eng.wards[0].until = end);
        unsafe { (*fixture).tick = end };
        Match.on_match_tick(sim, 0);
        assert_eq!(unsafe { (*fixture).entities[0].xy }, (80_000, 100_000));
        assert_eq!(read_state(end as u64)[9], -1);
    });
}

#[test]
fn targeted_cast_uses_positions_after_earlier_same_tick_flash() {
    with_sim(|fixture, sim| {
        RUN.with(|r| {
            let mut state = r.borrow_mut();
            let run = state.as_mut().unwrap();
            let mut out = String::new();
            run.eng.assign(
                0,
                &["flash".to_string(), "ghost".to_string()],
                "test",
                &mut out,
            );
            run.eng.assign(
                2,
                &["ignite".to_string(), "ghost".to_string()],
                "test",
                &mut out,
            );
        });
        assert_eq!(cast(100, 2, 0, 1, 0, 0), 1);
        assert_eq!(cast(100, 0, 0, 2, 30_000, 100_000), 1);
        unsafe { (*fixture).tick = 101 };
        Match.on_match_tick(sim, 0);
        assert_eq!(unsafe { (*fixture).entities[0].xy }, (30_000, 100_000));
        let mut other = [0; 12];
        assert_eq!(unsafe { state(101, 2, &mut other) }, 12);
        assert_eq!(&other[10..12], &[100, -6]);
    });
}
