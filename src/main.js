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
let ghAuthed = false;
let currentDraftId = null;
let bodyMarkdown = '';
let selectedSpecialNode = null;
let draftDirty = false;
let draftSaveTimer = 0;
let portableRoot = '';
let bootPythonPath = '';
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
  if (!currentDraftId) {
    try {
      currentDraftId = await invoke('draft_id_for_title', { title: $('#f-title').value });
    } catch {
      currentDraftId = 'untitled-draft';
    }
  }
  const path = await invoke('stage_file', {
    draftId: currentDraftId,
    filename: file.name,
    base64Data: await fileToBase64(file),
  });
  draftDirty = true;
  scheduleDraftSave();
  return path;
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
      stagedName: path.split(/[\\/]/).pop(),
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
    draftDirty = true;
    renderHeroes();
    scheduleDraftSave();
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
      draftDirty = true;
      renderHeroes();
      scheduleDraftSave();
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
      draftDirty = true;
      scheduleDraftSave();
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
  draftDirty = true;
  scheduleDraftSave();
}

// ------------------------------------------------------------ markdown helpers
// WYSIWYG editor: a contenteditable DOM is the editing surface;
// `bodyMarkdown` (the stored Markdown source) is re-serialized from
// the DOM on every edit. Formatting uses native execCommand toggles,
// so bold/italic/lists/quote behave exactly like a normal rich-text
// editor (no raw markers to manage, selections toggle off).
function editorEl() {
  return $('#f-body-edit');
}
function closestEditorBlock(node) {
  const ed = editorEl();
  if (!ed || !node) return null;
  let n = node.nodeType === 3 ? node.parentElement : node;
  while (n && n.parentNode !== ed) n = n.parentNode;
  if (n && n.parentNode === ed) return n;
  // Caret at the editor root (between blocks): use the child at the
  // anchor offset instead of falling back to the first block.
  const sel = getSelection();
  if (sel?.anchorNode === ed && ed.childNodes.length) {
    return ed.childNodes[Math.min(sel.anchorOffset, ed.childNodes.length - 1)];
  }
  return ed.firstElementChild || null;
}
function ytChipHtml(id, title) {
  const t = escapeHtml(title || 'YouTube video');
  return (
    `<div class="yt-chip-block" contenteditable="false" data-video-id="${id}" title="YouTube: ${t}">` +
    `${YT_PLAY_SVG}<span class="yt-chip-block__title">${t}</span></div>`
  );
}
function serializeInline(node) {
  if (node.nodeType === 3) return node.textContent;
  if (node.nodeType !== 1) return '';
  if (node.classList?.contains('yt-chip-block')) {
    return `{{youtube:${node.dataset?.videoId || ''}}}`;
  }
  const tag = node.tagName;
  const inner = [...node.childNodes].map(serializeInline).join('');
  // Markdown emphasis/link/code can't start or end on whitespace
  // (flanking rules) — move edge whitespace outside the markers.
  const wrap = (open, close) => {
    const lead = inner.match(/^\s+/)?.[0] || '';
    const trail = inner.match(/\s+$/)?.[0] || '';
    const core = inner.slice(lead.length, inner.length - trail.length);
    if (!core) return inner;
    return `${lead}${open}${core}${close}${trail}`;
  };
  switch (tag) {
    case 'STRONG':
    case 'B':
      return wrap('**', '**');
    case 'EM':
    case 'I':
      return wrap('*', '*');
    case 'CODE':
      return wrap('`', '`');
    case 'A':
      return inner.trim()
        ? `[${inner.trim()}](${node.getAttribute('href') || ''})`
        : inner;
    case 'BR':
      return '\n';
    case 'IMG': {
      const alt = node.getAttribute('alt') || '';
      const tok = node.dataset?.token;
      if (tok) return `![${alt}](blogster-inline://${tok})`;
      const sp = node.dataset?.srcPath || node.getAttribute('src') || '';
      return `![${alt}](${sp})`;
    }
    default:
      return inner;
  }
}
const serializeInlineChildren = (node) => {
  let out = '';
  for (const child of node.childNodes) {
    const piece = serializeInline(child);
    if (!piece) continue;
    // Adjacent text/formatted runs with no separator in the DOM
    // (paste artifacts) would fuse into one word in Markdown.
    if (out && /[\p{L}\p{N}]$/u.test(out) && /^[\p{L}\p{N}]/u.test(piece)) out += ' ';
    out += piece;
  }
  return out;
};
function serializeBlock(node) {
  if (node.nodeType === 3) {
    const t = node.textContent.trim();
    return t ? { kind: 'para', text: t } : null;
  }
  if (node.nodeType !== 1) return null;
  if (node.classList?.contains('yt-chip-block')) {
    return { kind: 'youtube', text: `{{youtube:${node.dataset?.videoId || ''}}}` };
  }
  const tag = node.tagName;
  if (tag === 'PRE') {
    return { kind: 'pre', text: '```\n' + node.textContent.replace(/\n$/, '') + '\n```' };
  }
  if (/^H[1-6]$/.test(tag)) {
    return { kind: 'h', text: '#'.repeat(+tag[1]) + ' ' + serializeInlineChildren(node).trim() };
  }
  if (tag === 'BLOCKQUOTE') {
    const txt = serializeInlineChildren(node).trim();
    return { kind: 'blockquote', text: txt.split('\n').map((l) => (l.trim() ? `> ${l}` : '>')).join('\n') };
  }
  if (tag === 'UL' || tag === 'OL') {
    const items = [...node.querySelectorAll(':scope > li')].map((li, i) =>
      (tag === 'OL' ? `${i + 1}. ` : '- ') + serializeInlineChildren(li).trim()
    );
    return { kind: 'list', text: items.join('\n') };
  }
  if (tag === 'HR') return { kind: 'hr', text: '---' };
  const t = serializeInlineChildren(node).trim();
  if (!t) return { kind: 'empty', text: '' };
  return { kind: 'para', text: t };
}
function serializeEditor() {
  const ed = editorEl();
  if (!ed) return bodyMarkdown || '';
  const blocks = [];
  for (const child of ed.childNodes) {
    const b = serializeBlock(child);
    if (b) blocks.push(b);
  }
  // Soft joins between plain paragraphs (single newline = Markdown
  // softbreak, restores as one flowing paragraph); hard joins around
  // headings/lists/pre/quotes/hr/chips and at empty paragraphs.
  const HARD = new Set(['h', 'pre', 'hr', 'blockquote', 'list', 'youtube']);
  let out = '';
  blocks.forEach((b, i) => {
    if (i === 0) {
      out = b.text;
      return;
    }
    const prev = blocks[i - 1];
    const blank =
      b.kind === 'empty' || prev.kind === 'empty' || HARD.has(b.kind) || HARD.has(prev.kind);
    out += (blank ? '\n\n' : '\n') + b.text;
  });
  return out.replace(/\n{3,}/g, '\n\n').trim();
}
function refreshBodyMarkdown() {
  bodyMarkdown = serializeEditor();
  return bodyMarkdown;
}
function markdownToEditorHtml(md, resolveImg) {
  const lines = (md || '').split('\n');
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
      html += `<pre>${escapeHtml(buf.join('\n'))}</pre>`;
      continue;
    }
    const yt = line.match(/^\{\{youtube:([A-Za-z0-9_-]{11})\}\}$/);
    if (yt) {
      flushPara();
      html += ytChipHtml(yt[1], ytTitles[yt[1]] || '');
      i++;
      continue;
    }
    const img = line.match(/!\[([^\]]*)\]\(([^)\s]+)\)/);
    if (img) {
      flushPara();
      const orig = img[2];
      const isToken = orig.startsWith('blogster-inline://');
      const tok = isToken ? orig.slice('blogster-inline://'.length) : '';
      const src = resolveImg ? resolveImg(orig) : orig;
      html +=
        `<p><img src="${escapeHtml(src)}" alt="${escapeHtml(img[1])}"` +
        (isToken ? ` data-token="${escapeHtml(tok)}"` : ` data-src-path="${escapeHtml(orig)}"`) +
        `></p>`;
      i++;
      continue;
    }
    const h = line.match(/^(#{1,6})\s+(.*)$/);
    if (h) {
      flushPara();
      html += `<h${h[1].length}>${renderInline(h[2])}</h${h[1].length}>`;
      i++;
      continue;
    }
    if (/^\s*(---|\*\*\*|___)\s*$/.test(line)) {
      flushPara();
      html += '<hr>';
      i++;
      continue;
    }
    if (/^\s*>\s?/.test(line)) {
      flushPara();
      const buf = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i]))
        buf.push(lines[i++].replace(/^\s*>\s?/, ''));
      html += `<blockquote><p>${renderInline(buf.join('<br>'))}</p></blockquote>`;
      continue;
    }
    if (/^\s*[-*]\s+/.test(line)) {
      flushPara();
      const items = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i]))
        items.push(`<li>${renderInline(lines[i++].replace(/^\s*[-*]\s+/, ''))}</li>`);
      html += `<ul>${items.join('')}</ul>`;
      continue;
    }
    if (/^\s*\d+\.\s+/.test(line)) {
      flushPara();
      const items = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i]))
        items.push(`<li>${renderInline(lines[i++].replace(/^\s*\d+\.\s+/, ''))}</li>`);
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
async function setBodyMarkdown(md) {
  const ed = editorEl();
  if (!ed) return;
  md = md || '';
  const srcs = [...md.matchAll(/!\[[^\]]*\]\(([^)\s]+)\)/g)].map((m) => m[1]);
  const resolved = {};
  for (const src of new Set(srcs)) {
    try {
      if (src.startsWith('blogster-inline://')) {
        const token = src.slice('blogster-inline://'.length);
        const f = inlineFiles.get(token);
        if (f) resolved[src] = await invoke('read_image_data_url', { path: f.path });
      } else if (src.startsWith('/')) {
        resolved[src] = await dataUrlForSitePath(src);
      } else {
        resolved[src] = src;
      }
    } catch {
      resolved[src] = src;
    }
  }
  for (const m of md.matchAll(/\{\{youtube:([A-Za-z0-9_-]{11})\}\}/g)) {
    if (!(m[1] in ytTitles)) await fetchYtTitle(m[1]);
  }
  ed.innerHTML = markdownToEditorHtml(md, (s) => resolved[s] || s);
  bodyMarkdown = md;
}
function placeCaretAt(el, atEnd) {
  const range = document.createRange();
  if (atEnd) range.selectNodeContents(el), range.collapse(false);
  else range.setStart(el, 0), range.collapse(true);
  const s = getSelection();
  s.removeAllRanges();
  s.addRange(range);
  editorEl().focus();
}
function preLineAt(pre, node, offset) {
  const r = document.createRange();
  r.selectNodeContents(pre);
  r.setEnd(node, offset);
  return r.toString().split('\n').length - 1;
}
function exitCodeBlockAtCaret() {
  const sel = getSelection();
  if (!sel.rangeCount) return false;
  const pre = closestEditorBlock(sel.anchorNode);
  if (!pre || pre.tagName !== 'PRE') return false;
  const range = sel.getRangeAt(0);
  const lineIdx = preLineAt(pre, range.startContainer, range.startOffset);
  const lines = pre.textContent.replace(/\n$/, '').split('\n');
  const p = document.createElement('p');
  p.innerHTML = '<br>';
  pre.after(p);
  const afterLines = lines.slice(lineIdx + 1);
  if (afterLines.length) {
    const pre2 = document.createElement('pre');
    pre2.textContent = afterLines.join('\n');
    p.after(pre2);
    pre.textContent = lines.slice(0, lineIdx + 1).join('\n');
  }
  placeCaretAt(p, false);
  refreshBodyMarkdown();
  draftDirty = true;
  scheduleDraftSave();
  return true;
}
function toggleCodeBlock() {
  const ed = editorEl();
  const sel = getSelection();
  if (!ed || !sel.rangeCount) return;
  const range = sel.getRangeAt(0);
  const touched = [];
  {
    let n = closestEditorBlock(range.startContainer);
    const last = closestEditorBlock(range.endContainer);
    while (n) {
      touched.push(n);
      if (n === last) break;
      n = n.nextElementSibling;
    }
  }
  if (!touched.length) return;
  // Collapsed caret inside code: exit the block after the caret line
  // (like closing a fence) instead of converting everything back.
  if (range.collapsed && touched[0].tagName === 'PRE') {
    exitCodeBlockAtCaret();
    return;
  }
  const allPre = touched.every((b) => b.tagName === 'PRE');
  if (allPre) {
    // Unwrap only the selected lines: keep PRE fragments outside the
    // selection, turn selected lines into paragraphs.
    for (const block of [...touched]) {
      const lines = block.textContent.replace(/\n$/, '').split('\n');
      const inBlock = range.intersectsNode(block);
      if (!inBlock) continue;
      const sLine =
        block.contains(range.startContainer) && range.startContainer !== block
          ? preLineAt(block, range.startContainer, range.startOffset)
          : 0;
      const eLine =
        block.contains(range.endContainer) && range.endContainer !== block
          ? preLineAt(block, range.endContainer, range.endOffset)
          : lines.length - 1;
      const frag = document.createDocumentFragment();
      const mkPre = (ls) => {
        if (!ls.length) return;
        const pre = document.createElement('pre');
        pre.textContent = ls.join('\n');
        frag.appendChild(pre);
      };
      mkPre(lines.slice(0, sLine));
      for (const l of lines.slice(sLine, eLine + 1)) {
        const p = document.createElement('p');
        p.textContent = l;
        if (!l) p.innerHTML = '<br>';
        frag.appendChild(p);
      }
      mkPre(lines.slice(eLine + 1));
      block.replaceWith(frag);
    }
  } else {
    const text = touched.map((b) => b.textContent).join('\n');
    const pre = document.createElement('pre');
    pre.textContent = text;
    touched[0].replaceWith(pre);
    for (let i = 1; i < touched.length; i++) touched[i].remove();
    placeCaretAt(pre, true);
  }
  refreshBodyMarkdown();
  draftDirty = true;
  scheduleDraftSave();
}
function toggleInlineCode() {
  const ed = editorEl();
  const sel = getSelection();
  if (!sel.rangeCount) return;
  const range = sel.getRangeAt(0);
  const parentEl = range.startContainer.parentElement;
  const codeEl = parentEl?.closest?.('code');
  if (codeEl && ed.contains(codeEl) && codeEl.parentElement?.tagName !== 'PRE') {
    const parent = codeEl.parentNode;
    while (codeEl.firstChild) parent.insertBefore(codeEl.firstChild, codeEl);
    parent.removeChild(codeEl);
    parent.normalize();
    return;
  }
  if (!range.collapsed) {
    const code = document.createElement('code');
    try {
      range.surroundContents(code);
    } catch {
      const frag = range.extractContents();
      code.appendChild(frag);
      range.insertNode(code);
    }
    const nr = document.createRange();
    nr.selectNodeContents(code);
    sel.removeAllRanges();
    sel.addRange(nr);
  } else {
    document.execCommand('insertText', false, 'code');
  }
}

