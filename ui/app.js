import { flow } from './flow.js';
import { recorder } from './record.js';

const T = window.__TAURI__;
const call = (cmd, args) => T ? T.core.invoke(cmd, args) : Promise.reject(cmd);
const $ = s => document.querySelector(s);

// h('button.btn', {onclick}, ...children). Text always goes in as text, never as HTML.
function h(sel, props, ...kids) {
  const [tag, ...cls] = sel.split('.');
  const e = document.createElement(tag || 'div');
  if (cls.length) e.className = cls.join(' ');
  for (const [k, v] of Object.entries(props || {})) {
    if (k in e && k !== 'role') e[k] = v; else if (v !== false && v != null) e.setAttribute(k, v);
  }
  e.append(...kids.flat().filter(k => k != null && k !== false));
  return e;
}
function icon(name) {
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  s.setAttribute('class', 'i'); s.setAttribute('aria-hidden', 'true');
  s.append(document.createElementNS(s.namespaceURI, 'use'));
  s.firstChild.setAttribute('href', '#i-' + name);
  return s;
}

const LANGS = { en: 'English', 'zh-CN': '简体中文', hi: 'हिन्दी', es: 'Español', ar: 'العربية', fr: 'Français', bn: 'বাংলা', pt: 'Português', ru: 'Русский', ur: 'اردو', id: 'Bahasa Indonesia', de: 'Deutsch', ja: '日本語', mr: 'मराठी', te: 'తెలుగు', tr: 'Türkçe', ta: 'தமிழ்', 'zh-TW': '繁體中文', vi: 'Tiếng Việt', fil: 'Filipino', ko: '한국어', fa: 'فارسی', ha: 'Hausa', sw: 'Kiswahili', jv: 'Basa Jawa', it: 'Italiano', pa: 'ਪੰਜਾਬੀ', gu: 'ગુજરાતી', th: 'ไทย', kn: 'ಕನ್ನಡ', am: 'አማርኛ', pl: 'Polski', uk: 'Українська', ml: 'മലയാളം', my: 'မြန်မာ', uz: 'Oʻzbekcha', ro: 'Română', nl: 'Nederlands', ms: 'Bahasa Melayu', az: 'Azərbaycanca' };
const RTL = ['ar', 'ur', 'fa'];

const REC = { v: 2, replay: 'always', seconds: 30, fps: 60, height: 0, quality: 'mid', notice: true, tick: true, sound: true, vol_sound: 100, mic: false, vol_mic: 100, mic_id: '', cursor: true, monitor: 0, key_clip: 'Alt+F8', key_rec: 'Alt+F7', key_shot: 'Alt+F6' };
const prefs = { lang: '', theme: 'slipstream', away: true, updates: true, steamclose: true, scale: 100, motion: true, counter: false, corner: 'tl', auto: true, power: true, lower: true, trim: true, ram: false, ram_at: 85, crash: true, start: false, tray: true, fav: [], hidden: [], ...await call('prefs_get').catch(() => null) };
prefs.rec = { ...REC, ...prefs.rec };
if (!LANGS[prefs.lang]) {
  prefs.lang = Object.keys(LANGS).find(l => navigator.language === l) || (/^zh-(HK|MO|Hant)/.test(navigator.language) && 'zh-TW') || Object.keys(LANGS).find(l => navigator.language.split('-')[0] === l.split('-')[0]) || 'en';
}
let en = {}, dict = {};
const t = (k, v = {}) => (dict[k] ?? en[k] ?? k).replace(/\{(\w)\}/g, (_, x) => v[x]);
const fmt = (n, o) => new Intl.NumberFormat(prefs.lang, o).format(n);
const bytes = b => b >= 2 ** 30 ? fmt(b / 2 ** 30, { maximumFractionDigits: 1, minimumFractionDigits: 1 }) + ' GB' : b >= 2 ** 20 ? fmt(Math.round(b / 2 ** 20)) + ' MB' : fmt(Math.ceil(b / 1024)) + ' KB';

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const LIVERIES = ['slipstream', 'radar', 'ember', 'titan'];
function look() {
  const d = document.documentElement;
  d.dataset.theme = LIVERIES.includes(prefs.theme) ? prefs.theme : LIVERIES[0];
  d.dataset.motion = prefs.motion ? 'on' : 'off';
  d.style.fontSize = prefs.scale * .16 + 'px';
  d.lang = prefs.lang; d.dir = RTL.includes(prefs.lang) ? 'rtl' : 'ltr';
}
// Saved one after another, so an older value never lands on top of a newer one. Resolves when the core knows it.
let saving = Promise.resolve();
async function setPref(k, v) {
  prefs[k] = v;
  const mine = saving = saving.then(() => call('prefs_set', { prefs })).then(ok => ok || toast(t('failed')), () => {});
  if (k === 'lang') await loadLang();
  look();
  if (k === 'lang') { chrome(); render(); }
  await mine;
}
async function loadLang() {
  // Languages without a file yet fall back to English.
  dict = await fetch(`lang/${prefs.lang}.json`).then(r => r.json()).catch(() => ({}));
  // The message above a game is shown while this page may be closed, so the core keeps its sentences.
  const say = Object.fromEntries(['clip', 'rec_on', 'rec_off', 'shot', 'empty', 'fail'].map(k => [k, dict['n_' + k] ?? en['n_' + k]]));
  if (JSON.stringify(say) !== JSON.stringify(prefs.say)) setPref('say', say);
}

// What helps inside the game. The first list leaves the picture alone, the second is a trade the player chooses.
const TIPS = v => [['t_reflex', { nvidia: 'v_reflex', amd: 'v_antilag', intel: 'v_xell' }[v] || 'on'], ['t_fps', 'v_fps'], ...(v === 'nvidia' ? [['t_nvpower', 'v_nvpower'], ['t_nvreplay', 'v_nvreplay']] : v === 'amd' ? [['t_nvreplay', 'v_amdreplay']] : [])];
const LOOKS = v => [['t_upscale', { nvidia: 'v_dlss', amd: 'v_fsr', intel: 'v_xess' }[v] || 'quality'], ['t_shadow', 'low'], ['t_rt', 'off'], ['t_blur', 'off']];
// Names for the settings Slipstream reads from game files.
const O = Object.entries({
  vsync: 'GstRender.VSyncMode VSync VSYNC vsync mat_vsync VerticalSyncEnabled WaitForVerticalSync enableVsync bUseVSync setting.mat_vsync setting.mat_vsync_mode vSync UseVsync Vsync', limit: 'GstRender.FrameRateLimit FPSLimit FrameRateCap GameFramerate maxFps maxFPS LimitFPS fps_max FrameRateLimit MaxFps EAresFloatSettingName::MaxFramerateAlways', latency: 'LatencyTweak2 setting.r_low_latency',
  shadow: 'entityShadows sg.ShadowQuality setting.videocfg_shadow_quality setting.shadow_enable ShadowQuality shadowQuality EAresBoolSettingName::ShadowsEnabled r_sun_shadow_quality DynamicShadows', farshadow: 'DistantShadowsQuality farShadowQuality',
  ao: 'setting.videocfg_ao_detail setting.ssao_enabled setting.r_ssao HBAO ssao SSAO effects.ao AmbientOcclusion', particle: 'GstRender.EffectsQuality EffectsQuality setting.videocfg_particle_detail sg.EffectsQuality ParticleQuality', shader: 'setting.shaderquality sg.ShadingQuality ShaderQuality',
  texture: 'setting.videocfg_texture_detail sg.TextureQuality EAresIntSettingName::TextureQuality', aa: 'setting.msaa_samples sg.AntiAliasingQuality MSAA EAresIntSettingName::AntiAliasing', mode: 'PreferredFeatureLevel',
  gi: 'GstRender.LightingQuality sg.GlobalIlluminationQuality globalIlluminationQuality', reflect: 'sg.ReflectionQuality SSR ReflectionQuality reflectionQuality', post: 'GstRender.PostProcessQuality sg.PostProcessQuality PostFX', view: 'renderDistance sg.ViewDistanceQuality', foliage: 'sg.FoliageQuality', grass: 'bShowGrass GrassQuality r_grass_density GstRender.UndergrowthQuality setting.r_grass_quality',
  grassd: 'Distance', blur: 'bMotionBlur effects.motionblur MotionBlur', nanite: 'bUseNanite', material: 'EAresIntSettingName::MaterialQuality', detail: 'GstRender.MeshQuality EAresIntSettingName::DetailQuality', ui: 'EAresIntSettingName::UIQuality', bloom: 'EAresIntSettingName::BloomQuality effects.bloom Bloom', vignette: 'EAresBoolSettingName::VignetteEnabled',
  env: 'EnvironmentQuality GstRender.TerrainQuality', object: 'ObjectDrawDistanceScale', volume: 'setting.volumetric_lighting volumetricsQuality' }).reduce((m, [k, v]) => { for (const x of v.split(' ')) m[x] = k; return m; }, {});
const GUIDES = { 'valorant': 'gv_', 'counter-strike 2': 'gc_', 'fortnite': 'gf_', 'arma reforger': 'gr_' };
// Games whose physics or speed is tied to the frame rate. Raising their limit breaks them.
const FIXED = /^(the elder scrolls v: )?skyrim|^the elder scrolls (iii|iv: oblivion(?! rem))|^fallout( 3|: new vegas| new vegas| 4)|^dark souls|^elden ring|^sekiro|^nier: ?automata|san andreas$/i;
const optValue = (k, v) => k === 'mode' ? /es31/i.test(v) ? t('o_perf') : v : k === 'limit' ? +v ? fmt(Math.round(+v)) + ' FPS' : t('o_unlimited') : /^(true|=?on)$/i.test(v) ? t('on') : /^(false|none|off)$/i.test(v) || v === '0' && ['vsync', 'latency', 'ao', 'aa'].includes(k) ? t('off') : k === 'vsync' || k === 'latency' ? t('on') : k === 'aa' ? v + '×' : k === 'reflect' && v === '0' ? t('off')
  : k === 'grassd' ? v + ' m' : { low: t('low'), medium: t('lv_medium'), high: t('lv_high'), ultra: t('lv_ultra') }[v.replace(/^kSettingLevel_/, '').toLowerCase()] || (/^[0-3]$/.test(v) ? [t('low'), t('lv_medium'), t('lv_high'), t('lv_ultra')][v] : v);
let report = null; // what the PC is made of, read once
const pc = async () => report ??= await call('system_report').catch(() => null);

let games = [], boosted = null, busy = false, page = 'home', current = null, shelf = 'mine', section = 'appearance', tab = 'windows', stat = { used: 9.6 * 2 ** 30, total: 16 * 2 ** 30, cpu: 0, cached: 0 };
const N = 32, hist = [], load = [];

// ---- pieces ----
const sw = (on, set) => h('input', { type: 'checkbox', role: 'switch', checked: on, onchange: e => set(e.target.checked) });
const row = (title, desc, ...end) => h(end.some(e => e?.type === 'checkbox') ? 'label.row' : 'div.row', null, h('span', null, h('b', null, title), desc && h('small', null, desc)), ...end);
const btn = (text, ic, onclick, cls = '') => h('button.btn' + cls, { onclick }, ic && icon(ic), text);
const iconBtn = (label, ic, onclick) => h('button.btn.icon', { onclick, title: label, 'aria-label': label }, icon(ic));
function seg(opts, val, set, label) {
  const box = h('div.seg', { role: 'group', 'aria-label': label });
  for (const [k, text] of opts) box.append(h('button', { 'aria-pressed': String(k === val), onclick: e => {
    for (const b of box.children) b.setAttribute('aria-pressed', String(b === e.currentTarget));
    set(k);
  } }, text));
  return box;
}
const group = (title, ...rows) => h('section.group', null, h('h2', null, title), ...rows);
// What the app really did, newest first. Kept between openings.
let log = [];
try { log = JSON.parse(localStorage.log || '[]'); } catch { /* a damaged list just starts over */ }
function note(text) {
  log.unshift([Date.now(), text]); log.length = Math.min(log.length, 40);
  localStorage.log = JSON.stringify(log);
  const el = $('#log');
  if (el) { el.prepend(logLine(log[0])); el.children[24]?.remove(); fast(el.firstChild, { opacity: [0, 1], transform: ['translateX(-10px)', 'none'] }, { duration: 260 }); }
}
const logLine = ([at, text]) => h('li', null, h('time', null, new Date(at).toLocaleTimeString(prefs.lang, { hour: '2-digit', minute: '2-digit', second: '2-digit' })), h('span', null, text));
// Headings resolve out of noise, once, when a page opens or the state changes.
function decode(el) {
  const text = el.textContent;
  if (!prefs.motion || calm.matches || !text || /[^\p{Script=Latin}\p{P}\p{N}\p{Z}\p{S}]/u.test(text)) return;
  const id = el.run = (el.run || 0) + 1, t0 = performance.now(), noise = '01<>/\\[]#=+';
  el.setAttribute('aria-label', text);
  requestAnimationFrame(function step(now) {
    if (el.run !== id) return;
    const k = Math.min(1, (now - t0) / 420), done = Math.floor(k * text.length);
    el.textContent = k === 1 ? text : text.slice(0, done) + text.slice(done).replace(/\S/g, () => noise[Math.random() * noise.length | 0]);
    if (k < 1) requestAnimationFrame(step);
  });
}
const say = (el, text) => { if (el.dataset.v !== text) { const first = el.dataset.v == null; el.dataset.v = text; el.run = (el.run || 0) + 1; el.textContent = text; if (!first) decode(el); } };
// The four signs of every message: done, look at this, did not work, still working.
const sign = kind => h('span.sign', { 'aria-hidden': 'true' }, { good: () => icon('check'), bad: () => icon('close'), run: () => h('i.spin') }[kind]?.() ?? '!');
const SAD = ['failed', 'open_fail', 'refused', 'close_first', 'no_config', 'no_frames', 'up_failed', 'up_offline', 'rec_disk', 'rec_capture', 'rec_empty', 'rec_save', 'rec_missing', 'rec_pick_bad', 'rename_fail', 'point_fail', 'fix_part', 'key_need', 'key_used', 'pick_first', 'keep_one'];
let toastTimer;
function toast(text, kind = SAD.some(k => t(k) === text) ? 'bad' : 'good') {
  if (kind !== 'run') note(text);
  const el = $('#toast');
  el.dataset.kind = kind; el.replaceChildren(sign(kind), h('b', null, text));
  if (el.matches(':popover-open')) el.hidePopover();
  el.showPopover(); // the newest thing on the page, so an open dialog cannot cover it
  fast(el, { opacity: [0, 1], transform: ['translateY(2.5rem) scale(.96)', 'none'] }, { duration: 380 });
  clearTimeout(toastTimer); toastTimer = setTimeout(() => { const out = fast(el, { opacity: [1, 0], transform: ['none', 'translateY(1rem)'] }, { duration: 220 }); if (out) out.onfinish = () => el.hidePopover(); else el.hidePopover(); }, kind === 'good' ? 4500 : 7000);
}
// The outcome of a tool, big and in one place. `tell('run', …)` while it works, then what came out.
function result() {
  const el = h('div.result', { role: 'status', hidden: true });
  el.tell = (kind, title, detail) => {
    const was = el.dataset.kind + el.querySelector('b')?.textContent, text = h('span', null, h('b', null, title), detail && h('small', null, detail));
    el.hidden = !title; el.dataset.kind = kind;
    if (kind === 'run' && el.querySelector('.spin')) return el.lastChild.replaceWith(text); // the wheel keeps turning
    el.replaceChildren(sign(kind), text);
    if (kind === 'run' || was === kind + title) return;
    fast(el, { transform: ['scale(.97)', 'scale(1.015)', 'none'], opacity: [.3, 1, 1] }, { duration: 420 });
    fast(el.firstChild, { transform: ['scale(0) rotate(-50deg)', 'scale(1.25)', 'none'] }, { duration: 520 });
    if (el.isConnected) el.scrollIntoView({ block: 'nearest', behavior: prefs.motion ? 'smooth' : 'auto' });
  };
  return el;
}

