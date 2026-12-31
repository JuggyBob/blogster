/* Blogster frontend — vanilla JS, talks to the Rust shell via
   window.__TAURI__.core.invoke (global Tauri enabled in config). */
const { invoke } = window.__TAURI__.core;
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];

const FONTS = {
  Poppins: "'Poppins','Segoe UI',system-ui,sans-serif",
  Inter: "'Inter','Segoe UI',system-ui,sans-serif",
  Roboto: "'Roboto','Segoe UI',Arial,sans-serif",
  'Open Sans': "'Open Sans','Segoe UI',Arial,sans-serif",
  Lato: "'Lato','Segoe UI',Arial,sans-serif",
  Montserrat: "'Montserrat','Segoe UI',Arial,sans-serif",
  Raleway: "'Raleway','Segoe UI',Arial,sans-serif",
  Nunito: "'Nunito','Segoe UI',Arial,sans-serif",
  'Work Sans': "'Work Sans','Segoe UI',Arial,sans-serif",
  'DM Sans': "'DM Sans','Segoe UI',Arial,sans-serif",
  Manrope: "'Manrope','Segoe UI',Arial,sans-serif",
  Outfit: "'Outfit','Segoe UI',Arial,sans-serif",
  Sora: "'Sora','Segoe UI',Arial,sans-serif",
  Lexend: "'Lexend','Segoe UI',Arial,sans-serif",
  Figtree: "'Figtree','Segoe UI',Arial,sans-serif",
  'Public Sans': "'Public Sans','Segoe UI',Arial,sans-serif",
  'Source Sans 3': "'Source Sans 3','Segoe UI',Arial,sans-serif",
  Ubuntu: "'Ubuntu','Segoe UI',Arial,sans-serif",
  Quicksand: "'Quicksand','Segoe UI',Arial,sans-serif",
  Barlow: "'Barlow','Segoe UI',Arial,sans-serif",
  Assistant: "'Assistant','Segoe UI',Arial,sans-serif",
  System: "system-ui,-apple-system,'Segoe UI',Roboto,Arial,sans-serif",
};
const ACCENTS = ['#2d81ff', '#8b5cf6', '#10b981', '#f59e0b', '#f43f5e', '#0d9488', '#ec4899', '#f97316'];

let settings = null;
let siteRepo = '';
let posts = [];
let bodyCache = {};
let currentSlug = null;
let editingSlug = null;
let heroes = []; // image: {kind:'image',path,name,alt,caption,previewUrl}
                 // video: {kind:'youtube',videoId,url,title,alt,caption,previewUrl}
let inlineFiles = new Map(); // token -> {path,name}
let ytTitles = {}; // videoId -> title (chip + embed labels)
const ytFetching = new Set();
const ytThumbUrl = (id) => `https://i.ytimg.com/vi/${id}/hqdefault.jpg`;
const ytWatchUrl = (id) => `https://www.youtube.com/watch?v=${id}`;
const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
const YT_PLAY_SVG =
  '<svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true"><rect x="1.5" y="5" width="21" height="14" rx="4" fill="#f03"/><path d="M10 9.2v5.6L15 12z" fill="#fff"/></svg>';
async function fetchYtTitle(id) {
  if (id in ytTitles || ytFetching.has(id)) return ytTitles[id] || '';
  ytFetching.add(id);
  try {
    const r = await invoke('youtube_resolve', { url: ytWatchUrl(id) });
    ytTitles[id] = r.title || '';
  } catch {
    ytTitles[id] = '';
  } finally {
    ytFetching.delete(id);
  }
  return ytTitles[id] || '';
}
let editorTags = [];
let videoPollTimer = 0;
let uploadAfterRenderSlug = null;

function toast(msg, isError = false) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.toggle('is-error', isError);
  t.hidden = false;
  clearTimeout(t._timer);
  t._timer = setTimeout(() => (t.hidden = true), isError ? 9000 : 5500);
}

function showScreen(name) {
  $$('.screen').forEach((s) => s.classList.toggle('active', s.id === `screen-${name}`));
  $('#main').scrollTop = 0;
}

// ------------------------------------------------------------ weighted X count
function charWeight(ch) {
  const cp = ch.codePointAt(0);
  const wide =
    (cp >= 0x1100 && cp <= 0x11ff) || (cp >= 0x2e80 && cp <= 0x9fff) ||
    (cp >= 0xa000 && cp <= 0xaaff) || (cp >= 0xac00 && cp <= 0xd7af) ||
    (cp >= 0xf900 && cp <= 0xfaff) || (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0x1f300 && cp <= 0x1f9ff) || (cp >= 0x20000 && cp <= 0x2fffd);
  return wide ? 2 : 1;
}
const weighted = (s) => [...s].reduce((n, c) => n + charWeight(c), 0);
function xLength() {
  const desc = $('#f-description').value.trim();
  const tagsLine = editorTags.map((t) => `#${t}`).join(' ');
  const link = $('#f-link').value.trim();
  const dW = weighted(desc);
  const tW = weighted(tagsLine);
  const lW = link ? 23 : 0;
  const sep1 = dW && tW ? 1 : 0;
  const sep2 = (dW || tW) && lW ? 1 : 0;
  return { total: dW + sep1 + tW + sep2 + lW, dW, tW, lW };
}
function updateCounter() {
  const { total, dW, tW, lW } = xLength();
  const el = $('#desc-counter');
  el.textContent = `X post: ${total} / 280  (description ${dW} · hashtags ${tW}${lW ? ' · link 23' : ''})`;
  el.classList.toggle('is-over', total > 280);
  const warn = $('#desc-warning');
  warn.hidden = total <= 280;
  if (total > 280) warn.textContent = `Too long — ${total - 280} character(s) over the X limit. Shorten the description or drop a tag/link.`;
  $('#btn-publish').disabled = total > 280;
}

