# Wards Public API v1

This API lets other native mods place wards, toggle automatic warding per player, and read ward charges and active ward positions.

Available from `tfm2_wards` **v0.2.5** (game 0.8.0). All functions are plain `extern "C"` exports of `tfm2_wards.dll`.

## Finding the functions

```rust
// once, after mods are loaded (e.g. first on_match_tick)
let h = GetModuleHandleW(w!("tfm2_wards.dll"));      // 0 => wards mod not loaded: skip everything
let place = GetProcAddress(h, s!("tfm2_wards_place_v1"));   // None => older wards version
```

Every function is optional — check each one for `None` and degrade gracefully.

## Rules that apply to every call

1. **Call from the match simulation thread, inside your own `StableMatchHook::on_match_tick`.**
   The wards engine is kept per simulation thread. A call from the render/UI thread returns `-1`.
2. **`tick`** = `StableSim::tick()` of the sim you are in. If it is not the wards engine's last tick or the one after it (another match, or the match has not started), the call returns `-1` and does nothing.
3. **`player`** = the index used by `StableSim::player_at(index)` (`0 .. player_count()`).
4. **Determinism.** Wards change vision, and vision changes AI decisions.
   - If the same match is simulated more than once (on-screen sim, server pre-simulation, replay), make the **same calls at the same tick in every copy**. For example, record manual-mode changes and placement requests with their input ticks, then replay them in each simulation of the match.
   - Automatic wards need nothing from you: they are already deterministic.
5. Return value `-1` always means "not available right now". Nothing was changed.

## Functions

### `tfm2_wards_set_manual_v1(tick: u64, player: u64, on: u32) -> isize`
Turn automatic wards off (`on != 0`) or back on (`on == 0`) for one player.
- The setting lasts until the end of the match. Calling it every tick is fine.
- Returns `0` ok · `-1` not available · `-2` player index out of range.

### `tfm2_wards_place_v1(tick: u64, player: u64, x: i64, y: i64) -> isize`
Plant a ward for `player` at map point `(x, y)`, in game map units (the same units as entity positions, not grid cells).
- Same rules as automatic wards:
  - uses one charge;
  - must be within the placement range of the player's position at the last tick;
  - if the player already has the maximum number of wards, their oldest ward is removed.
- Vision applies from this tick. The ward picture appears on the next tick.
- The ward cannot be destroyed. It disappears when its lifetime ends.
- Returns `1` planted · `-1` not available · `-2` bad player / no team · `-3` player dead · `-4` no charge · `-5` out of range · `-6` outside the map or a wall cell.

### `tfm2_wards_charges_v1(tick: u64, player: u64, out: *mut [i64; 8]) -> isize`
Ward state of one player, for HUD and range display. `out` =
`[charges, max_charges, next_charge_tick (-1 if full), placement_range (map units), ward_lifetime_ticks, max_wards_per_player, wards_standing_now, auto_off (0/1)]`.
- Returns `8` written · `-1` not available · `-2` player index out of range.
- Charges and range come from the user's `wards_config.jsonc`. Read them, do not hard-code them.

### `tfm2_wards_points_v1(tick: u64, out: *mut [i64; 4], cap: usize) -> isize`
All wards standing now: `[team (0 blue / 1 red), x, y, expire_tick (-1 = never)]`, up to `cap` entries.
- Returns the count, or `-1` if not available.
- Use the team field to filter which wards a HUD or minimap displays.

## Notes

- **Vision views.** On-screen ward fog follows the active game vision view (all, blue, or red).
- **Simulation thread changes.** The wards engine remains on the thread where the match started. Calls from a different thread return `-1`.
- **Deathmatch.** Wards are off in deathmatch matches (everything is already visible there). `points_v1` returns `0` and every other call returns `-1` for the whole match.
- **DLL probes.** When loaded by `rundll32`, the mod returns an empty descriptor and skips match hooks and log setup.
- **Versioning.** Arguments or meanings will never change under the same name. A change gets a new `_v2` export, and `_v1` stays.
