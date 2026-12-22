#[path = "panel.rs"]
mod panel;

use super::*;
use crate::{calendar, season, PREVIEW_COMMAND};
use panel::{Panel, Placement};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::mpsc;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Tab {
    #[default]
    Format,
    Bracket,
    Entrants,
    PlayIn,
    Calendar,
    Presets,
}

impl Tab {
    fn id(self) -> &'static str {
        match self {
            Self::Format => "format",
            Self::Bracket => "bracket",
            Self::Entrants => "entrants",
            Self::PlayIn => "play-in",
            Self::Calendar => "calendar",
            Self::Presets => "presets",
        }
    }
    fn from_id(id: &str) -> Option<Self> {
        [
            Self::Format,
            Self::Bracket,
            Self::Entrants,
            Self::PlayIn,
            Self::Calendar,
            Self::Presets,
        ]
        .into_iter()
        .find(|tab| tab.id() == id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Auto,
    Manual,
    Compact,
}

struct Calendar {
    preview: season::Preview,
    loaded_dates: Vec<season::Day>,
    mode: Mode,
    error: Option<String>,
}

impl Calendar {
    fn new(preview: season::Preview) -> Self {
        Self {
            loaded_dates: preview.dates.clone(),
            preview,
            mode: Mode::Manual,
            error: None,
        }
    }

    /// Keep local edits only if the same edition still has the dates we loaded.
    fn refresh(&mut self, preview: season::Preview) -> bool {
        let changed = self.preview.competition != preview.competition
            || self.preview.days != preview.days
            || self.preview.from_game != preview.from_game
            || self.loaded_dates != preview.dates;
        if changed {
            *self = Self::new(preview);
        }
        changed
    }

    fn json(&self) -> Value {
        let preview = &self.preview;
        let days: Vec<_> = preview.days.iter().map(|day| day.date_string()).collect();
        let fixtures: Vec<_> = preview
            .layout
            .fixtures
            .iter()
            .zip(&preview.dates)
            .enumerate()
            .map(|(id, (fixture, day))| {
                json!({
                    "id": id, "date": day.date_string(), "title": fixture.title,
                    "teams": fixture.teams,
                })
            })
            .collect();
        let error = self.error.clone().or_else(|| {
            (self.mode == Mode::Manual)
                .then(|| preview.layout.check(&preview.days, &preview.dates).err())
                .flatten()
        });
        json!({
            "days": days, "fixtures": fixtures, "error": error,
            "fromGame": preview.from_game && preview.dates == self.loaded_dates && self.mode == Mode::Manual,
            "mode": match self.mode { Mode::Auto => "auto", Mode::Manual => "manual", Mode::Compact => "compact" },
        })
    }
}

#[derive(Deserialize)]
struct Message {
    revision: Option<u64>,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Action {
    Ready,
    Close,
    Tab { tab: String },
    Category { cups: bool },
    Choose { field: usize, option: usize },
    Move { fixture: usize, date: String },
    Auto,
    Compact,
    Refresh,
    Apply,
    ApplyAll,
    Undo,
    Import,
    Export,
    PresetPick { index: usize },
    PresetLoad,
    PresetSave { name: String },
    PresetRemove,
    PresetRestore,
}

struct PendingPreview {
    nonce: u64,
    from: Instant,
    draft: Draft,
}

pub(super) struct Editor {
    panel: Option<Panel>,
    inbox: Option<mpsc::Receiver<Value>>,
    active: bool,
    failed: bool,
    dirty: bool,
    tab: Tab,
    revision: u64,
    choices: Vec<(Field, Vec<Choice>)>,
    current: Option<Draft>,
    today: Option<(i32, u32, u32)>,
    pending: Option<PendingPreview>,
    requested: bool,
    error: Option<String>,
    reload_notice: bool,
    calendars: Vec<(Draft, Calendar)>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            panel: None,
            inbox: None,
            active: false,
            failed: false,
            dirty: true,
            tab: Tab::Format,
            revision: 0,
            choices: Vec::new(),
            current: None,
            today: None,
            pending: None,
            requested: false,
            error: None,
            reload_notice: false,
            calendars: Vec::new(),
        }
    }
}

