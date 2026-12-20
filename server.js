'use strict';
// LoL Remote: local server that serves a phone-friendly web UI
// and forwards commands to the League client's local API (LCU).
const http = require('http');
const https = require('https');
const fs = require('fs');
const path = require('path');
const os = require('os');
const crypto = require('crypto');
const { execFile } = require('child_process');

const DIR = __dirname;
const CFG_PATH = path.join(DIR, 'config.json');

let cfg = {
  port: 8765,
  pin: String(crypto.randomInt(0, 1000000)).padStart(6, '0'),
  secret: crypto.randomBytes(24).toString('hex'),
  autoAccept: false,
  leaguePath: '',
};
try { cfg = { ...cfg, ...JSON.parse(fs.readFileSync(CFG_PATH, 'utf8')) }; } catch {}
const saveCfg = () => fs.writeFileSync(CFG_PATH, JSON.stringify(cfg, null, 2));
saveCfg();

// ---------- League client (LCU) connection ----------
const lockDirs = new Set(
  [cfg.leaguePath, ...['C', 'D', 'E', 'F'].map((d) => `${d}:\\Riot Games\\League of Legends`)].filter(Boolean)
);
let creds = null;
let lastProcLookup = 0;
const agent = new https.Agent({ keepAlive: true, rejectUnauthorized: false });

function readLock() {
  for (const d of lockDirs) {
    try {
      const p = fs.readFileSync(path.join(d, 'lockfile'), 'utf8').split(':');
      if (p.length >= 5) return { port: Number(p[2]), auth: 'Basic ' + Buffer.from('riot:' + p[3]).toString('base64') };
    } catch {}
  }
  return null;
}

function findViaProcess() {
  return new Promise((resolve) => {
    execFile(
      'powershell.exe',
      ['-NoProfile', '-Command', '(Get-Process LeagueClientUx -ErrorAction SilentlyContinue | Select-Object -First 1).Path'],
      { timeout: 8000, windowsHide: true },
      (err, out) => {
        const p = String(out || '').trim();
        if (p) lockDirs.add(path.dirname(p));
        resolve();
      }
    );
  });
}

async function getCreds() {
  if (creds) return creds;
  creds = readLock();
  if (!creds && Date.now() - lastProcLookup > 5000) {
    lastProcLookup = Date.now();
    await findViaProcess();
    creds = readLock();
  }
  return creds;
}

async function lcu(method, urlPath, body) {
  const c = await getCreds();
  if (!c) return { status: 503, headers: {}, buf: Buffer.from('{"message":"League client not found"}') };
  return new Promise((resolve) => {
    const data = body && body.length ? body : null;
    const headers = { Authorization: c.auth, Accept: 'application/json' };
    if (data) { headers['Content-Type'] = 'application/json'; headers['Content-Length'] = data.length; }
    const req = https.request({ host: '127.0.0.1', port: c.port, path: urlPath, method, headers, agent, timeout: 6000 }, (res) => {
      const chunks = [];
      res.on('data', (d) => chunks.push(d));
      res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, buf: Buffer.concat(chunks) }));
    });
    req.on('timeout', () => req.destroy(new Error('timeout')));
    req.on('error', () => {
      creds = null; // client closed or restarted: re-read the lockfile next time
      resolve({ status: 503, headers: {}, buf: Buffer.from('{"message":"No response from the League client"}') });
    });
    if (data) req.write(data);
    req.end();
  });
}

async function lcuJson(method, urlPath, body) {
  const r = await lcu(method, urlPath, body ? Buffer.from(JSON.stringify(body)) : null);
  if (r.status < 200 || r.status >= 300) return null;
  try { return r.buf.length ? JSON.parse(r.buf.toString('utf8')) : {}; } catch { return null; }
}

// ---------- aggregated state ----------
let stateCache = { at: 0, promise: null };

