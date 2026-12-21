'use strict';
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const img = (p) => (p ? '/lcu' + p : '');
const norm = (s) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
const mmss = (sec) => { sec = Math.max(0, Math.floor(sec)); return Math.floor(sec / 60) + ':' + String(sec % 60).padStart(2, '0'); };

let toastT;
function toast(msg) { const t = $('#toast'); t.textContent = msg; t.classList.add('on'); clearTimeout(toastT); toastT = setTimeout(() => t.classList.remove('on'), 2600); }

async function api(method, path, body) {
  const r = await fetch(path, { method, headers: body !== undefined ? { 'Content-Type': 'application/json' } : {}, body: body !== undefined ? JSON.stringify(body) : undefined });
  if (r.status === 401 && path !== '/api/login') { $('#login').classList.add('on'); throw new Error('auth'); }
  const t = await r.text();
  let d = null; try { d = t ? JSON.parse(t) : null; } catch {}
  if (!r.ok) throw new Error((d && d.message) || 'Error ' + r.status);
  return d;
}
const lcu = (m, p, b) => api(m, '/lcu' + p, b);
// runs an action and shows any error as a toast
async function act(fn, okMsg) { try { await fn(); if (okMsg) toast(okMsg); poll(true); return true; } catch (e) { if (e.message !== 'auth') toast(e.message); return false; } }

// ---------- login ----------
async function login() {
  try { await api('POST', '/api/login', { pin: $('#pin').value.trim() }); $('#login').classList.remove('on'); $('#loginErr').textContent = ''; poll(true); }
  catch (e) { $('#loginErr').textContent = e.message; }
}
$('#btnLogin').onclick = login;
$('#pin').onkeydown = (e) => { if (e.key === 'Enter') login(); };

// ---------- static client data ----------
let DATA = null, loadingData = false;
async function loadData() {
  if (DATA || loadingData) return;
  loadingData = true;
  try {
    const [champs, spells, perks, styles] = await Promise.all([
      lcu('GET', '/lol-game-data/assets/v1/champion-summary.json'),
      lcu('GET', '/lol-game-data/assets/v1/summoner-spells.json'),
      lcu('GET', '/lol-perks/v1/perks'),
      lcu('GET', '/lol-perks/v1/styles'),
    ]);
    const list = champs.filter((c) => c.id > 0 && c.id < 10000) // higher ids are mode-specific duplicates.sort((a, b) => a.name.localeCompare(b.name));
    DATA = {
      champs: list, champ: Object.fromEntries(list.map((c) => [c.id, c])),
      spells, spell: Object.fromEntries(spells.map((s) => [s.id, s])),
      perk: Object.fromEntries(perks.map((p) => [p.id, p])),
      styles, style: Object.fromEntries(styles.map((s) => [s.id, s])),
    };
    buildGrid();
  } catch {} finally { loadingData = false; }
}
const champIcon = (id) => (id > 0 ? img('/lol-game-data/assets/v1/champion-icons/' + id + '.png') : '');
const champName = (id) => (DATA && DATA.champ[id] ? DATA.champ[id].name : '');

// ---------- state loop ----------
let S = { connected: false }, lastPhase = null, tab = 'match', pollT = null, polling = false, serverDown = false;
async function poll(now) {
  clearTimeout(pollT);
  if (polling) { if (now) pollT = setTimeout(() => poll(true), 150); return; }
  polling = true;
  try { S = await api('GET', '/api/state'); serverDown = false; }
  catch (e) { if (e.message !== 'auth') { S = { connected: false }; serverDown = true; } }
  polling = false;
  render();
  pollT = setTimeout(poll, document.hidden ? 4000 : 1000);
}
document.addEventListener('visibilitychange', () => { if (!document.hidden) poll(true); });

function show(id) {
  document.querySelectorAll('.view').forEach((v) => v.classList.toggle('on', v.id === id));
  if (id !== 'cs') $('#lockBar').classList.remove('on');
}
function setTab(t) {
  tab = t;
  $('#tabMatch').classList.toggle('on', t === 'match');
  $('#tabRunes').classList.toggle('on', t === 'runes');
  if (t === 'runes') loadRunes();
  render();
}
$('#tabMatch').onclick = () => setTab('match');
$('#tabRunes').onclick = () => setTab('runes');
$('#goRunes').onclick = () => setTab('runes');