// ------------------------------------------------------------ files staging
async function fileToBase64(file) {
  const buf = new Uint8Array(await file.arrayBuffer());
  let bin = '';
  const chunk = 0x8000;
  for (let i = 0; i < buf.length; i += chunk) {
    bin += String.fromCharCode(...buf.subarray(i, i + chunk));
  }
  return btoa(bin);
}
async function stageFile(file) {
  const staging = editingSlug || `draft-${Date.now().toString(36)}`;
  return invoke('stage_file', {
    staging,
    filename: file.name,
    base64Data: await fileToBase64(file),
  });
}
async function addHeroFiles(fileList) {
  for (const file of [...fileList]) {
    if (!file.type.startsWith('image/')) continue;
    const path = await stageFile(file);
    heroes.push({
      kind: 'image',
      path,
      name: file.name,
      alt: file.name.replace(/\.[^.]+$/, '').replace(/[-_]+/g, ' '),
      caption: '',
      previewUrl: URL.createObjectURL(file),
    });
  }
  renderHeroes();
}
async function resolveHeroVideo(h, rawUrl) {
  const url = (rawUrl || '').trim();
  if (!url) return;
  try {
    const r = await invoke('youtube_resolve', { url });
    h.videoId = r.id;
    h.url = r.url;
    h.title = r.title || '';
    h.alt = r.title || '';
    h.previewUrl = ytThumbUrl(r.id);
    if (r.title) ytTitles[r.id] = r.title;
    renderHeroes();
  } catch (e) {
    toast(String(e), true);
  }
}
function addHeroVideo() {
  heroes.push({
    kind: 'youtube',
    videoId: '',
    url: '',
    title: '',
    alt: '',
    caption: '',
    previewUrl: '',
  });
  renderHeroes();
  const inputs = $$('#hero-list .hero-item__url');
  inputs[inputs.length - 1]?.focus();
}
function renderHeroes() {
  const wrap = $('#hero-list');
  wrap.innerHTML = '';
  const firstImageIdx = heroes.findIndex((h) => h.kind !== 'youtube');
  heroes.forEach((h, i) => {
    const isVideo = h.kind === 'youtube';
    const row = document.createElement('div');
    row.className = 'hero-item';
    const thumbWrap = document.createElement('div');
    thumbWrap.className = 'hero-item__thumb-wrap';
    const img = document.createElement('img');
    img.src = h.previewUrl || '';
    img.alt = '';
    thumbWrap.appendChild(img);
    if (isVideo) {
      const play = document.createElement('span');
      play.className = 'hero-item__thumb-play';
      play.innerHTML =
        '<svg width="13" height="13" viewBox="0 0 24 24" fill="#fff"><path d="M8 5v14l11-7z"/></svg>';
      thumbWrap.appendChild(play);
    }
    const fields = document.createElement('div');
    fields.className = 'hero-item__fields';
    const badge = document.createElement('span');
    badge.className = 'hero-item__badge' + (isVideo ? ' hero-item__badge--video' : '');
    badge.textContent = isVideo
      ? `▶ Video · Gallery ${i + 1}`
      : i === firstImageIdx
        ? 'Hero (cover) · Gallery 1'
        : `Gallery ${i + 1}`;
    fields.appendChild(badge);
    if (isVideo) {
      const urlInput = document.createElement('input');
      urlInput.className = 'hero-item__url';
      urlInput.placeholder = 'Paste a YouTube link, press Enter…';
      urlInput.value = h.url || '';
      urlInput.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          resolveHeroVideo(h, urlInput.value);
        }
      });
      urlInput.addEventListener('blur', () => {
        if (urlInput.value.trim() && urlInput.value.trim() !== h.url) {
          resolveHeroVideo(h, urlInput.value);
        }
      });
      const title = document.createElement('span');
      title.className = 'hero-item__title';
      title.textContent = h.title || (h.videoId ? 'YouTube video' : 'No video link yet');
      title.title = h.title || '';
      fields.append(urlInput, title);
    } else {
      const alt = document.createElement('input');
      alt.placeholder = 'Alt text';
      alt.value = h.alt || '';
      alt.addEventListener('input', () => (h.alt = alt.value));
      fields.appendChild(alt);
    }
    const cap = document.createElement('input');
    cap.placeholder = 'Caption (optional)';
    cap.value = h.caption || '';
    cap.addEventListener('input', () => (h.caption = cap.value));
    fields.appendChild(cap);
    const rm = document.createElement('button');
    rm.className = 'icon-btn icon-btn--danger';
    rm.textContent = '✕';
    rm.title = isVideo ? 'Remove video' : 'Remove image';
    rm.addEventListener('click', () => {
      heroes.splice(i, 1);
      renderHeroes();
    });
    row.append(thumbWrap, fields, rm);
    wrap.appendChild(row);
  });
}

