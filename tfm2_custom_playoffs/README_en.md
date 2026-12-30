# Playoff & International Format Editor

Edit domestic league playoffs and international events in Teamfight Manager 2 (game 0.8.1). The UI follows the game language (Korean, or English for any other language).

## How to use

1. Put the `tfm2_custom_playoffs` folder in the game's `mods` folder (or subscribe on the Workshop), enable it in the Mod Manager and restart the game.
2. In a career, open **ESC > Options > Competition** and press **Edit** next to **League Rules** or **Intl. Tourney Rules**.
3. Pick the competition, a format or preset and the number of teams. A competition without rules opens with the format the game will actually use (the domestic playoff bracket, or the groups and knockout of an international event).
   - Domestic: set **Groups**, **Swiss Round 1** pairs and the **Playoff Bracket** from regular-season ranks and the winner / loser of earlier matches. Picking a slot that is already used swaps the two.
   - International: start on **Entrants**. **Entrant Selection** has two modes:
     - **Game berths** (default for new rules): only the leagues and ranks the game gives this event are offered (for example KR Div 1 #1-3, JP Div 1 #1-2); you can reorder them. The allocation is shown at the top. If the game has not allocated this season yet, the latest allocation is shown as an estimate.
     - **Free pick**: any league and rank, for example an event with only Korean teams. Rules saved by versions before 0.2.4 open in this mode.
   - **Play-in** adds a single or double elimination qualifier (2-8 teams) whose winner takes a main-stage slot you choose. With **Single elim · top 2 advance** or **Double elim · top 2 advance** the play-in final is not played and both finalists join the main stage (single: both semifinal winners; double: the upper and lower bracket final winners), each in a main-stage slot you choose. Single elimination with two qualifiers needs at least 4 teams. Opening such a save with version 0.2.14 or older simply ignores that event's rules. With **Single elim · top 4 advance** or **Double elim · top 4 advance** the play-in stops when four teams are left and all four join the main stage (single: the four quarterfinal winners of an 8-team play-in), each in a main-stage slot you choose. The team count list only offers sizes that work with the chosen mode. Opening a save with a top-4 play-in in version 0.2.20 or older ignores that event's rules.
   - Match length per match: BO1, BO3, BO5 or BO7.
4. Open **Calendar** to see the dates available for this edition. Drag a match to another day, or select the match and then click a day. Earlier results must be available before dependent matches take place.
5. Press **Apply to this competition**, then save the game to keep the rules. The rule summary in Options lists every league that has rules (for example "3 leagues · KR Div 1 Single 6 / CN Div 1 Double 6 …"), and those leagues are marked "applied" in the competition list.
6. While editing a domestic league, press **Apply to All Leagues** twice to apply the rules in the editor to every domestic league at once. Leagues whose playoffs have started or that have too few teams are skipped, and the skipped leagues and the reason are shown at the bottom.

Domestic rules can be applied before the first playoff match day. International rules apply immediately if the bracket exists and has not started, otherwise when the next bracket is drawn. **Undo Last Change** reverts one step, and edits are kept while you switch between competitions. Applying also updates the existing matches on the game's schedule screen right away. Only if the result says to restart, save, then quit and restart the game (loading the save again without restarting can keep the old schedule on screen; round names there follow the original league format).

On the Standings screen, picking the playoffs of a changed league shows a bracket drawn by the mod (match numbers, teams, set scores, "Winner of match N" slots and connector lines; group / Swiss stages appear as the first columns). Unchanged leagues and the regular season keep the game's own screen. Playoffs of past seasons show the bracket used that season. International groups with five or more teams get a standings table drawn by the mod.

Final standings of a changed playoff (used for international qualifiers, trophies and team history) rank teams by how late they were eliminated; teams knocked out in the same round are ordered by regular-season rank. The season history shows the winner and runner-up of the final. Changed international events also record 3rd-4th, 5th-6th and 7th-8th places in team history.

Presets: 6-team single elimination, LCK Cup 6-team semi-double, LCK 2025 6-team double, MSI 8-team double, 8-team Swiss, Worlds 16-team Swiss, 8-team group stage, Worlds 2022 16-team groups. 16-team presets need a league with at least 16 teams.

## Calendar

Weeks start on Sunday, matching the game's calendar. Before a competition starts, reopening the editor or returning to the Calendar tab reloads the match dates if they have changed in the game.

**Spread automatically** keeps the original deadline and minimizes runs of consecutive match days. It then uses any spare dates for rest and spacing. If there are too few days for one round per day, the calendar displays the required and available day counts. **Compact schedule** uses the previous packing rules. The server checks manual dates again when you apply them. Manual dates apply to the edition shown. An international event whose bracket has not been drawn can be queued for automatic scheduling.

The game opens the editor through Microsoft Edge WebView2. If the panel cannot open, the game editor remains available.

## Presets

The **Presets** tab lists the built-in and custom presets. Choose a preset to load it or click **Remove selected** twice. Type a name and press **Save current format** to save the settings in the editor. A blank name receives a default and overwriting an existing preset takes two clicks. **Restore built-in presets** brings back removed built-in presets.

Presets are stored in `presets.json` in the mod folder and shared by every save. A preset saved while editing an international event keeps its play-in (entrant leagues and ranks are not included because they differ per save).

## Custom rules (JSON)

Copy `playoffs.example.json` to `playoffs.json` in the same folder, edit it and press **Import JSON**. The format is described in the Korean `README.md` (`knockout`, `groups`, `swiss`, `bracket` with `{"seed":n}` / `{"winner":n}` / `{"loser":n}` slots).

**Export JSON** saves the format and bracket you are editing as `playoffs_export.json` in the same folder. Rename it to `playoffs.json` to import it in another save or share it (international entrant seeds are not included).

## Notes

- Code mod (native DLL, Windows only) built for game 0.8.1; it needs an update for each game patch, and the game disables it on other versions.
- Rules are stored in the save.