let audioCtx = null;
document.addEventListener('pointerdown', () => { try { audioCtx = audioCtx || new (window.AudioContext || window.webkitAudioContext)(); } catch {} }, { once: true });
function alertUser(pattern) {
  try { navigator.vibrate && navigator.vibrate(pattern); } catch {}
  try {
    if (!audioCtx) return;
    const o = audioCtx.createOscillator(), g = audioCtx.createGain();
    o.frequency.value = 880; g.gain.value = 0.15; o.connect(g); g.connect(audioCtx.destination);
    o.start(); o.stop(audioCtx.currentTime + 0.35);
  } catch {}
}

const QUEUES = { 400: 'Normal Draft', 420: 'Ranked Solo/Duo', 440: 'Ranked Flex', 450: 'ARAM', 480: 'Swiftplay' };
const POS = { TOP: 'Top', JUNGLE: 'Jungle', MIDDLE: 'Mid', BOTTOM: 'Bot', UTILITY: 'Support', FILL: 'Fill', UNSELECTED: '—' };

function render() {
  $('#dot').classList.toggle('on', !!S.connected);
  if (document.activeElement !== $('#auto')) $('#auto').checked = !!S.autoAccept;
  if (!S.connected) {
    $('#offMsg').textContent = serverDown ? "Can't reach the server on your PC." : 'Open League of Legends on your PC.';
    lastPhase = null; return show('off');
  }
  loadData();
  const ph = S.phase;
  if (ph !== lastPhase) {
    if (ph === 'ReadyCheck') { setTabQuiet('match'); alertUser([300, 150, 300, 150, 300]); }
    if (ph === 'ChampSelect') { setTabQuiet('match'); csReset(); }
    lastPhase = ph;
  }
  if (tab === 'runes') { show('runes'); return; }
  if (ph === 'Lobby') return renderLobby();
  if (ph === 'Matchmaking') return renderQueue();
  if (ph === 'ReadyCheck') return renderReady();
  if (ph === 'ChampSelect') return renderCS();
  if (ph === 'None') return show('idle');
  if (ph === 'EndOfGame' || ph === 'PreEndOfGame' || ph === 'WaitingForStats') return show('end');
  $('#gameMsg').textContent = ph === 'InProgress' ? 'Game in progress' : ph === 'GameStart' ? 'Game starting…' : ph === 'Reconnect' ? 'Reconnect available on your PC' : ph;
  show('game');
}
function setTabQuiet(t) { tab = t; $('#tabMatch').classList.toggle('on', t === 'match'); $('#tabRunes').classList.toggle('on', t === 'runes'); }

$('#auto').onchange = (e) => act(() => api('POST', '/api/settings', { autoAccept: e.target.checked }), e.target.checked ? 'Auto accept on' : 'Auto accept off');

// ---------- lobby / queue / ready check ----------
$('#queues').innerHTML = [420, 440, 400, 480, 450].map((q) => `<button data-q="${q}">${QUEUES[q]}</button>`).join('');
$('#queues').onclick = (e) => { const q = e.target.dataset.q; if (q) act(() => lcu('POST', '/lol-lobby/v2/lobby', { queueId: Number(q) })); };
const posOpts = ['TOP', 'JUNGLE', 'MIDDLE', 'BOTTOM', 'UTILITY', 'FILL', 'UNSELECTED'].map((p) => `<option value="${p}">${POS[p]}</option>`).join('');
$('#pos1').innerHTML = posOpts; $('#pos2').innerHTML = posOpts;
const sendPos = () => act(() => lcu('PUT', '/lol-lobby/v2/lobby/members/localMember/position-preferences', { firstPreference: $('#pos1').value, secondPreference: $('#pos2').value }));
$('#pos1').onchange = sendPos; $('#pos2').onchange = sendPos;
$('#btnSearch').onclick = () => act(() => lcu('POST', '/lol-lobby/v2/lobby/matchmaking/search'));
$('#btnLeave').onclick = () => act(() => lcu('DELETE', '/lol-lobby/v2/lobby'));
$('#btnCancel').onclick = () => act(() => lcu('DELETE', '/lol-lobby/v2/lobby/matchmaking/search'));
$('#accept').onclick = () => act(() => lcu('POST', '/lol-matchmaking/v1/ready-check/accept'));
$('#decline').onclick = () => act(() => lcu('POST', '/lol-matchmaking/v1/ready-check/decline'));
$('#btnAgain').onclick = () => act(() => lcu('POST', '/lol-lobby/v2/play-again'));

