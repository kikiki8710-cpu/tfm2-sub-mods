#![windows_subsystem = "windows"]
//! 창: 세이브를 고르고 [용량 줄이기]. 인자로 폴더를 주면 그 폴더를 연다(시험용).
use native_windows_gui as nwg;
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::mpsc};

enum Msg { Checked(usize, Result<cleaner::slim::Report, String>), Cleaned(usize, Result<Option<cleaner::Done>, String>) }

fn ko() -> bool { if let Ok(l) = std::env::var("TFM2_CLEANER_LANG") { return l == "ko"; } #[link(name = "kernel32")] extern "system" { fn GetUserDefaultUILanguage() -> u16; } unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x12 } }
fn t(k: &'static str, e: &'static str) -> &'static str { if ko() { k } else { e } }
fn mb(n: u64) -> String { format!("{:.0} MB", n as f64 / 1048576.0) }
fn why(e: &str) -> String {
    if let Some(n) = e.strip_prefix("NOMEM ") { return format!("{} ({n} MB)", t("메모리가 부족합니다. 다른 프로그램을 끄고 다시 시도하세요.", "Not enough free memory. Close other programs and try again.")); }
    if e == "CHANGED" { return t("게임이 실행 중이거나 세이브가 변경됐습니다. 게임을 끄고 다시 시도하세요.", "The game is running or the save changed. Close the game and try again.").into(); }
    if e.starts_with("CHECK") { return format!("{} ({e})", t("오류가 나서 취소했습니다. 세이브는 그대로입니다.", "The result did not pass the check, so your save was left as it was.")); }
    if e.starts_with("not a 0.8.1") { return t("0.8.1 세이브 아님", "Not a 0.8.1 save").into(); }
    if e.starts_with("checksum") || e.starts_with("length") || e.starts_with("decompress") { return t("손상된 파일", "Damaged file").into(); }
    format!("{} ({e})", t("읽기 실패", "Cannot read"))
}

#[derive(Clone, Copy, PartialEq)] enum State { Wait, Can, Clean, Bad }
struct Data { files: Vec<PathBuf>, state: Vec<State>, dir: PathBuf, busy: bool }

fn main() {
    nwg::init().expect("ui"); let mut font = nwg::Font::default();
    let _ = nwg::Font::builder().family(t("맑은 고딕", "Segoe UI")).size(17).build(&mut font); nwg::Font::set_global_default(Some(font));
    let (mut win, mut top, mut lv, mut bar, mut status, mut go, mut pick, mut bak, mut notice) = Default::default();
    let title = t("TFM2 세이브 용량 줄이기", "TFM2 Save Cleaner");
    nwg::Window::builder().size((780, 470)).center(true).title(title).flags(nwg::WindowFlags::WINDOW | nwg::WindowFlags::MINIMIZE_BOX | nwg::WindowFlags::VISIBLE).build(&mut win).unwrap();
    nwg::Label::builder().parent(&win).position((16, 12)).size((748, 44)).text(t("게임을 끄고, 용량을 줄일 세이브를 선택하세요.\r\n원본은 자동으로 백업됩니다.", "Close the game, choose a save and press [Clean up].\r\nThe original is backed up automatically.")).build(&mut top).unwrap();
    nwg::ListView::builder().parent(&win).position((16, 62)).size((748, 300)).list_style(nwg::ListViewStyle::Detailed).ex_flags(nwg::ListViewExFlags::FULL_ROW_SELECT | nwg::ListViewExFlags::GRID)
        .flags(nwg::ListViewFlags::VISIBLE | nwg::ListViewFlags::SINGLE_SELECTION | nwg::ListViewFlags::ALWAYS_SHOW_SELECTION | nwg::ListViewFlags::TAB_STOP).build(&mut lv).unwrap();
    lv.set_headers_enabled(true);
    for (i, (h, w)) in [(t("팀", "Team"), 130), (t("게임 날짜", "In-game date"), 90), (t("저장 시간", "Saved at"), 130), (t("파일 크기", "File size"), 75), (t("상태", "Status"), 318)].iter().enumerate() {
        lv.insert_column(nwg::InsertListViewColumn { index: Some(i as i32), fmt: None, width: Some(*w), text: Some(h.to_string()) });
    }
    nwg::ProgressBar::builder().parent(&win).position((16, 370)).size((748, 8)).range(0..100).build(&mut bar).unwrap();
    nwg::Label::builder().parent(&win).position((16, 386)).size((748, 24)).build(&mut status).unwrap();
    nwg::Button::builder().parent(&win).position((16, 418)).size((180, 38)).text(t("용량 줄이기", "Clean up")).enabled(false).build(&mut go).unwrap();
    nwg::Button::builder().parent(&win).position((430, 418)).size((162, 38)).text(t("파일 열기...", "Open file...")).build(&mut pick).unwrap();
    nwg::Button::builder().parent(&win).position((602, 418)).size((162, 38)).text(t("백업 폴더", "Open backups")).build(&mut bak).unwrap();
    nwg::Notice::builder().parent(&win).build(&mut notice).unwrap();

    let dir = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(cleaner::save_dir);
    let d = Rc::new(RefCell::new(Data { files: vec![], state: vec![], dir, busy: false }));
    let (tx, rx) = mpsc::channel::<Msg>(); let sender = notice.sender(); let (h, hl, hg, hp, hb) = (win.handle, lv.handle, go.handle, pick.handle, bak.handle);
    let _keep = (top,);

    let put = move |lv: &nwg::ListView, r: usize, c: i32, s: String| lv.update_item(r, nwg::InsertListViewItem { index: Some(r as i32), column_index: c, text: Some(s) });
    let row = move |lv: &nwg::ListView, r: usize, p: &PathBuf| {
        let i = cleaner::info(p);
        let (a, b, c) = i.map_or((p.file_name().unwrap_or_default().to_string_lossy().to_string(), "-".into(), "-".into()), |i| (i.team, i.date, mb(i.size)));
        lv.insert_item(nwg::InsertListViewItem { index: Some(r as i32), column_index: 0, text: Some(a) });
        put(lv, r, 1, b); put(lv, r, 2, cleaner::saved_at(p)); put(lv, r, 3, c); put(lv, r, 4, t("확인 중...", "Checking...").into());
    };
    let scan = { let tx = tx.clone(); move |l: Vec<(usize, PathBuf)>| { let tx = tx.clone(); std::thread::spawn(move || for (i, p) in l {
        let r = std::panic::catch_unwind(|| cleaner::check(&p)).unwrap_or(Err("panic".into())); if tx.send(Msg::Checked(i, r)).is_err() { return; } sender.notice();
    }); } };
    {
        let mut x = d.borrow_mut(); x.files = cleaner::list(&x.dir); x.state = vec![State::Wait; x.files.len()];
        for (i, p) in x.files.iter().enumerate() { row(&lv, i, p); }
        status.set_text(if x.files.is_empty() { t("세이브가 없습니다. [파일 열기]로 직접 선택하세요.", "No saves found. Use [Open file].") } else { t("세이브 확인 중...", "Checking saves...") });
        scan(x.files.iter().cloned().enumerate().collect());
    }
    let d2 = d.clone();
    let refresh = move |lv: &nwg::ListView, go: &nwg::Button| { let Ok(x) = d2.try_borrow() else { return }; go.set_enabled(!x.busy && lv.selected_item().map_or(false, |i| x.state.get(i) == Some(&State::Can))); };
    let ev = nwg::full_bind_event_handler(&h, move |e, data, c| match e {
        nwg::Event::OnWindowClose if c == h => { if d.borrow().busy { nwg::modal_info_message(h, title, t("아직 작업 중입니다. 끝나고 닫아 주세요.", "Still working. Please close it when finished.")); if let nwg::EventData::OnWindowClose(w) = &data { w.close(false); } } else { nwg::stop_thread_dispatch(); } }
        nwg::Event::OnListViewItemChanged | nwg::Event::OnListViewClick if c == hl => refresh(&lv, &go),
        nwg::Event::OnButtonClick if c == hg => {
            let Some(i) = lv.selected_item() else { return };
            if d.borrow().busy || d.borrow().state[i] != State::Can { return; }
            if cleaner::game_running() { nwg::modal_error_message(h, title, t("게임이 실행 중입니다. 게임을 먼저 꺼 주세요.", "The game is running. Close it and press again.")); return; }
            let p = d.borrow().files[i].clone(); d.borrow_mut().busy = true; go.set_enabled(false); pick.set_enabled(false);
            status.set_text(t("용량 줄이는 중...", "Cleaning up. Please wait...")); bar.set_pos(40);
            let tx = tx.clone(); std::thread::spawn(move || { let r = std::panic::catch_unwind(|| cleaner::clean(&p)).unwrap_or(Err("CHECK panic".into())); let _ = tx.send(Msg::Cleaned(i, r)); sender.notice(); });
        }
        nwg::Event::OnButtonClick if c == hp => {
            let mut f = nwg::FileDialog::default(); let _ = nwg::FileDialog::builder().title(title).action(nwg::FileDialogAction::Open).filters("TFM2 save(*.data)").build(&mut f);
            if f.run(Some(h)) { if let Ok(p) = f.get_selected_item() {
                let p = PathBuf::from(p); let mut x = d.borrow_mut(); let i = x.files.iter().position(|q| *q == p);
                let i = i.unwrap_or_else(|| { let i = x.files.len(); row(&lv, i, &p); x.files.push(p.clone()); x.state.push(State::Wait); scan(vec![(i, p)]); i });
                drop(x); lv.select_item(i, true); refresh(&lv, &go);
            } }
        }
        nwg::Event::OnButtonClick if c == hb => {
            let x = d.borrow(); let base = lv.selected_item().and_then(|i| x.files.get(i)).and_then(|p| p.parent()).unwrap_or(&x.dir).join("cleaner_backup");
            if base.is_dir() { let _ = std::process::Command::new("explorer").arg(base).spawn(); } else { nwg::modal_info_message(h, title, t("백업이 없습니다.", "No backups yet.")); }
        }
        nwg::Event::OnNotice => while let Ok(m) = rx.try_recv() { match m {
            Msg::Checked(i, r) => {
                let (s, txt) = match &r {
                    Err(e) => (State::Bad, why(e)),
                    Ok(r) if r.removed == 0 => (State::Clean, if r.skipped.is_empty() { t("정상", "OK").into() } else { t("지원하지 않는 세이브", "Unknown format, left alone").to_string() }),
                    Ok(_) => (State::Can, t("용량 줄일 수 있음", "Can be reduced").into()),
                };
                let mut x = d.borrow_mut(); x.state[i] = s; put(&lv, i, 4, txt);
                let (n, w) = (x.state.len(), x.state.iter().filter(|s| **s == State::Wait).count()); let can = x.state.iter().filter(|s| **s == State::Can).count(); let busy = x.busy; drop(x);
                if !busy { bar.set_pos(((n - w) * 100 / n) as u32); if w == 0 { bar.set_pos(0);
                    if lv.selected_item().is_none() { let first = d.borrow().state.iter().position(|s| *s == State::Can); if let Some(k) = first { lv.select_item(k, true); lv.set_focus(); } }
                    status.set_text(&if can > 0 { if ko() { format!("용량을 줄일 수 있는 세이브: {can}개") } else { format!("{can} save(s) can be cleaned. Choose one and press [Clean up].") } } else { t("용량을 줄일 세이브가 없습니다.", "No save needs cleaning.").into() });
                } }
                refresh(&lv, &go);
            }
            Msg::Cleaned(i, r) => {
                { let mut x = d.borrow_mut(); x.busy = false; if matches!(r, Ok(_)) { x.state[i] = State::Clean; } } pick.set_enabled(true); bar.set_pos(0); refresh(&lv, &go);
                match r {
                    Ok(Some(o)) => {
                        put(&lv, i, 3, mb(o.after)); put(&lv, i, 4, format!("{}  ({} → {})", t("완료", "Done"), mb(o.before), mb(o.after)));
                        status.set_text(t("완료됐습니다. 게임을 켜도 됩니다.", "Finished. You can start the game now."));
                        nwg::modal_info_message(h, title, &format!("{}\r\n\r\n{} → {}\r\n\r\n{}\r\n{}", t("완료됐습니다.", "Finished."), mb(o.before), mb(o.after), t("원본 백업:", "Original backup:"), o.backup.display()));
                    }
                    Ok(None) => { put(&lv, i, 4, t("정상", "OK").into()); status.set_text(""); }
                    Err(e) => { status.set_text(t("취소됐습니다. 세이브는 그대로입니다.", "Not cleaned. Your save is unchanged.")); nwg::modal_error_message(h, title, &why(&e)); }
                }
            }
        } },
        _ => {}
    });
    nwg::dispatch_thread_events(); nwg::unbind_event_handler(&ev);
}
