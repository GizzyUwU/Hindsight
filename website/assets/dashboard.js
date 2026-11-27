/*
 * The dashboard's small extras. The server draws every page (crates/hindsight-server/src/dashboard)
 * and each tab has its own address; this only adds what plain HTML can't do:
 *   - readouts while you point at a chart (the donut, the calendar, effort columns, the timeline),
 *   - the project search filtering as you type (the server still draws the rows),
 *   - the pills that jump between days in a project's work log,
 *   - the snapshot viewer, and keyboard shortcuts: "/" searches projects, left and right step
 *     through recaps.
 * Nothing here animates.
 */

const pad = (n) => String(n).padStart(2, '0');
const localDate = (s) => { const [y, m, d] = s.split('-').map(Number); return new Date(y, m - 1, d); };
const shortDay = (s) => localDate(s).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' });
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);

function dur(seconds) {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  const h = Math.floor(minutes / 60);
  return h > 0 ? `${h}h ${pad(minutes % 60)}m` : `${minutes % 60}m`;
}

// ---- readouts while pointing ------------------------------------------------------------------

document.querySelectorAll('[data-hover-list]').forEach((list) => list.querySelectorAll('li').forEach((li) => {
  li.addEventListener('pointerenter', () => { list.classList.add('has-focus'); li.classList.add('on'); });
  li.addEventListener('pointerleave', () => { list.classList.remove('has-focus'); li.classList.remove('on'); });
}));

document.querySelectorAll('[data-donut]').forEach((box) => {
  const value = box.querySelector('.ds-donut__value'), what = box.querySelector('.ds-donut__what');
  const legend = [...box.querySelectorAll('.ds-legend li')];
  const focus = (k) => {
    const li = legend.find((x) => x.dataset.k === k);
    value.textContent = dur(li ? Number(li.dataset.v) : Number(box.dataset.total));
    what.textContent = li ? li.dataset.label : 'effort';
    box.querySelectorAll('.seg').forEach((c) => { c.classList.toggle('on', c.dataset.k === k); c.classList.toggle('dim', !!k && c.dataset.k !== k); });
    legend.forEach((x) => x.classList.toggle('on', x.dataset.k === k));
  };
  box.querySelectorAll('[data-k]').forEach((n) => { n.addEventListener('pointerenter', () => focus(n.dataset.k)); n.addEventListener('pointerleave', () => focus(null)); });
});

document.querySelectorAll('[data-cal]').forEach((box) => {
  const readout = box.querySelector('.ds-cal__readout');
  box.querySelectorAll('.ds-day[data-d]').forEach((n) => {
    n.addEventListener('pointerenter', () => { n.classList.add('on'); const s = Number(n.dataset.s); readout.innerHTML = `<b>${esc(shortDay(n.dataset.d))}</b> · ${s ? `${dur(s)} counted` : 'Nothing counted'}`; });
    n.addEventListener('pointerleave', () => { n.classList.remove('on'); readout.innerHTML = box.dataset.idle; });
  });
  // On a phone the year scrolls sideways; start at today.
  const scroll = box.querySelector('.ds-cal__scroll');
  scroll.scrollLeft = scroll.scrollWidth;
});

document.querySelectorAll('[data-ecols]').forEach((box) => {
  const read = box.querySelector('.ds-ecols__read'), cols = box.querySelector('.ds-ecols__cols');
  box.querySelectorAll('.ds-ecol').forEach((c) => {
    c.addEventListener('pointerenter', () => { cols.classList.add('has-focus'); c.classList.add('on'); read.innerHTML = c.dataset.read; });
    c.addEventListener('pointerleave', () => { cols.classList.remove('has-focus'); c.classList.remove('on'); read.innerHTML = box.dataset.idle; });
  });
});

document.querySelectorAll('[data-tl]').forEach((box) => {
  const pair = (i, on) => box.querySelectorAll(`[data-i="${i}"]`).forEach((n) => n.classList.toggle('is-active', on));
  box.querySelectorAll('[data-i]').forEach((n) => { n.addEventListener('pointerenter', () => pair(n.dataset.i, true)); n.addEventListener('pointerleave', () => pair(n.dataset.i, false)); });
});

// A Slack picture that doesn't load gives way to the initial.
document.querySelectorAll('.ds-avatar[data-initial] img').forEach((img) => {
  const fallback = () => { img.parentElement.textContent = img.parentElement.dataset.initial; };
  if (img.complete && !img.naturalWidth) fallback(); else img.addEventListener('error', fallback);
});

// ---- the project search -------------------------------------------------------------------------

const search = document.querySelector('[data-search]');
if (search) {
  const input = search.querySelector('input[name="q"]');
  const list = document.querySelector('[data-plist]');
  const status = document.querySelector('[data-match-status]');
  let timer = 0, asked = 0;
  const redraw = async () => {
    const params = new URLSearchParams(new FormData(search));
    if (!input.value.trim()) params.delete('q');
    const address = `/projects${params.toString() ? `?${params}` : ''}`;
    history.replaceState(null, '', address);
    params.set('part', 'rows');
    const n = ++asked;
    try {
      const res = await fetch(`/projects?${params}`, { credentials: 'same-origin' });
      if (!res.ok || n !== asked) return;
      list.innerHTML = await res.text();
      status.textContent = list.firstElementChild?.dataset.status ?? '';
    } catch { /* offline: the rows stay */ }
  };
  input.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(redraw, 120); });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && input.value) { e.preventDefault(); input.value = ''; redraw(); }
  });
  // Enter opens the first match, as in the app.
  search.addEventListener('submit', (e) => {
    const first = list.querySelector('.ds-prow__link');
    if (first) { e.preventDefault(); location.href = first.href; }
  });
}