async function buildState() {
  const base = { connected: false, autoAccept: cfg.autoAccept };
  if (!(await getCreds())) return base;
  const phase = await lcuJson('GET', '/lol-gameflow/v1/gameflow-phase');
  if (typeof phase !== 'string') return base;
  const s = { ...base, connected: true, phase };
  if (phase === 'Lobby') {
    const l = await lcuJson('GET', '/lol-lobby/v2/lobby');
    if (l && l.gameConfig) {
      const m = l.localMember || {};
      s.lobby = {
        queueId: l.gameConfig.queueId,
        showPos: !!l.gameConfig.showPositionSelector,
        canStart: !!l.canStartActivity,
        isLeader: !!m.isLeader,
        first: m.firstPositionPreference || 'UNSELECTED',
        second: m.secondPositionPreference || 'UNSELECTED',
        members: (l.members || []).length,
      };
    }
  } else if (phase === 'Matchmaking') {
    s.search = await lcuJson('GET', '/lol-matchmaking/v1/search');
  } else if (phase === 'ReadyCheck') {
    s.readyCheck = await lcuJson('GET', '/lol-matchmaking/v1/ready-check');
  } else if (phase === 'ChampSelect') {
    const [session, pickable, bannable] = await Promise.all([
      lcuJson('GET', '/lol-champ-select/v1/session'),
      lcuJson('GET', '/lol-champ-select/v1/pickable-champion-ids'),
      lcuJson('GET', '/lol-champ-select/v1/bannable-champion-ids'),
    ]);
    if (session) {
      const t = session.timer || {};
      s.session = session;
      s.timeLeft = Math.max(0, (t.adjustedTimeLeftInPhase || 0) - (Date.now() - (t.internalNowInEpochMs || Date.now())));
      s.pickable = pickable || [];
      s.bannable = bannable || [];
    }
  }
  return s;
}

function getState() {
  if (stateCache.promise && Date.now() - stateCache.at < 400) return stateCache.promise;
  stateCache = { at: Date.now(), promise: buildState().catch(() => ({ connected: false, autoAccept: cfg.autoAccept })) };
  return stateCache.promise;
}

// Auto accept runs here on the PC, so it works even with the phone locked.
setInterval(async () => {
  if (!cfg.autoAccept) return;
  const s = await getState();
  const rc = s.readyCheck;
  if (s.phase === 'ReadyCheck' && rc && rc.state === 'InProgress' && rc.playerResponse === 'None') {
    await lcu('POST', '/lol-matchmaking/v1/ready-check/accept');
    stateCache.at = 0;
  }
}, 1000);

// ---------- web server ----------
const ALLOWED = /^\/(lol-gameflow|lol-matchmaking|lol-champ-select|lol-perks|lol-lobby|lol-game-data\/assets)\//;
const assetCache = new Map();
const fails = new Map(); // ip -> { n, until }

const send = (res, status, body, headers = {}) => {
  const buf = Buffer.isBuffer(body) ? body : Buffer.from(typeof body === 'string' ? body : JSON.stringify(body));
  res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8', 'Content-Length': buf.length, 'Cache-Control': 'no-store', ...headers });
  res.end(buf);
};

const readBody = (req) =>
  new Promise((resolve, reject) => {
    const chunks = [];
    let n = 0;
    req.on('data', (d) => {
      n += d.length;
      if (n > 200000) { reject(new Error('body too large')); req.destroy(); } else chunks.push(d);
    });
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });

const safeEq = (a, b) => {
  const x = crypto.createHash('sha256').update(String(a)).digest();
  const y = crypto.createHash('sha256').update(String(b)).digest();
  return crypto.timingSafeEqual(x, y);
};

const authed = (req) => {
  const m = /(?:^|;\s*)lr=([a-f0-9]+)/.exec(req.headers.cookie || '');
  return !!m && safeEq(m[1], cfg.secret);
};