impl Editor {
    pub(super) fn hide(&mut self, leave_save: bool) {
        if let Some(panel) = &self.panel {
            panel.place(None, false);
        }
        if self.active {
            self.active = false;
            self.dirty = true;
            self.failed = false;
        }
        if leave_save {
            self.current = None;
            self.today = None;
            self.pending = None;
            self.requested = false;
            self.error = None;
            self.calendars.clear();
            self.reload_notice = false;
            self.tab = Tab::Format;
        }
    }

    pub(super) fn invalidate(&mut self, calendar: bool) {
        self.dirty = true;
        if calendar {
            if let Some(draft) = self.current.as_ref() {
                self.calendars.retain(|(key, _)| key.target != draft.target);
            }
            self.recheck();
        }
    }

    fn recheck(&mut self) {
        self.pending = None;
        self.requested = false;
        self.error = None;
        self.reload_notice = false;
        self.dirty = true;
    }

    fn calendar(&self) -> Option<&Calendar> {
        let key = self.current.as_ref()?;
        self.calendars
            .iter()
            .find(|(draft, _)| draft == key)
            .map(|(_, calendar)| calendar)
    }

    fn calendar_mut(&mut self) -> Option<&mut Calendar> {
        let key = self.current.as_ref()?;
        self.calendars
            .iter_mut()
            .find(|(draft, _)| draft == key)
            .map(|(_, calendar)| calendar)
    }

    fn request_calendar(
        &mut self,
        client: &mut StableClient<'_>,
        state: &State,
        bridge: &Mutex<Bridge>,
    ) {
        let Some(draft) = &state.draft else { return };
        self.requested = true;
        self.error = None;
        if let Err(error) = draft.validate() {
            self.error = Some(error);
            return;
        }
        let nonce = {
            let mut bridge = bridge.lock().unwrap_or_else(|error| error.into_inner());
            bridge.serial = bridge.serial.wrapping_add(1);
            let nonce = bridge.serial;
            bridge.preview_request =
                Some(request(draft, nonce, false, calendar::Choice::Automatic));
            bridge.preview_reply = None;
            nonce
        };
        if client.send_command(PREVIEW_COMMAND, nonce.to_string().as_bytes()) {
            self.pending = Some(PendingPreview {
                nonce,
                from: Instant::now(),
                draft: draft.clone(),
            });
        } else {
            self.error = Some(
                crate::lang::l(
                    "게임 서버에 연결할 수 없습니다.",
                    "Cannot reach the game server.",
                )
                .into(),
            );
        }
    }

    fn receive_calendar(&mut self, bridge: &Mutex<Bridge>) {
        let Some(pending) = &self.pending else { return };
        let reply = bridge
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .preview_reply
            .take_if(|(nonce, _)| *nonce == pending.nonce);
        if let Some((_, result)) = reply {
            let pending = self.pending.take().unwrap();
            match result {
                Ok(preview) => {
                    let from_game = preview.from_game;
                    if let Some(calendar) = self.calendar_mut() {
                        self.reload_notice = calendar.refresh(preview) && from_game;
                    } else {
                        self.calendars.push((pending.draft, Calendar::new(preview)));
                    }
                }
                Err(error) => {
                    self.calendars.retain(|(draft, _)| draft != &pending.draft);
                    self.error = Some(error);
                }
            }
            self.dirty = true;
        } else if pending.from.elapsed() > Duration::from_secs(15) {
            self.calendars.retain(|(draft, _)| draft != &pending.draft);
            self.pending = None;
            self.error = Some(
                crate::lang::l(
                    "달력 응답을 받지 못했습니다.",
                    "No response for the calendar.",
                )
                .into(),
            );
            self.dirty = true;
        }
    }

