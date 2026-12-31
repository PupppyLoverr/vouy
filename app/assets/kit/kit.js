// Runs the page: reveals and scroll. No libraries.
const still = matchMedia('(prefers-reduced-motion:reduce)');
const kit = {
  still: () => still.matches,
  clamp: (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)),
  mix: (a, b, t) => a + (b - a) * t,
  // Frame-rate independent smooth settling that never overshoots.
  follow: (cur, to, k, dt) => cur + (to - cur) * (1 - Math.exp(-k * Math.min(.05, dt / 1000))),
  on(el, name, fn, opt) { el.addEventListener(name, fn, opt); return () => el.removeEventListener(name, fn, opt); },
  // Calls fn(progress) while el is near the screen. 0: its top reaches the bottom edge. 1: its end leaves the top.
  scroll(el, fn, pinned) {
    let on = false, last = -1, raf = 0;
    const tick = () => {
      raf = 0;
      const r = el.getBoundingClientRect(), h = innerHeight;
      const p = kit.clamp(pinned ? -r.top / Math.max(1, r.height - h) : (h - r.top) / (h + r.height));
      if (p !== last) fn(last = p, r);
    };
    const ask = () => { if (on && !raf) raf = requestAnimationFrame(tick); };
    const io = new IntersectionObserver(e => { on = e[0].isIntersecting; ask(); }, { rootMargin: '20% 0px' });
    io.observe(el); addEventListener('scroll', ask, { passive: true }); addEventListener('resize', ask); tick();
    return () => { io.disconnect(); removeEventListener('scroll', ask); removeEventListener('resize', ask); cancelAnimationFrame(raf); };
  },
  // Calls fn(ms, delta) every frame while el is on screen.
  loop(el, fn) {
    let raf = 0, last = 0;
    const tick = t => { fn(t, Math.min(50, t - (last || t))); last = t; raf = requestAnimationFrame(tick); };
    const io = new IntersectionObserver(e => { cancelAnimationFrame(raf); last = 0; if (e[0].isIntersecting) raf = requestAnimationFrame(tick); });
    io.observe(el);
    return () => { io.disconnect(); cancelAnimationFrame(raf); };
  },
  words(el) {
    if (el.dataset.split) return [...el.querySelectorAll('.ln')];
    el.dataset.split = 1;
    const text = el.textContent.trim().split(/\s+/);
    el.textContent = '';
    text.forEach((w, i) => {
      const o = document.createElement('span'), s = document.createElement('span');
      o.className = 'ln'; o.style.setProperty('--i', i); s.textContent = w; o.append(s);
      el.append(o, i < text.length - 1 ? ' ' : '');
    });
    return [...el.children];
  },
  // Makes one line of type exactly as wide as its box.
  fit(el, most = 900) {
    const run = () => {
      const box = getComputedStyle(el.parentElement), w = el.parentElement.clientWidth - parseFloat(box.paddingLeft) - parseFloat(box.paddingRight); if (!(w > 0)) return;
      el.style.fontSize = '100px';
      el.style.fontSize = Math.min(most, 100 * w / Math.max(1, el.scrollWidth)) * .985 + 'px';
    };
    el.style.whiteSpace = 'nowrap'; el.style.display = 'inline-block';
    const ro = new ResizeObserver(() => setTimeout(run)); ro.observe(el.parentElement);
    document.fonts?.addEventListener('loadingdone', run); document.fonts?.ready.then(run); run();
    return () => { ro.disconnect(); document.fonts?.removeEventListener('loadingdone', run); };
  },
};

// A picture still being drawn is a small flat stand-in, so ask again until the real one is there.
// A page opened from disk may not use a file as a mask, so there a canvas joins the picture and its outline.
function pictures(el) {
  let live = true;
  const cutOf = i => /url\(["']?([^"')]+-cut\.png[^"')]*)/.exec(i.getAttribute('style') || '')?.[1];
  const again = (i, n) => setTimeout(() => {
    if (!live) return;
    const cut = cutOf(i), next = u => u.split('?')[0] + '?' + n;
    if (cut) i.style.webkitMask = i.style.mask = `url(${next(cut)}) center/cover`;
    i.src = next(i.getAttribute('src'));
  }, 900);
  const join = (i, n = 0) => {
    const m = new Image();
    m.onload = () => {
      if (!live || !i.isConnected) return;
      if (m.naturalWidth < 2) { if (n < 60) setTimeout(join, 900, i, n + 1); return; }
      const c = document.createElement('canvas'), x = c.getContext('2d');
      c.className = i.className; c.width = i.naturalWidth; c.height = i.naturalHeight;
      x.drawImage(m, 0, 0, c.width, c.height); x.globalCompositeOperation = 'source-in'; x.drawImage(i, 0, 0);
      i.replaceWith(c);
    };
    m.src = cutOf(i).split('?')[0] + (n ? '?' + n : '');
  };
  const off = [...el.querySelectorAll('img[data-draw][src]')].map(i => {
    let n = 0;
    const got = () => { if (i.naturalWidth === 48 && i.naturalHeight === 48) { if (n++ < 150) again(i, n); } else if (cutOf(i) && location.protocol === 'file:') join(i); };
    if (i.complete && i.naturalWidth) got();
    return kit.on(i, 'load', got);
  });
  return () => { live = false; off.forEach(f => f()); };
}

