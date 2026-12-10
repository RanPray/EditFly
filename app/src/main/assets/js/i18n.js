// EditFly i18n. Source strings are the Indonesian UI text; each language file maps them.
// Static UI text is translated in place by a MutationObserver, so markup keeps plain strings.
// Strings with values use EF.T('... {n} ...', { n }).
(function () {
  const EF = window.EF;
  EF.LANGS = {
    auto: 'Auto', id: 'Bahasa Indonesia', en: 'English', es: 'Español', pt: 'Português', fr: 'Français', de: 'Deutsch',
    ru: 'Русский', tr: 'Türkçe', vi: 'Tiếng Việt', th: 'ไทย', hi: 'हिन्दी', ms: 'Bahasa Melayu', fil: 'Filipino',
    ja: '日本語', ko: '한국어', zh: '简体中文',
  };
  EF.I18N = {};
  let pick = 'auto';
  try { pick = (JSON.parse(localStorage.getItem('ef.settings') || '{}').lang) || 'auto'; } catch (e) { }
  const sys = (navigator.languages && navigator.languages[0]) || navigator.language || 'en';
  const norm = (l) => { l = String(l).toLowerCase(); if (l === 'in') return 'id'; if (l.startsWith('tl')) return 'fil'; return l.split(/[-_]/)[0]; };
  let lang = pick !== 'auto' && EF.LANGS[pick] ? pick : norm(sys);
  if (!EF.LANGS[lang] || lang === 'auto') lang = 'en';
  EF.lang = lang;
  EF.locale = lang === 'fil' ? 'fil-PH' : lang === 'zh' ? 'zh-CN' : lang;
  document.documentElement.lang = lang;
  // Synchronous load keeps first paint in the right language.
  if (lang !== 'id') document.write(`<script src="i18n/${lang}.js"><\/script>`);

  let dict = null, prefixes = [];
  function ready() {
    if (dict) return dict;
    if (!EF.I18N[lang]) return {}; // language file not parsed yet
    dict = EF.I18N[lang];
    prefixes = Object.keys(dict).filter((k) => / $|: $/.test(k)).sort((a, b) => b.length - a.length);
    return dict;
  }
  EF.T = function (s, vars) {
    const d = ready();
    let out = d[s] != null ? d[s] : s;
    if (vars) out = out.replace(/\{(\w+)\}/g, (m, k) => (vars[k] != null ? vars[k] : m));
    return out;
  };
  function tr(text) {
    const d = ready();
    const t = text.trim();
    if (!t) return null;
    if (d[t] != null) return text.replace(t, d[t]);
    for (const p of prefixes) if (t.startsWith(p)) return text.replace(p, d[p]);
    return null;
  }
  const SKIP = new Set(['TEXTAREA', 'INPUT', 'SCRIPT', 'STYLE', 'CANVAS', 'svg']);
  function walk(node) {
    if (lang === 'id') return;
    if (node.nodeType === 3) {
      const p = node.parentNode;
      if (!p || SKIP.has(p.nodeName) || (p.closest && p.closest('[data-noi18n]'))) return;
      const v = tr(node.nodeValue);
      if (v != null && v !== node.nodeValue) node.nodeValue = v;
      return;
    }
    if (node.nodeType !== 1 || SKIP.has(node.nodeName) || node.hasAttribute('data-noi18n')) return;
    for (const a of ['aria-label', 'placeholder', 'title']) {
      const v = node.getAttribute(a);
      if (v) { const t = tr(v); if (t != null && t !== v) node.setAttribute(a, t); }
    }
    for (let c = node.firstChild; c; c = c.nextSibling) walk(c);
  }
  EF.translateTree = walk;
  function start() {
    if (lang === 'id') return;
    walk(document.body);
    new MutationObserver((ms) => {
      for (const m of ms) {
        if (m.type === 'characterData') walk(m.target);
        else if (m.type === 'attributes') walk(m.target);
        else m.addedNodes.forEach(walk);
      }
    }).observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['aria-label', 'placeholder', 'title'] });
  }
  // Start after every script (including the language file) has run.
  document.addEventListener('DOMContentLoaded', start);
})();
