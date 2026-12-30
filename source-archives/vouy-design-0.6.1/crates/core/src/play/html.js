(() => {
  "use strict";
  const data = JSON.parse(document.getElementById("data").textContent);
  const stage = document.getElementById("stage");
  const SLOP = 4;
  const PARALLAX = 0.3;
  /** Which variant copies show, by layer. */
  const variants = new Map();
  /** The base frame and the overlays above it, each { screen, el, root, timers, open, move }. */
  let base = null;
  let overlays = [];
  const past = [];
  let held = [];
  let hovered = [];
  let pointer = null;
  let press = null;
  let busy = null;
  let zoom = 1;
  let size = [1, 1];

  const add = (parent, tag, name) => {
    const el = document.createElement(tag);
    if (name) el.className = name;
    parent.appendChild(el);
    return el;
  };

  // ----- building

  const place = (el, item) => {
    el.style.width = `${item.s[0]}px`;
    el.style.height = `${item.s[1]}px`;
    if (item.t) el.style.transform = `matrix(${item.t.join(",")})`;
  };

  const fill = (parent, items) => {
    for (const item of items) make(parent, item);
  };

  const make = (parent, item) => {
    if (item.k === "image") {
      const el = add(parent, "img");
      el.alt = "";
      el.draggable = false;
      el.src = data.images[item.n];
      const [x, y, w, h] = item.r;
      Object.assign(el.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
      return;
    }
    const el = add(parent, "div", "part");
    el.item = item;
    place(el, item);
    if (item.k === "spot") {
      if (item.on.some((r) => ["click", "drag", "pressing", "down", "up"].includes(r.when))) el.classList.add("hot");
      el.spot = true;
    } else if (item.k === "cover") {
      el.spot = false;
    } else if (item.k === "copy") {
      el.copy = item;
      show(el, variants.get(item.id) ?? item.now);
    } else {
      el.style.opacity = item.o;
      if (item.hidden) el.hidden = true;
      if (item.id) el.dataset.id = item.id;
      if (item.clip) el.classList.add("clip");
      if (item.q) el.style.borderRadius = item.q.map((v) => `${v}px`).join(" ");
      fill(el, item.back);
      let inner = el;
      if (item.roll) {
        const roll = add(el, "div", "roll");
        roll.style.overflowX = item.roll[0] > 0 ? "auto" : "hidden";
        roll.style.overflowY = item.roll[1] > 0 ? "auto" : "hidden";
        roll.id = `roll${item.id}`;
        roll.scrolls = item.id;
        inner = add(roll, "div");
        inner.style.width = `${item.s[0] + item.roll[0]}px`;
        inner.style.height = `${item.s[1] + item.roll[1]}px`;
        roll.addEventListener("scroll", () => stick(roll));
      }
      fill(inner, item.kids);
      fill(el, item.top);
      if (item.field) input(el, item.field);
    }
  };

  const input = (el, f) => {
    const box = add(el, "input");
    box.type = f.type;
    box.placeholder = f.hint;
    box.required = f.required;
    box.setAttribute("aria-label", f.hint);
    box.field = f;
    const [x, y, w, h] = f.r;
    Object.assign(box.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px`, fontSize: `${f.font}px`, color: f.color || "black" });
  };

  const accepts = (f, value) => {
    const text = value.trim();
    if (!text) return !f.required;
    if ([...text].length < f.min) return false;
    if (f.type === "email") return /^[^@\s]+@[^@\s.][^@\s]*\.[^@\s]+$/.test(text);
    if (f.type === "number") return Number.isFinite(Number(text));
    return true;
  };

  /** Checks the fields of a screen and shows what is wrong. */
  const check = (it) => {
    let all = true;
    for (const box of it.el.querySelectorAll("input")) {
      const ok = accepts(box.field, box.value);
      all = all && ok;
      box.setAttribute("aria-invalid", !ok);
      if (box.field.error === null) continue;
      for (const el of it.el.querySelectorAll(`[data-id="${box.field.error}"]`)) el.hidden = ok;
    }
    return all;
  };

  /** Plays the timelines of the layers of a screen, on the clock or with its scroll position. */
  const animate = (it) => {
    const { ms, loop, linked } = data.screens[it.screen];
    const list = [];
    for (const el of it.el.querySelectorAll(".part")) {
      if (!el.item || !el.item.anim) continue;
      const frames = el.item.anim.map((v) => ({ transform: `matrix(${v.slice(0, 6).join(",")})`, opacity: v[6] }));
      const a = el.animate(frames, { duration: ms, iterations: loop && !linked ? Infinity : 1, fill: "both" });
      if (linked) a.pause();
      list.push(a);
    }
    const roll = linked && rolls(it.el)[0];
    if (!roll) return;
    const follow = () => {
      const max = roll.scrollHeight - roll.clientHeight;
      for (const a of list) a.currentTime = ms * (max > 0 ? Math.min(1, roll.scrollTop / max) : 0);
    };
    roll.addEventListener("scroll", follow);
    follow();
  };

  /** Waits for layers to come into view or to be scrolled far enough. */
  const watch = (it) => {
    const spots = [...it.el.querySelectorAll(".part")].filter((s) => s.spot);
    for (const spot of spots) {
      const seen = spot.item.on.filter((r) => r.when === "inview");
      if (seen.length && !spot.watched) {
        spot.watched = new IntersectionObserver((list) => {
          if (!list.some((e) => e.isIntersecting) || !shown(it)) return;
          spot.watched.disconnect();
          seen.forEach((r) => perform(spot, r));
        });
        spot.watched.observe(spot);
      }
      const far = spot.item.on.filter((r) => r.when === "scrolled");
      const roll = far.length && (spot.closest(".roll") || rolls(it.el)[0]);
      if (!roll) continue;
      const was = new Map();
      const look = () => {
        for (const r of far) {
          const past = (roll.scrollHeight > roll.clientHeight ? roll.scrollTop : roll.scrollLeft) >= r.key;
          if (past && !was.get(r) && spot.isConnected && shown(it)) perform(spot, r);
          was.set(r, past);
        }
      };
      roll.addEventListener("scroll", look);
      look();
    }
  };

  /** Shows one of the variants of a copy. */
  const show = (el, variant) => {
    const state = el.copy.states[variant] ?? el.copy.states[el.copy.now];
    el.replaceChildren();
    el.variant = variant;
    place(el, state);
    fill(el, state.items);
  };

  /** Keeps the layers that stop at the edge there. */
  const stick = (roll) => {
    for (const el of roll.firstChild.children) {
      const at = el.item && el.item.stick;
      if (!at) continue;
      const x = Math.max(0, roll.scrollLeft - Math.max(0, at[0]));
      const y = Math.max(0, roll.scrollTop - Math.max(0, at[1]));
      el.style.translate = `${x}px ${y}px`;
    }
  };

  const rolls = (el) => [...el.querySelectorAll(".roll")];

  const open = (group, screen, o) => {
    const { s, items, name } = data.screens[screen];
    const it = { screen, timers: [], open: o, move: null, dim: null, group };
    if (o && (o.outside || o.shade)) {
      it.dim = add(group, "div", "dim");
      if (o.shade) it.dim.style.backgroundColor = o.shade;
      it.dim.owner = it;
    }
    const el = add(group, "div", "part");
    el.setAttribute("role", "group");
    el.setAttribute("aria-label", name);
    place(el, { s });
    fill(el, items);
    const [x, y] = o ? spotFor(o, s) : [Math.max(0, (size[0] - s[0]) / 2), Math.max(0, (size[1] - s[1]) / 2)];
    el.style.left = `${x}px`;
    el.style.top = `${y}px`;
    el.sheet = it;
    it.el = el;
    it.rect = [x, y, s[0], s[1]];
    return it;
  };

  const spotFor = (o, s) => {
    const free = [size[0] - s[0], size[1] - s[1]];
    const keep = (v, f) => (f >= 0 ? Math.min(Math.max(v, 0), f) : v);
    if (o.at === "manual") return [keep(o.from[0] + o.off[0], free[0]), keep(o.from[1] + o.off[1], free[1])];
    const [v, h] = o.at.split(" ");
    const along = { top: 0, left: 0, middle: 0.5, center: 0.5, bottom: 1, right: 1 };
    return [free[0] * along[h], free[1] * along[v]];
  };

  const resize = () => {
    zoom = Math.min(1, innerWidth / size[0], innerHeight / size[1]);
    stage.style.width = `${size[0]}px`;
    stage.style.height = `${size[1]}px`;
    stage.style.transform = zoom < 1 ? `scale(${zoom})` : "";
  };

  // ----- moving

  const ways = { left: [-1, 0], right: [1, 0], top: [0, -1], bottom: [0, 1] };
  const opposite = { left: "right", right: "left", top: "bottom", bottom: "top" };
  const reversed = { movein: "moveout", moveout: "movein", slidein: "slideout", slideout: "slidein", push: "push", dissolve: "dissolve", smart: "smart" };
  const back = (m) => m && { ...m, kind: reversed[m.kind], way: opposite[m.way], back: !m.back };

  /** Start and end of what leaves and what arrives, and whether that is on top. */
  const poses = (m, out, into) => {
    const [w, h] = size;
    const [x, y] = ways[m.way] ?? [0, 0];
    const pose = (dx, dy, opacity = 1) => ({ translate: `${dx}px ${dy}px`, opacity });
    const still = pose(0, 0);
    const from = pose(-x * (x < 0 ? w - into[0] : into[0] + into[2]), -y * (y < 0 ? h - into[1] : into[1] + into[3]));
    const to = pose(x * (x < 0 ? out[0] + out[2] : w - out[0]), y * (y < 0 ? out[1] + out[3] : h - out[1]));
    const aside = (by) => pose(x * w * PARALLAX * by, y * h * PARALLAX * by, 0);
    switch (m.kind) {
      case "movein": return [[still, still], [from, still], true];
      case "moveout": return [[still, to], [still, still], false];
      case "push": return [[still, to], [from, still], true];
      case "slidein": return [[still, aside(1)], [from, still], true];
      case "slideout": return [[still, to], [aside(-1), still], false];
      default: return [[still, pose(0, 0, 0)], [pose(0, 0, 0), still], true];
    }
  };

  /** Plays keyframes on elements, then calls `done`. A new start or a click ends it at once. */
  const run = (m, list, done) => {
    settle();
    const all = list.filter(([el]) => el).map(([el, frames]) => el.animate(frames, { duration: m.ms, easing: m.ease, fill: "both" }));
    const own = { end: () => { all.forEach((a) => a.cancel()); done(); } };
    busy = own;
    const last = all[0];
    if (!last) return settle();
    last.onfinish = () => { if (busy === own) settle(); };
  };

  const settle = () => {
    const now = busy;
    busy = null;
    if (now) now.end();
  };

  const film = (m, done) => {
    settle();
    const el = add(stage, "img", "film");
    const list = data.films[m.film];
    const start = performance.now();
    const own = { end: () => { cancelAnimationFrame(own.id); el.remove(); done(); } };
    busy = own;
    const step = (now) => {
      const p = Math.min(1, Math.max(0, (now - start) / m.ms));
      const i = Math.round((m.back ? 1 - p : p) * (list.length - 1));
      if (el.at !== i) {
        el.src = list[i];
        el.at = i;
      }
      if (p < 1) own.id = requestAnimationFrame(step);
      else if (busy === own) settle();
    };
    step(start);
  };

  // ----- what interactions do

  const stop = (it) => it && it.timers.splice(0).forEach(clearTimeout);

  /** Starts the delays of the layers inside `el`. */
  const arm = (it, el = it.el) => {
    if (el === it.el) {
      animate(it);
      watch(it);
    }
    for (const spot of el.querySelectorAll(".part")) {
      if (!spot.spot) continue;
      for (const r of spot.item.on.filter((r) => r.when === "after")) {
        it.timers.push(setTimeout(() => { if (spot.isConnected && shown(it)) perform(spot, r); }, Math.max(r.wait, 4)));
      }
    }
  };

  const shown = (it) => it === base || overlays.includes(it);
  const owner = (el) => {
    for (let e = el; e; e = e.parentElement) if (e.sheet) return e.sheet;
    return null;
  };
  const untouched = () => overlays.length === 0 && variants.size === 0 && rolls(base.el).every((r) => r.scrollLeft === 0 && r.scrollTop === 0);

  const enter = (screen, m, rolled) => {
    settle();
    const old = base;
    const plain = old && untouched();
    stop(old);
    overlays.forEach(stop);
    overlays = [];
    size = data.size ?? data.screens[screen].s;
    resize();
    const group = add(stage, "div", "group");
    base = open(group, screen, null);
    for (const r of rolls(base.el)) {
      const at = rolled && rolled[r.scrolls];
      if (at) r.scrollTo(at[0], at[1]);
      stick(r);
    }
    const came = base;
    const done = () => {
      if (old) old.group.remove();
      if (base === came) arm(came);
      hover();
    };
    if (!old || !m || m.ms <= 0) return done();
    if (m.kind === "smart" && m.film !== undefined && plain && Object.values(rolled ?? {}).every(([x, y]) => x === 0 && y === 0)) return film(m, done);
    const whole = [0, 0, size[0], size[1]];
    const [out, into, over] = poses(m, whole, whole);
    if (!over) stage.appendChild(old.group);
    // What is covered in the end can stay as it is until then.
    if (m.kind === "dissolve" || m.kind === "smart") {
      if (data.screens[screen].solid) out[1] = out[0];
    }
    run(m, [[old.group, out], [group, into]], done);
  };

  const rolledNow = () => Object.fromEntries(rolls(base.el).map((r) => [r.scrolls, [r.scrollLeft, r.scrollTop]]));

  const goBack = (m) => {
    const last = past.pop();
    if (last) enter(last.screen, m ?? back(last.move), last.rolled);
  };

  /** Takes away the overlays from `at` on, and puts `next` there if given. */
  const change = (at, next, m) => {
    settle();
    const gone = overlays.splice(at);
    gone.forEach(stop);
    if (next) overlays.push(next);
    const done = () => {
      for (const it of gone) {
        it.el.remove();
        if (it.dim) it.dim.remove();
      }
      if (next && shown(next)) arm(next);
      hover();
    };
    if (!m || m.ms <= 0) return done();
    const whole = [0, 0, size[0], size[1]];
    const last = gone[gone.length - 1];
    const [out, into, over] = poses(m, last ? last.rect : whole, next ? next.rect : whole);
    if (last && next) {
      for (const it of gone) if (it.dim) it.dim.style.visibility = "hidden";
      if (!over) last.group.appendChild(last.el);
    }
    const list = gone.map((it) => [it.el, out]);
    if (next) list.push([next.el, into]);
    const fade = [{ opacity: 0 }, { opacity: 1 }];
    if (next && next.dim && !last) list.push([next.dim, fade]);
    if (!next) for (const it of gone) list.push([it.dim, [...fade].reverse()]);
    run(m, list, done);
  };

  const near = (it) => {
    const at = overlays.indexOf(it);
    return at >= 0 ? at : overlays.length - 1;
  };

  /** Runs an interaction. Returns what takes it back. */
  const perform = (spot, r) => {
    const undo = [];
    const it = owner(spot);
    const m = r.move;
    for (const a of r.do) {
      if (a.a === "check") {
        if (it && !check(it)) break;
      } else if (a.a === "go") {
        if (a.to === base.screen && !overlays.length) continue;
        const rolled = rolledNow();
        const kept = a.keep ? { [data.screens[a.to].id]: rolled[data.screens[base.screen].id] ?? [0, 0] } : null;
        if (a.to !== base.screen) past.push({ screen: base.screen, rolled, move: m });
        if (past.length > 200) past.shift();
        enter(a.to, m, kept);
        const here = base;
        undo.push(() => { if (base === here) goBack(back(m)); });
      } else if (a.a === "back") {
        goBack(m);
      } else if (a.a === "open") {
        const top = overlays[overlays.length - 1];
        if ((top && top.screen === a.to) || overlays.length >= 16) continue;
        const b = box(spot);
        const next = open(base.group, a.to, { ...a, from: [b[0], b[1]] });
        next.move = m;
        change(overlays.length, next, m);
        undo.push(() => { if (shown(next)) change(overlays.indexOf(next), null, back(m)); });
      } else if (a.a === "swap") {
        const at = near(it);
        if (at < 0 || overlays[at].screen === a.to) continue;
        const next = open(base.group, a.to, overlays[at].open);
        next.move = overlays[at].move;
        change(at, next, m);
      } else if (a.a === "close") {
        const at = near(it);
        if (at < 0) continue;
        const out = m && { ...m, kind: { movein: "moveout", slidein: "moveout" }[m.kind] ?? m.kind };
        change(at, null, out ?? back(overlays[at].move));
      } else if (a.a === "scroll") {
        roll(a, m);
      } else if (a.a === "link") {
        link(a.url);
      } else if (a.a === "variant") {
        for (let e = spot; e; e = e.parentElement) {
          if (!e.copy || !e.copy.states[a.to]) continue;
          if (e.variant !== a.to) {
            const was = e.variant;
            swap(e, a.to, m);
            undo.push(() => { if (e.isConnected) swap(e, was, back(m)); });
          }
          break;
        }
      }
    }
    return undo;
  };

  /** Shows another variant, the old one fading out below it. */
  const swap = (el, variant, m) => {
    const it = owner(el);
    let old = null;
    if (m && m.ms > 0) {
      old = el.cloneNode(true);
      old.querySelectorAll("*").forEach((e) => { e.style.pointerEvents = "none"; });
      old.style.pointerEvents = "none";
      el.before(old);
    }
    if (variant === el.copy.now) variants.delete(el.copy.id);
    else variants.set(el.copy.id, variant);
    show(el, variant);
    if (old) {
      el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: m.ms, easing: m.ease });
      // Under a new one that covers it, the old one can stay until then.
      const covered = old.offsetWidth <= el.offsetWidth && old.offsetHeight <= el.offsetHeight;
      old.animate([{ opacity: 1 }, { opacity: covered ? 1 : 0 }], { duration: m.ms, easing: m.ease, fill: "both" }).onfinish = () => old.remove();
    }
    if (it) arm(it, el);
  };

  const roll = (a, m) => {
    for (const [id, x, y] of a.at) {
      const el = [base, ...overlays].map((it) => it.el.querySelector(`#roll${id}`)).find((e) => e);
      if (!el) continue;
      const from = [el.scrollLeft, el.scrollTop];
      if (!m || m.ms <= 0) {
        el.scrollTo(x, y);
        continue;
      }
      const to = [Math.min(Math.max(x, 0), el.scrollWidth - el.clientWidth), Math.min(Math.max(y, 0), el.scrollHeight - el.clientHeight)];
      const start = performance.now();
      const curve = m.curve;
      const step = (now) => {
        const p = Math.min(1, Math.max(0, (now - start) / m.ms));
        const f = p * (curve.length - 1);
        const i = Math.min(Math.floor(f), curve.length - 2);
        const e = curve[i] + (curve[i + 1] - curve[i]) * (f - i);
        el.scrollTo(from[0] + (to[0] - from[0]) * e, from[1] + (to[1] - from[1]) * e);
        if (p < 1 && el.isConnected) requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    }
  };

  const link = (url) => {
    if (!/^https?:\/\//i.test(url)) return;
    // Not from inside the event, so that the page is drawn before the question comes.
    setTimeout(() => { if (confirm(`${data.ask}\n\n${url}`)) window.open(url, "_blank", "noopener,noreferrer"); }, 0);
  };

  // ----- pointer and keys

  /** The box of an element on the stage. */
  const box = (el) => {
    const [r, s] = [el.getBoundingClientRect(), stage.getBoundingClientRect()];
    const k = size[0] / s.width;
    return [(r.left - s.left) * k, (r.top - s.top) * k, r.width * k, r.height * k];
  };

  /** The layers with interactions at a point, front to back, and the overlay that a click there closes. */
  const hits = (p) => {
    const spots = [];
    let only = null;
    for (const el of document.elementsFromPoint(p[0], p[1])) {
      if (el.owner) return { spots, outside: spots.length ? null : el.owner.open.outside ? el.owner : null };
      if (el.sheet) return { spots, outside: null };
      if (el.spot === undefined) continue;
      if (el.hidden) continue;
      if (el.spot && (!only || only.includes(el.item.id))) spots.push(el);
      if (el.item.up && !only) only = el.item.up;
    }
    return { spots, outside: null };
  };

  const fire = (spots, wanted) => {
    const spot = spots.find((s) => s.item.on.some(wanted));
    if (!spot) return false;
    fireAt(spot, wanted);
    return true;
  };

  const fireAt = (spot, wanted) => {
    for (const r of spot.item.on.filter(wanted)) {
      const it = owner(spot);
      if (!r.wait) {
        if (spot.isConnected) perform(spot, r);
      } else if (it) {
        it.timers.push(setTimeout(() => {
          if (shown(it) && spot.isConnected && (r.when !== "enter" || hovered.includes(spot))) perform(spot, r);
        }, r.wait));
      }
    }
  };

  const hold = (spot, r, pressing) => {
    if (held.some((h) => h.key === spot.item.id && h.pressing === pressing)) return;
    const h = { key: spot.item.id, spot, pressing, area: spot.getBoundingClientRect(), undo: [], over: overlays.length };
    held.push(h);
    h.undo = perform(spot, r);
    h.menu = overlays[h.over];
  };

  const release = (which) => {
    const gone = held.filter(which);
    held = held.filter((h) => !gone.includes(h));
    for (const h of gone.reverse()) h.undo.reverse().forEach((f) => f());
    return gone.length > 0;
  };

  const inside = (r, p) => p[0] >= r.left && p[0] < r.right && p[1] >= r.top && p[1] < r.bottom;

  const hover = () => {
    if (busy) return;
    const now = pointer ? hits(pointer).spots : [];
    const ids = now.map((s) => s.item.id);
    const before = hovered;
    hovered = now;
    release((h) => {
      if (h.pressing || h.focus) return false;
      if (!pointer) return true;
      const over = h.menu && shown(h.menu) && inside(h.menu.el.getBoundingClientRect(), pointer);
      return !(ids.includes(h.key) || over || inside(h.spot.isConnected ? h.spot.getBoundingClientRect() : h.area, pointer));
    });
    const had = before.map((s) => s.item.id);
    for (const s of before) if (!ids.includes(s.item.id) && s.isConnected) fireAt(s, (r) => r.when === "leave");
    for (const s of now) {
      if (had.includes(s.item.id) || !s.isConnected) continue;
      fireAt(s, (r) => r.when === "enter");
      const r = s.item.on.find((r) => r.when === "hovering");
      if (r && s.isConnected) hold(s, r, false);
    }
  };

  /** The element that moves when this spot is dragged. */
  const movable = (spots) => {
    for (const s of spots) {
      for (let e = s; e && e !== stage; e = e.parentElement) if (e.item && e.item.drag && e.item.id === s.item.id) return e;
    }
    return null;
  };

  const shift = (el, x, y) => {
    el.off = [x, y];
    el.style.translate = `${x}px ${y}px`;
  };

  const dragTo = (p, dx, dy) => {
    const { min, max } = p.el.item.drag;
    const keep = (v, lo, hi) => Math.min(Math.max(v, lo), hi);
    shift(p.el, keep(p.from[0] + dx / zoom, min[0], max[0]), keep(p.from[1] + dy / zoom, min[1], max[1]));
  };

  const drop = (el) => {
    const { snaps } = el.item.drag;
    if (!snaps.length) return;
    const far = (s) => Math.hypot(s[0] - el.off[0], s[1] - el.off[1]);
    const to = snaps.reduce((a, b) => (far(b) < far(a) ? b : a));
    el.animate([{ translate: el.style.translate }, { translate: `${to[0]}px ${to[1]}px` }], { duration: 160, easing: "ease-out" });
    shift(el, to[0], to[1]);
  };

  const swipeWay = (dx, dy) => (Math.abs(dx) > Math.abs(dy) ? (dx < 0 ? "left" : "right") : dy < 0 ? "top" : "bottom");

  let focused = null;
  const setFocus = (spot) => {
    if (focused === spot) return;
    focused = spot;
    release((h) => h.focus);
    const r = spot && spot.item.on.find((r) => r.when === "focus");
    if (r && spot.isConnected) {
      const h = { key: spot.item.id, spot, focus: true, pressing: false, area: spot.getBoundingClientRect(), undo: [], over: overlays.length };
      held.push(h);
      h.undo = perform(spot, r);
    }
  };

  const focusable = () => {
    const top = overlays[overlays.length - 1] || base;
    return [...top.el.querySelectorAll(".part")].filter((s) => s.spot && s.item.on.some((r) => r.when === "focus"));
  };

  /** Fingers that are down, for a pinch. */
  const fingers = new Map();
  let spread = null;
  let long = null;
  const apart = () => {
    const [a, b] = [...fingers.values()];
    return Math.hypot(a[0] - b[0], a[1] - b[1]);
  };
  const pinch = (p, out) => fire(hits(p).spots, (r) => r.when === "pinch" && r.key === out);

  const pointed = new Set();
  const point = (spots) => {
    for (const s of spots) {
      for (const r of s.item.on.filter((r) => r.when === "point")) {
        const b = s.getBoundingClientRect();
        const past = (pointer[0] - b.left) * 100 >= r.key[0] * b.width && (pointer[1] - b.top) * 100 >= r.key[1] * b.height;
        const name = `${s.item.id}/${r.key}`;
        if (past && !pointed.has(name)) {
          pointed.add(name);
          perform(s, r);
        } else if (!past) pointed.delete(name);
      }
    }
    if (!spots.length) pointed.clear();
  };

  const drag = (spots, dx, dy) => {
    const fits = (r) => {
      const w = r.move && ways[r.move.way];
      return r.when === "drag" && (!w || w[0] * dx + w[1] * dy > Math.hypot(dx, dy) * 0.7);
    };
    const spot = spots.find((s) => s.item.on.some(fits));
    if (spot) perform(spot, spot.item.on.find(fits));
    return !!spot;
  };

  /** The innermost frame at a point that can still scroll this way. */
  const rollAt = (p, dx, dy) => {
    const across = Math.abs(dx) > Math.abs(dy);
    const room = (r) => {
      const [at, max, by] = across ? [r.scrollLeft, r.scrollWidth - r.clientWidth, dx] : [r.scrollTop, r.scrollHeight - r.clientHeight, dy];
      return by < 0 ? at > 0 : at < max;
    };
    for (const el of document.elementsFromPoint(p[0], p[1])) {
      if (el.owner) return null;
      for (let e = el; e && e !== stage; e = e.parentElement) {
        const r = e.scrolls === undefined ? [...e.children].find((c) => c.scrolls !== undefined) : e;
        if (r && room(r)) return r;
      }
      if (el.sheet) return null;
    }
    return null;
  };

  addEventListener("pointermove", (e) => {
    pointer = [e.clientX, e.clientY];
    if (fingers.has(e.pointerId)) fingers.set(e.pointerId, pointer);
    if (spread && fingers.size === 2) {
      const now = apart();
      if (Math.abs(now - spread.from) > 40 && !spread.done) spread.done = pinch(spread.at, now > spread.from) || true;
      return;
    }
    if (press) {
      const [dx, dy] = [pointer[0] - press.start[0], pointer[1] - press.start[1]];
      if (!press.moved && Math.hypot(dx, dy) > SLOP) {
        press.moved = true;
        press.last = press.start;
        clearTimeout(long);
        press.el = movable(press.spots);
        press.from = press.el && (press.el.off || [0, 0]);
        const swipes = press.spots.some((s) => s.item.on.some((r) => r.when === "swipe"));
        if (!press.el && !swipes && !drag(press.spots, dx, dy)) press.roll = rollAt(press.start, -dx, -dy);
      }
      if (press.moved && press.el) dragTo(press, dx, dy);
      if (press.moved && press.roll) press.roll.scrollBy((press.last[0] - pointer[0]) / zoom, (press.last[1] - pointer[1]) / zoom);
      press.last = pointer;
    }
    hover();
    point(hovered);
  });

  addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    if (e.target.tagName === "INPUT") return;
    fingers.set(e.pointerId, [e.clientX, e.clientY]);
    if (fingers.size === 2) {
      clearTimeout(long);
      press = null;
      spread = { from: apart(), at: [e.clientX, e.clientY], done: false };
      return;
    }
    settle();
    pointer = [e.clientX, e.clientY];
    press = null;
    hover();
    const { spots, outside } = hits(pointer);
    press = { start: pointer, last: pointer, spots, outside, moved: false, roll: null, long: false };
    setFocus(spots.find((s) => s.item.field && s.item.on.some((r) => r.when === "focus")) || null);
    clearTimeout(long);
    const held_ = spots.find((s) => s.item.on.some((r) => r.when === "long"));
    if (held_) {
      const r = held_.item.on.find((r) => r.when === "long");
      const mine = press;
      long = setTimeout(() => {
        if (press !== mine || mine.moved || !held_.isConnected) return;
        mine.long = true;
        perform(held_, r);
      }, r.wait);
    }
    fire(spots, (r) => r.when === "down");
    const s = spots.find((s) => s.item.on.some((r) => r.when === "pressing"));
    if (s) hold(s, s.item.on.find((r) => r.when === "pressing"), true);
  });

  addEventListener("pointerup", (e) => {
    fingers.delete(e.pointerId);
    if (spread) {
      if (!fingers.size) spread = null;
      return;
    }
    clearTimeout(long);
    const p = press;
    press = null;
    if (!p) return;
    pointer = e.pointerType === "touch" ? null : [e.clientX, e.clientY];
    release((h) => h.pressing);
    fire(p.spots, (r) => r.when === "up");
    if (p.el) drop(p.el);
    else if (p.moved && !p.roll) {
      const [dx, dy] = [e.clientX - p.start[0], e.clientY - p.start[1]];
      if (Math.hypot(dx, dy) >= 30) fire(p.spots, (r) => r.when === "swipe" && r.key === swipeWay(dx, dy));
    }
    if (!p.moved && !p.long && !fire(p.spots, (r) => r.when === "click") && p.outside && shown(p.outside)) {
      change(overlays.indexOf(p.outside), null, back(p.outside.move));
    }
    hover();
  });

  addEventListener("pointercancel", (e) => {
    fingers.delete(e.pointerId);
    if (!fingers.size) spread = null;
    clearTimeout(long);
    press = null;
    release((h) => h.pressing);
  });
  document.documentElement.addEventListener("pointerleave", () => { pointer = null; hover(); });

  let pinched = 0;
  addEventListener("wheel", (e) => {
    if (e.ctrlKey) {
      // A trackpad sends a pinch as the wheel with Ctrl.
      if (e.timeStamp - pinched > 400 && pinch([e.clientX, e.clientY], e.deltaY < 0)) {
        e.preventDefault();
        pinched = e.timeStamp;
      }
      return;
    }
    e.preventDefault();
    const lines = e.deltaMode ? 20 : 1;
    const by = e.shiftKey && !e.deltaX ? [e.deltaY, 0] : [e.deltaX, e.deltaY];
    const r = rollAt([e.clientX, e.clientY], by[0], by[1]);
    if (r) r.scrollBy(by[0] * lines, by[1] * lines);
    hover();
  }, { passive: false });

  addEventListener("keydown", (e) => {
    const name = e.key === " " ? "space" : e.key.toLowerCase();
    const key = (e.ctrlKey || e.metaKey ? "Ctrl+" : "") + (e.altKey ? "Alt+" : "") + (e.shiftKey ? "Shift+" : "") + name;
    // Typing belongs to the field. Enter and chords still reach the prototype.
    if (e.target.tagName === "INPUT" && !e.ctrlKey && !e.metaKey && name !== "enter") return;
    if (name === "tab") {
      const list = focusable();
      if (list.length) {
        const at = list.indexOf(focused);
        setFocus(list[at < 0 ? 0 : (at + (e.shiftKey ? list.length - 1 : 1)) % list.length]);
        e.preventDefault();
        return;
      }
    }
    for (const it of [...overlays].reverse().concat(base)) {
      const spots = [...it.el.querySelectorAll(".part")].filter((s) => s.spot);
      if (fire(spots, (r) => r.when === "key" && r.key === key)) {
        e.preventDefault();
        return;
      }
    }
  });

  addEventListener("resize", resize);
  data.films.flat().forEach((src) => { new Image().src = src; });
  enter(data.start, null, null);
})();
