# This folder: a part of LightCraft

negconvert is built on [LightCraft](https://github.com/storytold/lightcraft) (Copyright (c) 2026 ArtCraft Team and the LightCraft
contributors, MIT OR Apache-2.0: `LICENSE-MIT`, `LICENSE-APACHE`, and their `NOTICE`, all copied here from LightCraft).

This folder holds **only the 13 LightCraft crates that negconvert needs** (what it depends on, and what those depend on):
`codecs`, `color`, `develop`, `film`, `geom`, `inpaint`, `lensdb`, `meta`, `pipeline`, `raster`, `raw`, `scenes`, `testkit`
(in `crates/`). They are copied unchanged from LightCraft's `main` branch at commit
`041c8db2f7d5fead62d012909ebf06e87b5a289e` (20 November 2026). Its `Cargo.toml` still says version 0.21.1; this is not the tag v0.21.1.

What differs from LightCraft:

- `Cargo.toml` is LightCraft's, with one change: `members` no longer lists `xtask` (it is not part of this subset).
- `Cargo.lock` is LightCraft's, updated by Cargo for negconvert's extra dependencies and for the missing crates.
- The rest of LightCraft (the other crates, the app, `docs/`, `assets/` and its brand files) is not here. Get it from the link above.

`apps/negconvert` and `apps/negconvert-gui` are made by `../build.sh` from the sources in the root of this repository; they are not kept here.