// ------------------------------------------------------------ tags
function renderTags() {
  const wrap = $('#tags-chips');
  wrap.innerHTML = '';
  editorTags.forEach((tag, i) => {
    const chip = document.createElement('span');
    chip.className = 'chip';
    chip.textContent = `#${tag} `;
    const x = document.createElement('button');
    x.textContent = '×';
    x.title = `Remove #${tag}`;
    x.addEventListener('click', () => {
      editorTags.splice(i, 1);
      renderTags();
      updateCounter();
    });
    chip.appendChild(x);
    wrap.appendChild(chip);
  });
  const recent = $('#recent-tags');
  recent.innerHTML = '';
  (settings?.recent_tags || [])
    .filter((t) => !editorTags.some((e) => e.toLowerCase() === t.toLowerCase()))
    .forEach((t) => {
      const b = document.createElement('button');
      b.className = 'chip chip--recent';
      b.textContent = `#${t}`;
      b.addEventListener('click', () => addTag(t));
      recent.appendChild(b);
    });
}
function addTag(raw) {
  const t = raw.trim().replace(/^#+/, '').trim();
  if (!t || editorTags.some((e) => e.toLowerCase() === t.toLowerCase())) return;
  editorTags.push(t);
  renderTags();
  updateCounter();
}

// ------------------------------------------------------------ markdown helpers
function applyMd(kind) {
  const ta = $('#f-body');
  if (kind === 'image') {
    $('#inline-input').click();
    return;
  }
  if (kind === 'youtube') {
    // Inserts an editable tag on its own line; caret lands inside it
    // so the user can paste the link and press Enter to finalize.
    const s = ta.selectionStart ?? ta.value.length;
    const insert = '\n{{youtube:}}\n';
    ta.setRangeText(insert, s, ta.selectionEnd ?? s, 'end');
    ta.focus();
    const caret = s + insert.indexOf('}}');
    ta.selectionStart = ta.selectionEnd = caret;
    syncHighlight();
    return;
  }
  const s = ta.selectionStart ?? ta.value.length;
  const e = ta.selectionEnd ?? ta.value.length;
  const sel = ta.value.slice(s, e);
  let rep = sel;
  let cursorOffset = 0;
  const lineStart = ta.value.lastIndexOf('\n', Math.max(0, s - 1)) + 1;
  const lineEndIdx = ta.value.indexOf('\n', s);
  const lineEnd = lineEndIdx === -1 ? ta.value.length : lineEndIdx;
  const line = ta.value.slice(lineStart, lineEnd);
  switch (kind) {
    case 'bold': rep = `**${sel || 'bold text'}**`; break;
    case 'italic': rep = `*${sel || 'italic text'}*`; break;
    case 'inlinecode': rep = `\`${sel || 'code'}\``; break;
    case 'link': {
      const url = prompt('Link URL:', 'https://') || 'https://';
      rep = `[${sel || 'link text'}](${url})`;
      break;
    }
    case 'h2':
      rep = line.replace(/^#{1,6}\s+/, '');
      ta.setRangeText('', lineStart, lineEnd, 'start');
      rep = `## ${rep}`;
      cursorOffset = 0;
      break;
    case 'ul':
    case 'ol':
    case 'quote': {
      const prefix = kind === 'quote' ? '> ' : kind === 'ul' ? '- ' : '1. ';
      rep = sel.split('\n').map((l, i) => prefix + (kind === 'ol' ? l.replace(/^\d+\.\s+/, '') : l)).join('\n');
      break;
    }
    case 'code': rep = `\n\`\`\`\n${sel || 'code'}\n\`\`\`\n`; break;
    case 'hr': rep = '\n\n---\n\n'; break;
  }
  const from = kind === 'h2' ? lineStart : s;
  const to = kind === 'h2' ? lineStart : e;
  ta.setRangeText(rep, from, to, 'end');
  ta.focus();
  if (cursorOffset) ta.selectionStart = ta.selectionEnd += cursorOffset;
  hideFloatToolbar();
  syncHighlight();
}

async function insertInlineImage(file) {
  if (!file.type.startsWith('image/')) return;
  const path = await stageFile(file);
  const token = `i${Date.now().toString(36)}${Math.floor(Math.random() * 1e4)}`;
  inlineFiles.set(token, { path, name: file.name });
  const ta = $('#f-body');
  const alt = file.name.replace(/\.[^.]+$/, '').replace(/[-_]+/g, ' ');
  const md = `\n![${alt}](blogster-inline://${token})\n`;
  ta.setRangeText(md, ta.selectionStart ?? ta.value.length, ta.selectionEnd ?? ta.value.length, 'end');
  ta.focus();
  syncHighlight();
}

// caret pixel position via a mirror div (for the floating toolbar)
function caretCoords(ta, pos) {
  const mirror = document.createElement('div');
  const cs = getComputedStyle(ta);
  for (const p of ['fontFamily', 'fontSize', 'fontWeight', 'lineHeight', 'paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft', 'borderTopWidth', 'borderLeftWidth', 'width']) {
    mirror.style[p] = cs[p];
  }
  mirror.style.position = 'absolute';
  mirror.style.visibility = 'hidden';
  mirror.style.whiteSpace = 'pre-wrap';
  mirror.style.wordWrap = 'break-word';
  mirror.style.overflow = 'hidden';
  mirror.textContent = ta.value.slice(0, pos);
  const span = document.createElement('span');
  span.textContent = ta.value.slice(pos) || '.';
  mirror.appendChild(span);
  document.body.appendChild(mirror);
  const x = span.offsetLeft - ta.scrollLeft;
  const y = span.offsetTop - ta.scrollTop;
  mirror.remove();
  return { x, y };
}
function maybeShowFloatToolbar() {
  const ta = $('#f-body');
  const bar = $('#float-toolbar');
  if (document.activeElement !== ta || ta.selectionStart === ta.selectionEnd) {
    bar.hidden = true;
    return;
  }
  const pos = caretCoords(ta, ta.selectionStart);
  const wrap = ta.parentElement.getBoundingClientRect();
  const taRect = ta.getBoundingClientRect();
  let left = taRect.left - wrap.left + pos.x;
  let top = taRect.top - wrap.top + pos.y + 30;
  left = Math.max(4, Math.min(left, wrap.width - 170));
  bar.style.left = `${left}px`;
  bar.style.top = `${top}px`;
  bar.hidden = false;
}
function hideFloatToolbar() {
  $('#float-toolbar').hidden = true;
}

// ------------------------------------------------------------ youtube tags (editor chips)
// The body is a textarea; a highlight <pre> sits behind it mirroring
// the text. {{youtube:ID}} tokens render as chips exactly 23ch wide
// (the token's own length) so surrounding text never shifts.
function findYtToken(text, pos) {
  const re = /\{\{youtube:([^\n}]*)\}\}/g;
  let m;
  while ((m = re.exec(text))) {
    if (pos >= m.index && pos <= m.index + m[0].length) {
      return { start: m.index, end: m.index + m[0].length, inner: m[1] };
    }
  }
  return null;
}
function syncHighlight() {
  const ta = $('#f-body');
  const hl = $('#body-highlight');
  if (!ta || !hl) return;
  const text = ta.value;
  let html = '';
  let last = 0;
  const re = /\{\{youtube:([^\n}]*)\}\}/g;
  let m;
  let needsFetch = null;
  while ((m = re.exec(text))) {
    html += escapeHtml(text.slice(last, m.index));
    const inner = m[1].trim();
    if (YT_ID_RE.test(inner)) {
      const title = ytTitles[inner] || 'YouTube video';
      html +=
        `<span class="yt-chip" title="${escapeHtml(title)}">${YT_PLAY_SVG}` +
        `<span class="yt-chip__title">${escapeHtml(title)}</span></span>`;
      if (!(inner in ytTitles)) needsFetch = inner;
    } else {
      html += `<span class="yt-chip yt-chip--editing">${inner ? escapeHtml(inner) : '▶ paste link + Enter'}</span>`;
    }
    last = m.index + m[0].length;
  }
  html += escapeHtml(text.slice(last));
  hl.innerHTML = html + '\n';
  hl.scrollTop = ta.scrollTop;
  hl.scrollLeft = ta.scrollLeft;
  if (needsFetch) {
    fetchYtTitle(needsFetch).then(() => syncHighlight());
  }
}
async function finalizeYtTokenAtCaret() {
  const ta = $('#f-body');
  const tok = findYtToken(ta.value, ta.selectionStart ?? 0);
  if (!tok) return false;
  const raw = tok.inner.trim();
  if (!raw) {
    toast('Paste a YouTube link into the tag first, then press Enter.');
    return true;
  }
  try {
    const r = await invoke('youtube_resolve', { url: raw });
    ytTitles[r.id] = r.title || '';
    ta.setRangeText(`{{youtube:${r.id}}}`, tok.start, tok.end, 'end');
    ta.focus();
    syncHighlight();
  } catch (e) {
    toast(String(e), true);
  }
  return true;
}
function ytFacadeHtml(id, title) {
  const t = escapeHtml(title || 'YouTube video');
  return (
    `<div class="yt-embed" data-video-id="${id}">` +
    `<button type="button" class="yt-embed__facade" data-yt-play data-video-id="${id}" data-video-title="${t}" aria-label="Play video: ${t}">` +
    `<img src="${ytThumbUrl(id)}" alt="" loading="lazy" />` +
    `<span class="yt-embed__play" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 24 24" fill="#fff"><path d="M8 5v14l11-7z"/></svg></span>` +
    `<span class="yt-embed__title">${t}</span></button></div>`
  );
}
function loadYtFacade(btn) {
  const box = btn.closest?.('.yt-embed');
  const id = btn.dataset.videoId || '';
  if (!box || !YT_ID_RE.test(id)) return;
  const title = escapeHtml(btn.dataset.videoTitle || 'YouTube video');
  box.innerHTML =
    `<iframe src="https://www.youtube-nocookie.com/embed/${id}?autoplay=1&mute=1&playsinline=1&controls=1&rel=0" title="${title}" loading="lazy" allowfullscreen allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"></iframe>`;
}