const CURTAIN_SKIP = new Set(['opening', 'type-door', 'story-path', 'story-pin', 'story-stack', 'show-drum', 'app-board']);
function curtain(el) {
  const html = document.documentElement;
  const part = el.dataset.part || '';
  if (!el.dataset.field || part.startsWith('nav-') || CURTAIN_SKIP.has(part)) return;
  if (kit.still() || html.classList.contains('calm')) return;
  if (el.getBoundingClientRect().top < innerHeight) return;
  let near = false, raf = 0, last = -1;
  const settle = () => { el.dataset.curtain = 'done'; el.style.removeProperty('--curt'); last = 1; };
  const tick = () => {
    raf = 0;
    if (kit.still() || html.classList.contains('calm')) { settle(); return; }
    const h = Math.max(1, innerHeight);
    const raw = kit.clamp((h - el.getBoundingClientRect().top) / (h * .28));
    const k = 1 - (1 - raw) ** 3;
    if (k === last) return;
    last = k;
    if (raw >= 1) { el.dataset.curtain = 'done'; el.style.removeProperty('--curt'); }
    else { el.dataset.curtain = 'in'; el.style.setProperty('--curt', k.toFixed(4)); }
  };
  const ask = () => { if (!raf) raf = requestAnimationFrame(tick); };
  const onScroll = () => { if (near || el.dataset.curtain === 'in') ask(); };
  const io = new IntersectionObserver(e => { near = e[0].isIntersecting; ask(); }, { rootMargin: '20% 0px' });
  io.observe(el);
  tick();
  const offScroll = kit.on(window, 'scroll', onScroll, { passive: true });
  const offResize = kit.on(window, 'resize', ask);
  const offStill = still.addEventListener ? kit.on(still, 'change', tick) : null;
  return () => {
    io.disconnect(); cancelAnimationFrame(raf);
    offScroll(); offResize(); if (offStill) offStill();
    delete el.dataset.curtain; el.style.removeProperty('--curt');
  };
}

const PARTS = {};
const live = new Map();
function start(root = document) {
  const html = document.documentElement; html.classList.add('js');
  // A page nobody is looking at gets no frames. It shows everything at rest, so a picture of it is complete.
  let seen = false; requestAnimationFrame(() => { seen = true; html.classList.remove('calm'); });
  setTimeout(() => { if (!seen) html.classList.add('calm'); }, 300);
  for (const [el, off] of live) if (!el.isConnected) { off(); live.delete(el); }
  root.querySelectorAll('[data-part]').forEach(el => {
    if (live.has(el)) return;
    const off = [];
    el.querySelectorAll('[data-lines]').forEach(kit.words);
    const pending = new Set(el.querySelectorAll('[data-in],[data-lines]'));
    const show = n => { n.classList.add('on'); pending.delete(n); io.unobserve(n); };
    const io = new IntersectionObserver(es => es.forEach(e => {
      if (e.isIntersecting || e.boundingClientRect.top < innerHeight * .98) show(e.target);
    }), { rootMargin: '0px 0px 4% 0px', threshold: 0 });
    const sweep = () => {
      const lim = innerHeight * 1.02;
      pending.forEach(n => { if (still.matches || n.getBoundingClientRect().top < lim) show(n); });
    };
    let sraf = 0;
    const askSweep = () => { if (pending.size && !sraf) sraf = requestAnimationFrame(() => { sraf = 0; sweep(); }); };
    pending.forEach(n => still.matches ? show(n) : io.observe(n));
    requestAnimationFrame(sweep);
    off.push(() => { io.disconnect(); cancelAnimationFrame(sraf); });
    off.push(kit.on(window, 'scroll', askSweep, { passive: true }), kit.on(window, 'resize', askSweep));
    if (still.addEventListener) off.push(kit.on(still, 'change', sweep));
    off.push(pictures(el));
    const own = PARTS[el.dataset.part]?.(el, kit); if (own) off.push(own);
    const curt = curtain(el); if (curt) off.push(curt);
    live.set(el, () => off.forEach(f => f && f()));
  });
  return () => { live.forEach(f => f()); live.clear(); };
}
