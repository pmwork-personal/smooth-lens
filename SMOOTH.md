# What is different from Arke

This is a modified version of [Arke](https://github.com/Koimsurai/Arke), Copyright (C) 2026 Koimsurai, under AGPL-3.0. It is changed for
Smooth Glass since 2026-12-27, and is not made or supported by Koimsurai (see TRADEMARK.md).

- **Pure black is black glass.** The live glass of Smooth Glass is a layer right under Arke's own in the same window. `crates/glass` makes it on a
  thread of its own; `third_party/gpui-pre-windows/src/glass.rs` puts it there. `crates/ui/src/theme.rs` paints nothing over it. With the solid
  background, pure black is solid as before.
- **The accent colour of Smooth Glass**, while that runs (`tell_smooth` and `smooth_says` in `crates/platform/src/windows.rs`).
- `third_party/smooth` is taken from Smooth Glass with `tools/smooth.sh` (MIT or Apache-2.0); `crates/glass/src/behind.rs` and `screens.rs` come
  from there as well (GPL-3.0).
- `tools/build.sh` builds without the tools of Microsoft. A build of one's own has no updater, only one from `cargo xtask build`.

- **It is called Lens**, with a logo of its own (`crates/app/assets/brand/lens*`, drawn by `tools/logo`: `shapes.py`,
  then `glass.cpp` built and run as `glass A 1178 300 A.f32 1`, then `icon.py`). `crates/app/name.rs` puts the name into the interface
  texts while building, so `crates/app/locales` stay as Arke has them; `tools/name.py` does it in the two small text files of `crates/core` and
  `crates/remote`. The About page says whose program it comes from. At its start it renames its shortcuts
  from before (`rename_shortcut` in `crates/platform/src/windows/app_id.rs`).
- **It is a program of its own for Windows:** `lens.exe`, the folders `Smooth Lens` ("Lens" alone belongs to another program), the ID
  `SmoothGlass.Lens`, COM class, pipes, search service, passwords and the entry in the list of apps. So it can stand beside an installed Arke. The
  classes and messages of its windows are still those of Arke, as tools talk to it by them, and Smooth Glass knows both.
- **Links, reports and updates** go to `pmwork-personal/smooth-lens` (`HOME` in `crates/app/src/build_info.rs`, `release.toml`), never to Arke. There is no
  address to write to. **An update is only taken with a signature:** the public half of its key is in `crates/app/src/update_sig.rs`, the secret half in the secrets of
  the repository (`MINISIGN_SECRET_KEY`). `tools/key` has made it. A new key needs a release that knows both.
- `.github` has checks and releases of its own, for Windows on x64 only. The READMEs in other languages and what was about helping Arke are gone.

## A release of Lens

The version in `Cargo.toml` (and twice in `Cargo.lock`) is the year, the month and a number, as with Smooth Glass. A section for it goes to the top of the three changelogs, in the
form of the others. A tag `v<version>` on the published commit builds, tests and signs everything, and leaves a draft on GitHub. It is public once somebody publishes that.
There is nothing for Linux in it: the `install.sh` of Arke would install Arke.

## A new release of Arke

Merge its tag into this branch (first `python tools/name.py --back` and commit, afterwards `python tools/name.py` and commit; the merge is called "Arke <version>", which that script looks for), look at the files above, run the tests of `arke-ui` and `arke-glass`, and build. The tests of `arke-platform` and
`arke-app` work with the real Windows (Recycle Bin, questions on the screen): not on a computer somebody is using.