    fn sync_draft(&mut self, state: &State) {
        if self.current == state.draft {
            return;
        }
        if let Some(draft) = &state.draft {
            // Fixture indices belong to this format. Edits to the format must use a fresh calendar.
            self.calendars
                .retain(|(key, _)| key.target != draft.target || key == draft);
        }
        self.current = state.draft.clone();
        self.recheck();
    }

    pub(super) fn tick(
        &mut self,
        client: &mut StableClient<'_>,
        state: &mut State,
        bridge: &Mutex<Bridge>,
    ) -> bool {
        if !state.visible {
            self.hide(false);
            return false;
        }
        if !self.active {
            self.active = true;
            if let Some(inbox) = &self.inbox {
                while inbox.try_recv().is_ok() {}
            }
            if !state
                .draft
                .as_ref()
                .is_some_and(|draft| matches!(draft.target, Target::Cup(_)))
                && matches!(self.tab, Tab::PlayIn | Tab::Entrants)
            {
                self.tab = Tab::Format;
            }
            self.recheck();
        }
        if self.panel.as_ref().is_some_and(Panel::is_finished) {
            if let Some(reason) = self.panel.as_mut().and_then(Panel::failure) {
                state.status = crate::tr!(
                    "HTML 편집기를 열지 못해 게임 편집창을 표시합니다. {reason}",
                    "Could not open the HTML editor. The game editor is available. {reason}"
                );
                text(client, "status", &state.status);
            }
            self.panel = None;
            self.inbox = None;
            self.failed = true;
        }
        let canvas = client
            .ui_node_rect("body")
            .unwrap_or((0.0, 0.0, 1920.0, 1080.0));
        let w = canvas.2 * 0.94;
        let h = canvas.3 * 0.91;
        let placement = Placement {
            canvas,
            pane: (
                canvas.0 + (canvas.2 - w) / 2.0,
                canvas.1 + (canvas.3 - h) / 2.0,
                w,
                h,
            ),
        };
        if self.panel.is_none() && !self.failed {
            if let Some(hwnd) = panel::game_window() {
                let (tx, rx) = mpsc::sync_channel(32);
                match Panel::start(hwnd, placement, tx) {
                    Ok(panel) => {
                        self.panel = Some(panel);
                        self.inbox = Some(rx);
                    }
                    Err(_) => self.failed = true,
                }
            }
        }
        if let Some(panel) = &self.panel {
            panel.place(Some(placement), true);
        }
        if !self.panel.as_ref().is_some_and(Panel::is_ready) {
            return false;
        }
        let today = client.game_date();
        if self.today != today {
            self.today = today;
            self.calendars.clear();
            self.invalidate(true);
        }
        while let Some(message) = self.inbox.as_ref().and_then(|rx| rx.try_recv().ok()) {
            let Ok(message) = serde_json::from_value::<Message>(message) else {
                continue;
            };
            if !matches!(message.action, Action::Ready) && message.revision != Some(self.revision) {
                continue;
            }
            self.handle(client, state, bridge, message.action);
            if !state.visible {
                self.hide(false);
                return false;
            }
            // Remaining messages refer to the old snapshot and are ignored next frame.
            break;
        }
        self.sync_draft(state);
        self.receive_calendar(bridge);
        if self.tab == Tab::Calendar && !self.requested && state.wait.is_none() {
            self.request_calendar(client, state, bridge);
            self.dirty = true;
        }
        if self.dirty {
            let payload = self.snapshot(state);
            if let Some(panel) = &self.panel {
                panel.send(payload);
            }
            self.dirty = false;
        }
        true
    }

