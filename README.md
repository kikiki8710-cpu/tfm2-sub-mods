# SUB's Teamfight Manager 2 mods

Source code and releases of my Teamfight Manager 2 mods and tools, one folder per item.
The same builds are on the Steam Workshop; subscribing there is the easiest way to install them.

Current game version: **0.8.1**. Every release is built for one game version, so pick the one that matches your game:

| Game version | Release |
|---|---|
| **0.8.1** (current) | [`game-0.8.1`](../../releases/tag/game-0.8.1) |
| 0.8.0 | [`game-0.8.0`](../../releases/tag/game-0.8.0) |
| 0.8.0 (old Steam beta branch) | [`game-0.8.0b`](../../releases/tag/game-0.8.0b) |
| 0.7.4 | [`game-0.7.4`](../../releases/tag/game-0.7.4) |
| 0.7.3 | [`game-0.7.3`](../../releases/tag/game-0.7.3) |

The Workshop items only carry the build for the current game version.

## Items

| Folder | Name | Workshop | What it does |
|---|---|---|---|
| [`tfm2_level_cap`](tfm2_level_cap) | Champion Level Cap 18 | [3846485458](https://steamcommunity.com/sharedfiles/filedetails/?id=3846485458) | Champions keep leveling past 12 in matches (cap configurable). |
| [`tfm2_elemental_serpen`](tfm2_elemental_serpen) | Elemental & Elder Serpen | [3846485884](https://steamcommunity.com/sharedfiles/filedetails/?id=3846485884) | LoL-style elemental Serpens with stacking team buffs and the Elder Serpen. |
| [`tfm2_inhibitor`](tfm2_inhibitor) | Inhibitors & Super Minions | [3846486519](https://steamcommunity.com/sharedfiles/filedetails/?id=3846486519) | Inhibitors behind each lane's second tower; super minions while one is down. |
| [`tfm2_champ_pos_lock`](tfm2_champ_pos_lock) | Champion Position Lock | [3846486017](https://steamcommunity.com/sharedfiles/filedetails/?id=3846486017) | Choose which champions may play each position, for every team. |
| [`tfm2_detail_tactics`](tfm2_detail_tactics) | Detail Tactics | [3846486412](https://steamcommunity.com/sharedfiles/filedetails/?id=3846486412) | 64 AI decision thresholds per position or team-wide. |
| [`tfm2_transfer_fix`](tfm2_transfer_fix) | Transfer & Salary Fix | - (zip only since 0.8.0) | Removes the AI's 2.59x asking price floor and caps runaway salaries. |
| [`tfm2_negotiation_answer`](tfm2_negotiation_answer) | Negotiation Answer Key | [3854342946](https://steamcommunity.com/sharedfiles/filedetails/?id=3854342946) | Shows the exact salary a player accepts and the transfer fee an AI club accepts (plus its floor), with a table for every contract length, bonus and clause. |
| [`tfm2_champion_exclude`](tfm2_champion_exclude) | Champion Additions Control | [3846485634](https://steamcommunity.com/sharedfiles/filedetails/?id=3846485634) | Keep chosen (or all) unreleased champions out of season patches. |
| [`tfm2_comptest_unlock`](tfm2_comptest_unlock) | Composition Test Unlocked | [3846485755](https://steamcommunity.com/sharedfiles/filedetails/?id=3846485755) | No daily limit or stamina cost, up to 10 tests at once. |
| [`banpick_view_plus`](banpick_view_plus) | Ban/Pick View Plus | [3846486638](https://steamcommunity.com/sharedfiles/filedetails/?id=3846486638) | Bigger ban/pick screen with tiers, stat radar and splash-card slots. |
| [`daram2_view_plus`](daram2_view_plus) | View Plus (Integrated) | [3846486746](https://steamcommunity.com/sharedfiles/filedetails/?id=3846486746) | Roster / Staff / Recruitment / Training / Facilities / Custom Tiers in one mod. |
| [`tfm2_mod_manager`](tfm2_mod_manager) | Mod Manager (Folders) | [3853602895](https://steamcommunity.com/sharedfiles/filedetails/?id=3853602895) | The Mods button opens a mod list with folders: turn a whole folder on or off, reorder, rename mods for display. |
| [`tfm2_mod_order`](tfm2_mod_order) | Mod List Reorder | [3846486307](https://steamcommunity.com/sharedfiles/filedetails/?id=3846486307) | Reorder the Mod Manager list with Ctrl + Up / Down. |
| [`tfm2_summoner_spells`](tfm2_summoner_spells) | Summoner Spells | [3849511197](https://steamcommunity.com/sharedfiles/filedetails/?id=3849511197) | Flash, Ghost, Heal, Barrier, Ignite, Exhaust, Cleanse and Teleport in matches, picked per position and champion. |
| [`tfm2_wards`](tfm2_wards) | Wards | [3853824524](https://steamcommunity.com/sharedfiles/filedetails/?id=3853824524) | Both teams place vision wards on their own (bush checks, gank / objective / split-push vision); Teleport can land on them with Summoner Spells. Also works on the Summoner's Rift map mod (Rift fog, bushes and walls block ward vision). |
| [`tfm2_custom_playoffs`](tfm2_custom_playoffs) | Playoff & International Format Editor | [3849517702](https://steamcommunity.com/sharedfiles/filedetails/?id=3849517702) | Double elimination, Swiss, groups and play-ins for league playoffs and international events. |
| [`tfm2_save_slim`](tfm2_save_slim) | Save Bloat Fix | - (zip only) | Stops saves and RAM use from growing every time you load a career with a mod that changes item settings (such as Riot Games Item Expansion Pack). |
| [`tfm2_save_slim/cleaner`](tfm2_save_slim/cleaner) | TFM2 Save Cleaner | - (zip only) | Standalone program: shrinks saves that already became huge that way. Keeps a backup of the original. |
| [`tfm2_vr`](tfm2_vr) | TFM2 VR | [3846488476](https://steamcommunity.com/sharedfiles/filedetails/?id=3846488476) | Play in a PC VR headset (bridge mod + OpenXR viewer). |
| [`tfm2_battle_lab`](tfm2_battle_lab) | TFM2 Battle Lab | [3846572460](https://steamcommunity.com/sharedfiles/filedetails/?id=3846572460) | Standalone program: replay, simulate and test matches outside the game. |

Shared code: [`common`](common) (log folder helper) and [`ui_kit`](ui_kit) (UI helpers), pulled in with `#[path = ...]`.

## Also in the `game-0.8.1` release (source not in this repository)

- Cannon Minions (also on the Workshop: [3851174295](https://steamcommunity.com/sharedfiles/filedetails/?id=3851174295)).
- Transfer & Salary Rework (new; includes and replaces Transfer & Salary Fix - do not enable both). On the Workshop it took over the former Transfer & Salary Fix item: [3846486155](https://steamcommunity.com/sharedfiles/filedetails/?id=3846486155).
- In-Game Battle Lab: test champions and skills inside the game, with its own graphics (also on the Workshop: [3860431460](https://steamcommunity.com/sharedfiles/filedetails/?id=3860431460)). The standalone version is `tfm2_battle_lab`.

## Install

- **Workshop**: subscribe, enable the mod in the Mod Manager (**Mods** on the title screen), confirm the Code Mod Warning and restart the game.
- **Manual**: download the zip from [Releases](../../releases) and extract it into `<game folder>\mods\` so that you get `mods\<mod_id>\<mod_id>.dll` and `mod.mod_info`. Use only one of the two (Workshop or manual) for the same mod.

Mods only load on the game version they were built for; other versions disable them automatically.

## Build

The game mods use the game's official stable mod API.

1. Install Rust from <https://rustup.rs>.
2. Copy `<game folder>\mod-sdk-stable\mod-api-stable` into the root of this repository (it is not included here; it ships with the game).
3. In a mod folder: `cargo build --release`. The dll is in `target\release\`.
4. Copy the dll as `<mod_id>.dll` together with `mod.mod_info` (and `mod.override_info` / data files if the folder has them) into `<game folder>\mods\<mod_id>\`.

Keep `opt-level = 1` from each `Cargo.toml`: higher levels make some hooks use too much stack.

`tfm2_vr` and `tfm2_battle_lab` have their own notes in their folders.

## Notes

- Many mods patch or hook the game's own code at fixed addresses, so they are updated for each game version. Addresses in the source are for the version in the release they belong to.
- Code comments are mostly in Korean.
- Made with the help of AI (LLM) tools.
- Unofficial; not affiliated with the developer of Teamfight Manager 2.

## Credits

- `banpick_view_plus` and `daram2_view_plus` are based on the original View Plus mods by **daram2 (다람이)**, ported to the stable mod API and maintained by SUB.

## License

[MIT](LICENSE).