const artCache = {};
function loadArt(id, kind, into) {
  const key = id + kind;
  (artCache[key] ??= call('art', { id, kind }).catch(() => null)).then(src => {
    if (src) into.append(h('img', { src: __TAURI__.core.convertFileSrc(src), alt: '', loading: 'lazy', decoding: 'async' }));
  });
}
const fast = (el, frames, o) => prefs.motion ? el.animate(frames, { easing: 'cubic-bezier(.22,1,.36,1)', ...o }) : null;
const touched = o => o.preset !== 'original' || o.smooth || o.priority || o.fso || o.gpu || !!o.args;
const gain = o => o.before && o.after ? o.after[0] / o.before[0] - 1 : null;
const percent = v => fmt(v, { style: 'percent', signDisplay: 'exceptZero' });
const REASON = { running: 'close_first', no_config: 'no_config', refused: 'refused', no_frames: 'no_frames', busy: 'fps_wait' };
// Reads back what really took effect, so the page never shows a change that did not happen.
async function sync(g) {
  const info = await call('game_info', { id: g.id }).catch(() => null);
  if (info) { g.opts = info.opts; redraw(g); }
  return info;
}
const library = () => games.filter(g => !prefs.hidden.includes(g.id))
  .sort((a, b) => prefs.fav.includes(b.id) - prefs.fav.includes(a.id));
const toggleIn = (k, id) => setPref(k, prefs[k].includes(id) ? prefs[k].filter(x => x !== id) : [...prefs[k], id]);

function card(g) {
  const art = h('span.art', null, h('span.name', null, g.name));
  loadArt(g.id, 'cover', art);
  const el = h('div.game', { 'data-id': g.id, oncontextmenu: e => { e.preventDefault(); e.stopPropagation(); openMenu(e, g); } },
    h('button.open', { onclick: () => openGame(g), 'aria-label': g.name }, art),
    h('button.quick', { onclick: () => play(g), title: t('play'), 'aria-label': `${t('play')}: ${g.name}` }, icon('play')),
    h('span.badges', null, prefs.fav.includes(g.id) && icon('star'), touched(g.opts) && icon('check')),
    gain(g.opts) != null && h('span.gain.num', null, t('fps_gain', { n: percent(gain(g.opts)) })),
    h('span.title', { title: g.name }, g.name));
  return el;
}
// Lift-off: the cover rushes in while each real stage is ticked off. It ends when the game is seen running.
async function play(g) {
  if (stat.running) { toast(t('close_first')); return; }
  const store = await call('store_of', { id: g.id }).catch(() => null), d = $('#sheet');
  const cover = h('span.art', null, h('span.name', null, g.name)); loadArt(g.id, 'cover', cover);
  const say = h('p', { role: 'status' }, '\u00a0'), dots = {}, stage = (k, text) => dots[k] = h('li', null, h('i'), text);
  const list = h('ol', null, store && stage('store', t(store[1] ? 'go_store_on' : 'go_store', { a: store[0] })), prefs.auto && g.opts.auto !== false && stage('boost', t('go_boost')), stage('game', t('go_game')));
  const rush = h('div.rush', { 'aria-hidden': 'true' }, Array.from({ length: 26 }, (_, i) => h('i', { style: `top:${(i * 37 + 11) % 100}%;width:${8 + i * 7 % 22}rem;animation-duration:${.45 + i * 13 % 9 / 10}s;animation-delay:-${i * 17 % 10 / 10}s;--c:var(${['--sky', '--mint', '--stripe'][i % 3]})` })));
  d.className = 'liftoff'; d.setAttribute('aria-label', g.name);
  d.replaceChildren(rush, h('div.pad0', null, cover, h('div', null, h('h2', null, g.name), list, say)), iconBtn(t('close'), 'close', () => d.close()));
  if (!d.open) d.showModal();
  fast(cover, { transform: ['perspective(60rem) translateZ(-40rem) rotateY(38deg)', 'perspective(60rem)'], opacity: [0, 1] }, { duration: 700 });
  const on = () => rush.isConnected && d.open, mark = (k, v) => { if (dots[k]) dots[k].dataset.state = v; }, rest = ms => new Promise(r => setTimeout(r, ms));
  mark('store', 'run');
  if (!await call('play', { id: g.id }).catch(() => false)) { mark('store', 'bad'); mark('game', 'bad'); d.classList.add('stopped'); say.textContent = t('open_fail', { g: g.name }); return; }
  note(t('launching', { g: g.name }));
  for (let i = 0; on(); i++) {
    await rest(1000);
    const [s, st] = await Promise.all([call('status').catch(() => stat), store && call('store_of', { id: g.id }).catch(() => null)]);
    if (!store || st?.[1]) { mark('store', 'ok'); if (!s.running) mark('game', 'run'); }
    if (s.running) {
      mark('store', 'ok'); if (s.boost) mark('boost', 'ok'); mark('game', 'ok');
      say.textContent = t('go_ready'); d.classList.add('gone');
      await rest(prefs.motion ? 1500 : 600); if (on()) d.close();
      return;
    }
    if (i === 45) { d.classList.add('stopped'); say.textContent = store ? t('go_slow', { a: store[0] }) : t('go_slow_own'); }
  }
}
function redraw(g) { document.querySelector(`main .game[data-id="${g.id}"]`)?.replaceWith(card(g)); }
async function reset(g) {
  const r = await call('game_reset', { id: g.id }).catch(() => 'failed');
  await sync(g);
  toast(t(r === 'ok' ? 'reset_done' : REASON[r] || 'failed', { g: g.name }));
}
// A small dialog: title, content, buttons.
function modal(title, cls, ...kids) {
  const d = $('#sheet');
  d.className = cls; d.setAttribute('aria-label', title);
  d.replaceChildren(h('div.top', null, h('h2', null, title), iconBtn(t('close'), 'close', () => d.close())), ...kids);
  if (!d.open) d.showModal();
  return d;
}
function confirm(title, text, action, run) {
  const d = modal(title, 'small', h('p', null, text), h('div.end', null, btn(t('cancel'), null, () => d.close()), btn(action, null, () => { d.close(); run(); }, '.main')));
}
// Shows every single change before it is made. Rows can be left out, and the result is read back from Windows.
async function tune(g) {
  const steps = await call('game_plan', { id: g.id }).catch(() => []);
  const want = new Set(steps.filter(s => !s.done && !s.blocked).map(s => s.id));
  const line = s => {
    const el = h((s.done || s.blocked ? 'div' : 'label') + '.row.step', { 'data-t': s.id },
      h('span', null, h('b', null, t('p_' + s.id)), h('small', null, s.blocked ? t('locked', { a: s.blocked }) : t('p_' + s.id + '_d'))),
      s.done ? h('span.state.yes', null, icon('check'), t('already')) : s.blocked ? h('span.state', null, icon('shield'), t('left_alone')) : sw(true, v => { v ? want.add(s.id) : want.delete(s.id); label(); }));
    return el;
  };
  const list = h('div.steps', null, steps.map(line)), act = btn('', 'bolt', async () => {
    act.disabled = true;
    const r = await call('game_tune', { id: g.id, steps: [...want] }).catch(() => 'failed');
    const now = await call('game_plan', { id: g.id }).catch(() => steps);
    for (const s of now) {
      const old = list.querySelector(`[data-t="${s.id}"]`);
      if (!old || !want.has(s.id)) continue;
      const el = line(s); old.replaceWith(el);
      if (s.done) { want.delete(s.id); fast(el, { background: ['color-mix(in srgb,var(--green) 50%,transparent)', 'transparent'] }, { duration: 800 }); if (prefs.motion) await new Promise(r => setTimeout(r, 170)); }
    }
    await sync(g); label();
    if (page === 'game' && current === g) render();
    toast(t(r === 'ok' ? 'tuned' : REASON[r] || 'failed', { g: g.name }));
  }, '.main');
  const label = () => { act.lastChild.textContent = want.size ? t('apply_n', { n: fmt(want.size) }) : t('all_set'); act.disabled = !want.size; };
  label();
  modal(t('plan_for', { g: g.name }), 'plan', h('p', null, t('plan_d')), list,
    h('div.promise', null, icon('shield'), h('div', null, h('b', null, t('promise')), h('small', null, t('promise_d')))), h('div.end', null, act));
}

// Every installed game gets its own plan. Windows settings they share are changed once, at the end.
async function tuneAll() {
  const SHARED = ['dvr', 'gamemode', 'updlimit'], list = h('div.steps.long', null, h('p', null, t('net_run'))), act = btn('', 'bolt', run, '.main'), jobs = [];
  modal(t('tune_all'), 'plan', h('p', null, t('tune_all_d')), list, h('div.promise', null, icon('shield'), h('div', null, h('b', null, t('promise')), h('small', null, t('promise_d')))), h('div.end', null, act));
  const label = () => { const n = jobs.filter(j => j.on).length; act.lastChild.textContent = n ? t('tune_n', { n: fmt(n) }) : t('all_set'); act.disabled = !n; };
  act.disabled = true; act.lastChild.textContent = t('net_run');
  for (const g of library()) {
    const plan = await call('game_plan', { id: g.id }).catch(() => []), todo = plan.filter(s => !s.done && !s.blocked).map(s => s.id);
    jobs.push({ g, todo, own: todo.filter(s => !SHARED.includes(s)), on: todo.length > 0 });
  }
  list.replaceChildren(...jobs.map(j => j.el = h((j.todo.length ? 'label' : 'div') + '.row.step', null, h('span', null, h('b', null, j.g.name), h('small', null, j.todo.length ? j.todo.map(s => t('p_' + s)).join(', ') : t('all_set'))),
    j.todo.length ? sw(true, v => { j.on = v; label(); }) : h('span.state.yes', null, icon('check')))));
  label();
  async function run() {
    act.disabled = true;
    let good = 0;
    const chosen = jobs.filter(j => j.on), shared = SHARED.filter(s => chosen.some(j => j.todo.includes(s)));
    for (const j of chosen) {
      const r = j.own.length ? await call('game_tune', { id: j.g.id, steps: j.own }).catch(() => 'failed') : 'ok';
      j.on = false; good += r === 'ok';
      j.el.lastChild.replaceWith(h('span.state' + (r === 'ok' ? '.yes' : ''), null, r === 'ok' && icon('check'), r === 'ok' ? '' : t(REASON[r] || 'st_fail')));
      if (r === 'ok') fast(j.el, { background: ['color-mix(in srgb,var(--green) 50%,transparent)', 'transparent'] }, { duration: 800 });
    }
    const ok = !shared.length || await call('tweaks_set', { ids: shared, on: true }).catch(() => false);
    await loadGames(); if (page === 'games') render();
    act.disabled = false; act.onclick = () => $('#sheet').close(); act.lastChild.textContent = t('tune_done');
    toast(ok ? t('tuned_all', { n: fmt(good) }) : t('tuned_part', { n: fmt(good) }), ok && good ? 'good' : 'warn');
  }
}

// ---- right-click menu ----
function openMenu(e, g) {
  const fav = prefs.fav.includes(g.id), menu = $('#menu');
  const items = [['play', 'play', () => play(g)], ['tune', 'bolt', () => tune(g)], ['custom', 'optimize', () => openGame(g)],
    ...(touched(g.opts) ? [['reset', 'scan', () => reset(g)]] : []),
    [fav ? 'unfav' : 'fav', 'star', () => { toggleIn('fav', g.id); render(); }],
    ['reveal', 'folder', async () => { if (!await call('open_path', { path: g.dir, reveal: false }).catch(() => false)) toast(t('open_fail')); }],
    ['hide', 'hide', () => { toggleIn('hidden', g.id); render(); toast(t('hidden_done', { g: g.name })); }]];
  menu.setAttribute('aria-label', g.name);
  menu.replaceChildren(h('b', null, g.name), ...items.map(([k, i, f]) => h('button', { role: 'menuitem', tabindex: -1, class: k === 'play' ? 'first' : null, onclick: () => { menu.hidePopover(); f(); } }, icon(i), t(k))));
  menu.showPopover();
  const box = menu.getBoundingClientRect(), at = e.target.getBoundingClientRect();
  // The keyboard menu key sends no pointer position, so fall back to the card itself.
  const px = e.clientX || at.left + 40, py = e.clientY || at.top + 40;
  const left = Math.max(8, Math.min(px, innerWidth - box.width - 8)), top = Math.max(8, Math.min(py, innerHeight - box.height - 8));
  menu.style.left = left + 'px'; menu.style.top = top + 'px';
  fast(menu, { clipPath: [`circle(0 at ${px - left}px ${py - top}px)`, `circle(150% at ${px - left}px ${py - top}px)`] }, { duration: 380 });
  [...menu.children].forEach((b, i) => fast(b, { opacity: [0, 1], transform: ['translateX(-14px)', 'none'] }, { duration: 260, delay: 30 + i * 28, fill: 'backwards' }));
  menu.querySelector('button').focus();
}
$('#menu').onkeydown = e => {
  const all = [...e.currentTarget.querySelectorAll('button')], i = all.indexOf(document.activeElement);
  const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
  if (to !== undefined) { e.preventDefault(); all.at(to % all.length).focus(); }
};

// ---- tools ----
let tool = null, kind = 'all', query = '';
const tag = (id, el) => { el.dataset.t = id; return el; };
const EXT = f => f.dir ? 'folder' : /\.(png|jpe?g|gif|webp|bmp|svg|heic|psd)$/i.test(f.name) ? 'image' : /\.(mp4|mkv|mov|avi|webm|wmv|m4v)$/i.test(f.name) ? 'play' : 'file';
const openPath = async (f, reveal) => { if (!await call('open_path', { path: f.folder.replace(/\\$/, '') + '\\' + f.name, reveal }).catch(() => false)) toast(t('open_fail')); };
function marked(name, q) {
  const low = s => s.toLowerCase().replace(/ı/g, 'i').replace(/i\u0307/g, 'i'), src = low(name), out = [];
  if (src.length !== name.length) return [name]; // lowercasing changed the length, so positions would not line up
  const on = Array(name.length).fill(false);
  for (const w of low(q).split(/\s+/).filter(Boolean)) for (let i = src.indexOf(w); i >= 0; i = src.indexOf(w, i + w.length)) on.fill(true, i, i + w.length);
  for (let i = 0, j; i < name.length; i = j) {
    for (j = i; j < name.length && on[j] === on[i]; j++);
    out.push(on[i] ? h('mark', null, name.slice(i, j)) : name.slice(i, j));
  }
  return out;
}
const fileRow = (f, q = '') => h('div.file', null,
  h('button.open', { onclick: () => openPath(f, false) }, icon(EXT(f)), h('span', null, h('b', null, marked(f.name, q)), h('small', { dir: 'ltr' }, f.folder))),
  h('span.meta.num', null, f.dir ? '' : bytes(f.size)),
  btn(t('reveal'), 'folder', () => openPath(f, true)));