    fn handle(
        &mut self,
        client: &mut StableClient<'_>,
        state: &mut State,
        bridge: &Mutex<Bridge>,
        action: Action,
    ) {
        if state.wait.is_some() && !matches!(action, Action::Close) {
            return;
        }
        self.dirty = true;
        if !matches!(
            action,
            Action::Ready | Action::ApplyAll | Action::PresetSave { .. } | Action::PresetRemove
        ) {
            state.confirm = None;
        }
        match action {
            Action::Ready => {}
            Action::Close => event(client, state, bridge, Event::Close),
            Action::Tab { tab } => {
                if let Some(tab) = Tab::from_id(&tab) {
                    if tab == Tab::Calendar && self.tab != tab {
                        self.recheck();
                    }
                    self.tab = tab;
                    match tab {
                        Tab::Format => state.view = View::Opening,
                        Tab::Bracket => state.view = View::Bracket,
                        Tab::Entrants => state.view = View::Qualifiers,
                        Tab::PlayIn => state.view = View::PlayIn,
                        _ => {}
                    }
                }
            }
            Action::Category { cups } => {
                if let Some(target) = state.target(cups) {
                    state.select(target);
                    self.tab = Tab::Format;
                }
            }
            Action::Choose { field, option } => {
                if let Some((field, choices)) = self.choices.get(field) {
                    if let Some(choice) = choices.get(option) {
                        choose(state, *field, choice.clone());
                    }
                }
            }
            Action::Move { fixture, date } => {
                if let (Some(calendar), Some(day)) = (self.calendar_mut(), season::Day::read(&date))
                {
                    let p = &mut calendar.preview;
                    calendar.error = p
                        .layout
                        .move_fixture(&p.days, &mut p.dates, fixture, day)
                        .err();
                    if calendar.error.is_none() {
                        calendar.mode = Mode::Manual;
                    }
                }
            }
            Action::Auto | Action::Compact => {
                if let Some(calendar) = self.calendar_mut() {
                    let p = &mut calendar.preview;
                    let (result, mode) = if matches!(action, Action::Auto) {
                        (p.layout.automatic(&p.days), Mode::Auto)
                    } else {
                        (
                            p.layout
                                .legacy(&p.days, p.swiss)
                                .map(|days| days.into_iter().map(|start| start.day).collect()),
                            Mode::Compact,
                        )
                    };
                    match result {
                        Ok(dates) => {
                            p.dates = dates;
                            calendar.mode = mode;
                            calendar.error = None;
                        }
                        Err(error) => calendar.error = Some(error),
                    }
                }
            }
            Action::Refresh => self.recheck(),
            Action::Apply => {
                let schedule = match self.calendar() {
                    Some(calendar) => match calendar.mode {
                        Mode::Auto => calendar::Choice::Automatic,
                        Mode::Compact => calendar::Choice::Legacy,
                        Mode::Manual => {
                            let p = &calendar.preview;
                            if let Err(error) = p.layout.check(&p.days, &p.dates) {
                                state.status = error;
                                return;
                            }
                            calendar::Choice::Manual {
                                competition: p.competition,
                                dates: p.dates.clone(),
                            }
                        }
                    },
                    None => calendar::Choice::Automatic,
                };
                submit(state, bridge, false, schedule, self.calendar().is_some());
            }
            Action::ApplyAll => {
                if state.confirm.take() == Some(Confirm::AllLeagues) {
                    submit(state, bridge, true, calendar::Choice::Automatic, false);
                } else {
                    state.confirm = Some(Confirm::AllLeagues);
                    state.status = crate::lang::l("한 번 더 누르면 모든 국내 리그에 형식과 자동 분산을 적용합니다.", "Click again to apply this format and automatic spacing to all domestic leagues.").into();
                }
            }
            Action::Undo => event(client, state, bridge, Event::Undo),
            Action::Import => event(client, state, bridge, Event::Load),
            Action::Export => event(client, state, bridge, Event::Export),
            Action::PresetPick { index } => {
                if index < state.library.items().len() {
                    state.preset_pick = Some(index);
                    state.confirm = None;
                    state.preset_status.clear();
                }
            }
            Action::PresetLoad => {
                event(client, state, bridge, Event::PresetLoad);
                self.tab = Tab::Format;
            }
            Action::PresetSave { name } => {
                let confirm = state.confirm.take();
                preset_event(client, state, Event::PresetAdd, confirm, Some(&name));
            }
            Action::PresetRemove => event(client, state, bridge, Event::PresetRemove),
            Action::PresetRestore => event(client, state, bridge, Event::PresetRestore),
        }
    }