// ------------------------------------------------------------ markdown rendering (preview)
const escapeHtml = (s) =>
  s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
function renderInline(text) {
  let t = escapeHtml(text);
  t = t.replace(/`([^`]+)`/g, '<code>$1</code>');
  t = t.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  t = t.replace(/(^|[^*])\*([^*\n]+)\*/g, '$1<em>$2</em>');
  t = t.replace(/\[([^\]]+)\]\((https?:[^)\s]+|mailto:[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noopener">$1</a>');
  return t;
}
function renderMarkdown(src, imgResolver) {
  const lines = src.split('\n');
  let html = '';
  let i = 0;
  let para = [];
  const flushPara = () => {
    if (para.length) {
      html += `<p>${renderInline(para.join(' '))}</p>`;
      para = [];
    }
  };
  while (i < lines.length) {
    const line = lines[i];
    if (/^```/.test(line)) {
      flushPara();
      const buf = [];
      i++;
      while (i < lines.length && !/^```/.test(lines[i])) buf.push(lines[i++]);
      i++;
      html += `<pre><code>${escapeHtml(buf.join('\n'))}</code></pre>`;
      continue;
    }
    const yt = line.match(/^\{\{youtube:([A-Za-z0-9_-]{11})\}\}$/);
    if (yt) {
      flushPara();
      html += ytFacadeHtml(yt[1], ytTitles[yt[1]] || '');
      i++;
      continue;
    }
    if (line.includes('{{youtube:')) {
      flushPara();
      html += `<p>▶ YouTube tag not finished — paste the link in the editor and press Enter.</p>`;
      i++;
      continue;
    }
    const img = line.match(/!\[([^\]]*)\]\(([^)]+)\)/);
    if (img) {
      flushPara();
      const srcUrl = imgResolver(img[2]) || img[2];
      html += `<p><img alt="${escapeHtml(img[1])}" src="${escapeHtml(srcUrl)}" /></p>`;
      i++;
      continue;
    }
    const h = line.match(/^(#{1,6})\s+(.*)$/);
    if (h) {
      flushPara();
      const lvl = Math.min(6, h[1].length + 1);
      html += `<h${lvl}>${renderInline(h[2])}</h${lvl}>`;
      i++;
      continue;
    }
    if (/^\s*(---|\*\*\*|___)\s*$/.test(line)) {
      flushPara();
      html += '<hr />';
      i++;
      continue;
    }
    if (/^\s*>\s?/.test(line)) {
      flushPara();
      const buf = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) buf.push(lines[i++].replace(/^\s*>\s?/, ''));
      html += `<blockquote>${renderInline(buf.join('<br />'))}</blockquote>`;
      continue;
    }
    if (/^\s*[-*]\s+/.test(line)) {
      flushPara();
      const items = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        items.push(`<li>${renderInline(lines[i++].replace(/^\s*[-*]\s+/, ''))}</li>`);
      }
      html += `<ul>${items.join('')}</ul>`;
      continue;
    }
    if (/^\s*\d+\.\s+/.test(line)) {
      flushPara();
      const items = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(`<li>${renderInline(lines[i++].replace(/^\s*\d+\.\s+/, ''))}</li>`);
      }
      html += `<ol>${items.join('')}</ol>`;
      continue;
    }
    if (line.trim() === '') {
      flushPara();
      i++;
      continue;
    }
    para.push(line.trim());
    i++;
  }
  flushPara();
  return html;
}

// ------------------------------------------------------------ clock
function buildClock() {
  const svg = $('#clock');
  const NS = 'http://www.w3.org/2000/svg';
  const mk = (tag, attrs) => {
    const el = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    return el;
  };
  svg.appendChild(mk('circle', { cx: 100, cy: 100, r: 96, class: 'clock__face' }));
  const roman = ['XII', 'I', 'II', 'III', 'IIII', 'V', 'VI', 'VII', 'VIII', 'IX', 'X', 'XI'];
  roman.forEach((r, idx) => {
    const a = (idx * 30 * Math.PI) / 180;
    const x = 100 + 74 * Math.sin(a);
    const y = 100 - 74 * Math.cos(a);
    const t = mk('text', { x, y, class: 'clock__numeral' });
    t.textContent = r;
    svg.appendChild(t);
  });
  for (let i = 0; i < 60; i++) {
    const a = (i * 6 * Math.PI) / 180;
    const big = i % 5 === 0;
    const r1 = big ? 84 : 89;
    svg.appendChild(mk('line', {
      x1: 100 + r1 * Math.sin(a), y1: 100 - r1 * Math.cos(a),
      x2: 100 + 92 * Math.sin(a), y2: 100 - 92 * Math.cos(a),
      stroke: 'var(--faint)', 'stroke-width': big ? 2 : 1,
    }));
  }
  const hour = mk('line', { x1: 100, y1: 100, x2: 100, y2: 58, class: 'clock__hand-hour', id: 'hand-hour' });
  const minute = mk('line', { x1: 100, y1: 100, x2: 100, y2: 38, class: 'clock__hand-minute', id: 'hand-minute' });
  const second = mk('line', { x1: 100, y1: 112, x2: 100, y2: 34, class: 'clock__hand-second', id: 'hand-second' });
  svg.append(hour, minute, second, mk('circle', { cx: 100, cy: 100, r: 4.5, class: 'clock__pin' }));
}
function tickClock() {
  const now = new Date();
  const pad = (n) => String(n).padStart(2, '0');
  $('#greeting').textContent = `Hello, Ivan,\nit's ${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
  const s = now.getSeconds() + now.getMilliseconds() / 1000;
  const m = now.getMinutes() + s / 60;
  const h = (now.getHours() % 12) + m / 60;
  const set = (id, deg) => document.getElementById(id)?.setAttribute('transform', `rotate(${deg} 100 100)`);
  set('hand-second', s * 6);
  set('hand-minute', m * 6);
  set('hand-hour', h * 30);
}

// ------------------------------------------------------------ settings
function applySettings() {
  if (!settings) return;
  const scheme = settings.theme === 'system'
    ? matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
    : settings.theme;
  document.documentElement.dataset.theme = scheme;
  document.documentElement.style.setProperty('--accent', settings.accent);
  document.documentElement.style.setProperty('--accent-ink', settings.accent);
  const stack = FONTS[settings.font] || FONTS.Poppins;
  document.documentElement.style.setProperty('--font-ui', stack);
  document.documentElement.style.setProperty('--font-display', stack);
}
function fillSettingsForm() {
  $('#set-theme').value = settings.theme;
  $('#set-accent-custom').value = settings.accent;
  $('#set-font').value = settings.font;
  $('#set-mascot').checked = !!settings.mascot_enabled;
  $('#set-site-repo').value = settings.site_repo_dir || '';
  $('#set-tts-provider').value = settings.tts_provider || 'auto';
  $('#set-tts-voice').value = settings.tts_voice || '';
  $('#set-edge-voice').value = settings.edge_voice || '';
  $('#set-python').value = settings.python_path || 'python';
  $('#set-yt-client-id').value = settings.youtube_client_id || '';
  $('#set-yt-client-secret').value = settings.youtube_client_secret || '';
  $('#yt-status').textContent = settings.youtube_refresh_token
    ? 'Connected — uploads enabled.'
    : 'Not connected.';
  $$('.accent-swatch').forEach((b) => b.classList.toggle('is-active', b.dataset.color === settings.accent));
}

// ------------------------------------------------------------ sidebar list
function filteredPosts() {
  const q = $('#sidebar-search').value.trim().toLowerCase();
  const tag = $('#tag-select').value;
  const sort = $('#sort-select').value;
  let list = [...posts];
  if (tag) list = list.filter((p) => p.tags.some((t) => t.toLowerCase() === tag.toLowerCase()));
  if (q) {
    list = list.filter((p) =>
      [p.title, p.description, p.tags.join(' '), bodyCache[p.slug] || '']
        .join(' ')
        .toLowerCase()
        .includes(q)
    );
  }
  list.sort((a, b) =>
    sort === 'old' ? a.pub_date.localeCompare(b.pub_date) : b.pub_date.localeCompare(a.pub_date)
  );
  return list;
}
function renderPostList() {
  const wrap = $('#post-list');
  wrap.innerHTML = '';
  const list = filteredPosts();
  if (!list.length) {
    const empty = document.createElement('p');
    empty.className = 'post-list__empty';
    empty.textContent = posts.length
      ? 'No posts match the current search/filter.'
      : 'No posts yet. Your published posts will live here — press “Post blog” to write the first one.';
    wrap.appendChild(empty);
    return;
  }
  list.forEach((p) => {
    const btn = document.createElement('button');
    btn.className = 'post-item' + (p.slug === currentSlug ? ' is-active' : '');
    const title = document.createElement('span');
    title.className = 'post-item__title';
    title.textContent = p.title;
    const meta = document.createElement('span');
    meta.className = 'post-item__meta';
    let badge = '';
    if (p.video_status === 'pending') badge = ' · 🎬 rendering…';
    else if (p.video_status === 'done') badge = ' · 🎬 ready';
    else if (p.video_status === 'failed') badge = ' · 🎬 failed';
    meta.textContent = `${p.pub_date}${p.tags.length ? ' · ' + p.tags.join(' · ') : ''}${badge}`;
    const badgeSpan = document.createElement('span');
    btn.append(title, meta);
    btn.addEventListener('click', () => openPreview(p.slug));
    wrap.appendChild(btn);
  });
}
function fillTagFilter() {
  const sel = $('#tag-select');
  const current = sel.value;
  const tags = [...new Set(posts.flatMap((p) => p.tags))].sort((a, b) => a.localeCompare(b));
  sel.innerHTML = '<option value="">All tags</option>' +
    tags.map((t) => `<option value="${t.replace(/"/g, '&quot;')}">#${t}</option>`).join('');
  sel.value = [...sel.options].some((o) => o.value === current) ? current : '';
}

// ------------------------------------------------------------ preview
async function dataUrlForSitePath(sitePath) {
  const abs = siteRepo.replace(/[\\/]+$/, '') + sitePath;
  return invoke('read_image_data_url', { path: abs });
}
async function openPreview(slug) {
  currentSlug = slug;
  showScreen('preview');
  renderPostList();
  let loaded;
  try {
    loaded = await invoke('load_post_cmd', { slug });
  } catch (e) {
    toast(String(e), true);
    return;
  }
  const { meta, body } = loaded;
  $('#preview-title').textContent = meta.title;
  $('#preview-meta').textContent =
    `${meta.pub_date}${meta.tags.length ? ' · ' + meta.tags.map((t) => '#' + t).join(' ') : ''}`;
  // gallery (images + YouTube videos, in publish order)
  const items = [];
  if (meta.hero_image) items.push({ kind: 'image', src: meta.hero_image });
  (meta.gallery || []).forEach((g) => {
    if (g.youtube_id) items.push({ kind: 'youtube', id: g.youtube_id, title: g.title || '' });
    else if (g.src) items.push({ kind: 'image', src: g.src });
  });
  for (const it of items) {
    if (it.kind === 'youtube' && !it.title) it.title = await fetchYtTitle(it.id);
  }
  const gwrap = $('#preview-gallery');
  gwrap.innerHTML = '';
  if (items.length) {
    const urls = [];
    for (const it of items) {
      if (it.kind !== 'image') { urls.push(ytThumbUrl(it.id)); continue; }
      try { urls.push(await dataUrlForSitePath(it.src)); } catch { urls.push(it.src); }
    }
    const main = document.createElement('div');
    main.className = 'preview-gallery__main';
    const showItem = (idx) => {
      const it = items[idx];
      main.innerHTML = '';
      if (it.kind === 'youtube') {
        main.innerHTML = ytFacadeHtml(it.id, it.title);
      } else {
        const img = document.createElement('img');
        img.src = urls[idx];
        img.alt = meta.title;
        main.appendChild(img);
      }
    };
    showItem(0);
    gwrap.appendChild(main);
    if (items.length > 1) {
      const thumbs = document.createElement('div');
      thumbs.className = 'preview-gallery__thumbs';
      items.forEach((it, idx) => {
        const wrapTh = document.createElement('span');
        wrapTh.className = 'preview-gallery__thumb-wrap';
        const th = document.createElement('img');
        th.src = urls[idx];
        th.alt = '';
        th.title = it.kind === 'youtube' ? `▶ ${it.title || 'YouTube video'}` : '';
        if (idx === 0) th.classList.add('is-active');
        wrapTh.appendChild(th);
        if (it.kind === 'youtube') {
          const play = document.createElement('span');
          play.className = 'preview-gallery__thumb-play';
          play.innerHTML =
            '<svg width="12" height="12" viewBox="0 0 24 24" fill="#fff"><path d="M8 5v14l11-7z"/></svg>';
          wrapTh.appendChild(play);
        }
        th.addEventListener('click', () => {
          showItem(idx);
          thumbs.querySelectorAll('img').forEach((x, xi) => x.classList.toggle('is-active', xi === idx));
        });
        thumbs.appendChild(wrapTh);
      });
      gwrap.appendChild(thumbs);
    }
  }
  // inline images -> data urls
  const resolverMap = {};
  const inlineSrcs = [...body.matchAll(/!\[[^\]]*\]\(([^)]+)\)/g)].map((m) => m[1]);
  for (const src of new Set(inlineSrcs)) {
    if (src.startsWith('/')) {
      try { resolverMap[src] = await dataUrlForSitePath(src); } catch { resolverMap[src] = src; }
    }
  }
  for (const m of body.matchAll(/\{\{youtube:([A-Za-z0-9_-]{11})\}\}/g)) {
    if (!(m[1] in ytTitles)) await fetchYtTitle(m[1]);
  }
  $('#preview-body').innerHTML = renderMarkdown(body, (s) => resolverMap[s] || s);
  const vs = $('#preview-video');
  const upBtn = $('#btn-upload-yt');
  upBtn.hidden = true;
  upBtn.onclick = null;
  if (meta.video_status === 'pending') {
    vs.textContent = '🎬 Short is rendering in the background (temp/' + slug + '/short.mp4)…';
  } else if (meta.video_status === 'uploading') {
    vs.textContent = `🎬 Uploading to YouTube… ${meta.video_progress ?? 0}%`;
  } else if (meta.video_status === 'uploaded') {
    vs.textContent = `🎬 Uploaded: https://youtu.be/${meta.youtube_video_id || ''}`;
  } else if (meta.video_status === 'done' || (meta.video_status === 'failed' && meta.video_path)) {
    vs.textContent =
      meta.video_status === 'done'
        ? `🎬 Short ready: ${meta.video_path || ''}`
        : `🎬 Last attempt failed: ${meta.video_error || 'unknown error'}`;
    upBtn.hidden = false;
    upBtn.textContent = meta.video_status === 'done' ? 'Upload to YouTube' : 'Retry upload';
    upBtn.onclick = async () => {
      upBtn.disabled = true;
      try {
        await invoke('youtube_upload_start', { slug });
        toast('🎬 Upload started — progress shows here and in the sidebar.');
        startVideoPoll(slug);
      } catch (e) {
        toast(String(e), true);
        upBtn.disabled = false;
      }
    };
  } else if (meta.video_status === 'failed') {
    vs.textContent = `🎬 Video failed: ${meta.video_error || 'unknown error'}`;
  } else {
    vs.textContent = '';
  }
  $('#btn-delete').onclick = () => {
    $('#confirm-text').textContent = `“${meta.title}” will be removed from the website repo and from local data/. Nothing is deleted on X or YouTube.`;
    $('#confirm-modal').hidden = false;
  };
  $('#btn-edit-post').onclick = () => loadIntoEditor(meta, body);
}

