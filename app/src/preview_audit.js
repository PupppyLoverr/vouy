(function () {
  var root = document.documentElement || {};
  var body = document.body;
  var sw = root.scrollWidth || 0;
  var iw = window.innerWidth || 0;
  var sh = root.scrollHeight || 0;
  var imgs = Array.prototype.slice.call(document.querySelectorAll('img'));
  var broken = imgs.filter(function (i) { return i.complete && i.naturalWidth === 0; }).map(function (i) { return i.getAttribute('src') || i.alt || '(empty)'; }).slice(0, 10);
  var hs = Array.prototype.slice.call(document.querySelectorAll('h1,h2,h3')).slice(0, 12).map(function (h) { return h.tagName.toLowerCase() + ': ' + (h.innerText || '').trim().slice(0, 80); });
  var fonts = [], seenF = {};
  try {
    if (document.fonts) {
      document.fonts.forEach(function (f) { if (f.status === 'loaded' && !seenF[f.family]) { seenF[f.family] = true; fonts.push(f.family); } });
    }
  } catch (_) {}

  var design = {};
  try {
    var clean = function (s, n) { return String(s || '').replace(/\s+/g, ' ').trim().slice(0, n); };
    var pushUniq = function (arr, val, max) { if (val && arr.length < max && arr.indexOf(val) === -1) arr.push(val); };
    var toHex = function (c) {
      if (!c || c === 'transparent') return '';
      if (c.charAt(0) === '#') {
        if (c.length === 4) return ('#' + c[1] + c[1] + c[2] + c[2] + c[3] + c[3]).toLowerCase();
        return c.slice(0, 7).toLowerCase();
      }
      var m = c.match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[\s,/]+([\d.]+))?/i);
      if (!m) return '';
      if (m[4] !== undefined && parseFloat(m[4]) < 0.08) return '';
      var h = function (v) { var n = Math.max(0, Math.min(255, Math.round(parseFloat(v)))); return (n < 16 ? '0' : '') + n.toString(16); };
      return '#' + h(m[1]) + h(m[2]) + h(m[3]);
    };
    var isChromatic = function (hex) {
      if (!hex || hex.length !== 7) return false;
      var r = parseInt(hex.slice(1, 3), 16), g = parseInt(hex.slice(3, 5), 16), b = parseInt(hex.slice(5, 7), 16);
      return (Math.max(r, g, b) - Math.min(r, g, b)) >= 28;
    };
    var isVis = function (el) {
      if (!el || el.nodeType !== 1) return false;
      try {
        var cs = getComputedStyle(el);
        if (cs.display === 'none' || cs.visibility === 'hidden' || parseFloat(cs.opacity) === 0) return false;
        var r = el.getBoundingClientRect();
        return r.width > 1 && r.height > 1;
      } catch (_) { return false; }
    };
    var firstVis = function (sel) {
      try {
        var list = document.querySelectorAll(sel);
        for (var i = 0; i < list.length; i++) if (isVis(list[i])) return list[i];
      } catch (_) {}
      return null;
    };
    var typeInfo = function (el) {
      if (!el) return null;
      try {
        var cs = getComputedStyle(el);
        var fam = (cs.fontFamily || '').replace(/["']/g, '').split(',').slice(0, 2).map(function (s) { return s.trim(); }).filter(Boolean).join(', ').slice(0, 64);
        return {
          family: fam,
          size: cs.fontSize || '',
          weight: cs.fontWeight || '',
          lineHeight: cs.lineHeight || '',
          tracking: cs.letterSpacing || '',
          radius: cs.borderRadius || '',
          bg: toHex(cs.backgroundColor),
          color: toHex(cs.color)
        };
      } catch (_) { return null; }
    };

    var bodyCs = body ? getComputedStyle(body) : null;
    var rootCs = root && root.nodeType === 1 ? getComputedStyle(root) : null;
    var bgHex = (bodyCs && toHex(bodyCs.backgroundColor)) || (rootCs && toHex(rootCs.backgroundColor)) || '#ffffff';
    var textHex = (bodyCs && toHex(bodyCs.color)) || '#111111';
    var surfaces = [];
    var inks = [];
    pushUniq(surfaces, bgHex, 8);
    pushUniq(inks, textHex, 6);

    var fontLinks = [];
    try {
      var links = document.querySelectorAll('link[rel*="stylesheet"], link[as="style"]');
      for (var li = 0; li < links.length; li++) {
        var href = links[li].href || links[li].getAttribute('href') || '';
        if (/fonts\.googleapis|fontshare|typekit|fonts\.bunny|font/i.test(href)) {
          pushUniq(fontLinks, href.slice(0, 240), 6);
        }
      }
    } catch (_) {}

    var h1El = firstVis('h1');
    var h2El = firstVis('h2');
    var btnEl = firstVis('button, [role="button"], a[class*="btn"], a[class*="button"], a[class*="cta"], input[type="submit"]');
    var typeMap = {
      h1: typeInfo(h1El),
      h2: typeInfo(h2El),
      body: typeInfo(body),
      button: typeInfo(btnEl)
    };
    if (typeMap.h1 && typeMap.h1.color) pushUniq(inks, typeMap.h1.color, 6);
    if (typeMap.h2 && typeMap.h2.color) pushUniq(inks, typeMap.h2.color, 6);

    var accentHex = '';
    try {
      var ctaNodes = document.querySelectorAll('button, [role="button"], a[class*="btn"], a[class*="button"], a[class*="cta"], a');
      var fallbackAccent = '';
      for (var ci = 0; ci < ctaNodes.length && ci < 60; ci++) {
        if (!isVis(ctaNodes[ci])) continue;
        var ccs = getComputedStyle(ctaNodes[ci]);
        var cbg = toHex(ccs.backgroundColor);
        var ccol = toHex(ccs.color);
        pushUniq(inks, ccol, 6);
        if (cbg && cbg !== bgHex && cbg !== textHex) {
          if (isChromatic(cbg)) { accentHex = cbg; break; }
          if (!fallbackAccent) fallbackAccent = cbg;
        }
        if (ccol && ccol !== bgHex && ccol !== textHex && isChromatic(ccol)) {
          if (!fallbackAccent) fallbackAccent = ccol;
        }
      }
      if (!accentHex) accentHex = fallbackAccent;
    } catch (_) {}

    var navObj = null;
    try {
      var navEl = firstVis('header, nav, [role="banner"]');
      if (navEl) {
        var ncs = getComputedStyle(navEl);
        var nr = navEl.getBoundingClientRect();
        var nLinks = [];
        var nItems = navEl.querySelectorAll('a, button');
        for (var ni = 0; ni < nItems.length && nLinks.length < 8; ni++) {
          var lbl = clean(nItems[ni].innerText || nItems[ni].getAttribute('aria-label') || '', 32);
          pushUniq(nLinks, lbl, 8);
        }
        navObj = {
          height: Math.round(nr.height),
          position: ncs.position || 'static',
          bg: toHex(ncs.backgroundColor) || 'transparent',
          links: nLinks
        };
      }
    } catch (_) {}

    var sections = [];
    try {
      var skipTag = { SCRIPT: 1, STYLE: 1, NOSCRIPT: 1, LINK: 1, META: 1, TEMPLATE: 1 };
      var cands = [];
      var rawCands = document.querySelectorAll('header, main > *, section, footer');
      for (var si = 0; si < rawCands.length; si++) {
        var el = rawCands[si];
        if (skipTag[el.tagName] || !isVis(el)) continue;
        var sr = el.getBoundingClientRect();
        if (sr.height >= 80 && sr.width >= 100) cands.push(el);
      }
      cands = cands.filter(function (a) {
        var ar = a.getBoundingClientRect();
        if (sh > 0 && ar.height > sh * 0.85) {
          var inner = 0;
          for (var k = 0; k < cands.length; k++) if (cands[k] !== a && a.contains(cands[k])) inner++;
          if (inner >= 2) return false;
        }
        return true;
      });
      if (cands.length < 3 && body) {
        var cur = body;
        for (var d = 0; d < 5; d++) {
          var big = [];
          for (var ch = 0; ch < cur.children.length; ch++) {
            var cel = cur.children[ch];
            if (skipTag[cel.tagName] || !isVis(cel)) continue;
            var cr = cel.getBoundingClientRect();
            if (cr.height >= 80 && cr.width >= 100) big.push(cel);
          }
          if (big.length === 1) { cur = big[0]; }
          else { if (big.length > cands.length) cands = big; break; }
        }
      }
      var top = [];
      for (var ti = 0; ti < cands.length; ti++) {
        var nested = false;
        for (var tj = 0; tj < cands.length; tj++) {
          if (ti !== tj && cands[tj].contains(cands[ti])) { nested = true; break; }
        }
        if (!nested && top.indexOf(cands[ti]) === -1) top.push(cands[ti]);
      }
      top.sort(function (a, b) { return a.getBoundingClientRect().top - b.getBoundingClientRect().top; });
      top = top.slice(0, 12);

      var layoutOf = function (el, cs) {
        var useCs = cs;
        if (useCs.display === 'block' && el.children.length === 1) {
          try {
            var innerCs = getComputedStyle(el.children[0]);
            if (innerCs.display.indexOf('grid') !== -1 || innerCs.display.indexOf('flex') !== -1) useCs = innerCs;
          } catch (_) {}
        }
        var disp = useCs.display || 'block';
        var lay = 'block';
        if (disp.indexOf('grid') !== -1) {
          var cols = (useCs.gridTemplateColumns || '').trim().split(/\s+/).filter(function (x) { return x && x !== 'none'; }).length;
          lay = cols > 0 ? ('grid ' + cols + ' cols') : 'grid';
        } else if (disp.indexOf('flex') !== -1) {
          lay = 'flex ' + (useCs.flexDirection || 'row');
        }
        var gap = (useCs.gap && useCs.gap !== 'normal' && useCs.gap !== '0px') ? useCs.gap : '';
        return { layout: lay, gap: gap };
      };

      for (var k = 0; k < top.length; k++) {
        var sEl = top[k];
        var scs = getComputedStyle(sEl);
        var sr2 = sEl.getBoundingClientRect();
        var sbg = toHex(scs.backgroundColor);
        if (!sbg && sEl.children.length === 1) {
          try { sbg = toHex(getComputedStyle(sEl.children[0]).backgroundColor); } catch (_) {}
        }
        var scol = toHex(scs.color);
        pushUniq(surfaces, sbg, 8);
        pushUniq(inks, scol, 6);
        var lg = layoutOf(sEl, scs);
        var headEl = sEl.querySelector('h1, h2, h3');
        var heading = headEl ? clean(headEl.innerText, 80) : '';
        var txt = clean(sEl.innerText, 4000);
        var copyCount = txt ? txt.split(/\s+/).length : 0;
        var btns = [];
        var bNodes = sEl.querySelectorAll('button, [role="button"], a[class*="btn"], a[class*="button"], a[class*="cta"], input[type="submit"]');
        for (var bi = 0; bi < bNodes.length && btns.length < 3; bi++) {
          pushUniq(btns, clean(bNodes[bi].innerText || bNodes[bi].value || '', 32), 3);
        }
        var mItems = [];
        var mCount = 0;
        var mNodes = sEl.querySelectorAll('img, video, canvas, svg');
        for (var mi = 0; mi < mNodes.length; mi++) {
          var mn = mNodes[mi];
          var kind = mn.tagName.toLowerCase();
          var mr = mn.getBoundingClientRect();
          var mw = Math.round(mr.width), mh = Math.round(mr.height);
          if (kind === 'svg' && mw < 48 && mh < 48) continue;
          if (mw < 4 && mh < 4) continue;
          mCount++;
          if (mItems.length < 3) {
            var src = '';
            if (kind === 'img') src = mn.currentSrc || mn.getAttribute('src') || '';
            else if (kind === 'video') src = mn.currentSrc || mn.getAttribute('src') || mn.getAttribute('poster') || '';
            if (src.indexOf('data:') === 0) src = '(data-uri)';
            var item = { kind: kind, w: mw, h: mh };
            if (src) item.src = src.slice(0, 140);
            mItems.push(item);
          }
        }
        var sticky = scs.position === 'sticky' || scs.position === 'fixed';
        if (!sticky) {
          var desc = sEl.querySelectorAll('div, section, aside, header, nav');
          for (var di = 0; di < desc.length && di < 12; di++) {
            try { if (getComputedStyle(desc[di]).position === 'sticky') { sticky = true; break; } } catch (_) {}
          }
        }
        sections.push({
          tag: sEl.tagName.toLowerCase(),
          y: Math.round(sr2.top + (window.scrollY || 0)),
          h: Math.round(sr2.height),
          bg: sbg,
          color: scol,
          layout: lg.layout,
          gap: lg.gap,
          radius: (scs.borderRadius && scs.borderRadius !== '0px') ? scs.borderRadius : '',
          heading: heading,
          copyCount: copyCount,
          buttons: btns,
          media: { count: mCount, items: mItems },
          sticky: sticky
        });
      }
    } catch (_) {}

    var easings = [];
    var keyframes = [];
    var stickyCount = 0;
    try {
      var sample = document.querySelectorAll('a, button, section, header, nav, article, img, div');
      var bez = [], other = [];
      for (var ei = 0; ei < sample.length && ei < 120; ei++) {
        var ecs = getComputedStyle(sample[ei]);
        if (ecs.position === 'sticky') stickyCount++;
        var dur = ecs.transitionDuration || '';
        if (dur && dur !== '0s' && !/^(0s[,\s]*)+$/.test(dur)) {
          var tf = ecs.transitionTimingFunction || '';
          var parts = tf.match(/cubic-bezier\([^)]+\)|steps\([^)]+\)|[a-z-]+/gi) || [];
          for (var pi = 0; pi < parts.length; pi++) {
            var v = parts[pi].trim();
            if (!v || v === 'linear' || v === 'cubic-bezier(0, 0, 1, 1)') continue;
            if (v.indexOf('cubic-bezier') === 0) pushUniq(bez, v, 6);
            else pushUniq(other, v, 6);
          }
        }
      }
      for (var bi2 = 0; bi2 < bez.length; bi2++) pushUniq(easings, bez[bi2], 6);
      for (var oi = 0; oi < other.length; oi++) pushUniq(easings, other[oi], 6);
    } catch (_) {}
    try {
      var sheets = document.styleSheets || [];
      for (var shi = 0; shi < sheets.length && keyframes.length < 10; shi++) {
        try {
          var rules = sheets[shi].cssRules || [];
          for (var ri = 0; ri < rules.length && keyframes.length < 10; ri++) {
            if (rules[ri].type === 7 && rules[ri].name) pushUniq(keyframes, rules[ri].name, 10);
          }
        } catch (_) {}
      }
    } catch (_) {}

    design = {
      palette: { bg: bgHex, text: textHex, accent: accentHex, surfaces: surfaces, inks: inks },
      fontLinks: fontLinks,
      type: typeMap,
      nav: navObj,
      sections: sections,
      motion: {
        easings: easings,
        keyframes: keyframes,
        stickyCount: stickyCount,
        canvasCount: document.querySelectorAll('canvas').length,
        videoCount: document.querySelectorAll('video').length
      }
    };
  } catch (_) {}

  return JSON.stringify({
    url: location.href || '',
    title: document.title || '',
    overflowX: Math.max(0, Math.round(sw - iw)),
    scrollHeight: Math.round(sh),
    brokenImages: broken,
    headings: hs,
    loadedFonts: fonts.slice(0, 12),
    design: design
  });
})();