function renderLobby() {
  const l = S.lobby || {};
  $('#lobbyQ').textContent = QUEUES[l.queueId] || 'Queue ' + (l.queueId || '?');
  $('#posRow').style.display = l.showPos ? '' : 'none';
  if (document.activeElement !== $('#pos1')) $('#pos1').value = l.first || 'UNSELECTED';
  if (document.activeElement !== $('#pos2')) $('#pos2').value = l.second || 'UNSELECTED';
  $('#btnSearch').disabled = !l.isLeader;
  $('#lobbyNote').textContent = !l.isLeader ? 'Only the lobby leader can start the queue.' : l.members > 1 ? l.members + ' players in the lobby' : '';
  show('lobby');
}
function renderQueue() {
  const s = S.search || {};
  $('#qTime').textContent = mmss(s.timeInQueue || 0);
  $('#qEst').textContent = s.estimatedQueueTime ? 'Estimated: ' + mmss(s.estimatedQueueTime) : '';
  show('queue');
}
function renderReady() {
  const r = S.readyCheck || {};
  const resp = r.playerResponse || 'None';
  $('#rcMsg').textContent = resp === 'Accepted' ? 'Accepted! Waiting for the others…' : resp === 'Declined' ? 'Declined' : 'Match found!';
  $('#accept').style.display = resp === 'None' ? '' : 'none';
  $('#decline').style.display = resp === 'None' ? '' : 'none';
  show('ready');
}

// ---------- champion select ----------
let cs = {};
function csReset() {
  cs = { override: null, lastActive: null, mode: 'CLASSIC', mapId: 11, teamsSig: '' };
  $('#search').value = ''; filterGrid();
  lcu('GET', '/lol-gameflow/v1/session').then((g) => {
    if (g && g.gameData && g.gameData.queue && g.gameData.queue.gameMode) cs.mode = g.gameData.queue.gameMode;
    if (g && g.map && g.map.id) cs.mapId = g.map.id;
  }).catch(() => {});
}
function buildGrid() {
  $('#grid').innerHTML = DATA.champs.map((c) => `<button class="ch" data-id="${c.id}" data-n="${esc(norm(c.name))}"><img loading="lazy" src="${champIcon(c.id)}" alt=""><span>${esc(c.name)}</span></button>`).join('');
}
function filterGrid() {
  const q = norm($('#search').value.trim());
  document.querySelectorAll('#grid .ch').forEach((b) => b.classList.toggle('hide', !!q && !b.dataset.n.includes(q)));
}
$('#search').oninput = filterGrid;

function csInfo() {
  const ss = S.session;
  if (!ss) return null;
  const me = ss.localPlayerCellId;
  const acts = (ss.actions || []).flat();
  const mine = acts.filter((a) => a.actorCellId === me);
  const active = mine.find((a) => a.isInProgress && !a.completed) || null;
  const target = active || mine.find((a) => a.type === 'pick' && !a.completed) || null;
  const self = (ss.myTeam || []).find((p) => p.cellId === me) || {};
  let sel = target ? target.championId : 0;
  if (target && cs.override && cs.override.actionId === target.id) sel = cs.override.champ;
  return { ss, me, acts, active, target, self, sel };
}

