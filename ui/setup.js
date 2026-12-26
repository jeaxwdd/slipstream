import { flow } from './flow.js';
const T = window.__TAURI__, call = (c, a) => T.core.invoke(c, a), win = T.window.getCurrentWindow();
const TEXTS = await (await fetch('setup-lang.json')).json();
const WORDS = ['where', 'change', 'need', 'terms', 'read', 'install', 'working', 'keep', 'ready', 'start', 'back', 'close', 'write', 'space', 'failed'];
const $ = s => document.querySelector(s), calm = matchMedia('(prefers-reduced-motion: reduce)');
const h = (tag, props, ...kids) => {
  const [name, ...cls] = tag.split('.'), e = document.createElement(name); e.className = cls.join(' ');
  for (const [k, v] of Object.entries(props || {})) k.startsWith('on') ? e.addEventListener(k.slice(2), v) : v != null && v !== false && e.setAttribute(k, v);
  e.append(...kids.flat().filter(x => x != null && x !== false)); return e;
};
const sys = navigator.language, has = l => TEXTS[l] && l;
let lang = has(sys) || (/^zh-(HK|MO|Hant)/.test(sys) && 'zh-TW') || Object.keys(TEXTS).find(l => l.split('-')[0] === sys.split('-')[0]) || 'en';
const t = (k, n) => TEXTS[lang][WORDS.indexOf(k) + 1].replace('{n}', n);
const info = await call('info');
let dir = info.dir, percent = 0, finished = false, busy = false, moving = false;

flow($('#air'), () => ({ load: busy ? .25 + percent / 130 : .12, boosted: busy || finished, motion: !calm.matches }));

const page = $('main'), ease = 'cubic-bezier(.7,0,.2,1)';
/** Changes the page while the blades cover the window. The parts of the new page then follow one after another. */
async function show(build, sweep = true) {
  if (moving) return;
  moving = true;
  const back = document.documentElement.dir === 'rtl', x = n => `translateX(${back ? -n : n}%) skewX(-24deg)`;
  const swap = () => { page.replaceChildren(...build()); page.querySelector('[data-focus]')?.focus({ preventScroll: true }); };
  if (calm.matches) { swap(); moving = false; return; }
  if (sweep) {
    const run = (from, to, o) => Promise.all([...$('#blades').children].map((b, i) => b.animate({ transform: [x(from), x(to)] }, { duration: 420, delay: i * 70, easing: ease, fill: 'both', ...o }).finished));
    await run(-120, 0); swap(); run(0, 120, { easing: 'cubic-bezier(.4,0,.1,1)' });
  } else swap();
  [...page.children].forEach((e, i) => e.animate({ opacity: [0, 1], transform: [`translateX(${back ? -2.5 : 2.5}rem)`, 'none'] }, { duration: 520, delay: 120 + i * 70, easing: 'cubic-bezier(.16,1,.3,1)', fill: 'backwards' }));
  moving = false;
}
const speak = l => { document.documentElement.lang = l; document.documentElement.dir = ['ar', 'ur', 'fa'].includes(l) ? 'rtl' : 'ltr'; };