function applyMd(kind) {
  const ed = editorEl();
  if (!ed) return;
  if (kind === 'image') {
    $('#inline-input').click();
    return;
  }
  if (kind === 'youtube') {
    // Editable token paragraph inserted AFTER the current block
    // (never via insertHTML into the caret's container, which can
    // split/truncate nested structures). Caret lands inside it so
    // the user can paste the link and press Enter to finalize.
    ed.focus();
    const p = document.createElement('p');
    p.textContent = '{{youtube:}}';
    const sel0 = getSelection();
    const cur = sel0.rangeCount ? closestEditorBlock(sel0.anchorNode) : null;
    if (cur && cur.parentNode === ed && !cur.classList?.contains('yt-chip-block')) {
      cur.after(p);
    } else {
      ed.appendChild(p);
    }
    const after = document.createElement('p');
    after.innerHTML = '<br>';
    p.after(after);
    if (p.firstChild) {
      const range = document.createRange();
      range.setStart(p.firstChild, Math.min('{{youtube:'.length, p.firstChild.length));
      range.collapse(true);
      sel0.removeAllRanges();
      sel0.addRange(range);
    }
    refreshBodyMarkdown();
    return;
  }
  const sel = getSelection();
  if (!sel.rangeCount) return;
  if (!ed.contains(sel.anchorNode)) ed.focus();
  const block = closestEditorBlock(sel.anchorNode);
  switch (kind) {
    case 'bold':
      document.execCommand('bold');
      break;
    case 'italic':
      document.execCommand('italic');
      break;
    case 'inlinecode':
      toggleInlineCode();
      break;
    case 'link': {
      const a = sel.anchorNode?.parentElement?.closest?.('a');
      if (a && ed.contains(a)) {
        document.execCommand('unlink');
      } else {
        const url = prompt('Link URL:', 'https://');
        if (url) {
          if (!sel.getRangeAt(0).collapsed) {
            document.execCommand('createLink', false, url);
          } else {
            document.execCommand(
              'insertHTML',
              false,
              `<a href="${url.replace(/"/g, '&quot;')}">${url.replace(/</g, '&lt;')}</a>`
            );
          }
        }
      }
      break;
    }
    case 'h2':
      document.execCommand('formatBlock', false, block?.tagName === 'H2' ? 'P' : 'H2');
      break;
    case 'ul':
      document.execCommand('insertUnorderedList');
      break;
    case 'ol':
      document.execCommand('insertOrderedList');
      break;
    case 'quote':
      document.execCommand('formatBlock', false, block?.tagName === 'BLOCKQUOTE' ? 'P' : 'BLOCKQUOTE');
      break;
    case 'code':
      toggleCodeBlock();
      break;
    case 'removeNode': {
      const n = selectedSpecialNode;
      if (n && ed.contains(n)) {
        const r = document.createRange();
        r.selectNode(n);
        const s = getSelection();
        s.removeAllRanges();
        s.addRange(r);
        document.execCommand('delete');
        selectedSpecialNode = null;
        refreshBodyMarkdown();
        draftDirty = true;
        scheduleDraftSave();
      }
      break;
    }
    case 'undo':
      document.execCommand('undo');
      break;
    case 'redo':
      document.execCommand('redo');
      break;
    case 'hr':
      document.execCommand('insertHorizontalRule');
      break;
  }
  refreshBodyMarkdown();
  hideFloatToolbar();
}