$('#grid').onclick = (e) => {
  const b = e.target.closest('.ch'); if (!b) return;
  const i = csInfo(); if (!i || !i.target) return;
  const champ = Number(b.dataset.id);
  cs.override = { actionId: i.target.id, champ };
  renderCS();
  lcu('PATCH', '/lol-champ-select/v1/session/actions/' + i.target.id, { championId: champ }).catch((err) => toast(err.message));
};
// Lock in the ban/pick. The LCU accepts this in more than one way depending on the
// client version and phase, so try each until one works.
async function lockIn(id, champ) {
  const base = '/lol-champ-select/v1/session/actions/' + id;
  const ways = [
    () => lcu('PATCH', base, { championId: champ, completed: true }),
    async () => { await lcu('PATCH', base, { championId: champ }); await lcu('POST', base + '/complete'); },
    () => lcu('POST', base + '/complete'),
  ];
  let last;
  for (const way of ways) {
    try { await way(); } catch (e) { last = e; if (e.message === 'auth') throw e; }
    // the client answers "ok" even when it drops the request, so check the real state
    for (let n = 0; n < 5; n++) {
      await new Promise((r) => setTimeout(r, 350));
      const s = await api('GET', '/api/state');
      const a = s.session && (s.session.actions || []).flat().find((x) => x.id === id);
      if (!a || a.completed) return;
    }
  }
  throw last || new Error('The client did not confirm the action');
}
$('#lock').onclick = async () => {
  const i = csInfo(); if (!i || !i.active || !i.sel) return;
  const id = i.active.id, champ = i.sel, isBan = i.active.type === 'ban';
  $('#lock').disabled = true;
  $('#lock').textContent = isBan ? 'Banning…' : 'Locking in…';
  cs.locking = true;
  await act(() => lockIn(id, champ), (isBan ? 'Banned: ' : 'Locked in: ') + champName(champ));
  cs.locking = false;
};

