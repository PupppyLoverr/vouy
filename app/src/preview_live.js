/* Follows the agent's work in the built-in browser. Vouy runs this in a local
   page only. Nothing here is ever written to a project file. */
(function () {
  if (window.__vouyLive) return;
  var GAP = 450, TAG = 'vouy-live', KEEP = '__vouy_live_at';
  var words = { added: 'Added', changed: 'Changed', styled: 'Styled', face: '', scale: 1 };
  var source = null, queue = [], busy = false, edited = 0, touched = 0;
  var host = null, cursor = null, label = null, wash = null, target = null, frame = 0, x = 0, y = 0, watcher = null, seen = [], settle = 0;
  var calm = function () { return !!(window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches); };

  ['wheel', 'touchstart', 'keydown'].forEach(function (k) {
    addEventListener(k, function () { touched = Date.now(); }, { passive: true, capture: true });
  });

  /* A dev server that updates the page by itself. */
  function ownReload() {
    return !!document.querySelector('script[src*="/@vite/client"],script[src*="/@react-refresh"],script[src*="/_next/"],script[src*="/_nuxt/"],script[src*="webpack"],script[src*="livereload"],script[src*="browser-sync"],astro-dev-toolbar,nextjs-portal');
  }

  function parse(text) { return new DOMParser().parseFromString(text, 'text/html'); }

  function mine(n) { return n && (n === host || (n.nodeName || '').toLowerCase() === TAG); }

  /* The live elements that stand for the children of a source element, or null
     when scripts have changed the page too much to tell. */
  function pairs(live, kids) {
    var out = [], all = Array.prototype.filter.call(live.children, function (c) { return !mine(c); }), at = 0;
    for (var i = 0; i < kids.length; i++) {
      while (at < all.length && !(all[at].tagName === kids[i].tagName && all[at].id === kids[i].id)) at++;
      if (at >= all.length) return null;
      out.push(all[at++]);
    }
    return out;
  }

  /* Which old children stay, as [old, new] places in order. An unchanged one
     counts for more than one that only looks alike. */
  function same(a, b) {
    var memo = {}, like = function (i, j) { var k = i + '-' + j; return k in memo ? memo[k] : memo[k] = a[i].isEqualNode(b[j]) ? 3 : twin(a[i], b[j]) ? 2 : 0; };
    var n = a.length, m = b.length, t = [], i, j;
    for (i = n; i >= 0; i--) {
      t[i] = [];
      for (j = m; j >= 0; j--) t[i][j] = i === n || j === m ? 0 : Math.max(like(i, j) ? t[i + 1][j + 1] + like(i, j) : 0, t[i + 1][j], t[i][j + 1]);
    }
    var out = [];
    for (i = 0, j = 0; i < n && j < m;) {
      if (like(i, j) && t[i][j] === t[i + 1][j + 1] + like(i, j)) out.push([i++, j++]);
      else if (t[i + 1][j] >= t[i][j + 1]) i++; else j++;
    }
    return out;
  }

  function twin(a, b) {
    if (a.tagName !== b.tagName || a.id !== b.id || /^(SCRIPT|STYLE|LINK)$/.test(a.tagName)) return false;
    if (a.getAttribute('data-part') !== b.getAttribute('data-part')) return false;
    return !!a.id || (a.getAttribute('class') || '').split(' ')[0] === (b.getAttribute('class') || '').split(' ')[0];
  }

  function attributes(a, b, live) {
    var hit = false;
    Array.prototype.forEach.call(b.attributes, function (v) {
      if (a.getAttribute(v.name) !== v.value) { live.setAttribute(v.name, v.value); hit = true; }
    });
    Array.prototype.forEach.call(a.attributes, function (v) {
      if (!b.hasAttribute(v.name)) { live.removeAttribute(v.name); hit = true; }
    });
    return hit;
  }

  function words_of(n) {
    return Array.prototype.filter.call(n.childNodes, function (c) { return c.nodeType === 3 && c.data.trim(); }).map(function (c) { return c.data; }).join('\u0000');
  }

  /* Lists what has to happen. False means that only a reload gets it right. */
  function compare(a, b, live, jobs, inside) {
    if (a.isEqualNode(b)) return true;
    // A part of a Vouy page wakes as a whole, so it is swapped as a whole
    // unless the change is small.
    if (kit() && !inside && a.hasAttribute('data-part')) {
      var few = [];
      if (compare(a, b, live, few, true)) { jobs.push.apply(jobs, few); return true; }
      return swap(live, b, jobs);
    }
    if (a.tagName === 'SCRIPT') return false;
    if (Array.prototype.some.call(b.attributes, function (v) { return a.getAttribute(v.name) !== v.value; }) || a.attributes.length !== b.attributes.length) {
      jobs.push({ at: live, does: 'changed', go: function () { attributes(a, b, live); return live; } });
    }
    var from = Array.prototype.slice.call(a.children), to = Array.prototype.slice.call(b.children), body = a.tagName === 'BODY';
    if (a.tagName === 'STYLE' || words_of(a) !== words_of(b)) {
      if (body) return true;
      if (!from.length && !to.length && !live.children.length) {
        jobs.push({ at: live, does: 'changed', go: function () { live.textContent = b.textContent; return live; } });
        return true;
      }
      return !inside && swap(live, b, jobs);
    }
    if (from.length + to.length > 600) return false;
    var kids = pairs(live, from);
    if (!kids) return !body && !inside && swap(live, b, jobs);
    var stay = same(from, to), kept = {}, placed = {}, was = {}, ok = true;
    stay.forEach(function (p) { kept[p[0]] = 1; placed[p[1]] = kids[p[0]]; was[p[1]] = p[0]; });
    from.forEach(function (n, i) {
      if (kept[i]) return;
      if (n.tagName === 'SCRIPT') ok = false;
      jobs.push({ quiet: true, go: function () { kids[i].remove(); } });
    });
    var before = null;
    to.forEach(function (n, j) {
      // In reading order, so the cursor goes down the page once.
      if (placed[j]) {
        before = placed[j];
        if (ok) ok = compare(from[was[j]], n, placed[j], jobs, inside);
        return;
      }
      var last = before, own = { el: null };
      if (inside || !scripted(n)) ok = false;
      jobs.push({
        does: 'added', quiet: n.tagName === 'SCRIPT' || n.tagName === 'STYLE' || n.tagName === 'LINK',
        go: function () {
          own.el = grow(n);
          var after = last && last.own ? last.own.el : last;
          if (after) after.after(own.el); else live.prepend(own.el);
          return own.el;
        }
      });
      before = { own: own };
    });
    return ok;
  }

  /* New parts bring their own script, or the page has none to wake them. */
  function scripted(n) {
    return kit() || n.tagName === 'SCRIPT' || n.tagName === 'STYLE' || n.tagName === 'LINK' || !!n.querySelector('script') || !document.querySelector('script');
  }

  function kit() { return !!(window.__site && window.__site.start); }

  function wake() { if (kit()) window.__site.start(); }

  function swap(live, b, jobs) {
    if (!scripted(b)) return false;
    jobs.push({ at: live, does: 'changed', go: function () { var n = grow(b); live.replaceWith(n); return n; } });
    return true;
  }

  /* A copy whose scripts run. Parsed ones never do. */
  function grow(n) {
    var c = document.importNode(n, true);
    var list = c.tagName === 'SCRIPT' ? [c] : Array.prototype.slice.call(c.querySelectorAll('script'));
    list.forEach(function (s) {
      var fresh = document.createElement('script');
      Array.prototype.forEach.call(s.attributes, function (v) { fresh.setAttribute(v.name, v.value); });
      fresh.textContent = s.textContent;
      if (s === c) c = fresh; else s.replaceWith(fresh);
    });
    return c;
  }

  function head(a, b) {
    if (a.head.isEqualNode(b.head)) return true;
    var from = a.head.children, to = b.head.children;
    if (Array.prototype.some.call(to, function (n) { return n.tagName === 'SCRIPT' && !Array.prototype.some.call(from, function (o) { return o.isEqualNode(n); }); })) return false;
    document.title = b.title;
    var old = a.head.querySelectorAll('style'), now = b.head.querySelectorAll('style'), live = document.head.querySelectorAll('style:not([data-vouy])');
    for (var i = 0; i < now.length; i++) {
      if (!old[i]) document.head.appendChild(grow(now[i]));
      else if (old[i].textContent !== now[i].textContent) {
        var had = old[i].textContent;
        var hit = Array.prototype.find.call(live, function (s) { return s.textContent === had; });
        if (hit) hit.textContent = now[i].textContent; else return false;
      }
    }
    b.head.querySelectorAll('link').forEach(function (n) {
      if (!Array.prototype.some.call(a.head.querySelectorAll('link'), function (o) { return o.isEqualNode(n); })) document.head.appendChild(grow(n));
    });
    return true;
  }

  function reload(at) {
    try { sessionStorage.setItem(KEEP, JSON.stringify([at || '', scrollX, scrollY])); } catch (e) {}
    location.reload();
  }

  /* The outermost thing that is new or different, as a selector. */
  function news(was, now) {
    var a = was.body, b = now.body, hit = null;
    for (var deep = 0; deep < 3; deep++) {
      var next = Array.prototype.filter.call(b.children, function (n) {
        return !/^(SCRIPT|STYLE|LINK)$/.test(n.tagName) && !(a && Array.prototype.some.call(a.children, function (o) { return o.isEqualNode(n); }));
      });
      if (next.length !== 1) { hit = next[0] || hit; break; }
      hit = next[0];
      if (hit.hasAttribute('data-part')) break;
      a = a && Array.prototype.find.call(a.children, function (o) { return twin(o, hit); });
      if (!a) break;
      b = hit;
    }
    return place(hit);
  }

  function place(el) {
    if (!el || el.nodeType !== 1) return '';
    if (el.id) return '#' + CSS.escape(el.id);
    var parts = [], body = el.ownerDocument.body;
    while (el && el.nodeType === 1 && el !== body && parts.length < 6) {
      parts.unshift(el.tagName.toLowerCase() + ':nth-of-type(' + (1 + Array.prototype.filter.call(el.parentNode ? el.parentNode.children : [], function (s) { return s.tagName === el.tagName; }).indexOf(el)) + ')');
      el = el.parentElement;
    }
    return parts.length && el === body ? 'body > ' + parts.join(' > ') : '';
  }

  /* The work, one visible change at a time. */
  function run() {
    if (busy) return;
    var next = queue.shift();
    if (!next) return;
    busy = true;
    var done = function (wait) { setTimeout(function () { busy = false; run(); }, wait ? GAP : 0); };
    try { next(done); } catch (e) { done(false); }
  }

  function add(job) { queue.push(job); run(); }

  function html(text) {
    add(function (done) {
      var now = parse(text), was = source;
      source = now;
      if (!was) return done(false);
      var jobs = [], ok = head(was, now) && compare(was.body, now.body, document.body, jobs);
      if (!ok) return reload(news(was, now));
      var mine_ = jobs.map(function (j) {
        return function (then) {
          var el = j.go();
          if (el) wake();
          if (!j.quiet && el) show(el, words[j.does]);
          then(!j.quiet);
        };
      });
      queue = mine_.concat(queue);
      done(false);
    });
  }

  /* A changed style sheet takes the old one's place once it is ready. */
  function css(name, selector) {
    if (ownReload()) { edited = Date.now(); return; }
    add(function (done) {
      var hit = Array.prototype.filter.call(document.querySelectorAll('link[rel~="stylesheet"]'), function (l) {
        return decodeURIComponent(l.href.split(/[?#]/)[0]).split('/').pop() === name;
      });
      if (!hit.length) return done(false);
      hit.forEach(function (old) {
        var fresh = old.cloneNode();
        fresh.href = old.href.split(/[?#]/)[0] + '?vouy=' + Date.now();
        fresh.onload = function () { old.remove(); };
        fresh.onerror = function () { fresh.remove(); };
        old.after(fresh);
      });
      var el = null;
      try { el = selector && document.querySelector(selector); } catch (e) {}
      if (el && el !== document.body && el !== document.documentElement) show(el, words.styled);
      done(true);
    });
  }

  /* A changed script needs a fresh page. `text` is the page as it is now. */
  function script(name, text) {
    if (ownReload()) { edited = Date.now(); return; }
    var used = Array.prototype.some.call(document.scripts, function (s) {
      return s.type === 'module' || decodeURIComponent((s.src || '').split(/[?#]/)[0]).split('/').pop() === name;
    });
    if (!used) return;
    queue = [];
    var now = text && parse(text);
    reload(now && source && !now.isEqualNode(source) ? news(source, now) : target && target.isConnected ? place(target) : '');
  }

  function refetch() {
    if (ownReload()) { edited = Date.now(); return; }
    fetch(location.href, { cache: 'no-store' }).then(function (r) { return r.ok ? r.text() : null; }).then(function (t) {
      if (t && /<\/html>/i.test(t)) html(t);
    }).catch(function () {});
  }

  /* The cursor. */
  function build() {
    if (host && host.isConnected) return;
    host = document.createElement(TAG);
    host.style.cssText = 'all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483646';
    host.setAttribute('aria-hidden', 'true');
    var root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = '<style>.w{position:absolute;left:0;top:0;background:#4c8dff;opacity:0;border-radius:12px;transition:opacity 240ms cubic-bezier(.23,1,.32,1)}.c{position:absolute;left:0;top:0;display:flex;align-items:center;transform-origin:0 0;will-change:transform;opacity:0;transition:opacity 200ms cubic-bezier(.23,1,.32,1)}img{width:44px;height:44px;display:block;margin:10px 0 0 6px}svg{position:absolute;left:0;top:0;width:18px;height:18px}span{margin:12px 0 0 4px;padding:0 11px;height:28px;line-height:28px;border-radius:14px;background:#17181a;color:#fff;font:500 13px/28px Geist,system-ui,sans-serif;white-space:nowrap;max-width:260px;overflow:hidden;text-overflow:ellipsis}</style><div class="w"></div><div class="c"><svg viewBox="0 0 18 18"><path d="M2.2 1.6 15.6 7.4c.9.4.8 1.6-.1 1.9l-5 1.5-2 4.9c-.4.9-1.6.8-1.9-.1L1 2.9c-.3-.8.4-1.6 1.2-1.3Z" fill="#17181a" stroke="#fff" stroke-width="1.4"/></svg><img alt=""><span></span></div>';
    wash = root.querySelector('.w'); cursor = root.querySelector('.c'); label = root.querySelector('span');
    var img = root.querySelector('img');
    if (words.face) img.src = words.face; else img.remove();
    document.documentElement.appendChild(host);
    x = innerWidth * 0.6; y = innerHeight * 0.7;
  }

  function named(el) {
    var n = el.getAttribute('data-name') || el.getAttribute('aria-label');
    if (!n) { var h = /^(H[1-6]|BUTTON|A|P)$/.test(el.tagName) ? el : el.querySelector('h1,h2,h3'); n = h && h.textContent; }
    n = (n || el.id || el.tagName.toLowerCase()).replace(/\s+/g, ' ').trim();
    return n.length > 26 ? n.slice(0, 25).trim() + '\u2026' : n;
  }

  function show(el, verb) {
    if (!el || !el.getBoundingClientRect) return;
    build();
    target = el;
    label.textContent = verb + ' ' + named(el);
    cursor.style.opacity = 1;
    var r = el.getBoundingClientRect();
    if (Date.now() - touched > 2500 && (r.top < 0 || r.bottom > innerHeight)) {
      el.scrollIntoView({ behavior: calm() ? 'auto' : 'smooth', block: r.height > innerHeight * 0.8 ? 'start' : 'center' });
    }
    wash.style.opacity = 0.1;
    clearTimeout(settle);
    settle = setTimeout(function () { if (wash) wash.style.opacity = 0; }, 700);
    var until = performance.now() + 1600;
    cancelAnimationFrame(frame);
    var last = performance.now();
    (function step(now) {
      if (!host || !target) return;
      var b = target.getBoundingClientRect(), k = words.scale || 1;
      var tx = Math.min(innerWidth - 120 * k, Math.max(12, b.left + Math.min(b.width * 0.5, 260)));
      var ty = Math.min(innerHeight - 70 * k, Math.max(12, b.top + Math.min(b.height * 0.5, 180)));
      var e = calm() ? 1 : 1 - Math.pow(0.0008, Math.min(0.05, (now - last) / 1000) * 2.4);
      last = now;
      x += (tx - x) * e; y += (ty - y) * e;
      cursor.style.transform = 'translate3d(' + x + 'px,' + y + 'px,0) scale(' + k + ')';
      wash.style.transform = 'translate3d(' + b.left + 'px,' + b.top + 'px,0)';
      wash.style.width = b.width + 'px'; wash.style.height = b.height + 'px';
      if (now < until) frame = requestAnimationFrame(step);
    })(last);
  }

  /* When the dev server changes the page, only follow along. */
  function follow() {
    if (watcher) return;
    var late = 0;
    watcher = new MutationObserver(function (list) {
      if (Date.now() - edited > 4000) return;
      list.forEach(function (m) {
        if (m.type === 'characterData') { if (m.target.parentElement) seen.push(m.target.parentElement); return; }
        Array.prototype.forEach.call(m.addedNodes, function (n) { if (n.nodeType === 1 && !mine(n)) seen.push(n); else if (n.nodeType === 3) seen.push(m.target); });
      });
      clearTimeout(late);
      late = setTimeout(function () {
        var best = null, most = 0;
        seen.forEach(function (n) {
          if (!document.body.contains(n) || n === document.body) return;
          var r = n.getBoundingClientRect(), size = r.width * r.height;
          if (size > most) { best = n; most = size; }
        });
        seen = [];
        if (best) add(function (done) { show(best, words.changed); done(true); });
      }, 120);
    });
    watcher.observe(document.body, { childList: true, subtree: true, characterData: true });
  }

  Object.defineProperty(window, '__vouyLive', {
    configurable: true,
    value: {
      /* `text` is the page as it is on disk, or null when a server makes it. */
      start: function (say, text) {
        for (var k in say) words[k] = say[k];
        if (ownReload()) return follow();
        if (text) source = parse(text);
        else fetch(location.href, { cache: 'no-store' }).then(function (r) { return r.text(); }).then(function (t) { if (!source) source = parse(t); }).catch(function () {});
        var at = null;
        try { at = JSON.parse(sessionStorage.getItem(KEEP)); sessionStorage.removeItem(KEEP); } catch (e) {}
        if (at) {
          scrollTo(at[1], at[2]);
          try { if (at[0]) show(document.querySelector(at[0]), words.changed); } catch (e) {}
        }
      },
      html: html, css: css, script: script, refetch: refetch,
      size: function (k) { words.scale = k; },
      /* A new page: its parts come in one after another, the cursor with them.
         The hiding is only in this view, and never lasts. */
      play: function () {
        var all = Array.prototype.slice.call(document.querySelectorAll('[data-part]'));
        if (!all.length) return;
        var look = document.createElement('style');
        look.setAttribute('data-vouy', '');
        look.textContent = '[data-vouy-wait]{opacity:0!important}[data-vouy-in]{transition:opacity 280ms cubic-bezier(.23,1,.32,1)!important}';
        document.head.appendChild(look);
        all.forEach(function (n) { n.setAttribute('data-vouy-wait', ''); });
        var open = function () {
          all.forEach(function (n) { n.removeAttribute('data-vouy-wait'); n.removeAttribute('data-vouy-in'); });
          look.remove();
        };
        var end = setTimeout(open, 6000);
        all.forEach(function (n) {
          add(function (done) {
            n.setAttribute('data-vouy-in', '');
            n.removeAttribute('data-vouy-wait');
            show(n, words.added);
            done(true);
          });
        });
        add(function (done) {
          clearTimeout(end);
          setTimeout(open, 320);
          if (Date.now() - touched > 2500) scrollTo({ top: 0, behavior: calm() ? 'auto' : 'smooth' });
          done(true);
        });
      },
      /* A picture was drawn or changed: shows it without loading the page again. */
      image: function (name) {
        var again = function (u) { return u.split('?')[0] + '?' + Date.now(); };
        Array.prototype.forEach.call(document.images, function (i) {
          if (i.src && i.src.split('?')[0].split('/').pop() === name) i.src = again(i.getAttribute('src'));
          var m = i.style.maskImage || i.style.webkitMaskImage || '', at = /url\(["']?([^"')]+)["']?\)/.exec(m);
          if (at && at[1].split('?')[0].split('/').pop() === name) i.style.maskImage = i.style.webkitMaskImage = 'url("' + again(at[1]) + '")';
        });
      },
      /* The agent is done: finish what is waiting, then leave. */
      stop: function () {
        add(function (done) {
          if (watcher) watcher.disconnect();
          watcher = null;
          if (cursor) { cursor.style.opacity = 0; wash.style.opacity = 0; }
          setTimeout(function () { cancelAnimationFrame(frame); if (host) host.remove(); host = cursor = label = wash = target = null; }, 220);
          done(false);
        });
      }
    }
  });
})();