// ------------------------------------------------------------ editor
function resetEditor() {
  editingSlug = null;
  heroes = [];
  inlineFiles.clear();
  editorTags = [];
  $('#f-title').value = '';
  $('#f-description').value = '';
  $('#f-link').value = '';
  $('#f-body').value = '';
  $('#editor-heading').textContent = 'New post';
  $('#btn-publish').textContent = 'Post Blog';
  renderHeroes();
  renderTags();
  updateCounter();
  syncHighlight();
}
async function loadIntoEditor(meta, body) {
  editingSlug = meta.slug;
  currentSlug = meta.slug;
  $('#f-title').value = meta.title;
  $('#f-description').value = meta.description;
  $('#f-link').value = meta.link || '';
  $('#f-body').value = body;
  editorTags = [...meta.tags];
  $('#editor-heading').textContent = 'Edit post';
  $('#btn-publish').textContent = 'Update Post';
  heroes = [];
  const pushImage = async (gp, alt, caption) => {
    let previewUrl = gp;
    let absPath = gp;
    try {
      absPath = siteRepo.replace(/[\\/]+$/, '') + gp;
      previewUrl = await invoke('read_image_data_url', { path: absPath });
    } catch {}
    heroes.push({
      kind: 'image',
      path: absPath,
      name: gp.split('/').pop() || gp,
      alt: alt || '',
      caption: caption || '',
      previewUrl,
    });
  };
  if (meta.hero_image) await pushImage(meta.hero_image, meta.hero_alt || '', '');
  for (const g of meta.gallery || []) {
    if (g.youtube_id) {
      if (g.title) ytTitles[g.youtube_id] = g.title;
      heroes.push({
        kind: 'youtube',
        videoId: g.youtube_id,
        url: ytWatchUrl(g.youtube_id),
        title: g.title || '',
        alt: g.title || '',
        caption: g.caption || '',
        previewUrl: ytThumbUrl(g.youtube_id),
      });
    } else if (g.src) {
      await pushImage(g.src, g.alt || '', g.caption || '');
    }
  }
  inlineFiles.clear();
  renderHeroes();
  renderTags();
  updateCounter();
  syncHighlight();
  showScreen('editor');
}