async function insertInlineImage(file) {
  if (!file.type.startsWith('image/')) return;
  const path = await stageFile(file);
  const token = `i${Date.now().toString(36)}${Math.floor(Math.random() * 1e4)}`;
  inlineFiles.set(token, { path, name: file.name, stagedName: path.split(/[\\/]/).pop() });
  const alt = file.name.replace(/\.[^.]+$/, '').replace(/[-_]+/g, ' ');
  const ed = editorEl();
  if (ed && document.activeElement !== ed) ed.focus();
  const url = URL.createObjectURL(file);
  document.execCommand(
    'insertHTML',
    false,
    `<img src="${url}" alt="${alt.replace(/"/g, '&quot;')}" data-token="${token}">`
  );
  refreshBodyMarkdown();
}

function maybeShowFloatToolbar() {
  const ed = editorEl();
  const bar = $('#float-toolbar');
  const sel = getSelection();
  if (!ed || !sel.rangeCount || sel.isCollapsed || !ed.contains(sel.anchorNode)) {
    bar.hidden = true;
    return;
  }
  const rm = $('#float-remove');
  if (rm) rm.hidden = !selectedSpecialNode;
  const rect = sel.getRangeAt(0).getBoundingClientRect();
  const wrap = ed.parentElement.getBoundingClientRect();
  bar.hidden = false; // measure first, then clamp inside the editor wrap
  const bw = bar.offsetWidth || 170;
  const bh = bar.offsetHeight || 36;
  let left = rect.left - wrap.left;
  let top = rect.bottom - wrap.top + 8;
  left = Math.max(4, Math.min(left, wrap.width - bw - 4));
  if (top + bh > wrap.height - 4) {
    top = Math.max(4, rect.top - wrap.top - bh - 8);
  }
  bar.style.left = `${left}px`;
  bar.style.top = `${top}px`;
}
function hideFloatToolbar() {
  $('#float-toolbar').hidden = true;
}