const server = http.createServer(async (req, res) => {
  try {
    const url = req.url || '/';
    const p = url.split('?')[0];
    const ip = req.socket.remoteAddress || '';

    if (req.method === 'GET' && (p === '/' || p === '/index.html')) {
      return send(res, 200, fs.readFileSync(path.join(DIR, 'public', 'index.html')), { 'Content-Type': 'text/html; charset=utf-8' });
    }

    if (req.method === 'POST' && p === '/api/login') {
      const f = fails.get(ip);
      if (f && f.until > Date.now()) return send(res, 429, { message: 'Too many attempts. Wait 1 minute.' });
      let pin = '';
      try { pin = String(JSON.parse((await readBody(req)).toString('utf8')).pin || ''); } catch {}
      if (!safeEq(pin, cfg.pin)) {
        const n = ((f && f.n) || 0) + 1;
        fails.set(ip, { n: n >= 5 ? 0 : n, until: n >= 5 ? Date.now() + 60000 : 0 });
        return send(res, 401, { message: 'Wrong PIN' });
      }
      fails.delete(ip);
      return send(res, 200, { ok: true }, { 'Set-Cookie': `lr=${cfg.secret}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000` });
    }

    if (!authed(req)) return send(res, 401, { message: 'Not authenticated' });

    if (req.method === 'GET' && p === '/api/state') return send(res, 200, await getState());

    if (req.method === 'POST' && p === '/api/settings') {
      const b = JSON.parse((await readBody(req)).toString('utf8') || '{}');
      if (typeof b.autoAccept === 'boolean') { cfg.autoAccept = b.autoAccept; saveCfg(); }
      return send(res, 200, { autoAccept: cfg.autoAccept });
    }

    if (url.startsWith('/lcu/')) {
      const target = url.slice(4);
      if (!ALLOWED.test(target) || target.includes('..')) return send(res, 403, { message: 'Path not allowed' });
      const isAsset = req.method === 'GET' && target.startsWith('/lol-game-data/assets/');
      if (isAsset && assetCache.has(target)) {
        const a = assetCache.get(target);
        return send(res, 200, a.buf, { 'Content-Type': a.type, 'Cache-Control': 'private, max-age=604800' });
      }
      const body = ['POST', 'PUT', 'PATCH'].includes(req.method) ? await readBody(req) : null;
      const r = await lcu(req.method, target, body);
      const type = r.headers['content-type'] || 'application/json; charset=utf-8';
      if (isAsset && r.status === 200) {
        if (assetCache.size > 1500) assetCache.clear();
        assetCache.set(target, { buf: r.buf, type });
        return send(res, 200, r.buf, { 'Content-Type': type, 'Cache-Control': 'private, max-age=604800' });
      }
      if (req.method !== 'GET') {
        stateCache.at = 0;
        // log every write so failures can be diagnosed from server.log
        console.log(new Date().toISOString(), req.method, target, body && body.length ? body.toString('utf8').slice(0, 200) : '', '->', r.status, r.buf.toString('utf8').slice(0, 300));
        // the LCU replies 204 to champ select writes even when it ignores them: log what actually happened
        const m = /^\/lol-champ-select\/v1\/session\/actions\/(\d+)/.exec(target);
        if (m) {
          setTimeout(async () => {
            const ss = await lcuJson('GET', '/lol-champ-select/v1/session');
            const a = ss && (ss.actions || []).flat().find((x) => String(x.id) === m[1]);
            console.log(new Date().toISOString(), '  action', m[1], 'is now', JSON.stringify(a || null), 'phase', ss && ss.timer && ss.timer.phase);
          }, 700);
        }
      }
      if (r.status === 204) { res.writeHead(204); return res.end(); }
      return send(res, r.status, r.buf, { 'Content-Type': type });
    }

    send(res, 404, { message: 'Not found' });
  } catch (e) {
    try { send(res, 500, { message: String((e && e.message) || e) }); } catch {}
  }
});

server.listen(cfg.port, '0.0.0.0', () => {
  const ips = Object.entries(os.networkInterfaces()).flatMap(([name, list]) =>
    (list || []).filter((i) => i.family === 'IPv4' && !i.internal).map((i) => ({ name, ip: i.address }))
  );
  console.log('\n  LoL Remote is running.\n');
  console.log('  Open on your phone (same Wi-Fi network, or Tailscale):');
  for (const i of ips) console.log(`    http://${i.ip}:${cfg.port}    (${i.name})`);
  console.log(`\n  PIN: ${cfg.pin}\n`);
  console.log('  Keep this window open. Press Ctrl+C to quit.\n');
});
