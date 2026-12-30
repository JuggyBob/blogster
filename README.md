# Blogster

A fully portable Rust + Tauri desktop app for writing, publishing and
promoting posts on a static GitHub Pages journal site.

Everything the app needs lives **beside the exe** — settings, post
archive, staging files and bundled tools. Nothing is written to
`%LOCALAPPDATA%`, the registry, or any OS keyring, so you can carry
the folder to any Windows PC and post from anywhere.

## Features

- **Editor** — title, hero/gallery images, tags with recent-tag chips,
  Quick Description with a live 280-character X counter (description +
  hashtags + link), optional link, Markdown toolbar + floating
  selection toolbar, paste/drop images inline
- **Publishing** — images auto-convert to compressed WebP (max 1600px)
  into the site repo, originals stay in `temp/<slug>/`, frontmatter
  post written and pushed via the bundled GitHub CLI
- **X handoff** — new posts copy the exact post text to the clipboard
  and open X compose prefilled, with the originals folder opened in
  Explorer for drag-and-drop (no posting bot, no API cost)
- **Shorts generation** — background render of a 1080×1920 video:
  description as TTS script, karaoke subtitles (white → yellow active
  word with pop, thick black outline), blurred hero background with
  center-expand reveal cycling the hero images, optional mascot
  overlay swapping per sentence
- **Journal management** — sidebar search/sort/tag filter, site-style
  preview, edit (skips X/video), delete (site repo + local data only)

## Get the Windows build (no local install needed)

Builds run on GitHub Actions (`windows-latest`), manual trigger only:

1. Open this repo's **Actions** tab
2. Pick **Build Windows portable** → **Run workflow**
3. When it finishes, download the **`Blogster-Windows-portable`**
   artifact from the run summary and unzip it

Or build locally (Windows): install Rust, then

```powershell
cargo install tauri-cli --locked
npm ci
npm run tauri build -- --no-bundle
```

## First run setup

The portable folder looks like this — create/copy what's missing:

```
Blogster.exe
bin/            gh.exe, git, ffmpeg.exe, piper/  (see bin/README.md)
settings/       config.json (created on first launch)
data/           local post archive (created/used by the app)
temp/<slug>/    originals + generated short.mp4
assets/mascot/  transparent PNG poses for videos
site-repo/      clone of your site repo (or set its path in Settings)
```

1. Drop `gh.exe` (and optionally git/ffmpeg/Piper) into `bin/`
2. Clone your site into `site-repo/`:
   `gh repo clone <you>/<your-site-repo> site-repo`
3. Run `Blogster.exe` and use the in-app **Sign in to GitHub** button
   (`gh auth login`, browser device flow)
4. (Optional) add mascot poses to `assets/mascot/`

Requires the WebView2 runtime (built into Windows 11).

## Development

- `crates/core/` — all logic (validation, store, publish pipeline,
  video planning), platform-independent and unit-tested:
  `cargo test -p blogster-core`
- `src-tauri/` — thin Tauri shell (commands only)
- `src/` — vanilla HTML/CSS/JS frontend (no bundler)
- `.github/workflows/build-windows.yml` — Windows portable build

## License

MIT