    fn field(&mut self, state: &State, field: Field, label: &str, current: &str) -> Value {
        let mut options = options_for(state, field);
        let selected = options
            .iter()
            .position(|(_, choice)| {
                state
                    .draft
                    .as_ref()
                    .is_some_and(|draft| selected(draft, field, choice))
            })
            .unwrap_or_else(|| {
                options.insert(0, (current.to_owned(), Choice::Current));
                0
            });
        let index = self.choices.len();
        let (labels, choices): (Vec<_>, Vec<_>) = options.into_iter().unzip();
        self.choices.push((field, choices));
        json!({ "field": index, "label": label, "selected": selected, "options": labels })
    }

    fn snapshot(&mut self, state: &mut State) -> Value {
        self.revision = self.revision.wrapping_add(1);
        self.choices.clear();
        state.view = match self.tab {
            Tab::Format => View::Opening,
            Tab::Bracket => View::Bracket,
            Tab::Entrants => View::Qualifiers,
            Tab::PlayIn => View::PlayIn,
            _ => state.view,
        };
        let Some(draft) = &state.draft else {
            return json!({ "revision": self.revision, "ko": crate::lang::ko(), "empty": true });
        };
        let l = crate::lang::l;
        let cup = matches!(draft.target, Target::Cup(_));
        let name = state
            .entry(draft.target)
            .map_or(l("대회", "Competition"), |entry| entry.name.as_str());
        let target = self.field(state, Field::Target, l("대회", "Competition"), name);
        let mut controls = vec![];
        let mut table = vec![];
        let mut info = vec![];
        if matches!(
            self.tab,
            Tab::Format | Tab::Bracket | Tab::Entrants | Tab::PlayIn
        ) {
            if self.tab == Tab::Format {
                controls.push(self.field(
                    state,
                    Field::Preset,
                    l("형식 및 프리셋", "Format and presets"),
                    draft.format.title(),
                ));
                let count = draft.format.entrants();
                controls.push(self.field(
                    state,
                    Field::Entrants,
                    l("참가 팀 수", "Teams"),
                    &crate::tr!("{count}팀", "{count} teams"),
                ));
                if !matches!(draft.format, Format::Knockout { .. }) {
                    controls.push(self.field(
                        state,
                        Field::Knockout,
                        l("녹아웃 방식", "Knockout format"),
                        draft.format.bracket().title(),
                    ));
                }
                for (index, (label, value)) in settings(&draft.format).into_iter().enumerate() {
                    controls.push(self.field(state, Field::Setting(index), label, &value));
                }
            }
            if self.tab == Tab::Entrants && cup {
                controls.push(self.field(
                    state,
                    Field::SeedMode,
                    l("진출팀 선발", "Selection mode"),
                    seed_mode_caption(draft.free),
                ));
                info.extend(
                    berth_summary(state, draft)
                        .into_iter()
                        .filter(|line| !line.is_empty()),
                );
            }
            if self.tab == Tab::PlayIn && cup {
                let mode = draft.play_in.as_ref().map_or_else(
                    || String::from(l("사용 안 함", "Off")),
                    |stage| {
                        let (double, advance) = play_in_mode(stage);
                        play_in_mode_caption(double, advance)
                    },
                );
                controls.push(self.field(
                    state,
                    Field::PlayInMode,
                    l("플레이인 형식", "Play-in format"),
                    &mode,
                ));
                if let Some(stage) = &draft.play_in {
                    controls.push(self.field(
                        state,
                        Field::PlayInTeams,
                        l("플레이인 팀 수", "Play-in teams"),
                        &stage.bracket.seeds.to_string(),
                    ));
                    controls.push(self.field(
                        state,
                        Field::PlayInSeed,
                        l("첫 번째 본선 시드", "First main-stage seed"),
                        &stage.main_seed.to_string(),
                    ));
                    if let Some(seed) = stage.second_seed {
                        controls.push(self.field(
                            state,
                            Field::PlayInSeed2,
                            l("두 번째 본선 시드", "Second main-stage seed"),
                            &seed.to_string(),
                        ));
                    }
                    // ★v0.2.21 4팀 진출의 3·4번 진출팀
                    for (index, seed) in stage.more_seeds.iter().enumerate() {
                        let title = if index == 0 { l("세 번째 본선 시드", "Third main-stage seed") } else { l("네 번째 본선 시드", "Fourth main-stage seed") };
                        controls.push(self.field(state, Field::PlayInSeedN(index + 2), title, &seed.to_string()));
                    }
                }
            }
        }
        let show_rows = match self.tab {
            Tab::Format => !matches!(draft.format, Format::Knockout { .. }),
            Tab::Bracket => true,
            Tab::Entrants | Tab::PlayIn => cup,
            _ => false,
        };
        if show_rows {
            for row in rows(state, draft) {
                let fields: Vec<_> = row
                    .values
                    .into_iter()
                    .flatten()
                    .map(|(field, value)| {
                        let label = match field {
                            Field::BestOf(..) => l("경기 길이", "Best of"),
                            Field::Region(_) => l("리그", "League"),
                            Field::Rank(_) => l("순위", "Rank"),
                            _ => l("팀", "Team"),
                        };
                        self.field(state, field, label, &value)
                    })
                    .collect();
                table.push(json!({ "title": row.name, "fields": fields }));
            }
        }
        let presets = if self.tab == Tab::Presets {
            state
                .library
                .items()
                .into_iter()
                .map(|item| {
                    json!({
                        "name": item.name,
                        "type": preset_kind_caption(item.kind),
                        "format": format_line(&item.format, item.play_in.as_ref()),
                    })
                })
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        let can_edit = !matches!(
            timing(state, draft.target),
            Timing::Started | Timing::Unscheduled
        );
        json!({
            "revision": self.revision,
            "ko": crate::lang::ko(), "cup": cup, "target": target,
            "tab": self.tab.id(), "name": name, "title": draft.format.title(),
            "controls": controls, "rows": table, "info": info, "presets": presets,
            "presetPick": state.preset_pick, "presetStatus": state.preset_status,
            "calendar": self.calendar().map(Calendar::json),
            "calendarError": self.error, "calendarBusy": self.pending.is_some(),
            "calendarReloaded": self.reload_notice,
            "busy": state.wait.is_some(), "status": state.status, "note": state.note,
            "canApply": self.pending.is_none() && (can_submit(state, draft)
                || self.calendar().is_some() && can_edit && state.wait.is_none()) && draft.validate().is_ok(),
            "canUndo": state.undo.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(competition: usize) -> season::Preview {
        let days: Vec<_> = (16..=30)
            .map(|day| season::Day::read(&format!("2026-04-{day:02}")).unwrap())
            .collect();
        let layout = calendar::Layout::new(&Preset::Knockout6.format(), None);
        let dates = layout.automatic(&days).unwrap();
        season::Preview {
            competition,
            layout,
            days,
            dates,
            from_game: true,
            swiss: false,
        }
    }

    #[test]
    fn recheck_keeps_the_local_edit_only_until_the_game_changes() {
        let mut calendar = Calendar::new(preview(10));
        calendar.preview.dates[0] = calendar.preview.days[0];
        assert!(!calendar.refresh(preview(10)));
        assert_eq!(calendar.preview.dates[0], calendar.preview.days[0]);

        let mut updated = preview(10);
        updated.dates[0] = updated.days[1];
        assert!(calendar.refresh(updated));
        assert_eq!(calendar.preview.dates[0], calendar.preview.days[1]);
        assert_eq!(calendar.loaded_dates, calendar.preview.dates);

        assert!(calendar.refresh(preview(11)));
        assert_eq!(calendar.preview.competition, 11);
    }
}
