# Blogster

Fully portable Rust + Tauri desktop app for writing, publishing and
promoting posts on the JuggyBob Journal (Astro site on GitHub Pages).

**Portability contract:** everything lives beside `Blogster.exe` —
`settings/`, `data/`, `temp/`, `assets/mascot/`, `bin/`, and the site
repo clone (`site-repo/`). Nothing is read from or written to
`%LOCALAPPDATA%`, `%APPDATA%`, or the registry. Copy the folder to /
run it from any Windows PC (WebView2 runtime is built into Windows 11;
older systems may need the WebView2 runtime installed once).

> Proprietary, local project. Not published on GitHub.

## The app

- **Home:** live greeting + analog clock with Roman numerals, Post blog button.
- **Sidebar:** search (title/content), date sort, tag filter, post list,
  collapsible, settings gear pinned at the bottom.
- **Preview:** site-style article preview, gallery, trash (confirmation
  modal; deletes site repo + `data/` only — never X/YouTube) and pen
  (edit; updates skip X handoff + video).
- **Settings:** theme (Light/Dark/Follow System), accent presets +
  custom picker, font selector (Poppins default + 20 stacks), mascot
  toggle, plus portable paths/tool settings.
- **Editor:** title, multi-image hero picker (first = cover, each with
  alt/caption), tags with recent-tag chips, Quick Description with a
  live X counter, optional link, Markdown toolbar + floating selection
  toolbar, paste/drop images inline.
- **Publishing:** images → compressed WebP (max 1600px) into the site
  repo; originals kept in `temp/<slug>/`; frontmatter Markdown written
  into the site repo; commit + push via bundled `gh`/git. Site-side
  schema enforces Quick Description + hashtags ≤ 280 chars.
- **X handoff (new posts):** copies the exact post text
  (description / hashtags / link) to the clipboard, opens the X
  compose intent in your browser, and opens `temp/<slug>/` in Explorer
  so originals can be dragged onto the post. No bot, no API cost.
- **Shorts (new posts, background):** description as the spoken script
  (+ mandatory closing sentence), TTS with word timings (Piper offline
  or Edge neural), karaoke ASS subtitles (white → yellow active word
  with pop scale, thick black outline), blurred-drifting hero
  background with center-expand reveal cycling the hero images, mascot
  poses swapping per sentence. Output: `temp/<slug>/short.mp4`
  (1080×1920). The video description (X text + article URL) is saved
  on the post record.

## Build (Windows)

Prerequisites: Rust (https://rustup.rs), then the Tauri CLI:

```powershell
cargo install tauri-cli --locked
./build-portable.ps1
```

This produces `portable/Blogster.exe` plus the portable folder
skeleton. Then:

1. Copy tools into `portable/bin/` — see `bin/README.md`
   (`gh.exe`, git, `ffmpeg.exe`, optional Piper + voice).
2. Clone the site: `gh repo clone JuggyBob/juggybob.github.io site-repo`
   inside the portable folder (or set "Site repo path" in Settings).
3. Run `Blogster.exe`. On first launch it checks `gh auth status`;
   if needed, use the in-app **Sign in to GitHub** button
   (device-code flow in your browser).
4. Add mascot poses (transparent PNGs) to `assets/mascot/`.

## Layout

```
Blogster.exe
bin/            gh, git, ffmpeg, piper (portable tools)
settings/       config.json (theme/accent/font/tags/tools)
data/           <slug>.json + <slug>.md for every post (offline archive)
temp/<slug>/    original hero images, script, subs, short.mp4
assets/mascot/  transparent PNG poses
site-repo/      local clone of juggybob.github.io (default path)
```

## Development

- `crates/core` — all logic (validation, store, publish pipeline,
  video planning). Platform-independent, unit-tested:
  `cargo test -p blogster-core`
- `src-tauri/` — thin Tauri shell (commands only).
- `src/` — vanilla HTML/CSS/JS frontend (no bundler, no npm deps).
  Open `src/index.html` logic in the Tauri webview; the Rust side is
  called via `window.__TAURI__.core.invoke(...)`.

The sandbox this was authored in is Linux: the core is fully tested
there (`cargo test`, `cargo check -p blogster` with GTK/WebKit dev
libs), but the final Windows `.exe` build happens on your PC via
`build-portable.ps1`. If the first Windows build surfaces an error,
send the log — the shell code is small and the fix will be too.