// ------------------------------------------------------------ youtube tags (editor chips)
// The body is a textarea; a highlight <pre> sits behind it mirroring
// the text. {{youtube:ID}} tokens render as chips exactly 23ch wide
// (the token's own length) so surrounding text never shifts.
async function finalizeYtTokenAtCaret() {
  const ed = editorEl();
  const sel = getSelection();
  if (!ed || !sel.rangeCount) return false;
  const anchor = sel.anchorNode;
  if (!anchor || !ed.contains(anchor)) return false;
  const startEl = anchor.nodeType === 3 ? anchor.parentElement : anchor;
  const scope =
    startEl?.closest?.('p,li,h1,h2,h3,h4,h5,h6,pre,blockquote') || closestEditorBlock(anchor);
  if (!scope) return false;
  if (scope.tagName === 'PRE') {
    toast("YouTube tags can't live inside a code block — move it out first.");
    return true;
  }
  const m = scope.textContent.match(/\{\{youtube:([^\n}]*)\}\}/);
  if (!m) return false;
  const raw = m[1].trim();
  if (!raw) {
    toast('Paste a YouTube link into the tag first, then press Enter.');
    return true;
  }
  try {
    const r = await invoke('youtube_resolve', { url: raw });
    ytTitles[r.id] = r.title || '';
    const fullText = scope.textContent;
    const before = fullText.slice(0, m.index).trim();
    const after = fullText.slice(m.index + m[0].length).trim();
    if (!before && !after) {
      // Common case: the whole block is just the token. Replace via
      // execCommand so the change is undoable.
      const range = document.createRange();
      range.selectNode(scope);
      const s2 = getSelection();
      s2.removeAllRanges();
      s2.addRange(range);
      document.execCommand('insertHTML', false, ytChipHtml(r.id, r.title || ''));
    } else {
      // Token embedded in a text block: preserve surrounding text as
      // paragraphs around the chip (splitting loses only that
      // paragraph's inline formatting, never the words).
      const chip = document.createElement('div');
      chip.innerHTML = ytChipHtml(r.id, r.title || '');
      const chipEl = chip.firstElementChild;
      const frag = document.createDocumentFragment();
      if (before) {
        const bp = document.createElement('p');
        bp.textContent = before;
        frag.appendChild(bp);
      }
      frag.appendChild(chipEl);
      if (after) {
        const ap = document.createElement('p');
        ap.textContent = after;
        frag.appendChild(ap);
      }
      if (scope.tagName === 'LI') {
        const list = scope.closest('ul,ol');
        scope.remove();
        if (list) list.after(frag);
      } else {
        scope.replaceWith(frag);
      }
    }
    refreshBodyMarkdown();
    draftDirty = true;
    scheduleDraftSave();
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
  t = t.replace(/\*\*\*([^*]+)\*\*\*/g, '<strong><em>$1</em></strong>');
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
// ------------------------------------------------------------ custom dropdowns
// Native <select> popups can't be animated/styled cross-platform, so
// selects get a custom button+menu UI; the native select stays as the
// value source of truth (hidden), synced both ways.
const CHEV_SVG =
  '<svg class="cselect__chev" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6"/></svg>';
function syncCSelect(select) {
  const wrap = select.closest('.cselect');
  if (!wrap) return;
  const label = wrap.querySelector('.cselect__label');
  const opt = select.options[select.selectedIndex];
  label.textContent = opt ? opt.textContent : '—';
  label.title = opt ? opt.textContent : '';
  wrap.querySelectorAll('.cselect__item').forEach((it) => {
    it.classList.toggle('is-selected', it.dataset.value === select.value);
  });
}
function renderCSelectMenu(select) {
  const wrap = select.closest('.cselect');
  if (!wrap) return;
  const menu = wrap.querySelector('.cselect__menu');
  menu.innerHTML = '';
  [...select.options].forEach((opt) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'cselect__item' + (opt.value === select.value ? ' is-selected' : '');
    b.dataset.value = opt.value;
    b.textContent = opt.textContent;
    b.title = opt.textContent;
    b.setAttribute('role', 'option');
    b.addEventListener('click', () => {
      select.value = opt.value;
      syncCSelect(select);
      wrap.classList.remove('is-open');
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    menu.appendChild(b);
  });
}
function closeCSelects(except) {
  $$('.cselect.is-open').forEach((w) => {
    if (w !== except) w.classList.remove('is-open');
  });
}
document.addEventListener('mousedown', (e) => {
  if (!e.target.closest?.('.cselect')) closeCSelects(null);
});
function enhanceSelect(select) {
  if (!select || select.dataset.enhanced) return;
  select.dataset.enhanced = '1';
  const wrap = document.createElement('div');
  wrap.className = 'cselect';
  select.parentNode.insertBefore(wrap, select);
  wrap.appendChild(select);
  select.classList.add('cselect-native');
  select.setAttribute('tabindex', '-1');
  select.setAttribute('aria-hidden', 'true');
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'cselect__btn';
  btn.innerHTML = '<span class="cselect__label"></span>' + CHEV_SVG;
  const menu = document.createElement('div');
  menu.className = 'cselect__menu';
  menu.setAttribute('role', 'listbox');
  wrap.append(btn, menu);
  btn.addEventListener('click', (e) => {
    e.stopPropagation();
    renderCSelectMenu(select);
    syncCSelect(select);
    const was = wrap.classList.contains('is-open');
    closeCSelects(wrap);
    wrap.classList.toggle('is-open', !was);
  });
  new MutationObserver(() => {
    renderCSelectMenu(select);
    syncCSelect(select);
  }).observe(select, { childList: true });
  renderCSelectMenu(select);
  syncCSelect(select);
}
function syncAllCSelects() {
  $$('select[data-enhanced]').forEach((s) => syncCSelect(s));
}

let persistTimer = 0;
async function persistSettings(showToast = false) {
  if (!settings) return false;
  try {
    await invoke('save_settings_cmd', { settings });
    if (showToast) toast('Settings saved (beside Blogster.exe, portable).');
    return true;
  } catch (e) {
    toast(String(e), true);
    return false;
  }
}
function persistSoon() {
  clearTimeout(persistTimer);
  persistTimer = setTimeout(() => persistSettings(false), 400);
}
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
  const edgeSel = $('#set-edge-voice');
  if (settings.edge_voice && ![...edgeSel.options].some((o) => o.value === settings.edge_voice)) {
    const o = document.createElement('option');
    o.value = settings.edge_voice;
    o.textContent = settings.edge_voice;
    edgeSel.appendChild(o);
  }
  edgeSel.value = settings.edge_voice || 'en-US-ChristopherNeural';
  $('#set-python').value = settings.python_path || '';
  $('#set-python').placeholder = bootPythonPath
    ? `Auto: ${bootPythonPath}`
    : 'Auto (bundled python if present, else PATH)';
  $('#set-yt-client-id').value = settings.youtube_client_id || '';
  $('#set-yt-client-secret').value = settings.youtube_client_secret || '';
  $('#yt-status').textContent = settings.youtube_refresh_token
    ? 'Connected — uploads enabled.'
    : 'Not connected.';
  $$('.accent-swatch').forEach((b) => b.classList.toggle('is-active', b.dataset.color === settings.accent));
  $('#set-transfer-prompt').checked = settings.transfer_prompt !== false;
  syncAllCSelects();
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
  syncCSelect(sel);
}

// ------------------------------------------------------------ preview
async function dataUrlForSitePath(sitePath) {
  const abs = siteRepo.replace(/[\\/]+$/, '') + sitePath;
  try {
    return await invoke('read_image_data_url', { path: abs });
  } catch {
    // Local clone is stale (published from another copy/machine):
    // fall back to the live published asset instead of a broken icon.
    const base = (settings?.site_url || 'https://juggybob.github.io').replace(/\/+$/, '');
    return `${base}${sitePath}`;
  }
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
  currentDraftId = null;
  draftDirty = false;
  heroes = [];
  inlineFiles.clear();
  editorTags = [];
  $('#f-title').value = '';
  $('#f-description').value = '';
  $('#f-link').value = '';
  editorEl().innerHTML = '';
  bodyMarkdown = '';
  $('#editor-heading').textContent = 'New post';
  $('#btn-publish').textContent = 'Post Blog';
  renderHeroes();
  renderTags();
  updateCounter();
}
async function loadIntoEditor(meta, body) {
  editingSlug = meta.slug;
  currentSlug = meta.slug;
  $('#f-title').value = meta.title;
  $('#f-description').value = meta.description;
  $('#f-link').value = meta.link || '';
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
  currentDraftId = `${meta.slug}-draft`;
  draftDirty = false;
  await setBodyMarkdown(body);
  renderHeroes();
  renderTags();
  updateCounter();
  showScreen('editor');
}

// ------------------------------------------------------------ drafts
// Work-in-progress editor state autosaves to drafts/<name>-draft/
// (draft.json + images/). On publish the folder moves to posts/<slug>/.
function scheduleDraftSave() {
  if (!draftDirty) return;
  clearTimeout(draftSaveTimer);
  draftSaveTimer = setTimeout(() => saveDraftNow(), 700);
}
async function saveDraftNow() {
  if (!draftDirty) return;
  try {
    if (!currentDraftId) {
      currentDraftId = await invoke('draft_id_for_title', { title: $('#f-title').value });
    }
    // Untitled drafts adopt the post title as their folder name.
    const title = $('#f-title').value.trim();
    if (currentDraftId.startsWith('untitled') && title) {
      const desired = await invoke('draft_id_for_title', { title });
      if (desired && desired !== currentDraftId) {
        try {
          const oldId = currentDraftId;
          currentDraftId = await invoke('rename_draft', { oldId, newId: desired });
          // Staged file paths still point into the old folder — recut
          // the drafts/<id>/ segment to the new name.
          const rewrite = (p) => {
            if (!p) return p;
            const m = p.match(/^(.*[\/]drafts[\/])[^\/]+([\/].*)$/);
            return m ? m[1] + currentDraftId + m[2] : p;
          };
          heroes.forEach((h) => {
            if (h.kind === 'image' && h.path) h.path = rewrite(h.path);
          });
          inlineFiles.forEach((v) => {
            v.path = rewrite(v.path);
          });
        } catch {}
      }
    }
    const data = {
      title: $('#f-title').value,
      description: $('#f-description').value,
      tags: [...editorTags],
      link: $('#f-link').value,
      body: refreshBodyMarkdown(),
      heroes: heroes.map((h) =>
        h.kind === 'youtube'
          ? { kind: 'youtube', videoId: h.videoId, url: h.url, title: h.title, alt: h.alt, caption: h.caption }
          : {
              kind: 'image',
              filename: h.stagedName || null,
              path: h.stagedName ? null : h.path,
              alt: h.alt,
              caption: h.caption,
            }
      ),
      inlineFiles: [...inlineFiles.entries()].map(([token, v]) => ({
        token,
        filename: v.stagedName || null,
        path: v.stagedName ? null : v.path,
        name: v.name,
      })),
      editingSlug,
      updatedAt: new Date().toISOString(),
    };
    await invoke('save_draft', { draftId: currentDraftId, data });
    draftDirty = false;
  } catch (e) {
    console.warn('draft autosave failed', e);
  }
}
async function applyDraftData(data, draftId) {
  currentDraftId = draftId;
  draftDirty = false;
  editingSlug = data.editingSlug || null;
  currentSlug = editingSlug;
  $('#f-title').value = data.title || '';
  $('#f-description').value = data.description || '';
  $('#f-link').value = data.link || '';
  editorTags = [...(data.tags || [])];
  $('#editor-heading').textContent = editingSlug ? 'Edit post' : 'New post';
  $('#btn-publish').textContent = editingSlug ? 'Update Post' : 'Post Blog';
  heroes = [];
  for (const h of data.heroes || []) {
    if (h.kind === 'youtube') {
      if (h.title && h.videoId) ytTitles[h.videoId] = h.title;
      heroes.push({
        kind: 'youtube',
        videoId: h.videoId || '',
        url: h.url || (h.videoId ? ytWatchUrl(h.videoId) : ''),
        title: h.title || '',
        alt: h.alt || h.title || '',
        caption: h.caption || '',
        previewUrl: h.videoId ? ytThumbUrl(h.videoId) : '',
      });
    } else {
      const p = h.absPath || h.path;
      if (!p) continue;
      let previewUrl = p;
      try {
        previewUrl = await invoke('read_image_data_url', { path: p });
      } catch {}
      heroes.push({
        kind: 'image',
        path: p,
        name: p.split(/[\\/]/).pop() || 'image',
        stagedName: h.filename || null,
        alt: h.alt || '',
        caption: h.caption || '',
        previewUrl,
      });
    }
  }
  inlineFiles.clear();
  for (const f of data.inlineFiles || []) {
    const p = f.absPath || f.path;
    if (p) inlineFiles.set(f.token, { path: p, name: f.name, stagedName: f.filename || null });
  }
  await setBodyMarkdown(data.body || '');
  renderHeroes();
  renderTags();
  updateCounter();
  showScreen('editor');
}
async function offerDraftsOnStartup() {
  let drafts = [];
  try {
    drafts = await invoke('list_drafts');
  } catch {
    return;
  }
  if (!drafts?.length) return;
  const modal = $('#draft-modal');
  const list = $('#draft-list');
  list.innerHTML = '';
  drafts.forEach((d) => {
    const row = document.createElement('div');
    row.className = 'draft-row';
    const info = document.createElement('div');
    info.className = 'draft-row__info';
    const t = document.createElement('span');
    t.className = 'draft-row__title';
    t.textContent = d.title || d.id;
    const meta = document.createElement('span');
    meta.className = 'draft-row__meta';
    meta.textContent = `${d.id}${d.updatedAt ? ' · saved ' + new Date(d.updatedAt).toLocaleString() : ''}`;
    info.append(t, meta);
    const cont = document.createElement('button');
    cont.className = 'btn btn--accent';
    cont.textContent = 'Continue writing';
    cont.addEventListener('click', async () => {
      try {
        const data = await invoke('load_draft', { draftId: d.id });
        modal.hidden = true;
        await applyDraftData(data, d.id);
        toast('Draft restored exactly as you left it.');
      } catch (e) {
        toast(String(e), true);
      }
    });
    const disc = document.createElement('button');
    disc.className = 'btn btn--ghost';
    disc.textContent = 'Discard';
    disc.addEventListener('click', async () => {
      try {
        await invoke('delete_draft', { draftId: d.id });
        row.remove();
        if (!list.children.length) modal.hidden = true;
        toast('Draft discarded.');
      } catch (e) {
        toast(String(e), true);
      }
    });
    const actions = document.createElement('span');
    actions.className = 'draft-row__actions';
    actions.append(cont, disc);
    row.append(info, actions);
    list.appendChild(row);
  });
  modal.hidden = false;
}

// ------------------------------------------------------------ data transfer
let transferMode = 'first';
let transferOldRoot = '';
function fmtBytes(n) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}
function showTransferStep(step) {
  ['choose', 'preview', 'progress'].forEach((s) => {
    $('#transfer-step-' + s).hidden = s !== step;
  });
}
function openTransferWizard(mode) {
  transferMode = mode;
  $('#btn-transfer-fresh').textContent = mode === 'first' ? 'Start fresh' : 'Cancel';
  $('#transfer-error').hidden = true;
  showTransferStep('choose');
  $('#transfer-modal').hidden = false;
}
async function reloadAfterTransfer() {
  try {
    const boot2 = await invoke('bootstrap');
    settings = boot2.settings;
    portableRoot = boot2.root || portableRoot;
    bootPythonPath = boot2.pythonPath || bootPythonPath;
    siteRepo = boot2.siteRepo || siteRepo;
    ghAuthed = !!(boot2.gh && boot2.gh.authed);
    posts = boot2.posts || posts;
    applySettings();
    fillSettingsForm();
    fillTagFilter();
    renderPostList();
    updateCounter();
    $('#gh-banner').hidden = ghAuthed;
  } catch (e) {
    console.warn('reload after transfer failed', e);
  }
}
async function transferBrowse() {
  let picked = null;
  try {
    picked = await invoke('plugin:dialog|open', {
      options: { multiple: false, directory: true },
    });
  } catch (e) {
    toast(`Folder picker unavailable (${e})`, true);
    return;
  }
  if (!picked) return;
  transferOldRoot = typeof picked === 'string' ? picked : picked.path || '';
  if (!transferOldRoot) return;
  const errEl = $('#transfer-error');
  try {
    const scan = await invoke('transfer_scan', { oldRoot: transferOldRoot });
    $('#transfer-path').textContent = scan.oldRoot;
    const wrap = $('#transfer-categories');
    wrap.innerHTML = '';
    (scan.categories || []).forEach((cat) => {
      const row = document.createElement('label');
      row.className = 'transfer-cat' + (cat.exists ? '' : ' is-off');
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.checked = !!cat.exists && cat.defaultChecked;
      cb.disabled = !cat.exists;
      cb.dataset.key = cat.key;
      const lab = document.createElement('span');
      lab.className = 'transfer-cat__label';
      lab.textContent = cat.label;
      const meta = document.createElement('span');
      meta.className = 'transfer-cat__meta';
      meta.textContent = cat.exists ? `${cat.files} files · ${fmtBytes(cat.bytes)}` : 'not found';
      row.append(cb, lab, meta);
      wrap.appendChild(row);
    });
    $('#transfer-delete-old').checked = false;
    errEl.hidden = true;
    showTransferStep('preview');
  } catch (e) {
    errEl.textContent = String(e);
    errEl.hidden = false;
  }
}
async function transferStartCopy() {
  const cats = $$('#transfer-categories input[type="checkbox"]:checked').map((i) => i.dataset.key);
  if (!cats.length) {
    toast('Nothing selected to copy.', true);
    return;
  }
  showTransferStep('progress');
  $('#btn-transfer-done').hidden = true;
  $('#btn-transfer-close-progress').hidden = true;
  $('#transfer-bar-fill').style.width = '0%';
  $('#transfer-status').textContent = 'Starting…';
  try {
    await invoke('transfer_copy', {
      oldRoot: transferOldRoot,
      categories: cats,
      deleteOld: $('#transfer-delete-old').checked,
      overwriteConfig: transferMode === 'first',
    });
  } catch (e) {
    $('#transfer-status').textContent = String(e);
    $('#btn-transfer-close-progress').hidden = false;
    return;
  }
  const timer = setInterval(async () => {
    let p;
    try {
      p = await invoke('transfer_poll');
    } catch {
      return;
    }
    const pct =
      p.totalBytes > 0
        ? Math.min(100, Math.round((p.bytesDone / p.totalBytes) * 100))
        : p.phase === 'done'
          ? 100
          : 0;
    $('#transfer-bar-fill').style.width = pct + '%';
    if (p.phase === 'running') {
      $('#transfer-status').textContent = `${p.label || 'Copying'}… ${p.filesDone}/${p.totalFiles} files · ${fmtBytes(p.bytesDone)} / ${fmtBytes(p.totalBytes)}`;
    } else if (p.phase === 'done' || p.phase === 'failed') {
      clearInterval(timer);
      $('#transfer-status').textContent = p.message || '';
      $('#btn-transfer-done').hidden = false;
    }
  }, 600);
}