addEventListener('keydown', (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const t = e.target;
  if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return;
  if (e.key === '/' && search) { e.preventDefault(); const i = search.querySelector('input[name="q"]'); i.focus(); i.select(); }
  if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
    const step = document.querySelector(`.ds-stepper a[data-step="${e.key === 'ArrowLeft' ? -1 : 1}"]`);
    if (step) location.href = step.href;
  }
});

// ---- a project's work log: which day is at the top, and where the pills go ---------------------

const CHEVRON = (dir) => `<svg class="chev chev-${dir}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${dir === 'up' ? 'M4 10l4-4 4 4' : 'M4 6l4 4 4-4'}"/></svg>`;

document.querySelectorAll('[data-log]').forEach((box) => {
  const scroller = box.querySelector('.ds-log__scroller');
  const days = [...box.querySelectorAll('.ds-log__days > .day')];
  const top = box.querySelector('.ds-log__top'), fade = box.querySelector('.ds-log__fade');
  const prevBtn = top.querySelector('button'), nextBtn = fade.querySelector('button');
  let prev = null, next = null;
  const label = (i, dir) => `${CHEVRON(dir)}${esc(days[i].dataset.label)}${days[i].dataset.dur ? `<span class="mono jump-dur">${esc(days[i].dataset.dur)}</span>` : ''}`;

  function measure() {
    const t = scroller.scrollTop;
    // A day whose heading is within a heading's height of the top counts as the current one.
    let idx = 0;
    for (let k = 0; k < days.length; k++) {
      if (days[k].offsetTop <= t + 44) idx = k; else break;
    }
    const mid = !!days[idx] && t > days[idx].offsetTop + 4;
    const atTop = t <= 4;
    const atEnd = t + scroller.clientHeight >= scroller.scrollHeight - 4;
    const p = atTop ? null : mid ? idx : Math.max(0, idx - 1);
    const n = atEnd || idx + 1 >= days.length ? null : idx + 1;
    if (p !== prev) {
      prev = p;
      top.hidden = p === null;
      if (p !== null) { prevBtn.innerHTML = label(p, 'up'); prevBtn.setAttribute('aria-label', `Back to ${days[p].dataset.label}`); }
    }
    if (n !== next) {
      next = n;
      fade.hidden = n === null;
      if (n !== null) { nextBtn.innerHTML = label(n, 'down'); nextBtn.setAttribute('aria-label', `On to ${days[n].dataset.label}`); }
    }
  }
  const go = (i) => { if (i !== null && days[i]) scroller.scrollTo({ top: days[i].offsetTop }); };
  prevBtn.addEventListener('click', () => go(prev));
  nextBtn.addEventListener('click', () => go(next));
  scroller.addEventListener('scroll', measure, { passive: true });
  // The window's height follows the card, so measure again when it changes.
  new ResizeObserver(measure).observe(scroller);
  measure();
});

// ---- the snapshot viewer ----------------------------------------------------------------------

const snapData = document.getElementById('ds-snaps');
if (snapData) {
  const order = JSON.parse(snapData.textContent);
  const viewer = document.createElement('dialog');
  viewer.className = 'ds-viewer';
  viewer.setAttribute('aria-labelledby', 'ds-viewer-title');
  document.body.append(viewer);
  let at = -1;

  const arrow = (d, label, path) => (order.length > 1 ? `<button class="ds-v-icon ds-v-step" type="button" data-vstep="${d}" aria-label="${label}"><svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${path}"/></svg></button>` : '');
  const paint = () => {
    const s = order[at];
    viewer.innerHTML = `<header class="ds-v-bar"><div class="ds-v-title"><h2 id="ds-viewer-title">${esc(s.project)}</h2><span class="mono">${esc(s.day)} · ${esc(s.at)}</span></div>
        <div class="ds-v-actions"><span class="mono ds-v-count">${at + 1} / ${order.length}</span><button class="ds-v-icon" type="button" data-vclose aria-label="Close"><svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M5 5l10 10M15 5 5 15"/></svg></button></div></header>
      <div class="ds-v-stage">${arrow(-1, 'Previous snapshot', 'M12 4.5 6.5 10l5.5 5.5')}<div class="ds-v-picture">${s.picture ? `<img src="/api/v1/snapshots/${s.picture}/full.jpg" alt="Your screen on ${esc(s.day)} at ${esc(s.at)}, ${esc(s.project)}" decoding="async" draggable="false">` : s.frame}</div>${arrow(1, 'Next snapshot', 'M8 4.5 13.5 10 8 15.5')}</div>
      <footer class="ds-v-foot mono"><span>${esc(s.ref)}</span>${s.files ? `<span>${esc(s.files)}</span>` : ''}<span>Session ${esc(s.window)}</span>${s.verified ? '<span>Picture verified at capture time</span>' : ''}</footer>`;
    viewer.querySelector('[data-vclose]').addEventListener('click', () => viewer.close());
    viewer.querySelectorAll('[data-vstep]').forEach((b) => b.addEventListener('click', () => step(Number(b.dataset.vstep))));
  };
  const step = (d) => {
    at = (at + d + order.length) % order.length;
    paint();
    viewer.querySelector(`[data-vstep="${d}"]`)?.focus();
  };
  viewer.addEventListener('click', (e) => { if (e.target === viewer) viewer.close(); });
  viewer.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); e.stopPropagation(); step(e.key === 'ArrowLeft' ? -1 : 1); }
  });
  document.querySelectorAll('[data-shot]').forEach((b) => b.addEventListener('click', (e) => {
    const i = order.findIndex((s) => String(s.ts) === b.dataset.shot);
    if (i < 0) return;
    e.preventDefault();
    at = i;
    paint();
    if (!viewer.open) viewer.showModal();
  }));
}