function renderCS() {
  show('cs');
  const i = csInfo();
  if (!i) { $('#csMsg').textContent = 'Loading champion select…'; return; }
  const { ss, me, acts, active, target, self, sel } = i;
  const tphase = (ss.timer || {}).phase;
  const msg = active ? (active.type === 'ban' ? 'Your turn to BAN' : 'Your turn to PICK')
    : tphase === 'PLANNING' ? 'Declare your intent'
    : tphase === 'FINALIZATION' ? 'Finalization: adjust spells and runes'
    : tphase === 'GAME_STARTING' ? 'Game starting…' : 'Waiting for the others…';
  $('#csMsg').textContent = msg;
  $('#csMsg').classList.toggle('turn', !!active);
  $('#csTime').textContent = Math.ceil((S.timeLeft || 0) / 1000);
  if (active && cs.lastActive !== active.id) { cs.lastActive = active.id; alertUser([200, 100, 200]); }

  // teams and bans
  const actingCells = new Set(acts.filter((a) => a.isInProgress && !a.completed).map((a) => a.actorCellId));
  const swaps = swapList(ss);
  const reqCells = new Set(swaps.filter((x) => x.state === 'RECEIVED' || x.state === 'SENT').map((x) => x.cellId));
  renderSwapBar(swaps);
  const slot = (p, ally) => {
    const id = p.championId || p.championPickIntent || 0;
    const cls = ['slot', ally && reqCells.has(p.cellId) ? 'req' : '', p.cellId === me ? 'me' : '', !p.championId && p.championPickIntent ? 'intent' : '', actingCells.has(p.cellId) ? 'acting' : ''].join(' ');
    const label = ally ? (POS[(p.assignedPosition || '').toUpperCase()] || champName(id) || '') : champName(id);
    return `<div class="${cls}" ${ally ? `data-cell="${p.cellId}"` : ''}><div class="ic" style="${id ? `background-image:url('${champIcon(id)}')` : ''}"></div><div class="nm">${esc(label)}</div></div>`;
  };
  const bans = acts.filter((a) => a.type === 'ban' && a.completed && a.championId > 0);
  const banIcons = (ally) => bans.filter((a) => !!a.isAllyAction === ally).map((a) => `<i style="background-image:url('${champIcon(a.championId)}')"></i>`).join('');
  const html = `<div class="lbl">Your team <span style="text-transform:none;letter-spacing:0">(tap an ally to swap)</span></div><div class="team">${(ss.myTeam || []).map((p) => slot(p, true)).join('')}</div>
    <div class="lbl">Enemies</div><div class="team">${(ss.theirTeam || []).map((p) => slot(p, false)).join('')}</div>
    ${bans.length ? `<div class="bans"><span class="lbl">Bans</span>${banIcons(true)}<span class="sep"></span>${banIcons(false)}</div>` : ''}`;
  if (html !== cs.teamsSig) { cs.teamsSig = html; $('#teams').innerHTML = html; }

  // spells
  const spBg = (id) => (DATA && DATA.spell[id] ? `url('${img(DATA.spell[id].iconPath)}')` : '');
  $('#sp1').style.backgroundImage = spBg(self.spell1Id);
  $('#sp2').style.backgroundImage = spBg(self.spell2Id);

  // champion grid
  const mode = target ? target.type : null;
  $('#grid').style.display = mode ? '' : 'none';
  $('#search').style.display = mode ? '' : 'none';
  if (mode) {
    const rawAllowed = ((mode === 'ban' ? S.bannable : S.pickable) || []).filter((x) => x > 0);
    const allowed = rawAllowed.length ? new Set(rawAllowed) : null; // empty list: block nothing
    const taken = new Set(acts.filter((a) => a.completed && a.championId > 0 && (a.type === 'ban' || a.type === 'pick')).map((a) => a.championId));
    document.querySelectorAll('#grid .ch').forEach((b) => {
      const id = Number(b.dataset.id);
      b.classList.toggle('off', (allowed && !allowed.has(id)) || taken.has(id));
      b.classList.toggle('sel', id === sel);
    });
  }
  const lb = $('#lockBar');
  lb.classList.toggle('on', !!active);
  if (active && !cs.locking) {
    $('#lock').textContent = sel ? (active.type === 'ban' ? 'BAN ' : 'LOCK IN ') + champName(sel).toUpperCase() : active.type === 'ban' ? 'Choose who to ban' : 'Choose a champion';
    $('#lock').disabled = !sel;
    $('#lock').className = active.type === 'ban' ? 'bad' : 'pri';
  }
}

// swaps (position, pick order, champion)
const SWAP = {
  pos: { path: 'position-swaps', key: 'positionSwaps', name: 'position' },
  order: { path: 'pick-order-swaps', key: 'pickOrderSwaps', name: 'pick order' },
  trade: { path: 'champion-swaps', key: 'trades', name: 'champion' },
};
const swapList = (ss) => Object.entries(SWAP).flatMap(([kind, k]) => (ss[k.key] || []).map((x) => ({ ...x, kind })));
const swapDo = (kind, id, verb, okMsg) => act(() => lcu('POST', '/lol-champ-select/v1/session/' + SWAP[kind].path + '/' + id + '/' + verb), okMsg);
function allyLabel(ss, cellId) {
  const p = (ss.myTeam || []).find((x) => x.cellId === cellId) || {};
  return champName(p.championId || p.championPickIntent) || POS[(p.assignedPosition || '').toUpperCase()] || 'ally';
}
function renderSwapBar(swaps) {
  const bar = $('#swapBar'), ss = S.session;
  const inc = swaps.find((x) => x.state === 'RECEIVED'), out = swaps.find((x) => x.state === 'SENT');
  let html = '';
  if (inc) html = `<span><b>${esc(allyLabel(ss, inc.cellId))}</b> wants to swap ${SWAP[inc.kind].name}</span><button class="ok" data-a="accept" data-kind="${inc.kind}" data-id="${inc.id}">Accept</button><button class="ghost" data-a="decline" data-kind="${inc.kind}" data-id="${inc.id}">No</button>`;
  else if (out) html = `<span>${SWAP[out.kind].name} swap request sent to <b>${esc(allyLabel(ss, out.cellId))}</b></span><button class="ghost" data-a="cancel" data-kind="${out.kind}" data-id="${out.id}">Cancel</button>`;
  const sig = inc ? 'i' + inc.kind + inc.id : out ? 'o' + out.kind + out.id : '';
  if (sig !== cs.swapSig) { if (inc) alertUser([200, 100, 200]); cs.swapSig = sig; bar.innerHTML = html; bar.classList.toggle('on', !!html); }
}
$('#swapBar').onclick = (e) => { const b = e.target.closest('button'); if (b) swapDo(b.dataset.kind, b.dataset.id, b.dataset.a); };
$('#teams').onclick = (e) => {
  const el = e.target.closest('[data-cell]'); if (!el || !S.session) return;
  const cell = Number(el.dataset.cell), ss = S.session;
  if (cell === ss.localPlayerCellId) return;
  const opts = swapList(ss).filter((x) => x.cellId === cell && x.state === 'AVAILABLE');
  $('#sheetIn').innerHTML = `<div class="lbl">Swap with ${esc(allyLabel(ss, cell))}</div>` +
    (opts.length ? opts.map((x) => `<button class="opt" data-kind="${x.kind}" data-id="${x.id}">Request ${SWAP[x.kind].name} swap</button>`).join('') : '<div class="mut" style="margin-top:10px">No swap available with this player right now.</div>');
  $('#sheet').classList.add('on');
  $('#sheetIn').onclick = (ev) => {
    const b = ev.target.closest('.opt'); if (!b) return;
    $('#sheet').classList.remove('on');
    swapDo(b.dataset.kind, b.dataset.id, 'request', 'Request sent');
  };
};

