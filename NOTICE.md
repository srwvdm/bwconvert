# Third-party material, and where things come from

negconvert itself is licensed under MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`), like LightCraft.
It is built on LightCraft. This file lists what it uses, what it re-implements, what it only looked at, and the trademarks
that are named. (The [README](README.md) has the short version.)

## Built on

LightCraft is partly included (the folder `lightcraft/`, see below); the rest is fetched when you build (`./build.sh`). Everything keeps its own licence.

- **LightCraft**, https://github.com/storytold/lightcraft, the state of its `main` branch at commit `041c8db2f7d5fead62d012909ebf06e87b5a289e` (20 November 2026; the version number in its `Cargo.toml` still says 0.21.1, so this is not the tag v0.21.1).
  Copyright (c) 2026 ArtCraft Team and the LightCraft contributors. MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE` in LightCraft).
  negconvert uses its crates for film conversion, RAW reading, lens database, development, geometry, rasters, inpainting, colour,
  metadata and the TIFF writer. negconvert is added to a LightCraft checkout as two apps (`apps/negconvert`, `apps/negconvert-gui`);
  LightCraft's own sources are not changed. The ArtCraft name and logos are LightCraft's trademarks and are not used here.
  LightCraft has its own `NOTICE` for the material it contains.
- **egui / eframe**: LightCraft's workspace pins the whole egui family to its own fork, https://github.com/storytold/egui (commit `6d518fc799681571963842f95b55a6b68431b15a`), through `[patch.crates-io]` in `lightcraft/Cargo.toml`. Cargo fetches it; MIT OR Apache-2.0 like upstream egui.
- **craft-libs** (`craft-psd`, the PSD writer), https://github.com/storytold/craft-libs, MIT OR Apache-2.0, at the revision that LightCraft's `Cargo.lock` pins.
- **rfd**, **serde**, **serde_json**, **jpeg-encoder**, **zune-jpeg** and the other Rust crates in the dependency tree: from crates.io, under their own licences.
- **Exiv2** (https://exiv2.org) through **gexiv2**, both GPL-2.0-or-later: loaded at run time if the computer has them, to read lens and exposure from the makers' own notes in a raw. Optional, not distributed here and not linked at build time.
- **Camera colour matrices** (`MATRICES` in `digitaal.rs`, ten cameras): the XYZ-to-camera matrices that Adobe publishes in its DNG converter. Checked against DNGs that Adobe's converter made of the author's own photos; where there was no such DNG taken from the camera definitions of rawler (https://github.com/dnglab/dnglab, LGPL-2.1), as used by RapidRAW. darktable uses the same matrices. No code of these programs is used.
- **lensfun** lens profiles: read at run time from the files LightCraft uses (or `NEGCONVERT_LENSFUN_DIR`). Not distributed here; the lensfun database has its own licence (CC BY-SA 3.0).

## Re-implemented here, after LightCraft

Some files follow the algorithms of LightCraft, with the same maths, written again for negconvert's different setting (a finished
16-bit picture instead of scene-linear light). LightCraft is MIT OR Apache-2.0, and its notice applies to what follows it:

> Copyright (c) 2026 ArtCraft Team and the LightCraft contributors

- `effects.rs`: Haze (LightCraft's *Dehaze*), Texture and Clarity.
- `dust.rs`: the dust-spot detector follows LightCraft's *Find Dust Spots*; the repair uses LightCraft's inpainting crate.

## Written for negconvert

- The **Multigrade paper model** (`paper.rs`) uses the numbers published in Ilford's technical data sheet for MULTIGRADE IV RC (the ISO R range per grade, and the exposure ranges that fit them) and the definition of the range R in ISO 6846. The code is the author's.
- **Zones** (`zones.rs`): the zone system of Ansel Adams and Fred Archer, as a way of reading tones. The code is the author's.
- **Light field / flat field** (`flatfield.rs`): written for negconvert from the general principle (a photo of the light alone, smoothed, gives a gain map; the scan is multiplied with it). The measurement of the falloff, the window geometry, the optional keystone correction (a projective map about the middle of the window, worked out from the edge angles) and the file format are the author's own. NegPy (GPL-3.0) has a flat-field feature, which was looked at for the idea only; none of its code, structure or constants is used.
- **Channel equalising** (`mono.rs`), **scan check** (`scancheck.rs`) and the **colour profile in the files** (`icc.rs`): written for negconvert. The channel ratios are estimated from the picture itself; the scan check compares the film base with the sensor's full scale; the ICC profiles (version 2.1, a matrix/curve profile for sRGB and a grey one on the same curve) are made from the specification, with the sRGB primaries of IEC 61966-2-1 adapted to D50. NegPy's documentation was read for ideas about what improves a picture (no code, structure or constants of it is used). The Valoi easy120 was looked at from its public product pages only, for the advice about light fields.
- **Sky finder** (`sky.rs`), **Burn & Dodge** (`dodge.rs`), **copying** (`copy.rs`), **detail** (`detail.rs`), **highlight and shadow recovery** (`recovery.rs`), **lens use** (`lens.rs`), the retouch tools, the export, the help pages and the windows are written for negconvert.
- The **dust model** (`dustmodel.json`, used by `dustclass.rs`) is a forest of decision trees that the author trained with scikit-learn (`tools/stof-test`) on candidate spots judged by eye on the author's own scans. The file holds numbers only: no pictures and no weights from anyone else's model. `testdata/dustmodel_fixture.*` holds four patches and the scores the Python program gave them, to test that the Rust version agrees.
- The **icon** (`icon/`) is drawn by the author's script `icon/make_icon.py`, after a photograph of a Nikon F2 Photomic.
- The help text (`help/bouw_help.py`, and the pages made from it) is written for negconvert.
- The code was written by the author together with Claude Code (Anthropic).

## Looked at, nothing used

These were read or compared for ideas only. No code, data, curves or model weights are used from them.

- **Negative Lab Pro**, **NegaDoctor**: LightCraft's film tool follows the Edit screen of Negative Lab Pro; negconvert's README compares behaviour.
- **NegPy**, https://github.com/marcinz606/NegPy (GPL-3.0).
- **RapidRAW**, https://github.com/CyberTimon/RapidRAW (AGPL-3.0): looked at for how its black-and-white mode is set up, with a filter as a mix of red, green and blue and a slider per colour that can also be dragged on the photo. The colour filters in `digitaal.rs` are written for negconvert; no code or constants of it are used.
- **Spotless-Film**, https://github.com/yahyarahhawi/Spotless-Film (all rights reserved: nothing of it can be used).
- **darktable**: output was compared with it (and DNG files opened in it); it is not a dependency.

## Trademarks

Ilford and Multigrade are trademarks of HARMAN technology Limited. Nikon, Nikkor and Photomic are trademarks of Nikon Corporation.
Photoshop and PSD are Adobe's. LightCraft and ArtCraft belong to the ArtCraft Team. Negative Lab Pro, NegaDoctor, NegPy,
Spotless-Film and darktable are named for comparison. negconvert is not affiliated with or endorsed by any of them.

## Inter

The text on a contact sheet is set in Inter (`contactvel-letter.ttf`), by The Inter Project Authors, under the SIL Open Font License 1.1
(https://github.com/rsms/inter).
