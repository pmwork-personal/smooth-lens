<p align="center"><img src=".github/assets/lens.png" width="128" alt="A folder of coloured glass"></p>

# Lens

The file manager of [Smooth Glass](https://github.com/pmwork-personal/smooth-glass), a shell for Windows 11 made of clear, bending glass. Its windows are black liquid glass too.
It is a modified version of [Arke](https://github.com/Koimsurai/Arke) by Koimsurai.

**With Smooth Glass,** one click there brings Lens, on its welcome screen or under *Settings → General → Folders*. Folders then open in Lens, Start finds files with it, and it takes
on the accent colour. **On its own** it works just as well: it needs neither Smooth Glass nor Arke.

**What Lens can do is the work of Arke:** tabs and two panes, fast search over the whole computer, previews, archives, network places, and much more; see
[what it has](docs/features.md). **What is different here:**

- **Black glass.** With the darkest shade, windows let through what is behind them, live, and bend it at their edges. Nothing is recorded.
- **It has its own name, folder, settings and updates**, so it can stand beside an installed Arke. Each opens folders only if you let it.

There is no version for Linux, and none for ARM.

## Getting it

Get `lens-<version>-setup.exe` from the [releases](https://github.com/pmwork-personal/smooth-lens/releases). It installs for your account, without administrator rights. The other
file there, without `setup`, runs from any folder; put a folder called `data` next to it, and it keeps everything in there.

**Windows will warn you** at the first start, as the files are not signed with a certificate. GitHub makes them from the code on this page, not somebody's computer. Lens looks for
updates by itself, and installs one only if it carries the signature of this project. It can be switched off in the settings.

## Questions and problems

Please [tell them here](https://github.com/pmwork-personal/smooth-lens/issues), and not to Arke: Lens is not made or supported by Koimsurai.

## Building

With Rust and the C++ tools of Visual Studio: `cargo build --release -p arke-app --bin lens`. Without Visual Studio, see `tools/build.sh`.
[SMOOTH.md](SMOOTH.md) lists every difference from Arke and how a new version of it comes in. The parts of the code keep the names Arke gave them.

## Licence

[AGPL-3.0](LICENSE). Copyright (C) 2026 Koimsurai, with the additional terms in [NOTICE](NOTICE). Changed since 27 December 2026 for Smooth Glass. The
glass comes from Smooth Glass, which is based on [Smooth](https://github.com/fursonek/smooth) by fursonek.