// summoner spells
function openSpells(slotN) {
  const i = csInfo(); if (!i || !DATA) return;
  const cur = [i.self.spell1Id, i.self.spell2Id];
  let list = DATA.spells.filter((s) => (s.gameModes || []).includes(cs.mode));
  if (!list.length) list = DATA.spells.filter((s) => (s.gameModes || []).includes('CLASSIC'));
  list.sort((a, b) => a.name.localeCompare(b.name));
  $('#sheetIn').innerHTML = `<div class="lbl">Spell ${slotN + 1}</div><div class="spgrid">` +
    list.map((s) => `<button class="sp ${s.id === cur[slotN] ? 'on' : ''}" data-id="${s.id}"><img src="${img(s.iconPath)}" alt="">${esc(s.name)}</button>`).join('') + '</div>';
  $('#sheet').classList.add('on');
  $('#sheetIn').onclick = (e) => {
    const b = e.target.closest('.sp'); if (!b) return;
    const id = Number(b.dataset.id), next = cur.slice();
    if (next[1 - slotN] === id) next[1 - slotN] = cur[slotN]; // already in the other slot: swap them
    next[slotN] = id;
    $('#sheet').classList.remove('on');
    act(() => lcu('PATCH', '/lol-champ-select/v1/session/my-selection', { spell1Id: next[0], spell2Id: next[1] }));
  };
}
$('#sp1').onclick = () => openSpells(0);
$('#sp2').onclick = () => openSpells(1);
$('#sheet').onclick = (e) => { if (e.target.id === 'sheet') $('#sheet').classList.remove('on'); };

// ---------- runes ----------
let R = { pages: [], cur: null, draft: null, recs: null };
const splash = (styleId) => ((DATA.style[styleId] || {}).slots || []).filter((s) => s.type === 'kMixedRegularSplashable');
const slotsOf = (styleId, type) => ((DATA.style[styleId] || {}).slots || []).filter((s) => s.type === type);

function draftFrom(primaryStyleId, subStyleId, ids) {
  ids = ids || [];
  const sub = splash(subStyleId);
  const sec = [ids[4], ids[5]].map((id) => ({ id, row: sub.findIndex((s) => s.perks.includes(id)) })).filter((x) => x.row >= 0);
  return { ps: primaryStyleId, ss: subStyleId, prim: [0, 1, 2, 3].map((k) => ids[k] || 0), sec, stats: [6, 7, 8].map((k) => ids[k] || 0) };
}
function draftIds(d) {
  const sec = d.sec.slice().sort((a, b) => a.row - b.row).map((x) => x.id);
  return [...d.prim, ...sec, ...d.stats];
}
const draftOk = (d) => d && d.ps && d.ss && d.prim.every(Boolean) && d.sec.length === 2 && d.stats.every(Boolean);

