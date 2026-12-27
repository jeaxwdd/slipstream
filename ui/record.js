// Recording page and clip editor. `x` carries the shared helpers from app.js.
export function recorder(x) {
  const { call, h, icon, t, fmt, bytes, prefs, setPref, sw, row, btn, iconBtn, seg, toast, fast, group, go } = x;
  let tab = 'clips', state = null, clip = null, screens = [[1920, 1080, 60]];
  const clock = s => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const exact = s => `${clock(s)}.${Math.floor(s % 1 * 10)}`;
  const set = (k, v) => setPref('rec', { ...prefs.rec, [k]: v });
  const ERR = { disk: 'rec_disk', capture: 'rec_capture', empty: 'rec_empty', save: 'rec_save', missing: 'rec_missing' };

  // Reads the recorder once. Finished and failed work is reported exactly once.
  async function pull() {
    state = await call('rec_state').catch(() => state);
    if (!state) return;
    if (state.error) toast(t(ERR[state.error] || 'failed'));
    if (state.saved) { toast(t('rec_saved', { g: state.saved })); if (document.body.dataset.page === 'record' && tab === 'clips') x.render(); }
    document.querySelector('#nav-record')?.classList.toggle('live', state.recording != null);
  }
  const rate = () => {
    const r = prefs.rec, s = screens[r.monitor] || screens[0], own = r.height, H = own && own < s[1] ? own : s[1], W = s[0] * H / s[1];
    return W * H * r.fps * { low: .04, mid: .065, high: .11 }[r.quality] / 8 + 20000; // bytes a second, as in rec.rs
  };

  // A button that takes the next key combination.
  function keyBtn(k) {
    const show = () => prefs.rec[k] || t('key_none');
    const b = btn(show(), null, () => { b.textContent = t('key_press'); b.classList.add('wait'); });
    const end = () => { b.classList.remove('wait'); b.textContent = show(); };
    b.onblur = end;
    b.onkeydown = async e => {
      if (!b.classList.contains('wait')) return;
      e.preventDefault(); e.stopPropagation();
      if (e.key === 'Escape') return end();
      const key = /^Key([A-Z])$|^Digit(\d)$|^(F\d{1,2})$/.exec(e.code), name = key && (key[1] || key[2] || key[3]);
      if (e.key === 'Backspace') { await set(k, ''); return end(); }
      if (!name || (name === 'F4' && e.altKey)) return;
      const combo = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', name].filter(Boolean).join('+');
      if (combo === name && name[0] !== 'F' || name === 'F') return toast(t('key_need'));
      if (['key_clip', 'key_rec', 'key_shot'].some(o => o !== k && prefs.rec[o] === combo)) return toast(t('key_used'));
      await set(k, combo); end();
      setTimeout(async () => { await pull(); if (state?.busy_keys.includes(combo)) toast(t('key_taken', { a: combo }), 'bad'); }, 400);
    };
    return b;
  }

  function record() {
    const time = h('b.num', { dir: 'ltr' }), note = h('span'), lamp = h('i.lamp');
    const main = h('button.boost', { onclick: async () => { main.disabled = true; await call('rec_toggle').catch(() => {}); await pull(); main.disabled = false; draw(); } });
    const save = btn('', 'bolt', async () => { save.disabled = true; if (await call('rec_clip').catch(() => false)) fast(deck, { boxShadow: ['inset 0 0 0 3px var(--stripe)', 'inset 0 0 0 0 transparent'] }, { duration: 900 }); await pull(); draw(); });
    const shot = btn(t('rec_shot'), 'image', async () => { shot.disabled = true; await call('rec_shot').catch(() => {}); await pull(); shot.disabled = false; });
    const deck = h('section.deck', null,
      h('div.reel', null, lamp, h('div', null, time, note)), h('div.deckside', null, main, h('div.pair', null, save, shot)));
    const slow = h('p.fine', { hidden: '' }, t('rec_slow'));
    const draw = () => {
      slow.hidden = !state?.slow;
      const on = state?.recording != null, r = prefs.rec;
      deck.classList.toggle('on', on); deck.classList.toggle('armed', !on && !!state?.live);
      time.textContent = on ? clock(state.recording) : state?.live ? t('rec_armed') : t('rec_off');
      note.textContent = on ? t('rec_on_d') : state?.live ? t('rec_armed_d', { n: fmt(Math.max(1, state.held)) }) : t(r.replay !== 'off' ? 'rec_wait_d' : 'rec_off_d');
      main.textContent = t(on ? 'rec_stop' : 'rec_start');
      save.lastChild.textContent = t('rec_clip', { n: fmt(r.seconds) });
      save.disabled = !state?.live;
      save.title = r.key_clip; shot.title = r.key_shot; main.title = r.key_rec;
    };
    draw();
    const body = h('div');
    const views = { clips, setup };
    const show = () => body.replaceChildren(...[views[tab]()].flat());
    show();
    (async () => { for (;;) { await pull(); if (state) draw(); await new Promise(r => setTimeout(r, 700)); if (!deck.isConnected) return; } })();
    const keys = h('p.keys', null, ...[['key_rec', 'rec_k_rec'], ['key_clip', 'rec_k_clip'], ['key_shot', 'rec_shot']].filter(([k]) => prefs.rec[k]).flatMap(([k, s]) => [h('kbd', null, prefs.rec[k]), h('span', null, t(s))]));
    return h('div.page', null, h('div.head', null, h('h1', null, t('record')), iconBtn(t('rec_folder'), 'folder', () => state && call('open_path', { path: state.folder, reveal: false }).catch(() => {}))),
      deck, slow, keys, seg([['clips', t('clips')], ['setup', t('rec_setup')]], tab, k => { tab = k; show(); }, t('record')), body);
  }

  function setup() {
    const r = prefs.rec, s = screens[r.monitor] || screens[0], size = h('p.num.fine'), ringSize = h('p.num.fine');
    const redo = () => { size.textContent = t('rec_size', { n: bytes(rate() * 60) }); ringSize.textContent = t('rec_ring', { n: bytes(rate() * prefs.rec.seconds) }); };
    const pick = (k, opts, label) => seg(opts, r[k], v => { set(k, v); redo(); }, label);
    const picture = [
      row(t('rec_height'), null, pick('height', [[0, t('original')], ...[1440, 1080, 720].filter(n => n < s[1]).map(n => [n, n + 'p'])], t('rec_height'))),
      row(t('rec_fps'), null, pick('fps', [30, 60, 120].filter(n => n <= 60 || n <= s[2] + 1).map(n => [n, String(n)]), t('rec_fps'))),
      row(t('rec_quality'), null, pick('quality', ['low', 'mid', 'high'].map(k => [k, t('q_' + k)]), t('rec_quality')))];
    const long = n => n < 60 ? t('sec', { n: fmt(n) }) : n % 60 ? `${t('mins', { n: fmt(Math.floor(n / 60)) })} ${t('sec', { n: fmt(n % 60) })}` : t('mins', { n: fmt(n / 60) });
    const len = h('b.num.len', null, long(r.seconds)), range = h('input', { type: 'range', min: 10, max: 300, step: 5, value: r.seconds, 'aria-label': t('rec_seconds'),
      oninput: () => { len.textContent = long(+range.value); }, onchange: () => { set('seconds', +range.value); presets(); redo(); } });
    const quick = h('div'), presets = () => quick.replaceChildren(seg([30, 60, 120, 300].map(n => [n, long(n)]), prefs.rec.seconds, n => { range.value = n; len.textContent = long(n); set('seconds', n); redo(); }, t('rec_seconds')));
    presets(); redo();
    const box = h('div.cols', null,
      h('div.panel', null, h('h2', null, t('rec_replay')), h('p', null, t('rec_when_d')),
        row(t('rec_when'), null, pick('replay', ['off', 'game', 'always'].map(k => [k, t('replay_' + k)]), t('rec_when'))),
        h('div.row.stack', null, h('span', null, h('b', null, t('rec_seconds'))), len, h('div.slide', null, range), quick), ringSize),
      h('div.panel', null, h('h2', null, t('rec_picture')), h('p', null, t('rec_picture_d')), ...picture,
        ...(screens.length > 1 ? [row(t('rec_monitor'), null, pick('monitor', screens.map((m, i) => [i, `${i + 1}: ${m[0]}×${m[1]}`]), t('rec_monitor')))] : []), size),
      h('div.panel', null, h('h2', null, t('rec_keys')), h('p', null, t('rec_keys_d')),
        ...[['key_clip', 'rec_k_clip'], ['key_rec', 'rec_k_rec'], ['key_shot', 'rec_shot']].map(([k, l]) => row(t(l), state?.busy_keys.includes(r[k]) ? t('key_taken', { a: r[k] }) : null, keyBtn(k)))),
      h('div.panel', null, h('h2', null, t('rec_notice')),
        row(t('notice_on'), t('notice_d'), sw(r.notice, v => set('notice', v))), row(t('tick_on'), null, sw(r.tick, v => set('tick', v))), btn(t('notice_try'), 'play', () => call('notice_test'))),
      h('div.panel', null, h('h2', null, t('rec_where')), h('p', { dir: 'ltr' }, state?.folder || ''), r.folder && state && state.folder !== r.folder && h('p.fine', null, `${t('rec_pick_bad')} (${r.folder})`),
        h('div.lead', null, btn(t('rec_pick'), 'folder', async () => {
          const d = await call('rec_folder_pick').catch(() => null);
          if (d === '') return toast(t('rec_pick_bad'));
          if (d) { await set('folder', d); await pull(); x.render(); }
        }), r.folder && btn(t('rec_pick_back'), 'undo', async () => { await set('folder', ''); await pull(); x.render(); }))),
      h('div.panel', null, h('h2', null, t('rec_sound_t')),
        ...voices(),
        row(t('rec_cursor'), null, sw(r.cursor, v => set('cursor', v)))));
    return [box, h('p.fine', null, t('rec_private'))];
  }

  // PC sound and microphone: on or off, how loud, which microphone, and a live look at both.
  function voices() {
    const r = prefs.rec, bars = {}, notes = h('p.fine', { role: 'status' });
    const part = (k, d) => {
      const n = h('b.num.len', null, fmt(r['vol_' + k] / 100, { style: 'percent' })), name = t('vol_' + k);
      const vol = h('input', { type: 'range', min: 0, max: 200, step: 5, value: r['vol_' + k], 'aria-label': name, disabled: !r[k],
        oninput: () => { n.textContent = fmt(vol.value / 100, { style: 'percent' }); }, onchange: () => set('vol_' + k, +vol.value) });
      bars[k] = h('i');
      return [row(t('rec_' + k), t(d), sw(r[k], v => { vol.disabled = !v; set(k, v); })),
        h('div.row.stack', null, h('span', null, h('b', null, name)), n, h('div.slide', null, vol), h('div.meter.live', { 'aria-hidden': 'true' }, bars[k]))];
    };
    const mics = h('select.field', { 'aria-label': t('mic_pick'), onchange: () => set('mic_id', mics.value) }, h('option', { value: '' }, t('mic_auto')));
    call('mics').catch(() => []).then(all => {
      mics.append(...all.map(([id, name]) => h('option', { value: id }, name)));
      if (r.mic_id && !all.some(m => m[0] === r.mic_id)) mics.append(h('option', { value: r.mic_id }, t('mic_gone')));
      mics.value = r.mic_id;
    });
    let end = 0;
    const allow = btn(t('mic_allow'), 'lock', () => call('open_page', { id: 'mic' })), stop = () => { end = 0; call('sound_try', { on: false }); };
    allow.hidden = true;
    const go = btn(t('voice_try'), 'pulse', async () => {
      if (end) return stop();
      end = Date.now() + 15000; let heard = 0;
      go.lastChild.textContent = t('voice_stop'); notes.textContent = t('voice_say'); allow.hidden = true;
      await call('sound_try', { on: true });
      let problem = 0;
      while (Date.now() < end && go.isConnected) {
        const [sound, mic, bad] = await call('sound_levels').catch(() => [0, 0, 0]);
        problem = bad; heard = Math.max(heard, mic);
        // The square root makes quiet speech visible; a full bar turns orange because it is too loud.
        for (const [k, v] of [['sound', sound], ['mic', mic]]) { bars[k].style.width = Math.min(100, Math.sqrt(v) * 100) + '%'; bars[k].classList.toggle('hot', v > .95); }
        await new Promise(r => setTimeout(r, 80));
      }
      stop();
      for (const b of Object.values(bars)) b.style.width = 0;
      go.lastChild.textContent = t('voice_try');
      const bad = problem === 1 ? 'mic_none' : problem === 2 || heard < .003 ? 'mic_quiet' : null;
      notes.textContent = t(bad || 'mic_good'); allow.hidden = bad !== 'mic_quiet';
    });
    return [...part('sound', 'rec_sound_d'), ...part('mic', 'rec_mic_d'), row(t('mic_pick'), null, mics), h('div.lead', null, go, allow), notes];
  }

  function clips() {
    const grid = h('div.clips');
    call('clips_list').catch(() => []).then(list => {
      grid.replaceChildren(...list.map(c => {
        const face = h('span.shot', null, icon(c.image ? 'image' : 'play'));
        call('clip_thumb', { path: c.path, time: c.time }).catch(() => null).then(src => src && face.prepend(h('img', { src, alt: '' })));
        return h('div.clip', null, h('button.open', { 'aria-label': c.name, onclick: () => c.image ? call('open_path', { path: c.path, reveal: false }) : edit(c) }, face),
          h('div.under', null, h('div', null, h('b', { title: c.name }, c.name.replace(/^Slipstream /, '')), h('small.num', null, `${new Date(c.time).toLocaleString(prefs.lang, { dateStyle: 'medium', timeStyle: 'short' })}, ${bytes(c.size)}`)),
            iconBtn(t('reveal'), 'folder', () => call('open_path', { path: c.path, reveal: true })), iconBtn(t('delete'), 'clean', () => remove(c))));
      }));
      if (!list.length) grid.replaceChildren(h('p.empty', null, t('no_clips')));
    });
    return grid;
  }
  function remove(c, after = x.render) {
    x.confirm(t('delete_q'), t('delete_d', { g: c.name }), t('delete'), async () => { const ok = await call('clip_delete', { path: c.path }).catch(() => false); toast(t(ok ? 'deleted' : 'failed')); after(); });
  }
  function edit(c) { clip = c; go('edit'); }

  // ---- editor ----
  function editor() {
    const c = clip, page = h('div.page.editor');
    const back = () => go('record');
    const name = h('input.field', { value: c.name, 'aria-label': t('clip_name'), spellcheck: false, onchange: async () => {
      const to = name.value.trim();
      if (to === c.name) return;
      // The player holds the file open, so let go of it first.
      video.pause(); video.removeAttribute('src'); video.load();
      await new Promise(r => setTimeout(r, 250));
      const ok = await call('clip_rename', { path: c.path, name: to }).catch(() => false);
      if (ok) { c.path = c.path.slice(0, c.path.length - c.name.length - 4) + to + '.mp4'; c.name = to; } else name.value = c.name;
      toast(t(ok ? 'renamed' : 'rename_fail'));
      video.src = x.src(c.path);
    } });
    const video = h('video', { src: x.src(c.path), preload: 'auto' }), mask = h('div.mask', { hidden: true }, h('i')), screen = h('div.screen', null, video, mask);
    const e = { volume: 1, speed: 1, crop: 'wide', crop_x: .5, height: 0, fps: 0, quality: 'high', fast: false };
    let dur = 0, from = 0, to = 0, cuts = [], off = new Set(), pick = null, meta = null, undo = [];
    // Pieces between the cuts; `off` holds the start times of the removed ones.
    const pieces = () => { const p = [0, ...cuts, dur]; return p.slice(1).map((b, i) => [p[i], b]); };
    const kept = () => pieces().filter(p => !off.has(p[0])).map(([a, b]) => [Math.max(a, from), Math.min(b, to)]).filter(p => p[1] - p[0] > .05);
    const save = () => { undo.push([from, to, [...cuts], new Set(off)]); undoBtn.disabled = false; };

    const strip = h('div.strip12'), marks = h('div.marks'), head = h('div.playhead'), L = h('button.grip.left', { 'aria-label': t('cut_start') }), R = h('button.grip.right', { 'aria-label': t('cut_end') });
    const line = h('div.timeline', { dir: 'ltr' }, strip, marks, L, R, head), now = h('span.num'), total = h('span.num');
    const at = ev => { const r = line.getBoundingClientRect(); return Math.min(dur, Math.max(0, (ev.clientX - r.x) / r.width * dur)); };
    const seek = s => { video.currentTime = Math.min(dur - .01, Math.max(0, s)); };
    const drag = move => ev => {
      if (!dur) return;
      ev.preventDefault(); ev.stopPropagation(); ev.currentTarget.focus?.();
      const el = ev.currentTarget; el.setPointerCapture(ev.pointerId); move(at(ev), true);
      el.onpointermove = m => move(at(m)); el.onpointerup = () => { el.onpointermove = el.onpointerup = null; };
    };
    const setFrom = s => { from = Math.min(s, to - .2); seek(from); draw(); }, setTo = s => { to = Math.max(s, from + .2); seek(to); draw(); };
    L.onpointerdown = drag((s, first) => { if (first) save(); setFrom(s); }); R.onpointerdown = drag((s, first) => { if (first) save(); setTo(s); });
    const nudge = f => ev => { const d = { ArrowLeft: -.1, ArrowRight: .1 }[ev.key]; if (d) { ev.preventDefault(); ev.stopPropagation(); save(); f(d); } };
    L.onkeydown = nudge(d => setFrom(Math.max(0, from + d))); R.onkeydown = nudge(d => setTo(Math.min(dur, to + d)));
    line.onpointerdown = drag((s, first) => { if (first) { pick = pieces().find(p => s >= p[0] && s < p[1])?.[0] ?? null; } seek(s); draw(); });

    const playBtn = iconBtn(t('play_pause'), 'play', () => toggle());
    const toggle = () => { if (!video.paused) return video.pause(); const k = kept(); if (k.length && video.currentTime >= k.at(-1)[1] - .05) seek(k[0][0]); video.play().catch(() => {}); };
    const split = () => { const s = video.currentTime; if (s < .1 || s > dur - .1 || cuts.some(q => Math.abs(q - s) < .1)) return; save(); const old = pieces().find(p => s > p[0] && s < p[1]); cuts = [...cuts, s].sort((a, b) => a - b); if (old && off.has(old[0])) off.add(s); pick = s; draw(); };
    const drop = () => { if (pick == null) return toast(t('pick_first')); save(); off.has(pick) ? off.delete(pick) : off.add(pick); if (!kept().length) { [from, to, cuts, off] = undo.pop(); toast(t('keep_one')); } draw(); };
    const back1 = () => { const u = undo.pop(); if (u) { [from, to, cuts, off] = u; pick = null; draw(); } undoBtn.disabled = !undo.length; };
    const splitBtn = btn(t('split'), 'cut', split), dropBtn = btn(t('remove_part'), 'clean', drop), undoBtn = btn(t('undo_step'), 'undo', back1);
    undoBtn.disabled = true;

    const go1 = btn(t('export'), 'check', async () => {
      video.pause(); go1.disabled = true; bar.hidden = false;
      const work = call('clip_export', { edit: { ...e, path: c.path, parts: kept(), fast: e.fast && simple() } });
      let on = true;
      (async () => { while (on) { bar.firstChild.firstChild.style.width = await call('export_progress').catch(() => 0) + '%'; await new Promise(r => setTimeout(r, 250)); } })();
      const r = await work.then(n => [n], err => err);
      on = false; go1.disabled = false; bar.hidden = true;
      if (Array.isArray(r)) { toast(t('exported', { g: r[0] })); if (page.isConnected) { tab = 'clips'; back(); } } else toast(t(r === 'cancelled' ? 'cancelled' : 'rec_save'));
    }, '.main');
    const bar = h('div.progress', { hidden: true }, h('span.meter', null, h('i')), btn(t('cancel'), null, () => call('export_cancel')));
    const length = h('p.num'), xs = h('input', { type: 'range', min: 0, max: 100, value: 50, 'aria-label': t('crop_x'), oninput: () => { e.crop_x = xs.value / 100; draw(); } });
    const vol = h('input', { type: 'range', min: 0, max: 200, step: 5, value: 100, 'aria-label': t('volume'), oninput: () => { e.volume = vol.value / 100; video.volume = Math.min(1, e.volume); volN.textContent = fmt(e.volume, { style: 'percent' }); draw(); } }), volN = h('span.num', null, fmt(1, { style: 'percent' }));
    const simple = () => kept().length === 1 && e.volume === 1 && e.speed === 1 && e.crop === 'wide' && !e.height && !e.fps;
    const quick = sw(false, v => { e.fast = v; draw(); });
    const side = h('div.panel.side');
    const fields = () => side.replaceChildren(...[
      h('h2', null, t('shape')), seg([['wide', t('original')], ['tall', '9:16'], ['square', '1:1']], e.crop, v => { e.crop = v; draw(); }, t('shape')), cropRow,
      h('h2', null, t('volume')), h('div.slide', null, vol, volN),
      h('h2', null, t('speed')), seg([.5, 1, 1.5, 2].map(v => [v, fmt(v) + '×']), e.speed, v => { e.speed = v; video.playbackRate = v; draw(); }, t('speed')),
      h('h2', null, t('rec_height')), seg([[0, t('original')], ...[1440, 1080, 720].filter(n => n < meta.height).map(n => [n, n + 'p'])], e.height, v => { e.height = v; draw(); }, t('rec_height')),
      h('h2', null, t('rec_fps')), seg([[0, t('original')], ...[60, 30].filter(n => n < meta.fps - 1).map(n => [n, String(n)])], e.fps, v => { e.fps = v; draw(); }, t('rec_fps')),
      h('h2', null, t('rec_quality')), seg(['low', 'mid', 'high'].map(k => [k, t('q_' + k)]), e.quality, v => { e.quality = v; }, t('rec_quality')),
      row(t('quick_cut'), t('quick_cut_d'), quick), length, go1, bar, h('p.fine', null, t('export_d'))]);
    const cropRow = h('div.slide', null, h('small', null, t('crop_x')), xs);
    const draw = () => {
      if (!dur) return;
      const pc = s => s / dur * 100 + '%';
      marks.replaceChildren(...pieces().map(([a, b]) => h('span', { style: `left:${pc(a)};width:${pc(b - a)}`, class: (off.has(a) ? 'gone ' : '') + (pick === a && cuts.length ? 'pick' : '') })),
        h('span.gone', { style: `left:0;width:${pc(from)}` }), h('span.gone', { style: `left:${pc(to)};width:${pc(dur - to)}` }));
      L.style.left = pc(from); R.style.left = pc(to);
      dropBtn.lastChild.textContent = t(off.has(pick) ? 'keep_part' : 'remove_part'); dropBtn.disabled = !cuts.length;
      const sum = kept().reduce((s, p) => s + p[1] - p[0], 0) / (e.fast && simple() ? 1 : e.speed);
      length.textContent = t('new_length', { n: exact(sum) });
      quick.disabled = !simple(); cropRow.hidden = e.crop === 'wide';
      mask.hidden = e.crop === 'wide';
      const W = meta.width, H = meta.height, w = e.crop === 'tall' ? H * 9 / 16 / W : Math.min(W, H) / W;
      mask.firstChild.style.cssText = `width:${w * 100}%;left:${(1 - w) * e.crop_x * 100}%`;
    };
    const frame = () => {
      if (!page.isConnected) return;
      const s = video.currentTime;
      if (dur) {
        head.style.left = s / dur * 100 + '%'; now.textContent = exact(s);
        if (!video.paused) { // playback jumps over what was cut away
          const k = kept(), here = k.find(p => s < p[1]);
          if (!here) { video.pause(); seek(k.at(-1)[1]); } else if (s < here[0] - .05) seek(here[0]);
        }
      }
      requestAnimationFrame(frame);
    };
    video.onplay = video.onpause = () => playBtn.firstChild.firstChild.setAttribute('href', video.paused ? '#i-play' : '#i-pause');
    video.onclick = toggle;
    const keys = ev => {
      if (!page.isConnected) return removeEventListener('keydown', keys);
      if (ev.target.matches('input:not([type=checkbox])') || ev.ctrlKey && ev.key !== 'z' || document.querySelector('dialog[open]')) return;
      const f = { ' ': toggle, s: split, S: split, Delete: drop, ArrowLeft: () => seek(video.currentTime - (ev.shiftKey ? 1 : 1 / 30)), ArrowRight: () => seek(video.currentTime + (ev.shiftKey ? 1 : 1 / 30)), z: () => ev.ctrlKey && back1() }[ev.key];
      if (f && !(ev.key === ' ' && ev.target.matches('button,input'))) { ev.preventDefault(); f(); }
    };
    addEventListener('keydown', keys);
    call('clip_meta', { path: c.path }).catch(() => null).then(async m => {
      if (!m) { toast(t('open_fail')); return back(); }
      meta = m; dur = to = m.seconds; total.textContent = exact(dur);
      screen.style.aspectRatio = `${m.width}/${m.height}`;
      fields(); draw(); requestAnimationFrame(frame);
      for (const src of await call('clip_strip', { path: c.path, seconds: dur }).catch(() => [])) strip.append(h('span', { style: src ? `background-image:url(${src})` : '' }));
    });
    page.append(h('div.head', null, iconBtn(t('back'), 'back', back), name, iconBtn(t('reveal'), 'folder', () => call('open_path', { path: c.path, reveal: true })), iconBtn(t('delete'), 'clean', () => { video.pause(); remove(c, back); })),
      h('div.bench', null, h('div.stage', null, screen, h('div.transport', null, playBtn, now, h('span', null, '/'), total, h('span.gap'), splitBtn, dropBtn, undoBtn), line, h('p.fine', null, t('editor_keys'))), side));
    return page;
  }
  call('screens').then(s => { if (s?.length) screens = s; }, () => {});
  return { pull, record, edit: editor, live: () => state?.recording != null };
}