let publishing = false;
async function doPublish(opts = {}) {
  const { x: doX = true, video: doVideo = true, upload: doUpload = false } = opts;
  if (publishing) return;
  const payload = {
    mode: editingSlug ? 'update' : 'create',
    currentSlug: editingSlug,
    title: $('#f-title').value,
    description: $('#f-description').value,
    tags: editorTags,
    link: $('#f-link').value,
    body: $('#f-body').value,
    heroMedia: heroes.map((h) =>
      h.kind === 'youtube'
        ? {
            kind: 'youtube',
            videoId: h.videoId || null,
            url: h.url || null,
            title: h.title || null,
            alt: h.alt || null,
            caption: h.caption || null,
          }
        : {
            kind: 'image',
            path: h.path,
            name: h.name,
            alt: h.alt || null,
            caption: h.caption || null,
          }
    ),
    youtubeTitles: { ...ytTitles },
    inlineFiles: [...inlineFiles.entries()].map(([token, v]) => ({ token, path: v.path, name: v.name })),
  };
  const btn = $('#btn-publish');
  const status = $('#publish-status');
  publishing = true;
  btn.disabled = true;
  status.textContent = 'Publishing… converting images, writing post, pushing to GitHub…';
  try {
    const res = await invoke('publish_post', { payload });
    const slug = res.slug;
    let msg = `Published “${res.meta.title}”.`;
    if (res.warnings && res.warnings.length) msg += `\n${res.warnings.join('\n')}`;
    toast(msg, res.warnings && res.warnings.length > 0);
    await refreshPosts();
    if (payload.mode === 'create') {
      if (doX) {
        try {
          await invoke('prepare_x_handoff', { slug });
          toast('X compose is open with your text copied — the hero folder just opened too: Ctrl+A there, drag the images onto the X post, paste the text (Ctrl+V) and hit Post.', false);
        } catch (e) {
          toast(`Published, but the X handoff failed: ${e}`, true);
        }
      }
      if (doVideo) {
        try {
          await invoke('generate_video_start', { slug });
          uploadAfterRenderSlug = doUpload ? slug : null;
          toast(
            doUpload
              ? '🎬 Short is generating — it will upload to YouTube automatically when ready.'
              : '🎬 Short is generating in the background — watch the sidebar badge.',
            false
          );
          startVideoPoll(slug);
        } catch (e) {
          toast(`Video generation could not start: ${e}`, true);
        }
      } else if (doUpload) {
        toast('Video generation was skipped, so the YouTube upload was skipped too.');
      }
    }
    editingSlug = null;
    currentSlug = slug;
    showScreen('home');
    renderPostList();
  } catch (e) {
    toast(String(e), true);
    status.textContent = '';
  } finally {
    publishing = false;
    btn.disabled = xLength().total > 280;
  }
}

