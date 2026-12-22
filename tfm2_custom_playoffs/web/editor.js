'use strict';
let state = null;
let picked = null;
let dragged = null;
let presetName = '';
const root = id => document.getElementById(id);
const tr = (ko, en) => state?.ko ? ko : en;
const bridge = window.chrome?.webview;
const send = (action, params = {}) => bridge?.postMessage({ action, revision: state?.revision, ...params });

function element(tag, css, value) {
  const node = document.createElement(tag);
  if (css) node.className = css;
  if (value != null) node.textContent = value;
  return node;
}
function button(title, action, params, className = '', disabled = false) {
  const node = element('button', className, title);
  node.type = 'button';
  node.disabled = disabled;
  node.addEventListener('click', () => send(action, params));
  return node;
}
function field(data, hideLabel = false) {
  const wrap = element('label', 'field');
  if (!hideLabel) wrap.append(element('span', '', data.label));
  const select = element('select');
  select.setAttribute('aria-label', data.label);
  data.options.forEach((label, id) => {
    const option = element('option', '', label);
    option.value = String(id);
    select.append(option);
  });
  select.selectedIndex = data.selected;
  select.disabled = state.busy;
  select.addEventListener('change', () => send('choose', { field: data.field, option: select.selectedIndex }));
  wrap.append(select);
  return wrap;
}
function header() {
  const context = element('div', 'context');
  context.append(element('h1', '', tr('대회 편집기', 'Competition editor')));
  if (state.title) context.append(element('span', '', state.title));
  const items = element('div', 'switch');
  if (state.target) {
    const category = element('div', 'category');
    category.append(
      button(tr('국내 리그', 'Domestic'), 'category', { cups: false }, state.cup ? '' : 'active', state.busy),
      button(tr('국제대회', 'International'), 'category', { cups: true }, state.cup ? 'active' : '', state.busy)
    );
    items.append(category, field(state.target, true));
  }
  const close = button('×', 'close', {}, 'close quiet');
  close.setAttribute('aria-label', tr('닫기', 'Close'));
  items.append(close);
  root('header').replaceChildren(context, items);
}
function tabStrip() {
  const entries = [
    ['format', '형식', 'Format'],
    ['bracket', '녹아웃', 'Knockout'],
    ...(state.cup ? [['entrants', '진출팀', 'Entrants'], ['play-in', '플레이인', 'Play-in']] : []),
    ['calendar', '일정', 'Calendar'],
    ['presets', '프리셋', 'Presets'],
  ];
  const tabs = entries.map(([id, ko, en]) => {
    const node = button(tr(ko, en), 'tab', { tab: id }, id === state.tab ? 'current' : '', state.busy);
    if (id === state.tab) node.setAttribute('aria-current', 'page');
    return node;
  });
  root('tabs').replaceChildren(...(state.empty ? [] : tabs));
}
function renderFooter() {
  const feedback = element('div', 'feedback');
  feedback.setAttribute('role', 'status');
  if (state.status) feedback.append(element('p', '', state.status));
  if (state.note) feedback.append(element('p', '', state.note));
  const actions = element('div', 'actions');
  if (!state.empty) {
    actions.append(
      button(tr('되돌리기', 'Undo'), 'undo', {}, 'quiet', !state.canUndo || state.busy),
      button(tr('JSON 가져오기', 'Import JSON'), 'import', {}, 'quiet', state.busy),
      button(tr('JSON 내보내기', 'Export JSON'), 'export', {}, 'quiet', state.busy)
    );
    if (!state.cup) actions.append(button(tr('모든 리그에 적용', 'Apply to all leagues'), 'apply_all', {}, '', state.busy));
    actions.append(button(tr('이 대회에 적용', 'Apply to this competition'), 'apply', {}, 'primary', !state.canApply || state.busy));
  }
  root('footer').replaceChildren(feedback, actions);
}
function rulesView(main) {
  if (state.controls.length) {
    const controls = element('section', 'panel controls');
    state.controls.forEach(control => controls.append(field(control)));
    main.append(controls);
  }
  for (const text of state.info) main.append(element('p', 'info', text));
  if (state.rows.length) {
    const rows = element('section', 'table-rows');
    for (const row of state.rows) {
      const item = element('div', 'edit-row');
      item.append(element('strong', '', row.title));
      row.fields.forEach(control => item.append(field(control)));
      rows.append(item);
    }
    main.append(rows);
  } else if (state.tab === 'format' && !state.empty) {
    main.append(element('p', 'info', tr('대진과 경기 길이는 녹아웃 탭에서 편집할 수 있어요.', 'Edit pairings and series lengths on the Knockout tab.')));
  }
}
function iso(date) { return date.toISOString().slice(0, 10); }
function calendarView(main) {
  const calendar = state.calendar;
  const checking = state.calendarBusy || state.busy;
  const top = element('div', 'cal-head');
  const summary = element('div');
  summary.append(element('h2', '', state.name || tr('일정', 'Calendar')));
  const actions = element('div', 'cal-actions');
  actions.append(
    button(tr('새로 고침', 'Refresh'), 'refresh', {}, 'quiet', state.calendarBusy || state.busy),
    button(tr('기존 압축 편성', 'Compact schedule'), 'compact', {}, '', !calendar || checking),
    button(tr('자동 분산', 'Spread automatically'), 'auto', {}, 'primary', !calendar || checking)
  );
  top.append(summary, actions);
  main.append(top);
  if (!calendar) {
    const note = state.calendarError || tr('편집 가능한 날짜를 확인하고 있어요.', 'Checking which dates can be edited.');
    main.append(element('p', state.calendarError ? 'notice' : 'subtle', note));
    return;
  }
  const days = calendar.days;
  const allowed = new Set(days);
  const last = days[days.length - 1];
  const modes = { auto: tr('자동 분산', 'Automatically spaced'), compact: tr('압축 편성', 'Compact schedule'), manual: tr('수동 배치', 'Manual placement') };
  const mode = calendar.fromGame ? tr('게임에 기록된 일정', 'Game schedule') : modes[calendar.mode];
  summary.append(element('p', 'range', days[0] + ' – ' + last + ' · ' + mode));
  if (state.calendarBusy) main.append(element('p', 'subtle', tr('게임 일정을 다시 확인하고 있어요.', 'Checking the latest game schedule.')));
  if (state.calendarReloaded) main.append(element('p', 'info', tr('게임에 기록된 새 일정을 불러왔어요.', 'The updated game schedule was reloaded.')));
  main.append(element('p', 'subtle', picked === null
    ? tr('경기를 날짜 칸으로 끌어 옮기세요. 경기를 선택한 뒤 날짜를 눌러도 됩니다.', 'Drag a match to a date, or select a match and then click a date.')
    : tr('선택한 경기를 옮길 날짜를 누르세요.', 'Click the new date for the selected match.')));
  if (calendar.error) {
    const notice = element('p', 'notice', calendar.error);
    notice.setAttribute('role', 'alert');
    main.append(notice);
  }
  const weekdays = state.ko ? ['일','월','화','수','목','금','토'] : ['Sun','Mon','Tue','Wed','Thu','Fri','Sat'];
  const labels = element('div', 'weekdays');
  weekdays.forEach(day => labels.append(element('span', '', day)));
  const grid = element('div', 'calendar');
  const from = new Date(days[0] + 'T00:00:00Z');
  from.setUTCDate(from.getUTCDate() - from.getUTCDay());
  const to = new Date(last + 'T00:00:00Z');
  to.setUTCDate(to.getUTCDate() + 6 - to.getUTCDay());
  const byDay = new Map();
  for (const fixture of calendar.fixtures) {
    if (!byDay.has(fixture.date)) byDay.set(fixture.date, []);
    byDay.get(fixture.date).push(fixture);
  }
  for (const date = new Date(from); date <= to; date.setUTCDate(date.getUTCDate() + 1)) {
    const key = iso(date);
    const live = allowed.has(key);
    const cell = element('div', 'day' + (live ? '' : ' unavailable') + (key === last ? ' deadline' : ''));
    cell.dataset.date = key;
    const head = element('div', 'day-head');
    const number = element('button', '', date.getUTCDate() === 1 || key === days[0]
      ? (date.getUTCMonth() + 1) + '/' + date.getUTCDate() : date.getUTCDate());
    number.type = 'button';
    number.disabled = !live || checking;
    number.setAttribute('aria-label', key);
    number.addEventListener('click', () => {
      if (picked === null) return;
      const fixture = picked;
      picked = null;
      send('move', { fixture, date: key });
    });
    head.append(number);
    if (key === last) head.append(element('small', 'day-note', tr('마감', 'Deadline')));
    cell.append(head);
    if (live && !checking) {
      cell.addEventListener('dragover', event => {
        if (dragged === null) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = 'move';
        cell.classList.add('hover');
      });
      cell.addEventListener('dragleave', event => {
        if (!cell.contains(event.relatedTarget)) cell.classList.remove('hover');
      });
      cell.addEventListener('drop', event => {
        event.preventDefault();
        cell.classList.remove('hover');
        if (dragged === null) return;
        const fixture = dragged;
        dragged = null;
        picked = null;
        send('move', { fixture, date: key });
      });
    }
    for (const fixture of byDay.get(key) || []) {
      const item = element('button', 'match' + (picked === fixture.id ? ' selected' : ''));
      item.type = 'button';
      item.draggable = !checking;
      item.disabled = checking;
      item.setAttribute('aria-pressed', String(picked === fixture.id));
      item.append(element('strong', '', fixture.title), element('span', '', fixture.teams));
      item.addEventListener('click', () => {
        picked = picked === fixture.id ? null : fixture.id;
        renderContent();
      });
      item.addEventListener('dragstart', event => {
        dragged = fixture.id;
        event.dataTransfer.effectAllowed = 'move';
        event.dataTransfer.setData('text/plain', String(fixture.id));
      });
      item.addEventListener('dragend', () => {
        dragged = null;
        grid.querySelectorAll('.hover').forEach(node => node.classList.remove('hover'));
      });
      cell.append(item);
    }
    grid.append(cell);
  }
  main.append(labels, grid);
}
function presetView(main) {
  const grid = element('div', 'preset-grid');
  state.presets.forEach((preset, index) => {
    const item = button(preset.name, 'preset_pick', { index }, 'preset' + (state.presetPick === index ? ' active' : ''), state.busy);
    item.append(element('small', '', preset.type), element('small', '', preset.format));
    grid.append(item);
  });
  const tools = element('div', 'preset-tools');
  const name = element('input');
  name.type = 'text';
  name.maxLength = 30;
  name.value = presetName;
  name.placeholder = tr('프리셋 이름', 'Preset name');
  name.setAttribute('aria-label', name.placeholder);
  name.addEventListener('input', () => { presetName = name.value; });
  const save = element('button', 'primary', tr('현재 형식 저장', 'Save current format'));
  save.type = 'button';
  save.addEventListener('click', () => send('preset_save', { name: presetName }));
  tools.append(name, save,
    button(tr('불러오기', 'Load'), 'preset_load', {}, '', state.presetPick == null || state.busy),
    button(tr('선택 삭제', 'Remove selected'), 'preset_remove', {}, '', state.presetPick == null || state.busy),
    button(tr('기본 프리셋 복원', 'Restore built-in presets'), 'preset_restore', {}, 'quiet', state.busy)
  );
  main.append(grid, tools);
  if (state.presetStatus) main.append(element('p', 'info', state.presetStatus));
}
function renderContent() {
  const main = root('content');
  const scroll = main.scrollTop;
  main.replaceChildren();
  if (state.empty) main.append(element('p', 'info', tr('대회 정보를 불러오는 중이에요.', 'Loading competitions.')));
  else if (state.tab === 'calendar') calendarView(main);
  else if (state.tab === 'presets') presetView(main);
  else rulesView(main);
  main.scrollTop = scroll;
}
function render(next) {
  if (state?.name !== next.name || state?.tab !== next.tab) {
    picked = null;
    root('content').scrollTop = 0;
  }
  state = next;
  document.documentElement.lang = state.ko ? 'ko' : 'en';
  header();
  tabStrip();
  renderContent();
  renderFooter();
}
bridge?.addEventListener('message', event => render(event.data));
send('ready');
window.addEventListener('keydown', event => {
  if (event.key === 'Escape') {
    event.preventDefault();
    send('close');
  }
});