async function loadRunes() {
  try {
    await loadData();
    if (!DATA) return;
    const pages = await lcu('GET', '/lol-perks/v1/pages');
    R.pages = pages.filter((p) => p.isValid !== false || p.isEditable);
    R.cur = R.pages.find((p) => p.current) || null;
    R.draft = R.cur ? draftFrom(R.cur.primaryStyleId, R.cur.subStyleId, R.cur.selectedPerkIds) : null;
    R.recs = null;
    renderRunes();
  } catch (e) { if (e.message !== 'auth') toast(e.message); }
}

function renderRunes() {
  $('#pages').innerHTML = R.pages.map((p) => `<button class="chip ${p.current ? 'on' : ''}" data-id="${p.id}">${esc(p.name)}</button>`).join('');
  const i = S.phase === 'ChampSelect' ? csInfo() : null;
  const champ = i ? i.self.championId || i.self.championPickIntent || i.sel || 0 : 0;
  let rec = '';
  if (champ) {
    rec = `<div class="sec"><h3>Recommended for ${esc(champName(champ))}${R.cur ? ` (tap to overwrite "${esc(R.cur.name)}")` : ''}</h3>`;
    if (!R.recs || R.recs.champ !== champ) rec += `<button class="ghost" id="loadRecs" data-c="${champ}" style="width:100%">Show recommended runes</button>`;
    else rec += R.recs.list.map((p, n) => `<button class="rec" data-n="${n}">` + p.perks.map((id, k) => `<img class="${k === 0 ? 'k' : ''}" src="${img((DATA.perk[id] || {}).iconPath)}" alt="">`).join('') + '</button>').join('') || '<div class="mut small">No recommendations.</div>';
    rec += '</div>';
  }
  $('#recBox').innerHTML = rec;
  renderEditor();
}

function renderEditor() {
  const d = R.draft;
  if (!d || !R.cur) { $('#editor').innerHTML = '<div class="mut" style="padding:20px;text-align:center">No rune page selected.</div>'; $('#saveRunes').style.display = 'none'; return; }
  const pk = (id, on, attrs, cls) => `<button class="rk ${cls || ''} ${on ? 'on' : ''}" ${attrs} data-name="${esc((DATA.perk[id] || {}).name || '')}"><img src="${img((DATA.perk[id] || {}).iconPath)}" alt=""></button>`;
  const st = (s, on, k) => `<button class="rk ${on ? 'on' : ''}" data-k="${k}" data-v="${s.id}" data-name="${esc(s.name)}"><img src="${img(s.iconPath)}" alt=""></button>`;
  let h = `<div class="sec"><h3>Primary</h3><div class="rrow">${DATA.styles.map((s) => st(s, s.id === d.ps, 'ps')).join('')}</div>`;
  const pstyle = DATA.style[d.ps];
  if (pstyle) {
    const rows = [...slotsOf(d.ps, 'kKeyStone'), ...splash(d.ps)];
    h += rows.map((s, r) => `<div class="rrow">${s.perks.map((id) => pk(id, d.prim[r] === id, `data-k="p" data-r="${r}" data-v="${id}"`, r === 0 ? 'key' : '')).join('')}</div>`).join('');
  }
  h += `</div><div class="sec"><h3>Secondary (pick 2)</h3><div class="rrow">${DATA.styles.filter((s) => s.id !== d.ps).map((s) => st(s, s.id === d.ss, 'ss')).join('')}</div>`;
  h += splash(d.ss).map((s, r) => `<div class="rrow">${s.perks.map((id) => pk(id, d.sec.some((x) => x.row === r && x.id === id), `data-k="s" data-r="${r}" data-v="${id}"`)).join('')}</div>`).join('');
  h += '</div><div class="sec"><h3>Shards</h3>';
  h += slotsOf(d.ps, 'kStatMod').map((s, r) => `<div class="rrow">${s.perks.map((id) => pk(id, d.stats[r] === id, `data-k="st" data-r="${r}" data-v="${id}"`, 'stat')).join('')}</div>`).join('');
  h += '</div>';
  $('#editor').innerHTML = h;
  const b = $('#saveRunes');
  b.style.display = '';
  b.disabled = !draftOk(d) || !R.cur.isEditable;
  b.textContent = !R.cur.isEditable ? 'Page is not editable' : draftOk(d) ? `Save to "${R.cur.name}"` : 'Fill in every rune';
}

