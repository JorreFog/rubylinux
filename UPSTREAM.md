# Upstream baseline

- Project: https://github.com/RamazanKara/Rubylight (GPL-3.0-only)
- Pinned commit: `d254108894f367333c94cba839e2331cfdc2438d` (2026-12-22, "Skip device result forms in version checks and preserve maintainer labels")
- Submodules, vendored as plain files at their pinned commits:
  - `third-party/moonlight-common-c` `e80a786afedeaccff63e839e68c8f3d8a057c13d`
    (its own `nanors` submodule `a9b1636f9c98dbfdd0daeaf6982ccd24d1c30f29`)
  - `third-party/nanors` `19f07b513e924e471cadd141943c1ec4adc8d0e0`

Not imported: the Android app (`client/app`, except the files the Rust crates and tests read), `client/{fastlane,docs,site}`, the SDL
submodule under `client/protocol/vendor/sdl3-src`, `.github` and `.signpath` (upstream's CI,
release and issue automation), and `.mcp.json`. Upstream's README is `docs/upstream-README.md`.

The first import commit is unmodified upstream source, so
`git diff <import-commit> -- <path>` shows exactly what the Linux port changed.