// Repeats `f` until the index is complete or `el` has left the page.
async function whileIndexing(el, f) {
  for (;;) {
    const st = await call('files_state').catch(() => ({ count: 0, done: true }));
    await f(st);
    if (st.done) return;
    await new Promise(r => setTimeout(r, 700));
    if (!el.isConnected) return;
  }
}
const tools = {
  ram() {
    const big = h('div.ram.num', null, h('b', { dir: 'ltr' }), h('span')), bar = h('div.cells.wide', { 'aria-hidden': 'true' }, Array.from({ length: 48 }, () => h('i')));
    const list = h('div.files'), out = result();
    const refresh = async () => {
      stat = await call('status').catch(() => stat);
      roll(big.firstChild, stat.used / 2 ** 30, v => `${fmt(v, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} / ${bytes(stat.total)}`);
      big.lastChild.textContent = t('cached', { n: bytes(stat.cached) });
      [...bar.children].forEach((c, i) => { c.style.transitionDelay = i * 8 + 'ms'; c.classList.toggle('lit', i < Math.round(stat.used / stat.total * 48)); });
      const top = await call('ram_apps').catch(() => []), most = top[0]?.mem || 1;
      list.replaceChildren(...top.map(a => h('div.use', null, h('b', null, a.name), h('span.meter', null, h('i', { style: `width:${a.mem / most * 100}%` })), h('span.meta.num', null, bytes(a.mem)), btn(t('trim'), null, async e => { e.target.disabled = true; await call('ram_trim', { name: a.name }).catch(() => {}); setTimeout(refresh, 700); }))));
    };
    const go = deep => async () => {
      for (const b of buttons) b.disabled = true;
      out.tell('run', t('ram_run')); bar.classList.add('busy');
      const n = await call('ram_clean', { deep }).catch(() => null);
      await refresh();
      bar.classList.remove('busy');
      if (n == null) out.tell('bad', t('refused')); else { const big = n > 2 ** 20 ? t('ram_done', { n: bytes(n) }) : t('ram_clear'); out.tell('good', big); note(big); }
      for (const b of buttons) b.disabled = false;
    };
    const buttons = [btn(t('ram_go'), 'bolt', go(false), '.main'), btn(t('ram_deep'), 'disk', go(true))];
    refresh();
    (async () => { do { await new Promise(r => setTimeout(r, 4000)); if (list.isConnected && !document.hidden && !buttons[0].disabled) await refresh(); } while (list.isConnected); })();
    return [big, bar, h('div.lead', null, ...buttons), out, h('p', null, t('ram_d')), h('section.group', null, h('h2', null, t('ram_top')), list)];
  },
  find() {
    const list = h('div.files', { 'aria-live': 'polite' }), info = h('p.num.info'), beam = h('div.sweep', { 'aria-hidden': 'true' });
    let turn = 0, seen = '', whole = false;
    const search = async () => {
      const mine = ++turn, q = query;
      const hits = q.trim() ? await call('files_find', { query: q, kind }).catch(() => []) : [];
      if (mine !== turn) return; // a newer search has started
      const now = JSON.stringify([q, hits, whole]);
      if (now === seen) return;
      seen = now;
      list.replaceChildren(...hits.map(f => fileRow(f, q)));
      if (q.trim() && !hits.length) list.append(h('p.empty', null, t(whole ? 'find_none' : 'find_wait')));
    };
    whileIndexing({ get isConnected() { return list.isConnected || !turn; } }, async st => {
      info.textContent = t(st.done ? 'ready_n' : 'scanning', { n: fmt(st.count) });
      beam.classList.toggle('on', !st.done); whole = st.done;
      await search();
    });
    const input = h('input', { type: 'search', value: query, placeholder: t('find_ph'), 'aria-label': t('find'), spellcheck: false, autofocus: true, oninput: e => { query = e.target.value; search(); } });
    setTimeout(() => input.focus());
    return [h('div.finder', null, icon('search'), input, beam), h('div.lead', null, info),
      seg(['all', 'folders', 'pictures', 'videos', 'documents', 'programs'].map(k => [k, t(k)]), kind, k => { kind = k; search(); }, t('find')), list];
  },
  big() {
    const list = h('div.files'), info = h('p');
    let started = false;
    whileIndexing({ get isConnected() { return list.isConnected || !started; } }, async st => {
      info.textContent = t('big_d') + (st.done ? '' : ' ' + t('big_wait'));
      list.replaceChildren(...(await call('files_biggest').catch(() => [])).map(f => fileRow(f)));
      started = true;
    });
    return [h('div.lead', null, info), list];
  },
  link() {
    const bars = h('div.pings', { 'aria-hidden': 'true' }, Array.from({ length: 20 }, () => h('i')));
    const val = k => h('div.gauge', null, h('span', null, t(k)), h('b', { dir: 'ltr' }, '–'));
    const [ms, jit, loss] = ['ping', 'jitter', 'loss'].map(val), verdict = result();
    const run = btn(t('link_go'), 'pulse', async () => {
      run.disabled = true; verdict.tell('run', t('link_run'));
      for (const b of bars.children) { b.style.height = ''; b.className = ''; }
      const got = [];
      let avg = 0, j = 0, lost = 0;
      for (const b of bars.children) {
        const v = await call('ping').catch(() => null);
        if (!bars.isConnected) return;
        got.push(v);
        const ok = got.filter(x => x != null);
        avg = ok.reduce((a, b) => a + b, 0) / (ok.length || 1);
        j = ok.slice(1).reduce((a, x, i) => a + Math.abs(x - ok[i]), 0) / (ok.length - 1 || 1);
        lost = 1 - ok.length / got.length;
        b.style.height = v == null ? '100%' : Math.min(100, 6 + v / 1.5) + '%';
        b.className = v == null || v > 100 ? 'bad' : v > 50 ? 'mid' : 'good';
        ms.lastChild.textContent = ok.length ? fmt(Math.round(avg)) + ' ms' : '–';
        jit.lastChild.textContent = ok.length ? fmt(Math.round(j)) + ' ms' : '–';
        loss.lastChild.textContent = fmt(lost, { style: 'percent' });
        await new Promise(r => setTimeout(r, 180));
      }
      verdict.tell(...(lost === 1 ? ['bad', t('link_none')] : avg <= 50 && j <= 10 && !lost ? ['good', t('link_good')] : avg <= 100 && lost <= .05 ? ['warn', t('link_ok')] : ['bad', t('link_bad')]));
      run.disabled = false;
    }, '.main');
    return [h('div.lead', null, h('p', null, t('link_d')), run), verdict, bars, h('div.gauges.num', null, ms, jit, loss)];
  },
  check() {
    const body = result(), all = h('div.files');
    const load = async () => {
      report = null; body.tell('run', t('checking'));
      const r = await pc();
      if (!r) return body.tell('bad', t('failed'));
      const bad = r.checks.filter(c => !c.good);
      const fix = { refresh: tryRefresh, check_gamemode: () => tweak('gamemode'), check_dvr: () => tweak('dvr'), runtime: () => call('open_page', { id: 'runtime' }) };
      const tweak = async id => { toast(t(await call('tweaks_set', { ids: [id], on: true }).catch(() => false) ? 'fixed' : 'failed')); load(); };
      const line = c => h('div.row.check' + (c.good ? '.ok' : '.bad'), null, h('i.light'), h('span', null, h('b', null, t('c_' + c.id + (c.good ? '' : '_bad'), { a: c.a, b: c.b })), !c.good && h('small', null, t('c_' + c.id + '_d', { a: c.a, b: c.b }))), !c.good && c.fix && btn(t('fix'), null, fix[c.id], '.main'));
      body.tell(bad.length ? 'warn' : 'good', bad.length ? t('c_found', { n: fmt(bad.length) }) : t('c_none'));
      all.replaceChildren(...[...bad, ...r.checks.filter(c => c.good)].map(line),
        h('section.group', null, h('h2', null, t('specs')), h('dl.specs', null, [['processor', r.cpu], ['gpu_name', r.gpu], ['memory', r.ram], ['screen', r.screen], ['Windows', r.windows]].flatMap(([k, v]) => [h('dt', null, t(k)), h('dd', { dir: 'ltr' }, v)]))));
      deal(all.children);
    };
    const tryRefresh = async () => {
      if (!await call('refresh_rate', { step: 'try' }).catch(() => false)) return toast(t('failed'));
      let left = 12, kept = false;
      const n = h('p.num'), d = modal(t('keep_q'), 'small', n, h('div.end', null, btn(t('go_back'), null, () => d.close()), btn(t('keep'), null, () => { kept = true; d.close(); }, '.main')));
      const show = () => n.textContent = t('keep_d', { n: fmt(left) });
      show();
      // Without an answer the old rate comes back, in case the screen stays black.
      const timer = setInterval(() => { left--; show(); if (left <= 0) d.close(); }, 1000);
      d.addEventListener('close', async () => { clearInterval(timer); await call('refresh_rate', { step: kept ? 'keep' : 'undo' }).catch(() => {}); load(); }, { once: true });
    };
    load();
    return [body, all];
  },
  health() {
    const out = h('div.files'), title = result(); title.tell('run', t('scanning_logs'));
    call('health_scan').catch(() => null).then(list => {
      if (!list) return title.tell('bad', t('failed'));
      // A program that crashed once is no fault of the PC, so those come last and don't raise the alarm.
      const app = p => p.kind === 'crash' || p.kind === 'hang', hard = list.filter(p => !app(p)).length;
      list.sort((a, b) => app(a) - app(b));
      title.tell(hard ? 'warn' : 'good', !list.length ? t('h_none') : hard ? t('h_found', { n: fmt(hard) }) : t('h_fine'), list.length > hard ? t('h_apps', { n: fmt(list.length - hard) }) : '');
      out.replaceChildren(...list.map(p => h('div.row.check' + (app(p) ? '.soft' : '.bad'), null, h('i.light'), h('span', null, h('b', null, t('h_' + p.kind, { a: p.name })), h('small', null, t('h_' + p.kind + '_d'))),
        h('span.meta.num', null, h('div', null, t('times', { n: fmt(p.count) })), h('div', null, new Date(p.last).toLocaleDateString(prefs.lang, { dateStyle: 'medium' }))))));
      deal(out.children);
    });
    return [title, h('p', null, t('health_d')), out];
  },
  copies() {
    const list = h('div.files'), say = result();
    const b = btn(t('copies_go'), 'search', async () => {
      b.disabled = true; list.replaceChildren(); say.tell('run', t('copies_run'));
      await whileIndexing(list, () => {});
      const tick = setInterval(async () => { const s = await call('files_state').catch(() => null); if (s && b.disabled) say.tell('run', t('copies_run'), fmt(s.compared / 100, { style: 'percent' })); }, 1000);
      const all = await call('file_copies').catch(() => []);
      clearInterval(tick);
      b.disabled = false;
      say.tell(all.length ? 'warn' : 'good', all.length ? t('copies_found', { n: bytes(all.reduce((s, c) => s + c.size * (c.paths.length - 1), 0)) }) : t('copies_none'));
      list.replaceChildren(...all.map(c => h('section.group', null, h('h2.num', null, `${c.paths.length} × ${bytes(c.size)}`), c.paths.map(p => { const i = p.lastIndexOf('\\'); return fileRow({ name: p.slice(i + 1), folder: p.slice(0, i), size: c.size }); }))));
    }, '.main');
    return [h('div.lead', null, h('p', null, t('copies_d')), b), say, list];
  },
  speed_test() {
    const num = h('div.big.num', { dir: 'ltr' }, '–'), bar = h('span.meter.fat', null, h('i', { style: 'width:0' })), verdict = result();
    const b = btn(t('link_go'), 'pulse', async () => {
      b.disabled = true; verdict.tell('run', t('link_run'));
      const stop = new AbortController(), t0 = performance.now(), log = [[0, 0]];
      let got = 0;
      const pull1 = async () => {
        while (!stop.signal.aborted) {
          const r = await fetch('https://speed.cloudflare.com/__down?bytes=25000000', { signal: stop.signal, cache: 'no-store' });
          if (!r.ok) throw Error(r.status);
          for (const read = r.body.getReader();;) { const { done, value } = await read.read(); if (done) break; got += value.length; }
        }
      };
      const work = Array.from({ length: 4 }, () => pull1().catch(e => { if (e.name !== 'AbortError') stop.abort(); }));
      let mbit = 0;
      while (!stop.signal.aborted) {
        await new Promise(r => setTimeout(r, 200));
        const s = (performance.now() - t0) / 1000;
        log.push([s, got]);
        const old = log.findLast(x => x[0] <= Math.max(0, s - 3)) || log[0]; // the last 3 seconds, so the slow start doesn't count
        mbit = (got - old[1]) * 8 / 1e6 / (s - old[0]);
        num.textContent = fmt(mbit, { maximumFractionDigits: mbit < 10 ? 1 : 0 }) + ' Mbit/s'; bar.firstChild.style.width = Math.min(100, s / 8 * 100) + '%';
        if (s >= 8 || got > 400e6 || !num.isConnected) stop.abort();
      }
      await Promise.all(work);
      if (got < 1e5) verdict.tell('bad', t('link_none')); else verdict.tell('good', num.textContent, t('speed_say', { n: fmt(Math.max(1, Math.round(50e9 * 8 / (mbit * 1e6) / 60))) }));
      b.disabled = false;
    }, '.main');
    return [h('div.lead', null, h('p', null, t('speed_d')), b), verdict, num, bar];
  },
  mouse_test() {
    const hz = h('b', { dir: 'ltr' }, '–'), best = h('b', { dir: 'ltr' }, '–'), pad = h('div.pad', null, h('p', null, t('mouse_pad'))), keys = h('div.keycaps', { 'aria-live': 'off' }), held = new Map();
    let times = [], top = 0;
    // Counts every report the mouse sends, also those the browser bundles into one event.
    const count = e => { const now = performance.now(); times.push(...Array(Math.max(1, e.getCoalescedEvents().length)).fill(now)); };
    pad.addEventListener('pointerrawupdate', count);
    pad.onpointerdown = e => { e.preventDefault(); caps('m' + e.button, t('mouse_b', { n: fmt(e.button + 1) })); }; pad.onpointerup = e => drop('m' + e.button);
    const draw = () => keys.replaceChildren(...held.size ? [...held.values()].map(k => h('kbd', null, k)) : [h('p', null, t('keys_none'))]);
    const caps = (id, name) => { held.set(id, name); draw(); }, drop = id => { held.delete(id); draw(); };
    const down = e => { if (!pad.isConnected) return removeEventListener('keydown', down, true), removeEventListener('keyup', up, true); if (e.ctrlKey && /^[1-7f]$/.test(e.key)) return; e.preventDefault(); e.stopPropagation(); caps(e.code, e.key === ' ' ? 'Space' : e.key.length === 1 ? e.key.toLocaleUpperCase(prefs.lang) : e.key); };
    const up = e => { e.stopPropagation(); drop(e.code); };
    addEventListener('keydown', down, true); addEventListener('keyup', up, true); onblur = () => { held.clear(); if (pad.isConnected) draw(); };
    draw();
    (async () => { do { await new Promise(r => setTimeout(r, 250)); const now = performance.now(); times = times.filter(x => now - x < 1000); top = Math.max(top, times.length); if (times.length) hz.textContent = fmt(times.length) + ' Hz'; if (top) best.textContent = fmt(top) + ' Hz'; } while (pad.isConnected); })();
    return [h('div.lead', null, h('p', null, t('mouse_test_d'))), pad, h('div.gauges.num', null, h('div.gauge', null, h('span', null, t('mouse_now')), hz), h('div.gauge', null, h('span', null, t('mouse_best')), best)), h('section.group', null, h('h2', null, t('keys_t')), h('p', null, t('keys_d')), keys)];
  },
  reaction() {
    const text = h('b'), pad = h('button.pad.react', null, text), out = h('p.num'), got = [];
    let phase = 'idle', at = 0, timer;
    const set = (p, k, v) => { phase = p; pad.dataset.phase = p; text.textContent = t(k, v); };
    set('idle', 'react_go');
    pad.onpointerdown = () => {
      if (phase === 'wait') { clearTimeout(timer); return set('idle', 'react_early'); }
      if (phase === 'now') { got.push(performance.now() - at); set('idle', 'react_ms', { n: fmt(Math.round(got.at(-1))) }); out.textContent = t('react_avg', { n: fmt(Math.round(got.reduce((a, b) => a + b) / got.length)), m: fmt(Math.round(Math.min(...got))) }); return; }
      set('wait', 'react_wait');
      timer = setTimeout(() => { set('now', 'react_now'); requestAnimationFrame(() => at = performance.now()); at = performance.now(); }, 1200 + Math.random() * 2600);
    };
    pad.onclick = e => { if (!e.detail) pad.onpointerdown(); }; // keyboard
    return [h('div.lead', null, h('p', null, t('react_d'))), pad, out];
  },
  pixels() {
    return [h('div.lead', null, h('p', null, t('pixels_d'))), btn(t('pixels_go'), 'play', async () => {
      const w = T?.window.getCurrentWindow(), colors = ['#fff', '#000', '#f00', '#0f0', '#00f'];
      let i = 0;
      const d = modal(t('pixels'), 'pixels');
      const paint = () => d.style.background = colors[i];
      const next = () => { if (++i >= colors.length) d.close(); else paint(); };
      d.replaceChildren(); paint();
      await w?.setFullscreen(true).catch(() => {});
      d.addEventListener('pointerdown', next); d.onkeydown = e => { if (e.key === ' ' || e.key === 'ArrowRight') next(); };
      d.addEventListener('close', () => { d.removeEventListener('pointerdown', next); d.onkeydown = null; d.style.background = ''; w?.setFullscreen(false).catch(() => {}); }, { once: true });
    }, '.main')];
  },
  timer() {
    let min = 60; const out = result();
    const say = async (n, k) => { const ok = await call('shutdown_in', { minutes: n }).catch(() => false), text = t(ok ? k : 'failed', { n: new Date(Date.now() + n * 60000).toLocaleTimeString(prefs.lang, { timeStyle: 'short' }) }); out.tell(ok ? 'good' : 'bad', text); note(text); };
    return [h('div.lead', null, h('p', null, t('timer_d'))), out, seg([15, 30, 60, 120, 180].map(n => [n, t('mins', { n: fmt(n) })]), min, v => { min = v; }, t('timer')),
      h('div.lead', null, btn(t('timer_go'), 'clock', () => say(min, 'timer_on'), '.main'), btn(t('timer_stop'), null, () => say(0, 'timer_off')))];
  },
  dns() {
    const out = result();
    return [h('div.lead', null, h('p', null, t('dns_d'))), btn(t('dns_go'), 'scan', async e => { const b = e.currentTarget; b.disabled = true; const ok = await call('flush_dns').catch(() => false); b.disabled = false; out.tell(ok ? 'good' : 'bad', t(ok ? 'dns_done' : 'failed')); if (ok) note(t('dns_done')); }, '.main'), out];
  },
  net_fix() {
    const path = h('div.path', { 'aria-hidden': 'true' }), title = result(), rows = h('div.files'), servers = h('div.files'), keep = h('div');
    const ms = v => fmt(v, { maximumFractionDigits: v < 10 ? 1 : 0 }) + ' ms';
    let r = null;
    const work = async f => { for (const b of [auto, again]) b.disabled = true; path.classList.add('busy'); try { await f(); } finally { path.classList.remove('busy'); for (const b of [auto, again]) b.disabled = false; } };
    const node = (ic, name) => h('div.node', null, icon(ic), h('span', null, name)), wire = (p, bad) => h('div.wire' + (p ? bad ? '.bad' : '.ok' : ''), null, h('b.num', { dir: 'ltr' }, p ? ms(p.avg) : '–'));
    const draw = () => {
      const homeBad = r?.home && (r.home.loss > .07 || r.home.avg > 12 || r.home.jitter > 8), outBad = r && (!r.out || r.out.loss > 0 || r.out.avg > 80 || r.out.jitter > 15);
      path.replaceChildren(node('window', t('this_pc')), wire(r?.home, homeBad), node('router', t('router')), wire(r?.out, outBad), node('globe', t('internet')));
      if (!r) return;
      const own = r.dns.find(d => d.id === 'current'), best = r.dns.filter(d => d.id !== 'current' && d.ms != null).sort((a, b) => a.ms - b.ms)[0];
      const list = [];
      const add = (id, good, v = {}, fix) => list.push([id, good, v, fix]);
      if (r.wifi) add('wifi', false, { n: r.signal == null ? '–' : fmt(r.signal / 100, { style: 'percent' }) }); else if (r.mbit) add('cable', r.mbit > 100, { n: fmt(r.mbit) });
      if (r.home) add('home', !homeBad, { n: ms(r.home.avg), m: fmt(r.home.loss, { style: 'percent' }) });
      add('out', !outBad, r.out ? { n: ms(r.out.avg), j: ms(r.out.jitter), m: fmt(r.out.loss, { style: 'percent' }) } : { n: '–', j: '–', m: fmt(1, { style: 'percent' }) });
      const fine = own?.ms != null && !(best && best.ms + 10 < own.ms);
      add(fine && own.ms > 60 ? 'dns_ok' : 'dns', fine, { n: own?.ms != null ? ms(own.ms) : '–' });
      add('tuned', r.tuned, {}, () => work(async () => { await call('repair_run', { ids: ['tcp'], point: false }).catch(() => false); await scan(); }));
      add('proxy', !r.proxy, { a: r.proxy }, () => call('open_page', { id: 'proxy' }));
      list.sort((a, b) => a[1] - b[1]);
      const bad = list.filter(x => !x[1]).length;
      title.tell(bad ? 'warn' : 'good', bad ? t('c_found', { n: fmt(bad) }) : t('net_good'));
      rows.replaceChildren(...list.map(([id, good, v, fix]) => h('div.row.check' + (good ? '.ok' : '.bad'), null, h('i.light'), h('span', null, h('b', null, t(`q_${id}${good ? '' : '_bad'}`, v)), !good && h('small', null, t(`q_${id}_d`, v))), !good && fix && btn(t('fix'), null, fix, '.main'))));
      const slow = Math.max(...r.dns.map(d => d.ms || 0), 1);
      servers.replaceChildren(...r.dns.map(d => h('div.use.dns', null, h('b', null, d.id === 'current' ? t('dns_own') : { cloudflare: 'Cloudflare', google: 'Google', quad9: 'Quad9' }[d.id], d.id === 'current' && h('small', { dir: 'ltr' }, r.current)),
        h('span.meter', null, h('i', { style: `width:${(d.ms || 0) / slow * 100}%` })), h('span.meta.num', { dir: 'ltr' }, d.ms == null ? t('dns_none') : ms(d.ms)),
        d.id !== 'current' ? h('button.btn', { disabled: d.ms == null, onclick: () => swap(d.id) }, t('dns_use')) : r.changed ? h('button.btn', { onclick: () => swap('back') }, t('dns_back')) : h('span'))));
      deal(rows.children);
    };
    const swap = id => work(async () => { const ok = await call('dns_set', { id }).catch(() => false); toast(t(ok ? id === 'back' ? 'dns_old' : 'dns_new' : 'failed')); if (ok) await scan(); });
    const scan = async () => { title.tell('run', t('net_run')); r = await call('net_scan').catch(() => null); if (!title.isConnected) return; if (!r) { rows.replaceChildren(); servers.replaceChildren(); title.tell('bad', t('link_none')); path.replaceChildren(node('window', t('this_pc')), wire(null), node('router', t('router')), wire(null), node('globe', t('internet'))); return; } draw(); };
    const fill = async () => keep.replaceChildren(...await switches(TWEAKS.net, fill));
    const again = btn(t('net_scan'), 'scan', () => work(scan));
    const auto = btn(t('net_auto'), 'bolt', () => work(async () => {
      const a = await call('tweaks_set', { ids: ['updlimit', 'delivery'], on: true }).catch(() => false);
      const b = r && !r.tuned ? await call('repair_run', { ids: ['tcp'], point: false }).catch(() => false) : true;
      const c = await call('flush_dns').catch(() => false);
      toast(t(a && b && c ? 'net_done' : 'failed'));
      await fill(); await scan();
    }), '.main');
    draw(); fill(); setTimeout(() => work(scan));
    return [h('div.lead', null, h('p', null, t('net_d')), again, auto), path, title, rows, h('section.group', null, h('h2', null, t('dns_t')), h('p', null, t('dns_say')), servers), h('section.group', null, h('h2', null, t('net_keep')), keep), h('p.fine', null, t('net_truth'))];
  },
  repair() {
    const list = h('div.files'), title = result(), want = new Set(), point = sw(true, () => {});
    const run = btn(t('fix_go'), 'wrench', async () => {
      run.disabled = true; list.classList.add('working');
      const job = call('repair_run', { ids: [...want], point: point.checked }).catch(() => false);
      follow(); await job; await show(true);
    }, '.main');
    let offers = [], following = false; title.tell('run', t('fix_scan'));
    const count = () => { run.disabled = !want.size; };
    const line = s => h('label.row.fixrow', { 'data-t': s.id }, h('span', null, h('b', null, t('r_' + s.id)), h('small', null, t('r_' + s.id + '_d')), s.why && h('small.why', null, icon('shield'), t('w_' + s.why))),
      h('span.meta', null, h('div', null, t('about_min', { n: fmt(s.minutes) })), s.admin && h('div', null, t('admin')), s.restart && h('div', null, t('restart'))), h('span.state'), sw(want.has(s.id), v => { v ? want.add(s.id) : want.delete(s.id); count(); }));
    const show = async end => {
      const st = await call('repair_state').catch(() => null);
      if (!st?.steps.length) return st;
      for (const s of st.steps) { const el = list.querySelector(`[data-t="${s.id}"]`), out = el?.querySelector('.state'); if (out) { el.dataset.state = s.state; out.replaceChildren(...[s.state === 'done' && icon('check'), t('st_' + s.state)].filter(Boolean)); } }
      const now = st.steps.find(s => s.state === 'run');
      const is = s => st.steps.some(x => x.state === s && x.id !== 'point');
      if (st.busy) title.tell('run', now ? t('fix_now', { a: t(now.id === 'point' ? 'point' : 'r_' + now.id) }) : t('fix_wait')); else title.tell(is('refused') || !is('done') ? 'bad' : is('fail') ? 'warn' : 'good', t(is('refused') ? 'refused' : is('fail') ? 'fix_part' : 'fix_done'), st.steps.some(s => s.id === 'network' && s.state === 'done') ? t('restart_now') : '');
      if (end) { note(title.querySelector('b').textContent); list.classList.remove('working'); count(); }
      return st;
    };
    const follow = async () => { if (following) return; following = true; do { await new Promise(r => setTimeout(r, 900)); if (!(await show())?.busy) break; } while (list.isConnected); following = false; };
    call('repair_scan').catch(() => []).then(async got => {
      offers = got; got.filter(s => s.why).forEach(s => want.add(s.id));
      list.replaceChildren(...[...got].sort((a, b) => !!b.why - !!a.why).map(line)); deal(list.children); count();
      title.tell(want.size ? 'warn' : 'good', want.size ? t('fix_found', { n: fmt(want.size) }) : t('fix_none'));
      if ((await call('repair_state').catch(() => null))?.busy) { run.disabled = true; list.classList.add('working'); await show(); await follow(); await show(true); }
    });
    run.disabled = true;
    return [h('div.lead', null, h('p', null, t('fix_d')), run), title, row(t('fix_point'), t('fix_point_d'), point), list];
  },
  security() {
    const title = result(), list = h('div.files');
    title.tell('run', t('checking'));
    call('security_check').catch(() => null).then(all => {
      if (!all) return title.tell('bad', t('failed'));
      const bad = all.filter(g => !g.good).length;
      title.tell(bad ? 'warn' : 'good', bad ? t('c_found', { n: fmt(bad) }) : t('g_none'));
      list.replaceChildren(...all.sort((a, b) => a.good - b.good).map(g => h('div.row.check' + (g.good ? '.ok' : '.bad'), null, h('i.light'), h('span', null, h('b', null, t(`g_${g.id}${g.good ? '' : '_bad'}`, { a: g.a })), !g.good && h('small', null, t(`g_${g.id}_d`, { a: g.a }))), !g.good && btn(t('open'), null, () => call('open_page', { id: g.id })))));
      deal(list.children);
    });
    return [title, h('p', null, t('security_d')), list];
  },
  talkers() {
    const list = h('div.files'), info = h('p.num.info', { role: 'status' }, t('net_run'));
    const refresh = async () => {
      const all = await call('net_talkers').catch(() => []);
      info.textContent = all.length ? t('talk_n', { n: fmt(all.length), m: fmt(all.reduce((s, a) => s + a.count, 0)) }) : t('talk_none');
      list.replaceChildren(...all.map(a => h('div.file', null, h('div.open', null, icon('globe'), h('span', null, h('b', null, a.name), h('small', { dir: 'ltr', title: a.path }, a.remotes.join('   ')))), h('span.meta.num', null, t('talk_c', { n: fmt(a.count) })), a.path && btn(t('reveal'), 'folder', () => call('open_path', { path: a.path, reveal: true })))));
    };
    refresh().then(async () => { do { await new Promise(r => setTimeout(r, 4000)); if (list.isConnected && !document.hidden && !list.matches(':hover')) await refresh(); } while (list.isConnected); });
    return [h('div.lead', null, h('p', null, t('talkers_d'))), info, list];
  },
  counter() {
    const say = result(), spots = h('div.spots', { role: 'radiogroup', 'aria-label': t('co_place') }, ['tl', 'tr', 'ml', 'mr', 'bl', 'br'].map(k => h('button', { role: 'radio', 'aria-label': t('co_' + k), title: t('co_' + k), 'aria-checked': String(prefs.corner === k),
      onclick: async e => { for (const b of e.currentTarget.parentNode.children) b.setAttribute('aria-checked', String(b === e.currentTarget)); await setPref('corner', k); call('counter_preview'); } }, h('b', null, '144'), ' FPS')));
    const toggle = sw(prefs.counter, async on => {
      if (!on) { setPref('counter', false); say.tell('good', ''); return; }
      toggle.disabled = true; say.tell('run', t('co_ask'));
      const r = await call('counter_allow').catch(() => 'failed');
      toggle.disabled = false; toggle.checked = r === 'ok' || r === 'restart';
      say.tell(r === 'ok' ? 'good' : r === 'restart' ? 'warn' : 'bad', t('co_' + r));
      setPref('counter', toggle.checked);
      if (toggle.checked) call('counter_preview');
    });
    return [row(t('co_on'), t('co_on_d'), toggle), say, h('div.lead', null, h('h2', null, t('co_place')), btn(t('co_try'), 'eye', () => call('counter_preview'))), spots, h('p', null, t('co_note'))];
  },
  limit() {
    const say = result(), box = h('div.loads', { hidden: true }), ORDER = ['gpu', 'core', 'cpu', 'mem'];
    const bars = Object.fromEntries(ORDER.map(k => [k, [h('i'), h('b')]]));
    box.append(...ORDER.map(k => h('div', null, h('span', null, t('lm_' + k)), h('div.meter', null, bars[k][0]), bars[k][1])));
    const go = btn(t('lm_go'), 'bolt', async () => { go.disabled = true; await call('limit_start').catch(() => {}); watch(); }, '.main');
    const show = s => {
      const p = s?.phase; go.disabled = p === 'wait' || p === 'run';
      if (p === 'wait') say.tell('run', t('lm_wait'), t('lm_wait_d')); else if (p === 'run') say.tell('run', t('lm_run', { g: s.game, n: fmt(s.left) }));
      else if (p === 'done') say.tell(s.verdict === 'cap' ? 'good' : 'warn', t('lm_is_' + s.verdict), t(`lm_is_${s.verdict}_d`)); else if (p) say.tell('bad', t('lm_failed'));
      box.hidden = !(p === 'run' || p === 'done');
      if (!box.hidden) for (const k of ORDER) { bars[k][0].style.width = s[k] + '%'; bars[k][0].style.background = s[k] >= 88 ? 'var(--stripe)' : ''; bars[k][1].textContent = fmt(Math.round(s[k]) / 100, { style: 'percent' }); }
      return go.disabled;
    };
    const watch = async () => { do { if (!show(await call('limit_state').catch(() => null))) return; await new Promise(r => setTimeout(r, 1000)); } while (say.isConnected); };
    setTimeout(watch);
    return [h('div.lead', null, h('p', null, t('lm_d')), go), say, box];
  },
  // Degrees turned per mouse count at sensitivity 1, for the default field of view in hip fire.
  sens() {
    const YAW = { 'CS2 / Apex Legends': .022, VALORANT: .07, 'Overwatch 2': .0066, 'Fortnite (%)': .005555 }, names = Object.keys(YAW).map(k => [k, k]);
    let from = 'CS2 / Apex Legends', to = 'VALORANT';
    const num = v => { const n = parseFloat(String(v).replace(',', '.')); return n > 0 && n < 1e5 ? n : NaN; }, show = (v, d) => isFinite(v) ? fmt(v, { maximumFractionDigits: d }) : '–';
    const out = h('b'), turn = h('b'), field = (k, v) => h('input.field', { value: v, inputmode: 'decimal', 'aria-label': t(k), oninput: () => calc() }), s = field('se_value', '1'), dpi = field('se_dpi', '800');
    const calc = () => { const deg = num(s.value) * YAW[from]; out.textContent = show(deg / YAW[to], 3); turn.textContent = show(360 / (deg * num(dpi.value)) * 2.54, 1) + ' cm'; };
    calc();
    return [h('div.lead', null, h('p', null, t('sens_d'))), h('div.sens', null, h('h2', null, t('se_from')), seg(names, from, v => { from = v; calc(); }, t('se_from')),
      h('div.duo', null, h('label', null, t('se_value'), s), h('label', null, t('se_dpi'), dpi)), h('h2', null, t('se_to')), seg(names, to, v => { to = v; calc(); }, t('se_to')),
      h('div.gauges.num', null, h('div.gauge', null, h('span', null, t('se_new')), out), h('div.gauge', null, h('span', null, t('se_turn')), turn)))];
  },
  hz_test() {
    const num = h('b', { dir: 'ltr' }, '–'), rows = [1, 2, 4].map(n => ({ n, el: h('i'), label: h('b') })), box = h('div.races', null, rows.map(r => h('div', null, r.label, r.el)));
    let frame = 0, t0 = 0, n0 = 0, hz = 0;
    requestAnimationFrame(function step(now) {
      if (!box.isConnected) { if (frame++ < 5) requestAnimationFrame(step); return; }
      frame++;
      if (!t0) { t0 = now; n0 = frame; }
      if (now - t0 >= 500) { hz = (frame - n0) * 1000 / (now - t0); t0 = now; n0 = frame; num.textContent = fmt(Math.round(hz)) + ' Hz'; for (const r of rows) r.label.textContent = fmt(Math.round(hz / r.n)) + ' FPS'; }
      const W = box.clientWidth - 70;
      for (const r of rows) if (frame % r.n === 0) r.el.style.transform = `translateX(${now * .75 % W}px)`;
      requestAnimationFrame(step);
    });
    return [h('div.lead', null, h('p', null, t('hz_d'))), h('div.gauges.num', null, h('div.gauge', null, h('span', null, t('hz_now')), num)), box];
  },
  pad_test() {
    const say = h('h2', { role: 'status' }, t('pad_none')), dots = [h('i'), h('i')], caps = [h('figcaption'), h('figcaption')], keys = h('div.keycaps'), sticks = h('div.sticks', { hidden: true }, dots.map((d, i) => h('figure', null, h('div.stick', null, d), caps[i])));
    const NAMES = ['A', 'B', 'X', 'Y', 'LB', 'RB', 'LT', 'RT', 'View', 'Menu', 'LS', 'RS', '↑', '↓', '←', '→', 'Home'];
    let was = '', begun = false;
    requestAnimationFrame(function step() {
      if (!say.isConnected) { if (!begun) requestAnimationFrame(step); return; }
      begun = true;
      const p = [...navigator.getGamepads()].find(Boolean);
      sticks.hidden = !p;
      if (p) {
        let drift = 0;
        [0, 1].forEach(i => { const x = p.axes[i * 2] || 0, y = p.axes[i * 2 + 1] || 0, d = Math.hypot(x, y); dots[i].style.transform = `translate(${x * 4.9}rem,${y * 4.9}rem)`; caps[i].textContent = fmt(d, { style: 'percent' }); if (d < .35) drift = Math.max(drift, d); });
        const text = t(drift > .1 ? 'pad_drift' : 'pad_ok', { a: p.id.replace(/\s*\(.*/, ''), n: fmt(drift, { style: 'percent' }) }), down = p.buttons.map((b, i) => b.value > .02 && [NAMES[i] || i + 1, b.value]).filter(Boolean);
        if (say.textContent !== text) say.textContent = text;
        const now = JSON.stringify(down);
        if (now !== was) { was = now; keys.replaceChildren(...down.map(([k, v]) => h('kbd', null, v < 1 ? `${k} ${fmt(v, { style: 'percent' })}` : k))); }
      } else if (say.textContent !== t('pad_none')) say.textContent = t('pad_none');
      requestAnimationFrame(step);
    });
    return [h('div.lead', null, h('p', null, t('pad_d'))), say, sticks, keys];
  },
  sound_test() {
    const beep = pan => () => {
      const a = new AudioContext(), o = a.createOscillator(), g = a.createGain(), p = a.createStereoPanner(), n = a.currentTime;
      p.pan.value = pan; o.frequency.setValueAtTime(440, n); o.frequency.setValueAtTime(660, n + .25);
      g.gain.setValueAtTime(0, n); g.gain.linearRampToValueAtTime(.18, n + .03); g.gain.setValueAtTime(.18, n + .55); g.gain.linearRampToValueAtTime(0, n + .7);
      o.connect(g).connect(p).connect(a.destination); o.start(); o.stop(n + .72); o.onended = () => a.close();
    };
    return [h('div.lead', null, h('p', null, t('sound_d'))), h('div.speakers', { dir: 'ltr' }, btn(t('sound_l'), 'back', beep(-1)), btn(t('sound_b'), 'play', beep(0)), btn(t('sound_r'), 'play', beep(1)))];
  },
  drives() {
    const title = result(), list = h('div.files'), run = btn(t('drives_go'), 'bolt', async () => { run.disabled = true; title.tell('run', t('fix_now', { a: t('r_drives') })); const ok = await call('repair_run', { ids: ['drives'], point: false }).catch(() => false); toast(t(ok ? 'drives_done' : 'failed')); run.disabled = false; load(); }, '.main');
    title.tell('run', t('checking'));
    const load = () => call('drives').catch(() => null).then(all => {
      if (!all) return title.tell('bad', t('failed'));
      const sick = all.filter(d => d.health !== 'Healthy').length, slow = all.filter(d => d.kind === 'HDD' && d.games.length);
      title.tell(sick ? 'bad' : 'good', sick ? t('drives_bad') : t('drives_ok'));
      list.replaceChildren(...all.map(d => h('div.row.check' + (d.health === 'Healthy' && !slow.includes(d) ? '.ok' : '.bad'), null, h('i.light'), h('span', null, h('b', null, `${d.name}${d.letters.length ? ` (${d.letters.map(l => l + ':').join(' ')})` : ''}`),
        h('small', null, t(d.health !== 'Healthy' ? 'drives_sick' : slow.includes(d) ? 'drives_hdd' : 'drives_fine', { g: d.games.slice(0, 4).join(', ') }))), h('span.meta.num', null, h('div', null, d.kind === 'Unspecified' ? '' : d.kind), h('div', null, bytes(d.size))))));
      deal(list.children);
    });
    load();
    return [h('div.lead', null, h('p', null, t('drives_d')), run), title, list];
  },
  heat() {
    const bars = h('div.pings.heat', { 'aria-hidden': 'true' }, Array.from({ length: 20 }, () => h('i'))), say = result();
    const run = btn(t('link_go'), 'bolt', async () => {
      run.disabled = true; for (const b of bars.children) { b.style.height = ''; b.className = ''; }
      let over = false; const job = call('heat_run').catch(() => {}).then(() => over = true);
      let v = [];
      while (!over) {
        await Promise.race([job, new Promise(r => setTimeout(r, 1000))]);
        v = await call('heat_state').catch(() => v);
        if (!bars.isConnected) return;
        const top = Math.max(...v, 1);
        v.forEach((x, i) => { bars.children[i].style.height = x / top * 100 + '%'; bars.children[i].className = x / top < .75 ? 'hot' : 'cool'; });
        if (!over) say.tell('run', t('heat_run', { n: fmt(Math.max(0, 20 - v.length)) }));
      }
      const mean = a => a.reduce((x, y) => x + y, 0) / (a.length || 1), first = mean(v.slice(1, 5)), last = mean(v.slice(-4)), drop = Math.max(0, 1 - last / first);
      if (v.length < 20) say.tell('bad', t('failed')); else say.tell(drop > .1 ? 'bad' : 'good', t(drop > .1 ? 'heat_bad' : 'heat_ok', { n: fmt(drop, { style: 'percent' }) }));
      for (const b of bars.children) b.className = drop > .1 && parseFloat(b.style.height) < 90 ? 'hot' : 'cool'; // the bars agree with the verdict
      run.disabled = false;
    }, '.main');
    return [h('div.lead', null, h('p', null, t('heat_d')), run), say, bars];
  },
  sizes() {
    const list = h('div.files'), title = h('div.big.num', { role: 'status' }, t('net_run'));
    call('game_sizes').catch(() => []).then(all => {
      title.textContent = bytes(all.reduce((s, g) => s + g.size, 0));
      list.replaceChildren(...all.map(g => h('div.file', null, h('button.open', { onclick: () => call('open_path', { path: g.dir, reveal: false }) }, icon('games'), h('span', null, h('b', null, g.name), h('small', null, g.last ? t('last_played', { n: new Date(g.last * 1000).toLocaleDateString(prefs.lang, { dateStyle: 'medium' }) }) : t(g.steam ? 'never_played' : 'other_store')))),
        h('span.meta.num', null, bytes(g.size)), g.steam && btn(t('uninstall'), 'clean', () => call('game_remove', { id: g.id })))));
      deal(list.children);
    });
    return [h('div.lead', null, h('p', null, t('sizes_d'))), title, list];
  },
  point() {
    const out = result(), b = btn(t('point_go'), 'shield', async () => { b.disabled = true; out.tell('run', t('point_run')); const ok = await call('restore_point').catch(() => false); out.tell(ok ? 'good' : 'bad', t(ok ? 'point_done' : 'point_fail')); if (ok) note(t('point_done')); b.disabled = false; }, '.main');
    return [h('div.lead', null, h('p', null, t('point_d'))), b, out];
  },
};
// Rows slide in one after another, only for the first screenful.
function deal(list) {
  [...list].filter(Boolean).slice(0, 14).forEach((el, i) => fast(el, { opacity: [0, 1], transform: ['translateY(14px)', 'none'] }, { duration: 340, delay: i * 26, fill: 'backwards' }));
}

const TOOLS = { counter: 'eye', limit: 'pulse', sens: 'mouse', hz_test: 'eye', pad_test: 'games', sound_test: 'pulse', drives: 'disk', heat: 'bolt', sizes: 'games', net_fix: 'globe', repair: 'wrench', security: 'lock', talkers: 'router', ram: 'bolt', health: 'pulse', copies: 'file', speed_test: 'optimize', check: 'check2', cleanup: 'clean', startup: 'power', apps: 'window', find: 'search', big: 'disk', link: 'pulse', dns: 'scan', mouse_test: 'mouse', reaction: 'bolt', pixels: 'eye', timer: 'clock', point: 'shield' };
const TOOL_GROUPS = [['g_speed', ['counter', 'limit', 'ram', 'check', 'cleanup', 'startup', 'apps', 'heat']], ['g_fix', ['repair', 'health', 'point']], ['g_net', ['net_fix', 'link', 'speed_test', 'dns']], ['g_safe', ['security', 'talkers']], ['g_files', ['find', 'sizes', 'big', 'copies', 'drives']], ['g_gear', ['hz_test', 'sens', 'mouse_test', 'pad_test', 'reaction', 'sound_test', 'pixels']], ['g_pc', ['timer']]];
function openTool(k) { if (k in tools) { tool = k; page = ''; go('tools'); } else { tab = k; go('optimize'); } }

// Windows settings by purpose. Used by the Optimize page and the internet tool.
const TWEAKS = { games: ['gamemode', 'dvr', 'hags', 'throttle', 'mouse', 'sticky'], memory: ['bgapps', 'browsers', 'news', 'visuals'], net: ['updlimit', 'delivery', 'netthrottle'], start: ['startdelay', 'fastboot'], privacy: ['tips', 'adid', 'diag'] };
async function switches(ids, redraw) {
  const list = await call('tweaks_list').catch(() => []);
  return ids.map(id => list.find(x => x.id === id)).filter(Boolean).map(x => tag(x.id, row(t(x.id), t(x.id + '_d'), (x.admin || x.restart) && h('span.meta', null, x.admin && h('div', null, t('admin')), x.restart && h('div', null, t('restart'))),
    sw(x.on, async v => { if (await call('tweaks_set', { ids: [x.id], on: v }).catch(() => false)) note(`${t(x.id)}: ${t(v ? 'on' : 'off')}`); else { toast(t('failed')); redraw(); } }))));
}
// One light per check of this PC. Nothing is scored that was not measured.
function dial() {
  const NS = 'http://www.w3.org/2000/svg', svg = document.createElementNS(NS, 'svg'), b = h('b.num'), box = h('button.dial', { onclick: () => openTool('check') }, svg, h('span', null, b, h('small', null, t('dial'))));
  svg.setAttribute('viewBox', '0 0 100 100'); svg.setAttribute('aria-hidden', 'true');
  const draw = r => {
    const list = r?.checks || Array(12).fill(null), n = list.length, good = list.filter(c => c?.good).length;
    b.textContent = r ? `${fmt(good)}/${fmt(n)}` : '–';
    svg.replaceChildren(...[...list].sort((a, z) => (z?.good || 0) - (a?.good || 0)).map((c, i) => {
      const p = document.createElementNS(NS, 'path'), at = (u, R) => { const a = u / n * 2 * Math.PI - Math.PI / 2; return `${50 + Math.cos(a) * R} ${50 + Math.sin(a) * R}`; }, A = i + .07, B = i + .93;
      p.setAttribute('d', `M${at(A, 47)}A47 47 0 0 1 ${at(B, 47)}L${at(B, 39)}A39 39 0 0 0 ${at(A, 39)}Z`);
      p.setAttribute('class', c ? c.good ? 'ok' : 'bad' : '');
      if (c) fast(p, { opacity: [0, 1] }, { duration: 160, delay: i * 45, fill: 'backwards' });
      return p;
    }));
    box.setAttribute('aria-label', `${t('check')}: ${b.textContent} ${t('dial')}`);
  };
  draw(report); pc().then(r => { if (box.isConnected || r) draw(r); showFrame(); });
  return box;
}
// Time the PC has for one frame at the screen's refresh rate, and the measured gain over all tested games.
function showFrame() {
  const hz = +report?.checks.find(c => c.id === 'refresh')?.a, won = games.map(g => gain(g.opts)).filter(v => v != null);
  if (!$('#frame')) return;
  $('#frame').textContent = hz ? fmt(1000 / hz, { maximumFractionDigits: 1 }) + ' ms' : '–'; $('#frame-n').textContent = hz ? t('frame_d', { n: fmt(hz) }) : '';
  $('#won').textContent = won.length ? percent(won.reduce((a, b) => a + b) / won.length) : '–'; $('#won-n').textContent = won.length ? t('won_d', { n: fmt(won.length) }) : t('fps_unmeasured');
}

// ---- pages ----
const pages = {
  home() {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('class', 'stripe'); svg.setAttribute('viewBox', '0 0 100 100');
    svg.setAttribute('preserveAspectRatio', 'none'); svg.setAttribute('aria-hidden', 'true');
    for (const c of ['area', 'cpu', 'rim', 'edge', 'core']) { const p = document.createElementNS(svg.namespaceURI, 'path'); p.setAttribute('class', c); svg.append(p); }
    const list = library().length
      ? h('div.strip', null, library().slice(0, 10).map(card))
      : h('p', null, t('no_games'));
    const air = h('canvas.air', { 'aria-hidden': 'true' });
    setTimeout(() => { paint(); showFrame(); flow(air, () => ({ load: stat.cpu / 100, boosted: !!boosted, motion: prefs.motion && !calm.matches })); });
    const fact = (k, id) => h('div.gauge', null, h('span', null, t(k)), h('b', { id, dir: 'ltr' }, '–'), h('small', { id: id + '-n' }));
    const gauge = (k, id) => h('div.gauge', null, h('span', null, t(k)), h('b', { id, dir: 'ltr' }), h('div.cells', { id: id + '-cells', 'aria-hidden': 'true' }, Array.from({ length: 24 }, () => h('i'))));
    return [
      h('section.hero', null, air,
        h('div.top', null, h('div', null, h('h1', { id: 'state' }), h('p', { id: 'note' }), btn(t('what_boost'), null, () => modal(t('what_boost'), 'plan', h('div.steps', null, ['mem', 'cpu', 'power', 'not'].map(k => h('div.row.step', null, h('span', null, h('b', null, t('wb_' + k)), h('small', null, t(`wb_${k}_d`))))))))),
          h('div.launch', null, h('button.boost', { id: 'boost', onclick: toggleBoost }), btn(t('deep'), 'optimize', deepBoost))),
        h('div.console', null, dial(), h('div.scope', null, svg, h('span.key.a', null, t('memory')), h('span.key.b', null, t('processor')), h('small', null, t('last_min')))),
        h('div.gauges.num', null, gauge('memory', 'mem'), gauge('processor', 'cpu'), fact('frame', 'frame'), fact('fps', 'won'))),
      h('section.tools', null, ['counter', 'ram', 'net_fix', 'repair', 'check', 'find'].map(k => h('button.tool', { onclick: () => openTool(k) }, icon(TOOLS[k]), t(k)))),
      h('div.lower', null, h('section.shelf', null,
        h('div.head', null, h('h2', null, t('your_games')), games.length > 0 && btn(t('all_games'), null, () => go('games'))), list),
        h('section.logbox', null, h('h2', null, t('log')), h('ul', { id: 'log' }, log.slice(0, 24).map(logLine)), !log.length && h('p', null, t('log_none'))))];
  },
  deals() {
    const SHOPS = { steam: 'Steam', epic: 'Epic Games', gog: 'GOG', xbox: 'Xbox / Microsoft Store', ubisoft: 'Ubisoft', gmg: 'Green Man Gaming', fanatical: 'Fanatical', gamesplanet: 'Gamesplanet', indiegala: 'IndieGala', itch: 'itch.io', other: t('de_other') };
    const MAIN = ['steam', 'epic', 'gog', 'xbox'], money = (v, c) => !v ? '' : c ? fmt(+v, { style: 'currency', currency: c }) : v;
    const when = (iso, k) => { const ms = new Date(iso) - Date.now(); if (!iso || !(ms > 0)) return ''; const n = ms / 36e5; return t(k, { n: n < 48 ? new Intl.NumberFormat(prefs.lang, { style: 'unit', unit: 'hour', unitDisplay: 'long' }).format(Math.max(1, Math.round(n))) : new Date(iso).toLocaleDateString(prefs.lang, { day: 'numeric', month: 'long' }) }); };
    const card = d => h('button.deal' + (d.free ? '.free' : ''), { onclick: () => call('deals_open', { url: d.url }).then(ok => ok || toast(t('failed'))), title: d.name },
      h('span.shot2', null, h('img', { src: d.image, alt: '', loading: 'lazy', decoding: 'async', referrerPolicy: 'no-referrer', onerror: e => { const i = e.target, small = i.src.replace('_2x.jpg', '.jpg'); if (small !== i.src) i.src = small; else i.remove(); } }), h('b.cut.num', null, d.from ? t('de_soon') : d.free ? t('de_free') : '-' + fmt(d.cut / 100, { style: 'percent' }))),
      h('span.info', null, h('b', null, d.name), h('small', null, SHOPS[d.store]), h('span.cost.num', null, d.old && h('s', null, money(d.old, d.currency)), h('b', null, d.free ? t('de_free') : d.near ? '≈ ' + money(d.near, coin) : money(d.price, d.currency))), d.near && h('small', null, t('de_real', { n: money(d.price, d.currency) })), h('small.till', null, d.from ? when(d.from, 'de_from') : when(d.until, 'de_until'))));
    const free = h('div.dealgrid.gifts'), grid = h('div.dealgrid'), state = h('p', { role: 'status' }, t('de_load')), warn = h('p'), freeHead = h('h2', { hidden: true }, t('de_now')), saleHead = h('h2', { hidden: true }, t('de_sale'));
    const clock = h('small.meta');
    let coin = 'USD', all = [], q = '', shop = 'all', order = 'hot';
    const fill = () => {
      const hit = all.filter(d => !(d.until && new Date(d.until) < Date.now()) && d.name.toLocaleLowerCase(prefs.lang).includes(q) && (shop === 'all' || (shop === 'rest' ? !MAIN.includes(d.store) : d.store === shop)));
      const gifts = hit.filter(d => d.free).sort((a, b) => !!a.from - !!b.from || MAIN.includes(b.store) - MAIN.includes(a.store));
      let sale = hit.filter(d => !d.free);
      if (order === 'cut') sale.sort((a, b) => b.cut - a.cut);
      else { const at = {}, rank = new Map(sale.map(d => [d, at[d.store] = (at[d.store] || 0) + 1])); sale.sort((a, b) => rank.get(a) - rank.get(b)); } // one from each store in turn
      free.replaceChildren(...gifts.map(card)); grid.replaceChildren(...sale.map(card));
      freeHead.hidden = !gifts.length; saleHead.hidden = !sale.length;
      state.textContent = hit.length ? '' : t(all.length ? 'no_match' : 'de_fail');
      deal(free.children); deal(grid.children);
    };
    const load = async fresh => {
      again.disabled = true; if (!all.length) state.textContent = t('de_load');
      const r = await call('deals_load', { lang: prefs.lang, fresh }).catch(() => null);
      again.disabled = false; if (r) { all = r.deals; coin = r.currency; clock.textContent = t('de_time', { n: new Date(r.time).toLocaleTimeString(prefs.lang, { timeStyle: 'short' }) }); }
      warn.textContent = r?.failed.length ? t('de_miss', { a: r.failed.map(k => SHOPS[k]).join(', ') }) : '';
      fill();
    };
    const again = iconBtn(t('de_again'), 'scan', () => load(true));
    load(false);
    // Stays current by itself while the page is open.
    const timer = setInterval(() => { if (!grid.isConnected) clearInterval(timer); else if (!document.hidden) load(true); }, 6e5);
    return h('div.page', null, h('div.head', null, h('h1', null, t('deals')), h('div.field', null, icon('search'), h('input', { type: 'search', placeholder: t('search_games'), 'aria-label': t('search_games'), oninput: e => { q = e.target.value.trim().toLocaleLowerCase(prefs.lang); fill(); } })), again),
      h('div.lead.tight', null, seg([['all', t('de_all')], ['steam', 'Steam'], ['epic', 'Epic'], ['gog', 'GOG'], ['xbox', 'Xbox'], ['rest', t('de_rest')]], shop, k => { shop = k; fill(); }, t('de_shop')), seg([['hot', t('de_hot')], ['cut', t('de_cut')]], order, k => { order = k; fill(); }, t('de_order')), clock),
      state, freeHead, free, saleHead, grid, warn, h('p.credit', null, t('de_credit')));
  },
  games() {
    const grid = h('div'), views = {
      mine(q) {
        const hit = library().filter(g => g.name.toLocaleLowerCase(prefs.lang).includes(q));
        grid.className = 'grid'; grid.replaceChildren(...hit.map(card));
        if (!hit.length) grid.replaceChildren(h('p', { style: 'grid-column:1/-1' }, t(games.length ? 'no_match' : 'no_games')));
        deal(grid.children);
      },
      async all(q) {
        const list = await (catalog ??= call('catalog_list').catch(() => []));
        if (shelf !== 'all') return;
        const own = new Map(games.flatMap(g => [[g.id, g], [g.name.toLowerCase(), g]]));
        grid.className = 'ranks';
        grid.replaceChildren(...list.map((c, i) => [c, i]).filter(([c]) => c.name.toLocaleLowerCase(prefs.lang).includes(q)).map(([c, i]) => {
          const g = c.id && own.get(c.id) || own.get(c.name.toLowerCase());
          return h('div.rank', null, h('span.num', null, fmt(i + 1)), h('b', null, c.name), h('small', null, t('k_' + c.kind)), h('small', null, c.guard && icon('shield'), c.guard || ''), g ? btn(t('open'), null, () => openGame(g)) : h('small', null, t('not_installed')));
        }));
        grid.append(h('div.promise', null, icon('plus'), h('div', null, h('b', null, t('unlisted')), h('small', null, t('unlisted_d'))), btn(t('add_game'), null, add)));
      } };
    let q = '';
    const add = async () => { if (await call('game_add').catch(() => false)) { await loadGames(); shelf = 'mine'; render(); } };
    const hint = h('p.hint');
    const fill = () => { hint.textContent = t(shelf === 'mine' ? 'right_click' : 'all_d'); views[shelf](q.toLocaleLowerCase(prefs.lang)); };
    fill();
    return h('div.page', null,
      h('div.head', null, h('h1', null, t('games')),
        h('div.field', null, icon('search'), h('input', { type: 'search', placeholder: t('search_games'), 'aria-label': t('search_games'), oninput: e => { q = e.target.value.trim(); fill(); } })),
        iconBtn(t('rescan'), 'scan', async () => { await loadGames(); fill(); toast(t('scanned')); }),
        prefs.hidden.length > 0 && btn(t('unhide', { n: fmt(prefs.hidden.length) }), 'hide', () => { setPref('hidden', []); render(); }),
        btn(t('add_game'), 'plus', add), games.length > 0 && btn(t('tune_all'), 'bolt', tuneAll, '.main')),
      h('div.lead.tight', null, seg([['mine', t('mine')], ['all', t('all_1000')]], shelf, k => { shelf = k; fill(); }, t('games')), hint), grid);
  },
  optimize() {
    const body = h('div');
    const views = {
      async windows() {
        const list = await call('tweaks_list').catch(() => []);
        const set = async (ids, on) => { if (!await call('tweaks_set', { ids, on }).catch(() => false)) { toast(t('failed')); show(); return false; } return true; };
        const groups = await Promise.all(Object.entries(TWEAKS).map(async ([k, ids]) => h('section.group', null, h('h2', null, t('w_' + k)), await switches(ids, show))));
        return [
          h('div.lead', null, h('p', null, t('windows_d')), btn(t('apply_rec'), null, async () => {
            const todo = list.filter(x => x.recommended && !x.on);
            if (!await set(todo.map(x => x.id), true)) return;
            for (const x of todo) { // switches go on one after another
              x.on = true;
              const box = body.querySelector(`[data-t="${x.id}"]`);
              if (box) { box.querySelector('input').checked = true; fast(box, { background: ['color-mix(in srgb,var(--green) 45%,transparent)', 'transparent'] }, { duration: 700 }); }
              if (prefs.motion) await new Promise(r => setTimeout(r, 140));
            }
            toast(t('applied'));
          }, '.main')),
          ...groups];
      },
      async apps() {
        const list = await call('open_apps').catch(() => []);
        return [h('div.lead', null, h('p', null, t(list.length ? 'apps_d' : 'no_apps'))),
          ...list.map(a => row(a.name, null, h('span.meta.num', null, bytes(a.mem)), btn(t('close'), null, async () => { await call('close_app', { name: a.name }).catch(() => {}); setTimeout(show, 1200); })))];
      },
      async startup() {
        const list = await call('startup_list').catch(() => []);
        return [h('div.lead', null, h('p', null, t('startup_d'))),
          ...list.map(x => row(x.name, null, x.scope !== 'user' && h('span.meta', null, t('admin')), sw(x.on, async on => { if (!await call('startup_set', { name: x.name, scope: x.scope, on }).catch(() => false)) { toast(t('failed')); show(); } })))];
      },
      async cleanup() {
        const n = await call('cleanup', { delete: false }).catch(() => 0);
        return [h('div.big.num', null, n ? bytes(n) : t('nothing')), h('p', { style: 'margin-bottom:1.25rem' }, t('cleanup_d')),
          h('button.btn.main', { disabled: !n, onclick: async e => { e.currentTarget.disabled = true; toast(t('cleaned', { n: bytes(await call('cleanup', { delete: true }).catch(() => 0)) })); show(); } }, t('clean'))];
      },
    };
    const show = async () => {
      const mine = tab, rows = await views[mine]();
      if (mine === tab) { const first = body.dataset.tab !== mine; body.dataset.tab = mine; body.replaceChildren(...rows.filter(Boolean)); if (first) deal(body.children); }
    };
    show();
    return h('div.page', null, h('div.head', null, h('h1', null, t('optimize'))),
      seg(Object.keys(views).map(k => [k, t(k)]), tab, k => { tab = k; show(); }, t('optimize')), body);
  },
  tools() {
    if (['find', 'big', 'copies'].includes(tool)) call('files_start', { fresh: false }).catch(() => {});
    if (!tool) return h('div.page', null, h('div.head', null, h('h1', null, t('tools'))), TOOL_GROUPS.map(([k, ids]) => h('section.kit', null, h('h2', null, t(k)),
      h('div', null, ids.map(id => h('button.tool', { 'data-t': id, onclick: () => openTool(id) }, icon(TOOLS[id]), h('span', null, h('b', null, t(id)), h('small', null, t('i_' + id)))))))));
    const body = h('div.toolbody', null, tools[tool]());
    return h('div.page', null, h('div.head', null, iconBtn(t('back'), 'back', () => { tool = null; page = ''; go('tools'); }), h('h1', null, t(tool))), body);
  },
  settings() {
    const s = (k, desc) => row(t('s_' + k), desc && t(desc), sw(prefs[k], v => setPref(k, v)));
    const parts = {
      appearance: () => [row(t('language'), t('language_d'), btn(LANGS[prefs.lang], null, openLangs)),
        h('div.liveries', { role: 'radiogroup', 'aria-label': t('theme') }, LIVERIES.map(k => h('button.livery', { role: 'radio', 'data-theme': k, 'aria-checked': String(k === document.documentElement.dataset.theme),
          onclick: e => { for (const b of e.currentTarget.parentNode.children) b.setAttribute('aria-checked', String(b === e.currentTarget)); setPref('theme', k); } }, h('i'), h('span', null, t('th_' + k))))),
        row(t('text_size'), null, seg([90, 100, 115, 130].map(k => [k, fmt(k / 100, { style: 'percent' })]), prefs.scale, v => setPref('scale', v), t('text_size'))),
        row(t('animations'), t('animations_d'), sw(prefs.motion, v => setPref('motion', v)))],
      boosting: () => [s('auto', 's_auto_d'), s('trim', 's_trim_d'), row(t('s_ram', { n: fmt(prefs.ram_at / 100, { style: 'percent' }) }), t('s_ram_d'), sw(prefs.ram, v => setPref('ram', v))),
        row(t('ram_at'), null, seg([70, 80, 85, 90].map(n => [n, fmt(n / 100, { style: 'percent' })]), prefs.ram_at, async v => { await setPref('ram_at', v); show('boosting'); }, t('ram_at'))), s('lower', 's_lower_d'), s('power', 's_power_d')],
      background: () => [s('start'), s('tray', 's_tray_d'), s('away', 's_away_d'), s('steamclose', 's_steamclose_d'), s('updates', 's_updates_d')],
      safety: () => [s('crash', 's_crash_d'), row(t('restore'), t('restore_d'), btn(t('restore_btn'), 'undo', () => confirm(t('restore'), t('restore_d'), t('restore_btn'), async () => toast(t(await call('tweaks_restore').catch(() => false) ? 'restored' : 'failed'))))),
        row(t('point'), t('i_point'), btn(t('open'), null, () => openTool('point')))],
      about: () => [h('div.about', null, h('img', { src: 'icon.png', alt: '', width: 72, height: 72 }), h('div', null, h('h2', null, 'Slipstream 1.2.3'), h('p', null, t('about_d')), h('div.lead', null, btn(t('up_check'), 'scan', async () => { const r = await findUpdate(); toast(t(r === null ? 'up_offline' : r ? 'up_found' : 'up_none', { n: r?.version })); })))),
        h('section.group.maker', null, h('h2', null, t('made_by', { a: 'jeaxwd' })), h('div.lead', null, btn('jeaxtech.org', 'globe', () => call('open_page', { id: 'site' })), btn('github.com/jeaxwdd', 'folder', () => call('open_page', { id: 'github' }))), h('p', null, t('rights')), h('div.lead', null, btn(t('license'), 'file', () => call('open_page', { id: 'license' })))),
        h('section.group', null, h('h2', null, t('shortcuts')), h('dl.specs', null, [['Ctrl+1 … 7', 'sc_pages'], ['Ctrl+F', 'find'], [prefs.rec.key_rec, 'rec_k_rec'], [prefs.rec.key_clip, 'rec_k_clip'], [prefs.rec.key_shot, 'rec_shot']].filter(([k]) => k).flatMap(([k, d]) => [h('dt', null, h('kbd', null, k)), h('dd', null, t(d))]))),
        h('section.group', null, h('h2', null, t('thanks')), h('p', null, t('thanks_d')), h('div.lead', null, btn(t('licenses_other'), 'file', () => call('open_page', { id: 'third' }))))],
    };
    const body = h('div.panel'), list = h('div.sections', { role: 'group', 'aria-label': t('settings') });
    const show = k => { section = k; for (const b of list.children) b.setAttribute('aria-pressed', String(b.dataset.k === k)); body.replaceChildren(h('h2', null, t(k)), ...parts[k]()); deal(body.children); };
    list.append(...Object.keys(parts).map(k => h('button', { 'data-k': k, onclick: () => show(k) }, t(k))), h('button', { onclick: () => go('record') }, t('record')));
    show(section);
    return h('div.page', null, h('div.head', null, h('h1', null, t('settings'))), h('div.split', null, list, body));
  },
  game() {
    const g = current, body = h('div.cols.gamebody'), page = h('div.page.gamepage'), wide = h('div.banner'), cover = h('span.art', null, h('span.name', null, g.name));
    loadArt(g.id, 'wide', wide); loadArt(g.id, 'cover', cover);
    let info = { config: true, running: false, opts: g.opts };
    const change = async (k, v) => {
      const r = await call('game_apply', { id: g.id, opts: { ...g.opts, [k]: v } }).catch(() => 'failed');
      info = await sync(g) || info;
      if (r !== 'ok') toast(t(REASON[r] || 'failed'));
      if (k !== 'args') draw();
    };
    const slot = (k, v) => h('div.gauge', null, h('span', null, t(k)), h('b', { dir: 'ltr' }, v ? fmt(Math.round(v[0])) : '–'), h('small', null, v ? t('fps_low', { n: fmt(Math.round(v[1])) }) : t('fps_unmeasured')));
    const list = rows => h('dl', null, rows.flatMap(([k, v]) => [h('dt', null, t(k)), h('dd', null, t(v))]));
    // The game's real values next to the ones that give the most frames.
    const sheet = () => {
      const seen = new Set(), list = (info.tips || []).filter(x => O[x.key] && !seen.has(O[x.key]) && seen.add(O[x.key])), pre = GUIDES[g.name.toLowerCase()] || (FIXED.test(g.name) ? 'gp_' : `g${g.kind || 'g'}k_`);
      const part = look => { const l = list.filter(x => x.look === look); return l.length ? [h('h3', null, t(look ? 'now_look' : 'now_same')), h('div.opts', null, l.map(x => { const k = O[x.key]; return h('div' + (x.good ? '.ok' : look ? '.may' : '.bad'), null, h('i.light'), h('span', null, t('o_' + k)), h('b.num', null, optValue(k, x.now)), !x.good && h('b.num.want', null, optValue(k, x.want))); }))] : []; };
      if (!list.length && !pre) return null;
      return h('div.panel', null, list.length > 0 && [h('h2', null, t('now_t')), h('p', null, t(info.cloud ? 'now_cloud' : list.every(x => x.good) ? 'now_all' : 'now_d')), part(false), part(true)].flat(),
        pre && [h('h2.next', null, t('guide_t', { g: g.name })), h('ul.guide', null, [1, 2, 3].map(n => h('li', null, t(pre + n))))]);
    };
    const draw = () => {
      const o = g.opts, d = gain(o), used = touched(o), light = g.kind === 'l';
      const presets = seg(['original', 'balanced', 'performance'].map(k => [k, t(k)]), o.preset, v => change('preset', v), t('graphics'));
      if (!info.config) for (const b of presets.children) b.disabled = true;
      const test = btn(t(busy ? 'fps_wait' : used ? 'fps_after_go' : 'fps_before_go'), 'pulse', async () => {
        busy = true; draw(); toast(t('fps_hint'), 'run');
        const r = await call('fps_test', { id: g.id }).catch(() => 'failed');
        busy = false; await sync(g); draw();
        toast(t(r === 'ok' ? 'fps_saved' : REASON[r] || 'failed'));
      });
      test.disabled = busy || info.running;
      const rows = ks => ks.map(k => {
        const locked = k === 'priority' && g.guard, box = sw(o[k], v => change(k, v));
        box.disabled = !!locked;
        return row(t(k === 'auto' ? 'auto_game' : k), locked ? t('locked', { a: g.guard }) : t('p_' + k + '_d'), box);
      });
      body.replaceChildren(
        h('div', null,
          h('div.panel', null, h('h2', null, t('for_game')), h('p', null, t('same_look')), rows(['auto', ...(info.tips?.some(x => !x.look && (!x.good || o.smooth)) && info.config ? ['smooth'] : []), 'priority', 'gpu', 'fso'])),
          h('div.panel', null, h('h2', null, t('graphics')), h('p', null, t(info.config ? 'graphics_d' : info.cloud ? 'now_cloud' : 'no_config')), presets, info.config && h('p.fine', null, t('graphics_warn'))),
          h('label.panel', null, h('h2', null, t('args')), h('p', null, t('args_d')), h('input.field', { value: o.args, spellcheck: false, dir: 'ltr', onchange: e => change('args', e.target.value.trim()) }))),
        h('div', null, sheet(),
          h('div.panel', null, h('h2', null, t('fps')), h('div.fps.num', null, slot('fps_before', o.before), slot('fps_after', o.after), d != null && h('div', { class: 'delta ' + (d >= 0 ? 'up' : 'down') }, percent(d))), h('p.fine', null, t('fps_d')), test),
          h('div.panel', null, h('h2', null, t('tips_same')), light ? h('p', null, t('tips_light')) : list(TIPS(report?.vendor).filter(([k]) => k !== 't_fps' || !FIXED.test(g.name))), !light && [h('h2', null, t('tips_look')), list(LOOKS(report?.vendor))]),
          h('div.panel', null, h('h2', null, t('safety')), h('p', null, t(g.guard ? 'safe_guard' : 'safe_plain', { a: g.guard })), used && btn(t('reset'), 'undo', async () => { await reset(g); info = await sync(g) || info; draw(); }))));
    };
    page.append(wide, h('div.gametop', null, cover, h('div', null,
      h('h1', null, g.name), h('p', null, [t(g.kind ? 'k_' + g.kind : 'unlisted_game'), g.guard].filter(Boolean).join(', ')),
      h('div.acts', null, btn(t('play'), 'play', () => play(g), '.main'), btn(t('tune'), 'bolt', () => tune(g)), iconBtn(t('more'), 'more', e => openMenu(e, g))))), body);
    wide.append(iconBtn(t('back'), 'back', () => go('games')));
    draw();
    sync(g).then(i => { info = i || info; if (body.isConnected) draw(); });
    pc().then(() => { if (body.isConnected) draw(); });
    return page;
  },
};
let catalog = null;
function openGame(g) { current = g; page = ''; go('game'); }
function openLangs() {
  const ul = h('ul');
  const fold = s => s.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replace(/ı/g, 'i');
  const names = new Intl.DisplayNames([prefs.lang], { type: 'language' }), eng = new Intl.DisplayNames(['en'], { type: 'language' });
  const fill = q => ul.replaceChildren(...Object.entries(LANGS)
    .filter(([k, n]) => fold(`${n} ${names.of(k)} ${eng.of(k)}`).includes(fold(q)))
    .map(([k, n]) => h('li', null, h('button', { lang: k, 'aria-current': k === prefs.lang ? 'true' : null, onclick: () => { $('#langs').close(); setPref('lang', k); } }, n, k === prefs.lang && icon('check')))));
  fill('');
  $('#langs').setAttribute('aria-label', t('language'));
  $('#langs').replaceChildren(h('div.top', null,
    h('div.field', null, icon('search'), h('input', { type: 'search', placeholder: t('search_lang'), 'aria-label': t('search_lang'), autofocus: true, oninput: e => fill(e.target.value.trim()) })),
    iconBtn(t('close'), 'close', () => $('#langs').close())), ul);
  $('#langs').showModal();
}
for (const d of document.querySelectorAll('dialog')) d.onclick = e => { if (e.target === d && d.className !== 'pixels') d.close(); };

// ---- live stripe: the last minute of memory use, 0 to 100% ----
function stripePath(hist0 = hist) {
  // Averaging neighbours keeps a sudden drop from kinking the wide stripe.
  const soft = hist0.map((_, i) => { const w = hist0.slice(Math.max(0, i - 4), i + 5); return w.reduce((a, b) => a + b) / w.length; });
  const y = i => 92 - soft[i] * 84;
  let d = `M-4 ${y(0)}`;
  const w = 108 / (N - 1), lean = i => (y(Math.min(N - 1, i + 1)) - y(Math.max(0, i - 1))) / 6;
  for (let i = 1; i < N; i++) {
    const x = i * w - 4;
    d += ` C${x - w * 2 / 3} ${y(i - 1) + lean(i - 1)} ${x - w / 3} ${y(i) - lean(i)} ${x} ${y(i)}`;
  }
  return d;
}
// Numbers count to their new value instead of jumping.
function roll(el, to, show) {
  const from = el.at ?? to, t0 = performance.now(), id = el.run = (el.run || 0) + 1;
  el.at = to;
  if (!prefs.motion || from === to) { el.textContent = show(to); return; }
  requestAnimationFrame(function step(now) {
    if (el.run !== id || !el.isConnected) return;
    const k = Math.min(1, Math.max(0, (now - t0) / 600));
    el.textContent = show(from + (to - from) * (1 - (1 - k) ** 3));
    if (k < 1) requestAnimationFrame(step);
  });
}
function paint() {
  if (page !== 'home' || !$('#state')) return;
  document.body.dataset.boosted = !!boosted;
  say($('#state'), stat.running ? t(boosted ? 'boosted_for' : 'playing', { g: stat.running[1] }) : t(boosted ? 'boosted' : 'ready'));
  $('#note').textContent = boosted ? t('result', { n: bytes(boosted.freed), m: fmt(boosted.apps) }) : t('idle');
  $('#boost').textContent = t(boosted ? 'unboost' : 'boost');
  roll($('#mem'), stat.used / 2 ** 30, v => `${fmt(v, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} / ${bytes(stat.total)}`);
  roll($('#cpu'), stat.cpu, v => fmt(Math.round(v) / 100, { style: 'percent' }));
  for (const [id, v] of [['mem', stat.used / stat.total], ['cpu', stat.cpu / 100]])
    [...$(`#${id}-cells`).children].forEach((c, i) => c.classList.toggle('lit', i < Math.round(v * 24)));
  const d = stripePath(), c = stripePath(load);
  for (const p of document.querySelectorAll('.hero .stripe path')) p.style.d = `path("${{ cpu: c, area: d + ' L104 100 L-4 100 Z' }[p.getAttribute('class')] || d}")`;
}
function push() {
  for (const [list, v] of [[hist, stat.used / stat.total], [load, stat.cpu / 100]]) { if (!list.length) list.push(...Array(N).fill(v)); list.push(v); list.shift(); }
}
// The boost in parts: choose, then watch each one run. Every run starts clean, so it can be repeated.
const PARTS = { mem: 'bolt', apps: 'window', power: 'power', dns: 'globe', temp: 'clean' };
function deepBoost() {
  const picks = new Set(prefs.picks || ['mem', 'apps', 'power', 'dns']), rest = ms => new Promise(r => setTimeout(r, prefs.motion ? ms : 0));
  const lane = h('div.lane', { 'aria-hidden': 'true' }), line = h('p', { role: 'status' }, t('deep_d')), list = h('div.steps.parts'), act = btn('', 'bolt', run, '.main');
  const d = modal(t('deep'), 'plan deep', line, lane, list, h('div.end', null, act));
  const label = () => { act.lastChild.textContent = picks.size ? t('deep_go', { n: fmt(picks.size) }) : t('deep_none'); act.disabled = !picks.size; };
  const rows = Object.fromEntries(Object.entries(PARTS).map(([k, i]) => [k, h('label.row.step.part', null, h('span.pic', null, icon(i)), h('span', null, h('b', null, t('bp_' + k)), h('small', null, t(`bp_${k}_d`))), h('span.end2'))]));
  const lanes = () => lane.replaceChildren(...[...picks].map(() => h('i')));
  const reset = () => { for (const k in rows) { rows[k].dataset.state = ''; rows[k].lastChild.replaceChildren(sw(picks.has(k), v => { v ? picks.add(k) : picks.delete(k); setPref('picks', [...picks]); label(); lanes(); })); } };
  list.replaceChildren(...Object.values(rows)); reset(); label(); lanes(); deal(list.children);
  async function run() {
    // Any earlier results are cleared first. The choice itself stays.
    const todo = Object.keys(PARTS).filter(k => picks.has(k));
    if (!todo.length) return;
    act.disabled = true; $('#sheet .change')?.remove(); d.classList.remove('won'); lanes();
    for (const k in rows) { const on = picks.has(k); rows[k].dataset.state = on ? 'wait' : 'skip'; rows[k].lastChild.replaceChildren(on ? '' : t('deep_skip')); }
    let freed = 0, bad = 0;
    for (const [i, k] of todo.entries()) {
      const row = rows[k], bar = lane.children[i];
      row.dataset.state = 'run'; bar.className = 'run'; line.textContent = t('deep_now', { a: t('bp_' + k) });
      const [n] = await Promise.all([call('boost_step', { id: k }).catch(() => null), rest(750)]);
      const ok = n != null; bad += !ok; if (k === 'mem' || k === 'temp') freed += n || 0;
      row.dataset.state = ok ? 'ok' : 'bad'; bar.className = ok ? 'ok' : 'bad';
      const out = h('b.num'); out.at = 0;
      row.lastChild.replaceChildren(out, icon(ok ? 'check' : 'close'));
      if (!ok) out.textContent = t('st_fail');
      else if (k === 'mem' || k === 'temp') n ? roll(out, n, bytes) : out.textContent = t('deep_clean');
      else if (k === 'apps') roll(out, n, v => t('deep_apps', { n: fmt(Math.round(v)) }));
      else out.textContent = t(n ? 'deep_ok' : 'deep_skip');
      fast(row.lastChild.lastChild, { transform: ['scale(0) rotate(-40deg)', 'scale(1.35)', 'none'] }, { duration: 420 });
      fast(row.firstChild, { transform: ['scale(1.25)', 'none'] }, { duration: 420 });
      await rest(160);
    }
    d.classList.toggle('won', !bad);
    [...lane.children].forEach((b, i) => fast(b, { transform: ['none', 'translateY(-.35rem)', 'none'] }, { duration: 420, delay: i * 70 }));
    line.textContent = bad ? t('deep_part', { n: fmt(bad) }) : t('deep_done', { n: bytes(freed) });
    await pull(); paint();
    if (!$('#sheet .change')) act.before(btn(t('deep_change'), 'back', e => { e.currentTarget.remove(); reset(); lanes(); label(); d.classList.remove('won'); line.textContent = t('deep_d'); }, '.change'));
    act.lastChild.textContent = t('deep_again'); act.disabled = false;
  }
}
async function toggleBoost() {
  const button = $('#boost');
  button.disabled = true; $('.hero').classList.add('scan');
  await call('boost_set', { on: !boosted }).catch(() => toast(t('failed')));
  button.disabled = false;
  const was = !!boosted;
  await pull();
  $('.hero')?.classList.remove('scan');
  if (!!boosted === was || !$('.hero')) return;
  paint();
  // The new colour spreads out from the button.
  const b = $('#boost').getBoundingClientRect(), r = $('.hero').getBoundingClientRect(), at = `${b.x + b.width / 2 - r.x}px ${b.y + b.height / 2 - r.y}px`;
  const wave = h('span.wave', { style: `background:var(${boosted ? '--hero' : '--hero-on'})` });
  $('.hero').prepend(wave);
  const run = fast(wave, { maskImage: [`radial-gradient(circle at ${at},transparent 0px,#000 40px)`, `radial-gradient(circle at ${at},transparent 1500px,#000 1540px)`] }, { duration: 900, easing: 'cubic-bezier(.3,0,.3,1)' });
  if (run) run.onfinish = () => wave.remove(); else wave.remove();
}
async function pull() {
  stat = await call('status').catch(() => stat);
  const was = pull.was;
  boosted = stat.boost; busy = stat.measuring;
  pull.was = { boost: !!boosted, game: stat.running?.[1] };
  // While a game runs, only the small core is needed. Without `tray`, closing the window would end the app.
  if (was && !was.game && pull.was.game && prefs.away && prefs.tray && !stat.measuring) setTimeout(async () => { const win = T?.window.getCurrentWindow(); if (win && stat.running && !stat.measuring && !$('#sheet').open && !await win.isFocused()) win.close(); }, 8000);
  if (was && was.game !== pull.was.game) note(t(pull.was.game ? 'playing' : 'closed', { g: pull.was.game || was.game }));
  if (was && was.boost !== pull.was.boost) note(pull.was.boost ? `${t('boosted')}. ${t('result', { n: bytes(boosted.freed), m: fmt(boosted.apps) })}` : t('boost_off'));
  for (const [id, v] of [['mem', stat.used / stat.total], ['cpu', stat.cpu / 100]]) { const el = $('#side-' + id); if (el) { el.lastChild.textContent = fmt(v, { style: 'percent' }); el.children[1].firstChild.style.width = v * 100 + '%'; } }
}
async function tick() {
  if (!document.hidden) { await Promise.all([pull(), page !== 'record' && rec.pull()]); push(); paint(); }
  setTimeout(tick, 2000);
}

// ---- opening: the stripe accelerates across the window, then becomes the live graph ----
async function intro() {
  const W = innerWidth, H = innerHeight, hero = $('.hero').getBoundingClientRect(), slot = $('.brand span').getBoundingClientRect();
  const graph = $('.hero .stripe').getBoundingClientRect(), rtl = document.documentElement.dir === 'rtl';
  const NS = 'http://www.w3.org/2000/svg', svg = document.createElementNS(NS, 'svg');
  // Both shapes use the same number of segments, so the browser can morph one into the other.
  const B = [[-80, H * .8], [W * .62, H * .8], [W * .74, H * .72], [W * .93, -120]];
  const at = u => [0, 1].map(i => (1 - u) ** 3 * B[0][i] + 3 * (1 - u) ** 2 * u * B[1][i] + 3 * (1 - u) * u * u * B[2][i] + u ** 3 * B[3][i]);
  const slope = u => [0, 1].map(i => (3 * (1 - u) ** 2 * (B[1][i] - B[0][i]) + 6 * (1 - u) * u * (B[2][i] - B[1][i]) + 3 * u * u * (B[3][i] - B[2][i])) / (N - 1) / 3);
  let from = 'M' + at(0), to = '';
  for (let i = 1; i < N; i++) {
    const a = (i - 1) / (N - 1), b = i / (N - 1), p = at(a), q = at(b), s = slope(a), e = slope(b);
    from += ` C${p[0] + s[0]} ${p[1] + s[1]} ${q[0] - e[0]} ${q[1] - e[1]} ${q[0]} ${q[1]}`;
  }
  let n = 0;
  to = stripePath().replace(/-?[\d.]+(e-?\d+)?/g, v => n++ % 2 ? graph.top + v * graph.height / 100 : graph.left + v * graph.width / 100);
  const paths = ['rim', 'edge', 'core'].map(c => {
    const p = document.createElementNS(NS, 'path');
    p.setAttribute('class', c); p.setAttribute('pathLength', 1); p.style.d = `path("${from}")`;
    svg.append(p); return p;
  });
  svg.setAttribute('class', 'stripe');
  const word = h('span.word', null, 'Slipstream'), field = h('div.field-blue', null, svg), splash = h('div', { id: 'splash', 'aria-hidden': 'true' }, field, word);
  document.body.append(splash);
  document.body.classList.add('opening');
  await call('ready').catch(() => {});
  await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));

  const runs = [], run = (el, frames, o) => { const a = el.animate(frames, { fill: 'both', ...o }); runs.push(a); return a; };
  const settle = { delay: 1350, duration: 750, easing: 'cubic-bezier(.7,0,.15,1)', composite: 'replace' };
  for (const p of paths) {
    run(p, { strokeDashoffset: [1, 0] }, { duration: 950, easing: 'cubic-bezier(.65,0,.45,1)' });
    const thin = getComputedStyle($('.hero .stripe .' + p.getAttribute('class'))).strokeWidth;
    run(p, { d: [`path("${from}")`, `path("${to}")`], strokeWidth: [getComputedStyle(p).strokeWidth, thin] }, settle);
  }
  const box = word.getBoundingClientRect(), k = slot.height / box.height;
  run(word, { clipPath: ['inset(-20% 100% -20% 0)', 'inset(-20% -5% -20% 0)'] }, { delay: 330, duration: 520, easing: 'cubic-bezier(.22,1,.36,1)' });
  run(word, { transform: ['none', `translate(${slot.left - box.left}px,${slot.top - box.top}px) scale(${k})`], color: ['#fff', getComputedStyle($('.brand')).color] }, settle);
  const cut = `inset(0px ${W - hero.right}px ${H - hero.bottom}px ${hero.left}px round ${rtl ? '0px 0px 32px 0px' : '0px 0px 0px 32px'})`;
  run(field, { clipPath: ['inset(0px 0px 0px 0px round 0px)', cut] }, settle);

  const skip = () => runs.forEach(a => a.finish()); // any click or key goes straight to the app
  addEventListener('pointerdown', skip); addEventListener('keydown', skip);
  await Promise.all(runs.map(a => a.finished));
  removeEventListener('pointerdown', skip); removeEventListener('keydown', skip);
  document.body.classList.remove('opening');
  splash.remove();
}

