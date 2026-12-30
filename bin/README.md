# bin/ — portable tools

Blogster looks for tools here first, then falls back to your PATH.
Everything stays beside Blogster.exe so the whole folder can move to
any PC/USB stick.

Expected layout (Windows):

```
bin/
  gh.exe              GitHub CLI (for git push authentication)
  git.exe             (or a portable Git folder: bin/git/cmd/git.exe)
  ffmpeg.exe          image→WebP conversion + Short rendering
  ffprobe.exe         (optional; duration probing falls back to ffmpeg)
  piper/
    piper.exe         Piper TTS (offline voice)
    voices/
      en_US-lessac-medium.onnx
      en_US-lessac-medium.onnx.json
```

Notes:
- `gh` is not bundled by default because it must be *your* signed-in
  copy. Download the Windows build from https://cli.github.com and
  drop `gh.exe` here. First launch: Blogster offers an in-app
  "Sign in to GitHub" step (`gh auth login`).
- Git: a full PortableGit folder works best (`bin/git/cmd/git.exe` is
  found automatically). If neither is present, Blogster falls back to
  a `git` on PATH; commits work locally but push needs credentials.
- ffmpeg: any recent static Windows build (e.g. from gyan.dev builds).
- Piper: get `piper.exe` from the piper project releases and a voice
  `.onnx` (+ its `.json`) from the piper voices repo. Without Piper,
  Blogster falls back to Edge neural TTS via Python
  (`pip install edge-tts`, set the Python path in Settings).