$('#editor').onclick = (e) => {
  const b = e.target.closest('.rk'); if (!b) return;
  const d = R.draft, k = b.dataset.k, v = Number(b.dataset.v), r = Number(b.dataset.r);
  $('#rname').textContent = b.dataset.name || '';
  if (k === 'ps' && v !== d.ps) {
    d.ps = v; d.prim = [0, 0, 0, 0];
    if (d.ss === v) { d.ss = DATA.styles.find((s) => s.id !== v).id; d.sec = []; }
    const rows = slotsOf(v, 'kStatMod'); d.stats = d.stats.map((id, n) => (rows[n] && rows[n].perks.includes(id) ? id : 0));
  } else if (k === 'ss' && v !== d.ss) { d.ss = v; d.sec = []; }
  else if (k === 'p') d.prim[r] = v;
  else if (k === 'st') d.stats[r] = v;
  else if (k === 's') {
    const same = d.sec.find((x) => x.row === r);
    if (same) same.id = v; else { if (d.sec.length >= 2) d.sec.shift(); d.sec.push({ row: r, id: v }); }
  }
  renderEditor();
};

$('#pages').onclick = (e) => {
  const b = e.target.closest('.chip'); if (!b) return;
  act(async () => { await lcu('PUT', '/lol-perks/v1/currentpage', Number(b.dataset.id)); await loadRunes(); }, 'Page selected');
};

async function saveRunes() {
  const d = R.draft, p = R.cur;
  if (!draftOk(d) || !p || !p.isEditable) return;
  await act(async () => {
    await lcu('PUT', '/lol-perks/v1/pages/' + p.id, { id: p.id, name: p.name, order: p.order, current: true, primaryStyleId: d.ps, subStyleId: d.ss, selectedPerkIds: draftIds(d) });
    await loadRunes();
  }, 'Runes saved');
}
$('#saveRunes').onclick = saveRunes;

$('#recBox').onclick = async (e) => {
  const lb = e.target.closest('#loadRecs');
  if (lb) {
    const champ = Number(lb.dataset.c), i = csInfo();
    const pos = (i && (i.self.assignedPosition || '').toUpperCase()) || 'NONE';
    try {
      const list = await lcu('GET', `/lol-perks/v1/recommended-pages/champion/${champ}/position/${pos}/map/${cs.mapId || 11}`);
      R.recs = { champ, list: (list || []).map((p) => ({ ps: p.primaryPerkStyleId, ss: p.secondaryPerkStyleId, perks: (p.perks || []).map((x) => (typeof x === 'object' ? x.id : x)) })) };
      renderRunes();
    } catch (err) { toast(err.message); }
    return;
  }
  const rb = e.target.closest('.rec');
  if (rb && R.recs) {
    const p = R.recs.list[Number(rb.dataset.n)];
    if (!R.cur) return toast('No rune page selected');
    if (!R.cur.isEditable) return toast('Select an editable page first');
    R.draft = draftFrom(p.ps, p.ss, p.perks);
    renderEditor();
    if (draftOk(R.draft)) saveRunes(); else toast('Incomplete recommendation: adjust and save');
  }
};

// opened from the QR code: the PIN comes in the address (#pin=123456)
const qrPin = /^#pin=(\d+)$/.exec(location.hash);
if (qrPin) { history.replaceState(null, '', location.pathname); $('#pin').value = qrPin[1]; login(); }
else poll(true);