// ---- frame ----
const NAV = ['home', 'games', 'deals', 'record', 'optimize', 'tools', 'settings'];
const rec = recorder({ call, h, icon, t, fmt, bytes, prefs, setPref, sw, row, btn, iconBtn, seg, toast, fast, group, go, confirm, render: () => render(), src: p => T ? T.core.convertFileSrc(p) : p });
pages.record = rec.record; pages.edit = rec.edit;
function chrome() {
  const w = T?.window.getCurrentWindow();
  $('#controls').replaceChildren(...[['minimize', 'min', () => w?.minimize()], ['maximize', 'max', () => w?.toggleMaximize()], ['close', 'close', () => w?.close()]]
    .map(([k, i, f]) => h('button', { onclick: f, 'aria-label': t(k), title: t(k) }, icon(i))));
  $('nav').replaceChildren(h('i'), ...NAV.map(k => h('button', { onclick: () => { if (k === 'tools') { tool = null; page = ''; } go(k); }, id: 'nav-' + k }, icon(k), h('span', null, t(k)))));
  const live = (id, k) => h('div', { id: 'side-' + id }, h('span', null, t(k)), h('span.meter', null, h('i')), h('b.num', { dir: 'ltr' }, '–'));
  $('#side').replaceChildren(live('cpu', 'processor'), live('mem', 'memory'), h('button.by', { onclick: () => { section = 'about'; go('settings'); } }, t('made_by', { a: 'jeaxwd' })));
  offerUpdate();
  mark();
}
// A button above the meters as soon as jeaxtech.org has a newer version. One press downloads, checks and installs it.
let update = null;
async function findUpdate() { const r = await call('update_check').catch(() => null); if (r !== null || !update) update = r; offerUpdate(); return r; }
function offerUpdate() {
  $('#update')?.remove();
  if (!update) return;
  const label = h('span', null, t('up_go', { n: update.version })), bar = h('i'), b = h('button.btn', { id: 'update', title: update.notes || null, onclick: async () => {
    b.disabled = true; label.textContent = t('up_load', { n: fmt(0, { style: 'percent' }) });
    call('update_start').catch(() => {});
    for (let at = 0; b.isConnected;) {
      await new Promise(r => setTimeout(r, 200));
      const n = await call('update_step').catch(() => at);
      if (n === -1) { b.disabled = false; bar.style.width = 0; label.textContent = t('up_go', { n: update.version }); toast(t('up_failed')); return; }
      if (n < 0) continue;
      at = n; bar.style.width = n + '%'; label.textContent = n >= 100 ? t('up_install') : t('up_load', { n: fmt(n / 100, { style: 'percent' }) });
    }
  } }, bar, icon('scan'), label);
  $('#side').prepend(b);
  fast(b, { opacity: [0, 1], transform: ['translateY(1rem)', 'none'] }, { duration: 450 });
}
if (prefs.updates) { setTimeout(findUpdate, 4000); setInterval(() => prefs.updates && !document.hidden && findUpdate(), 3600e3); }
function mark() {
  document.body.dataset.page = page;
  const here = { game: 'games', edit: 'record' }[page] || page;
  NAV.forEach((k, i) => {
    $('#nav-' + k).toggleAttribute('aria-current', k === here);
    if (k !== here) return;
    const pill = $('nav i'), was = pill.at ?? i;
    pill.at = i; pill.style.transform = `translateY(${i * 3.15}rem)`;
    if (was !== i) fast(pill, { transform: [`translateY(${was * 3.15}rem)`, `translateY(${(was + i) / 2 * 3.15}rem) scaleY(${1 + Math.abs(i - was) * .35}) scaleX(.94)`, `translateY(${i * 3.15}rem)`] }, { duration: 420 });
  });
}
function render() { $('main').replaceChildren(...[pages[page]()].flat()); $('main').scrollTop = 0; }
function go(p) {
  if (p === page) return;
  page = p; mark(); render();
  const title = $('main h1');
  if (title && !title.dataset.v) decode(title);
  const top = $('.hero') ? [$('.hero .top'), $('.gauges'), ...document.querySelectorAll('.tool, .strip .game')] : [$('.head'), ...document.querySelectorAll('.page > :not(.head):not(.grid):not(.toolbody):not(.ranks), .toolbody > *')];
  deal(top);
}
// Covers lean towards the pointer and catch the light.
addEventListener('pointermove', e => {
  const art = e.target.closest?.('.game')?.querySelector('.art');
  if (!art || !prefs.motion || calm.matches) return;
  const r = art.getBoundingClientRect(), x = (e.clientX - r.x) / r.width, y = (e.clientY - r.y) / r.height;
  art.style.setProperty('--x', x); art.style.setProperty('--y', Math.min(1, y));
}, { passive: true });
addEventListener('keydown', e => {
  if (e.ctrlKey && e.key === 'f') { e.preventDefault(); if (!document.querySelector('dialog[open]')) openTool('find'); return; }
  const i = '1234567'.indexOf(e.key);
  if (e.ctrlKey && i >= 0 && !document.querySelector('dialog[open]')) $('#nav-' + NAV[i]).click();
});
// Once the home page scrolls, the window buttons need ground under them.
$('main').addEventListener('scroll', e => $('#bar').classList.toggle('solid', e.target.scrollTop > 8), { passive: true });
if (T) addEventListener('contextmenu', e => { if (!e.target.matches('input')) e.preventDefault(); });
async function loadGames() { games = await call('games').catch(() => games); }

en = await fetch('lang/en.json').then(r => r.json());
await loadLang(); look();
await Promise.all([pull(), loadGames()]);
push(); chrome(); render();
await document.fonts.ready;
const first = await call('first_open').catch(() => true);
if (first && prefs.motion && !matchMedia('(prefers-reduced-motion: reduce)').matches) await intro();
else call('ready').catch(() => {});
setTimeout(tick, 2000);
