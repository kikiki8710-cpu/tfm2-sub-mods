# Summoner Spells Public API

Available in Summoner Spells v0.3.7 for TFM2 0.8.0 on Windows. This API lets other mods read spell state and targeting rules, toggle automatic casting per player, submit cast requests, and read damage events by spell. Resolve the optional C ABI exports from the loaded tfm2_summoner_spells.dll using `GetModuleHandleW` and `GetProcAddress`. Integrations built against v0.3.6 need to update their export lookups. The existing state, casting, manual-mode, and observed-damage signatures carry over.

```rust
extern "C" {
    fn tfm2_summoner_spells_set_manual(tick: u64, player: u64, on: u32) -> isize;
    fn tfm2_summoner_spells_cast(
        tick: u64, player: u64, slot: u32, target_kind: u32, a: i64, b: i64,
    ) -> isize;
    fn tfm2_summoner_spells_state(tick: u64, player: u64, out: *mut [i64; 12]) -> isize;
    fn tfm2_summoner_spells_damage_observed(
        tick: u64, after_id: u64, out: *mut [u64; 7], cap: usize,
    ) -> isize;
    fn tfm2_summoner_spells_damage_requested(
        tick: u64, after_id: u64, out: *mut [u64; 6], cap: usize,
    ) -> isize;
}
```

## Match hook and tick order

Call from your StableMatchHook::on_match_tick on the match simulation thread. Pass StableSim::tick() and the StableSim::player_at(index) slot as player. Entity IDs below are the raw IDs returned by StableEntity::id(). All calls return -1 if the match state is temporarily unavailable, including from the UI/render thread. Resolve missing exports as unavailable.

Input submitted on tick N runs on tick N+1, regardless of which mod's hook runs first. Manual-mode changes apply before casts. One cast per player per input tick is accepted. Same-tick casts by different players run in player-slot order, before auto-casts. Enable manual mode for a player to suppress their automatic casts. Previously started effects and channels continue to run. Pass on=0 to restore automatic casting. The mode resets when a new match starts.

Reads reflect the last completed Summoner Spells hook. To read a cast result submitted on tick N reliably with arbitrary hook ordering, poll on tick N+2. The latest result per player persists until another request resolves. Request ticks, pending inputs and damage IDs are scoped to one simulation. Reset your damage cursor at match start. To reproduce input in another simulation of the match or a replay, record manual-mode changes and cast requests and resubmit them on their original input ticks.

## HUD state and target selection

state writes 12 i64 values in order:

| Index | Value |
|---:|---|
| 0–3 | Slot 0: spell ID, cooldown-ready tick, range, accepted target flags |
| 4–7 | Slot 1: same four fields |
| 8 | Manual mode, 0 or 1 |
| 9 | Active Teleport channel end tick, or -1 |
| 10 | Last resolved cast's input tick, or -1 |
| 11 | Last resolved cast result, or 0 if none |

An empty slot is [-1, -1, -1, 0]. The cooldown-ready tick includes the shared summoner spell cooldown. Cast execution also checks whether the player is alive, crowd control, any active channel, and target validity. Cooldowns and channels are in simulation ticks (60 ticks/second with this build). Range uses the same map units as entity positions. -1 means no distance limit within the match. Flags use one bit per target kind, i.e. 1 << kind.

| Spell ID | Spell | Valid input |
|---:|---|---|
| 0 | Flash | Map point within range and on walkable terrain in the active map |
| 1 | Ghost | Self |
| 2 | Heal | Self, or another living allied champion within range; the caster is healed in both cases |
| 3 | Barrier | Self |
| 4 | Ignite | Visible, living enemy champion within range |
| 5 | Exhaust | Visible, living enemy champion within range |
| 6 | Cleanse | Self |
| 7 | Teleport | Living allied champion, minion or tower, or an active allied ward, at any distance |

| target_kind | Meaning | a | b |
|---:|---|---|---|
| 0 | Self | 0 | 0 |
| 1 | Champion | StableSim::player_at(index) slot | 0 |
| 2 | Map point | x | y |
| 3 | Ward | Ward x | Ward y |
| 4 | Minion | StableEntity::id() | 0 |
| 5 | Tower | StableEntity::id() | 0 |

For ward coordinates, use the exact values from tfm2_wards_points_v1. Manual Teleport uses the normal channel and team/target validity checks. Existing channel interruption rules still apply. The automatic decision rules for when to teleport and whether the destination fight looks safe are bypassed for manual Teleport. No matchup, strategy, nearby-enemy, or enemy-tower heuristic vetoes a selected allied destination.

## Returns

- set_manual: 0 means queued.
- state: 12 means the state buffer was written.
- cast: 1 means queued. Read the cast result in state.
- Cast result 1 means the effect was cast. For Teleport it means the channel started. The channel can subsequently be interrupted.

| Code | Meaning |
|---:|---|
| -1 | Current simulation state unavailable, or an invalid output buffer |
| -2 | Invalid player slot |
| -3 | Invalid or empty spell slot |
| -4 | Caster is dead, blocked, on cooldown, or already channeling Teleport |
| -5 | Invalid target kind, target, or map position |
| -6 | Out of range |
| -7 | A cast for this player and input tick is already queued |
| -8 | The scheduled execution tick was skipped |
| -9 | The game rejected the effect |

## Damage attribution and death recap

Both functions write up to `cap` rows in ascending event ID order and return the number written. Each stream retains its newest 2048 events per simulation. Maintain a separate `after_id` for each stream. Start at 0 for each simulation and advance to the last ID returned.

Use `damage_requested` to identify Ignite in a death recap. It reports each Ignite pulse the game accepts, including pulses queued for application later in the tick. Match by tick and entity IDs against the game's damage log when you need the applied damage. `requested_damage` is the amount submitted to the game before shields and other effects.

```text
[event_id, tick, spell_id, source_entity_id, target_entity_id, requested_damage]
```

`damage_observed` reports the HP and shield loss observed after a pulse. If the game applies the damage later in the tick, the observed HP and shield loss becomes readable after the next Summoner Spells hook. The row still carries the original pulse tick. Other damage or healing in that interval can affect the observed loss, which is capped at the requested amount. Pulses with no observed loss produce no row.

```text
[event_id, tick, spell_id, source_entity_id, target_entity_id, hp_lost, shield_lost]
```