// 1. The language, always asked in English. Arrow keys walk through the list.
function language() {
  speak('en');
  const list = h('div.tongues', { role: 'radiogroup', 'aria-label': 'Language' });
  const pick = (l, focus) => { lang = l; for (const b of list.children) { const on = b.dataset.l === l; b.setAttribute('aria-checked', on); b.tabIndex = on ? 0 : -1; if (on && focus) b.focus(); } };
  const all = Object.keys(TEXTS);
  list.append(...all.map(l => h('button', { role: 'radio', 'data-l': l, lang: l, onclick: () => pick(l, true), ondblclick: () => show(place) }, TEXTS[l][0])));
  list.addEventListener('keydown', e => {
    const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 5, ArrowUp: -5 }[e.key];
    if (e.key === 'Enter') { e.preventDefault(); show(place); }
    if (by) { e.preventDefault(); const n = all.indexOf(lang) + by; if (all[n]) pick(all[n], true); }
  });
  pick(lang); list.querySelector('[aria-checked=true]').dataset.focus = '';
  return [h('h1', null, 'Choose your language'), h('p', null, 'Slipstream will start in this language. You can change it later in the settings.'), list,
    h('div.foot', null, h('button.boost', { onclick: () => show(place) }, 'Continue'))];
}
// 2. The folder and the license.
function place() {
  speak(lang);
  const path = h('b', null, dir), wrong = h('p.wrong', { role: 'alert', hidden: '' });
  const go = h('button.boost', { 'data-focus': '', onclick: async () => {
    go.disabled = true; wrong.hidden = true;
    const r = await call('install', { dir, lang }).catch(() => 'failed');
    go.disabled = false;
    if (r !== 'ok') { wrong.textContent = t(r); wrong.hidden = false; return; }
    busy = true; percent = 0; await show(running); follow();
  } }, t('install'));
  return [h('h1', null, t('where')),
    h('div.place', null, path, h('button.btn', { onclick: async () => { const d = await call('pick').catch(() => null); if (d) { path.textContent = dir = d; wrong.hidden = true; } } }, t('change'))),
    h('p.note', null, info.old ? t('keep') : t('need', new Intl.NumberFormat(lang, { style: 'unit', unit: 'megabyte' }).format(Math.ceil(info.need / 2 ** 20)))), wrong,
    h('div.foot', null, h('div', null, h('p.terms', null, t('terms'), h('button', { onclick: read }, t('read'))), h('div.acts', { style: 'margin-top:1rem' }, h('button.btn', { onclick: () => show(language) }, t('back')))), go)];
}
async function read() { const d = $('#paper'); d.querySelector('pre').textContent = await call('license'); const b = d.querySelector('.btn'); b.textContent = t('close'); b.onclick = () => d.close(); d.showModal(); }
// 3. Progress, counted from the files that are really there.
function running() {
  const n = () => percent + '%';
  return [h('div.run', { style: `--p:${percent}` }, h('h1', { role: 'status' }, t('working')), h('span.count', { 'aria-hidden': 'true' }, h('span', null, n()), h('i', null, n())), h('div.track', { role: 'progressbar', 'aria-valuemin': 0, 'aria-valuemax': 100, 'aria-label': t('working') }, h('i')))];
}
async function follow() {
  let real = 0;
  while (percent < 100) {
    await new Promise(r => setTimeout(r, 40));
    if (real < 100) real = await call('progress').catch(() => real);
    if (real < 0) { busy = false; return show(broken); }
    // The number never jumps, it runs after the real value.
    if (percent < real) percent = Math.min(real, percent + Math.max(1, Math.round((real - percent) / 8)));
    const run = $('.run'); if (!run) continue;
    run.style.setProperty('--p', percent); run.querySelector('.track').setAttribute('aria-valuenow', percent);
    for (const e of run.querySelectorAll('.count>*')) e.textContent = percent + '%';
  }
  await new Promise(r => setTimeout(r, 450));
  busy = false; finished = true; await show(ready);
}
const leave = () => win.close();
// 4. Ready.
function ready() {
  const art = h('div'); // a plate with the app's cut corners, and a tick that draws itself
  art.innerHTML = '<svg viewBox="0 0 100 100" aria-hidden="true"><path class="plate" d="M0 0h80l20 20v80H20L0 80z"/><path class="tick" pathLength="1" d="m28 52 16 16 30-36"/></svg>';
  if (!calm.matches) {
    art.querySelector('.plate').animate({ transform: ['translate(50px,50px) scale(.2) rotate(-24deg) translate(-50px,-50px)', 'none'] }, { duration: 600, delay: 160, easing: 'cubic-bezier(.16,1.3,.3,1)', fill: 'backwards' });
    art.querySelector('.tick').animate({ strokeDashoffset: [1, 0], opacity: [0, 1, 1] }, { duration: 420, delay: 620, easing: 'cubic-bezier(.65,0,.35,1)', fill: 'backwards' });
  }
  return [h('div.done', null, art, h('div', null, h('h1', { role: 'status' }, t('ready')))),
    h('div.foot', null, h('button.btn', { onclick: leave }, t('close')), h('button.boost', { 'data-focus': '', onclick: async e => { e.currentTarget.disabled = true; await call('start', { dir }).catch(() => {}); leave(); } }, t('start')))];
}
function broken() {
  return [h('div.done', null, h('h1', { role: 'alert', style: 'font-size:1.8rem;max-width:34ch' }, t('failed'))),
    h('div.foot', null, h('button.btn', { onclick: leave }, t('close')), h('button.boost', { 'data-focus': '', onclick: () => show(place) }, t('back')))];
}
$('#min').onclick = () => win.minimize(); $('#close').onclick = () => { if (!busy) leave(); };
addEventListener('contextmenu', e => e.preventDefault());
await document.fonts.ready;
show(language, false);