let publishing = false;
async function doPublish(opts = {}) {
  const { x: doX = true, video: doVideo = true, upload: doUpload = false } = opts;
  if (publishing) return;
  if (xLength().total > 280) {
    toast(`X post text is ${xLength().total}/280 — over the limit. Shorten the Quick Description, drop a tag or the link, then post again.`, true);
    return;
  }
  if (!ghAuthed) {
    toast('Not signed in to GitHub — publishing now would only save locally and never reach the site. Use “Sign in to GitHub” at the top of the editor first.', true);
    return;
  }
  if (doUpload && !settings?.youtube_refresh_token) {
    toast('YouTube is not connected. Connect it in Settings (paste the OAuth client ID/secret, save, then Connect YouTube) — or untick “Upload the Short to YouTube when ready”.', true);
    return;
  }
  if (!currentDraftId) {
    try {
      currentDraftId = await invoke('draft_id_for_title', { title: $('#f-title').value });
    } catch {}
  }
  const payload = {
    mode: editingSlug ? 'update' : 'create',
    currentSlug: editingSlug,
    title: $('#f-title').value,
    description: $('#f-description').value,
    tags: editorTags,
    link: $('#f-link').value,
    body: refreshBodyMarkdown(),
    draftId: currentDraftId,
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
    currentDraftId = null;
    draftDirty = false;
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
      if (settings) {
        settings.accent = c;
        applySettings();
        persistSettings(false);
      }
    });
    accents.appendChild(b);
  });

  // Replace native selects with animated custom dropdowns.
  ['sort-select', 'tag-select', 'set-theme', 'set-tts-provider', 'set-font', 'set-edge-voice']
    .forEach((id) => enhanceSelect(document.getElementById(id)));

  let boot;
  try {
    boot = await invoke('bootstrap');
  } catch (e) {
    toast(`Blogster backend unavailable: ${e}`, true);
    return;
  }
  settings = boot.settings;
  portableRoot = boot.root || '';
  bootPythonPath = boot.pythonPath || '';
  ghAuthed = !!(boot.gh && boot.gh.authed);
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
    updateCounter(); // fresh length/auth state before any popup
    if (xLength().total > 280) return;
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
  const ed = editorEl();
  // Click selects chips/images as whole nodes (Delete removes them);
  // double-click a chip to change its URL.
  ed.addEventListener('click', (e) => {
    const chip = e.target.closest?.('.yt-chip-block');
    const img = !chip ? e.target.closest?.('img') : null;
    const target = chip || img;
    selectedSpecialNode = target || null;
    if (!target) return;
    const range = document.createRange();
    range.selectNode(target);
    const s = getSelection();
    s.removeAllRanges();
    s.addRange(range);
    hideFloatToolbar();
  });
  ed.addEventListener('dblclick', async (e) => {
    const chip = e.target.closest?.('.yt-chip-block');
    if (!chip) return;
    const url = prompt('YouTube link for this embed:', ytWatchUrl(chip.dataset.videoId || ''));
    if (!url) return;
    try {
      const r = await invoke('youtube_resolve', { url });
      ytTitles[r.id] = r.title || '';
      const range = document.createRange();
      range.selectNode(chip);
      const s = getSelection();
      s.removeAllRanges();
      s.addRange(range);
      document.execCommand('insertHTML', false, ytChipHtml(r.id, r.title || ''));
      refreshBodyMarkdown();
      draftDirty = true;
      scheduleDraftSave();
    } catch (err) {
      toast(String(err), true);
    }
  });
  ed.addEventListener('paste', async (e) => {
    const item = [...(e.clipboardData?.items || [])].find((i) => i.type.startsWith('image/'));
    if (item) {
      e.preventDefault();
      const file = item.getAsFile();
      if (file) {
        try { await insertInlineImage(file); } catch (err) { toast(String(err), true); }
      }
      return;
    }
    // Plain-text paste only: rich HTML from other apps would break the
    // Markdown serializer's block model.
    const text = e.clipboardData?.getData('text/plain') || '';
    if (text) {
      e.preventDefault();
      document.execCommand('insertText', false, text);
    }
  });
  $('#btn-add-video').addEventListener('click', (e) => {
    e.stopPropagation(); // don't let the dropzone open the file picker
    addHeroVideo();
  });
  ed.addEventListener('input', () => {
    refreshBodyMarkdown();
    draftDirty = true;
    scheduleDraftSave();
  });
  ['f-title', 'f-description', 'f-link'].forEach((id) => {
    document.getElementById(id)?.addEventListener('input', () => {
      draftDirty = true;
      scheduleDraftSave();
    });
  });
  ed.addEventListener('keydown', async (e) => {
    if (e.key === 'Escape') {
      hideFloatToolbar();
      return;
    }
    if (e.key !== 'Enter' || e.shiftKey || e.ctrlKey || e.metaKey) return;
    // YouTube token finalize (lists/quotes continue natively).
    const sel = getSelection();
    if (!sel.rangeCount) return;
    const block = closestEditorBlock(sel.anchorNode);
    if (block && block.textContent && block.textContent.includes('{{youtube:')) {
      e.preventDefault();
      await finalizeYtTokenAtCaret();
      return;
    }
    // Enter at the very end of a code block exits it (new paragraph
    // after, caret there) instead of adding another code line.
    if (block?.tagName === 'PRE' && sel.isCollapsed) {
      const preR = document.createRange();
      preR.selectNodeContents(block);
      const beforeR = document.createRange();
      beforeR.setStart(preR.startContainer, preR.startOffset);
      beforeR.setEnd(sel.anchorNode, sel.anchorOffset);
      if (beforeR.toString().length >= block.textContent.length) {
        e.preventDefault();
        exitCodeBlockAtCaret();
      }
    }
  });
  // Floating toolbar: follow the selection, vanish on click-away,
  // blur, Escape, or textarea scroll (caret coords would go stale).
  document.addEventListener('selectionchange', () => {
    const s = getSelection();
    if (s.rangeCount && !s.isCollapsed && editorEl()?.contains(s.anchorNode)) maybeShowFloatToolbar();
    else {
      selectedSpecialNode = null;
      hideFloatToolbar();
    }
  });
  document.addEventListener('mousedown', (e) => {
    if (!e.target.closest?.('#float-toolbar') && !e.target.closest?.('#f-body-edit')) hideFloatToolbar();
  });
  ed.addEventListener('scroll', hideFloatToolbar);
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
    if (settings) {
      settings.accent = e.target.value;
      applySettings();
      persistSoon();
    }
  });
  // Theme/font/mascot apply immediately and autosave.
  $('#set-theme').addEventListener('change', (e) => {
    if (settings) { settings.theme = e.target.value; applySettings(); persistSettings(false); }
  });
  $('#set-font').addEventListener('change', (e) => {
    if (settings) { settings.font = e.target.value; applySettings(); persistSettings(false); }
  });
  $('#set-mascot').addEventListener('change', (e) => {
    if (settings) { settings.mascot_enabled = e.target.checked; persistSettings(false); }
  });
  // Path choosers (python / piper voice): native dialog via the
  // dialog plugin; the text field stays editable as a fallback.
  const relDisplay = (abs) => {
    const root = (portableRoot || '').replace(/[\\/]+$/, '');
    return root && abs.startsWith(root)
      ? abs.slice(root.length).replace(/^[\\/]+/, '')
      : abs;
  };
  async function pickPath(filters) {
    try {
      const picked = await invoke('plugin:dialog|open', {
        options: { multiple: false, directory: false, filters },
      });
      if (!picked) return null;
      return typeof picked === 'string' ? picked : picked.path || null;
    } catch (e) {
      toast(`File picker unavailable (${e}) — type or paste the path instead.`, true);
      return null;
    }
  }
  $('#btn-pick-python').addEventListener('click', async () => {
    const picked = await pickPath([{ name: 'Python executable', extensions: ['exe'] }]);
    if (picked && settings) {
      const rel = relDisplay(picked);
      $('#set-python').value = rel;
      settings.python_path = rel;
      persistSettings(false);
      toast(`Python: ${rel}`);
    }
  });
  $('#btn-reset-python').addEventListener('click', () => {
    $('#set-python').value = '';
    if (settings) { settings.python_path = ''; persistSettings(false); }
    toast(bootPythonPath ? `Python auto: ${bootPythonPath}` : 'Python auto (bundled if present, else PATH).');
  });
  $('#btn-pick-piper').addEventListener('click', async () => {
    const picked = await pickPath([{ name: 'Piper voice', extensions: ['onnx'] }]);
    if (picked && settings) {
      const rel = relDisplay(picked);
      $('#set-tts-voice').value = rel;
      settings.tts_voice = rel;
      persistSettings(false);
      toast(`Piper voice: ${rel}`);
    }
  });
  // Manual edits to path fields persist too (debounced autosave).
  $('#set-python').addEventListener('input', (e) => {
    if (settings) { settings.python_path = e.target.value.trim(); persistSoon(); }
  });
  $('#set-tts-voice').addEventListener('input', (e) => {
    if (settings) { settings.tts_voice = e.target.value.trim(); persistSoon(); }
  });
  // External links (e.g. Google Cloud Console) open in the system browser.
  $$('#settings-panel a[target="_blank"]').forEach((a) => {
    a.addEventListener('click', (e) => {
      e.preventDefault();
      invoke('open_url', { url: a.href }).catch(() => {});
    });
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
    applySettings();
    await persistSettings(true); // panel stays open — autosave keeps it in sync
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

  // GitHub login: backend streams `gh auth login --web`, copies the
  // device code when it appears and opens the device page itself.
  // Poll status until done/failed.
  $('#btn-gh-login').addEventListener('click', async () => {
    const st = $('#gh-login-status');
    st.textContent = 'Starting GitHub sign-in…';
    try {
      await invoke('gh_login');
    } catch (e) {
      st.textContent = String(e);
      toast(String(e), true);
      return;
    }
    const timer = setInterval(async () => {
      let p;
      try {
        p = await invoke('gh_login_poll');
      } catch {
        return;
      }
      if (p.phase === 'running') {
        st.textContent = p.code
          ? `Code ${p.code} copied to your clipboard — approve it in the browser window that just opened (${p.url || 'github.com/login/device'}).`
          : 'Waiting for GitHub device code…';
      } else if (p.phase === 'done') {
        clearInterval(timer);
        ghAuthed = true;
        st.textContent = p.message || 'GitHub CLI authenticated.';
        $('#gh-banner').hidden = true;
        toast('GitHub CLI authenticated.');
      } else if (p.phase === 'failed') {
        clearInterval(timer);
        st.textContent = p.message || 'GitHub login failed.';
        toast(st.textContent, true);
      }
    }, 1500);
  });

  $('#btn-draft-later').addEventListener('click', () => {
    $('#draft-modal').hidden = true;
  });

  // Data-transfer wizard wiring
  $('#btn-transfer-open').addEventListener('click', () => openTransferWizard('settings'));
  $('#set-transfer-prompt').addEventListener('change', (e) => {
    if (settings) { settings.transfer_prompt = e.target.checked; persistSettings(false); }
  });
  $('#btn-transfer-fresh').addEventListener('click', () => {
    $('#transfer-modal').hidden = true;
  });
  $('#btn-transfer-browse').addEventListener('click', transferBrowse);
  $('#btn-transfer-back').addEventListener('click', () => showTransferStep('choose'));
  $('#btn-transfer-copy').addEventListener('click', transferStartCopy);
  $('#btn-transfer-close-progress').addEventListener('click', () => {
    $('#transfer-modal').hidden = true;
  });
  $('#btn-transfer-done').addEventListener('click', async () => {
    $('#transfer-modal').hidden = true;
    await reloadAfterTransfer();
    if (transferMode === 'first') offerDraftsOnStartup();
    else toast('Import complete — settings, posts and drafts are loaded.');
  });

  resetEditor();
  if (boot.firstRun && settings.transfer_prompt !== false) openTransferWizard('first');
  else offerDraftsOnStartup();
}

document.addEventListener('DOMContentLoaded', init);