function startVideoPoll(slug) {
  clearInterval(videoPollTimer);
  videoPollTimer = setInterval(async () => {
    try {
      const fresh = await invoke('list_posts_cmd');
      posts = fresh;
      fillTagFilter();
      renderPostList();
      const me = fresh.find((p) => p.slug === slug);
      if (me && currentSlug === slug && $('#screen-preview').classList.contains('active')) {
        openPreview(slug);
      }
      if (me && me.video_status === 'done' && uploadAfterRenderSlug === slug) {
        // Render finished and the user asked for auto-upload: kick it off
        // and keep polling for the upload to finish.
        uploadAfterRenderSlug = null;
        try {
          await invoke('youtube_upload_start', { slug });
          toast('🎬 Short rendered — uploading to YouTube…');
        } catch (e) {
          clearInterval(videoPollTimer);
          toast(`🎬 Upload could not start: ${e}`, true);
        }
        return;
      }
      if (!me || me.video_status === 'done' || me.video_status === 'uploaded') {
        clearInterval(videoPollTimer);
        if (me && me.video_status === 'uploaded') {
          toast(`🎬 Uploaded! https://youtu.be/${me.youtube_video_id || ''}`);
        } else if (me) {
          toast(`🎬 Short ready for “${me.title}” — file is in temp/${slug}/short.mp4 (description was saved with the post).`);
        }
      } else if (me.video_status === 'failed') {
        clearInterval(videoPollTimer);
        toast(`🎬 Video failed for “${me.title}”:\n${me.video_error || 'unknown error'}`, true);
      }
    } catch {}
  }, 4000);
}

async function refreshPosts() {
  posts = await invoke('list_posts_cmd');
  fillTagFilter();
  renderPostList();
}

// ------------------------------------------------------------ init & wiring
async function init() {
  buildClock();
  tickClock();
  setInterval(tickClock, 1000);
  matchMedia('(prefers-color-scheme: dark)').addEventListener?.('change', () => {
    if (settings?.theme === 'system') applySettings();
  });

  // font select
  const fontSel = $('#set-font');
  Object.keys(FONTS).forEach((name) => {
    const o = document.createElement('option');
    o.value = name;
    o.textContent = name;
    o.style.fontFamily = FONTS[name];
    fontSel.appendChild(o);
  });
  // accent presets
  const accents = $('#accent-presets');
  ACCENTS.forEach((c) => {
    const b = document.createElement('button');
    b.className = 'accent-swatch';
    b.dataset.color = c;
    b.style.background = c;
    b.title = c;
    b.addEventListener('click', () => {
      $('#set-accent-custom').value = c;
      $$('.accent-swatch').forEach((x) => x.classList.toggle('is-active', x === b));
    });
    accents.appendChild(b);
  });

  let boot;
  try {
    boot = await invoke('bootstrap');
  } catch (e) {
    toast(`Blogster backend unavailable: ${e}`, true);
    return;
  }
  settings = boot.settings;
  siteRepo = boot.siteRepo || '';
  posts = boot.posts || [];
  applySettings();
  fillSettingsForm();
  fillTagFilter();
  renderPostList();

  if (boot.gh && !boot.gh.authed) {
    $('#gh-banner').hidden = false;
  }

  // wiring
  $('#btn-collapse').addEventListener('click', () => {
    document.body.classList.add('sidebar-collapsed');
    $('#btn-expand').hidden = false;
  });
  $('#btn-expand').addEventListener('click', () => {
    document.body.classList.remove('sidebar-collapsed');
    $('#btn-expand').hidden = true;
  });
  $('#btn-to-editor').addEventListener('click', () => {
    resetEditor();
    showScreen('editor');
    $('#f-title').focus();
  });
  $$('.back-btn').forEach((b) => b.addEventListener('click', () => showScreen('home')));
  $('#sidebar-search').addEventListener('input', async () => {
    renderPostList();
  });
  $('#sidebar-search').addEventListener('focus', async () => {
    // lazily cache bodies for content search
    const missing = posts.filter((p) => !(p.slug in bodyCache));
    for (const p of missing) {
      try {
        const loaded = await invoke('load_post_cmd', { slug: p.slug });
        bodyCache[p.slug] = loaded.body || '';
      } catch {}
    }
    renderPostList();
  });
  $('#sort-select').addEventListener('change', renderPostList);
  $('#tag-select').addEventListener('change', renderPostList);

  // Post Blog: updates publish directly; new posts first ask which
  // extras (X handoff / Short generation / YouTube upload) to run.
  $('#btn-publish').addEventListener('click', () => {
    if (publishing) return;
    if (editingSlug) {
      doPublish({ x: false, video: false, upload: false });
    } else {
      $('#publish-modal').hidden = false;
    }
  });
  $('#opt-video').addEventListener('change', (e) => {
    const up = $('#opt-upload');
    up.disabled = !e.target.checked;
    if (!e.target.checked) up.checked = false;
  });
  $('#btn-publish-cancel').addEventListener('click', () => {
    $('#publish-modal').hidden = true;
  });
  $('#btn-confirm-publish').addEventListener('click', () => {
    $('#publish-modal').hidden = true;
    doPublish({
      x: $('#opt-x').checked,
      video: $('#opt-video').checked,
      upload: $('#opt-upload').checked && $('#opt-video').checked,
    });
  });
  $('#f-description').addEventListener('input', updateCounter);
  $('#f-link').addEventListener('input', updateCounter);
  $('#f-tags-input').addEventListener('keydown', (ev) => {
    if (ev.key === 'Enter' || ev.key === ',') {
      ev.preventDefault();
      addTag(ev.target.value);
      ev.target.value = '';
    }
  });
  $('#f-tags-input').addEventListener('blur', (ev) => {
    if (ev.target.value.trim()) { addTag(ev.target.value); ev.target.value = ''; }
  });

  $('#btn-pick-hero').addEventListener('click', () => $('#hero-input').click());
  $('#hero-dropzone').addEventListener('click', (e) => {
    if (e.target.id !== 'hero-input') $('#hero-input').click();
  });
  $('#hero-input').addEventListener('change', (e) => addHeroFiles(e.target.files));
  const dz = $('#hero-dropzone');
  dz.addEventListener('dragover', (e) => { e.preventDefault(); dz.classList.add('is-dragging'); });
  dz.addEventListener('dragleave', () => dz.classList.remove('is-dragging'));
  dz.addEventListener('drop', (e) => {
    e.preventDefault();
    dz.classList.remove('is-dragging');
    addHeroFiles(e.dataTransfer.files);
  });

  $$('#md-toolbar button, #float-toolbar button').forEach((b) => {
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => applyMd(b.dataset.md));
  });
  const body = $('#f-body');
  body.addEventListener('mouseup', maybeShowFloatToolbar);
  body.addEventListener('keyup', maybeShowFloatToolbar);
  body.addEventListener('blur', () => setTimeout(hideFloatToolbar, 150));
  body.addEventListener('paste', async (e) => {
    const item = [...(e.clipboardData?.items || [])].find((i) => i.type.startsWith('image/'));
    if (item) {
      e.preventDefault();
      const file = item.getAsFile();
      if (file) {
        try { await insertInlineImage(file); } catch (err) { toast(String(err), true); }
      }
    }
  });
  $('#btn-add-video').addEventListener('click', (e) => {
    e.stopPropagation(); // don't let the dropzone open the file picker
    addHeroVideo();
  });
  body.addEventListener('input', syncHighlight);
  body.addEventListener('scroll', () => {
    const hl = $('#body-highlight');
    if (hl) {
      hl.scrollTop = body.scrollTop;
      hl.scrollLeft = body.scrollLeft;
    }
  });
  body.addEventListener('keydown', async (e) => {
    if (e.key !== 'Enter' || e.shiftKey || e.ctrlKey || e.metaKey) return;
    if (findYtToken(body.value, body.selectionStart ?? 0)) {
      e.preventDefault();
      await finalizeYtTokenAtCaret();
    }
  });
  // Preview: click-to-play YouTube facades (gallery + body embeds)
  $('#screen-preview').addEventListener('click', (e) => {
    const btn = e.target.closest?.('[data-yt-play]');
    if (btn) loadYtFacade(btn);
  });
  $('#inline-input').addEventListener('change', async (e) => {
    const f = e.target.files[0];
    if (f) {
      try { await insertInlineImage(f); } catch (err) { toast(String(err), true); }
    }
    e.target.value = '';
  });

  // settings panel
  const panel = $('#settings-panel');
  $('#btn-settings').addEventListener('click', () => { fillSettingsForm(); panel.hidden = false; });
  $('#btn-close-settings').addEventListener('click', () => (panel.hidden = true));
  $('#set-accent-custom').addEventListener('input', (e) => {
    $$('.accent-swatch').forEach((x) => x.classList.toggle('is-active', x.dataset.color === e.target.value));
  });
  $('#btn-save-settings').addEventListener('click', async () => {
    settings.theme = $('#set-theme').value;
    settings.accent = $('#set-accent-custom').value;
    settings.font = $('#set-font').value;
    settings.mascot_enabled = $('#set-mascot').checked;
    settings.site_repo_dir = $('#set-site-repo').value;
    settings.tts_provider = $('#set-tts-provider').value;
    settings.tts_voice = $('#set-tts-voice').value;
    settings.edge_voice = $('#set-edge-voice').value;
    settings.python_path = $('#set-python').value;
    settings.youtube_client_id = $('#set-yt-client-id').value.trim();
    settings.youtube_client_secret = $('#set-yt-client-secret').value.trim();
    try {
      await invoke('save_settings_cmd', { settings });
      applySettings();
      toast('Settings saved (beside Blogster.exe, portable).');
      panel.hidden = true;
    } catch (e) {
      toast(String(e), true);
    }
  });

  // delete modal
  $('#btn-confirm-cancel').addEventListener('click', () => ($('#confirm-modal').hidden = true));
  $('#btn-confirm-delete').addEventListener('click', async () => {
    $('#confirm-modal').hidden = true;
    try {
      const res = await invoke('delete_post_cmd', { slug: currentSlug });
      let msg = 'Post deleted from the site repo and local data/.';
      if (res.warnings && res.warnings.length) msg += `\n${res.warnings.join('\n')}`;
      toast(msg, res.warnings && res.warnings.length > 0);
      await refreshPosts();
      currentSlug = null;
      showScreen('home');
      renderPostList();
    } catch (e) {
      toast(String(e), true);
    }
  });

  // YouTube connect/disconnect
  $('#btn-yt-connect').addEventListener('click', async () => {
    // Save the client credentials first so the backend can use them.
    settings.youtube_client_id = $('#set-yt-client-id').value.trim();
    settings.youtube_client_secret = $('#set-yt-client-secret').value.trim();
    try {
      await invoke('save_settings_cmd', { settings });
    } catch (e) {
      toast(String(e), true);
      return;
    }
    const st = $('#yt-status');
    st.textContent = 'Opening Google sign-in in your browser…';
    try {
      const channel = await invoke('youtube_connect');
      settings.youtube_refresh_token = 'connected';
      st.textContent = `Connected to: ${channel}`;
      toast(`YouTube connected: ${channel}`);
    } catch (e) {
      st.textContent = String(e);
      toast(String(e), true);
    }
  });
  $('#btn-yt-disconnect').addEventListener('click', async () => {
    try {
      await invoke('youtube_disconnect');
      settings.youtube_refresh_token = '';
      $('#yt-status').textContent = 'Not connected.';
      toast('YouTube disconnected (refresh token removed from local settings).');
    } catch (e) {
      toast(String(e), true);
    }
  });

  // GitHub login
  $('#btn-gh-login').addEventListener('click', async () => {
    const st = $('#gh-login-status');
    st.textContent = 'Running `gh auth login` — complete sign-in in the browser window that opens…';
    try {
      const out = await invoke('gh_login');
      st.textContent = out;
      toast('GitHub CLI authenticated.');
      $('#gh-banner').hidden = true;
    } catch (e) {
      st.textContent = String(e);
      toast(String(e), true);
    }
  });

  resetEditor();
}

document.addEventListener('DOMContentLoaded', init);
