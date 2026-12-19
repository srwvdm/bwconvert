# BWConvert

**English** · [Nederlands](#nederlands)

Makes **black-and-white** pictures from scanned film negatives and from digital photos (camera raws). A negative is found, straightened
and converted with a model of graded (Multigrade) paper; a digital photo first becomes a soft negative and then goes through the same
paper. You can retouch, burn and dodge, make a contact sheet to print, and write a 16-bit PSD, TIFF, DNG or JPG.
Two programs with the same core: `bwconvert` (command line) and `bwconvert-gui` (window, in Dutch or English). BWConvert was called
negconvert until December 2026.

> **Black and white only.** There is no colour output; for colour negatives, use a program made for them, such as NegPy.

## Status

- A young project by one person, in daily use for black-and-white film. Expect rough edges.
- Developed and tested on **Linux** (Wayland and X11). Other systems are untested.
- The tests (`cargo test`) cover the core and the window logic; the pictures themselves have been judged by eye on real scans.

## What it does

- **Light field (flat field)**: corrects the unevenness of the light box and the lens' vignetting with a photo of the light alone (any new photo can become a new light field), and measures how much the light falls off, the lens distortion and the camera's position from it.
- **Frame**: finds the frame (film edge or holder opening) and the tilt by itself; you can correct it by hand. Strips of two negatives, mirroring and rotating, the film format (135, 6x4.5, 6x6, 6x7, 4x5, 6x9).
- **Conversion** with a **Multigrade paper model** (grades 00 to 5, after Ilford's numbers): black (the clear film base) and white are fixed for the whole film, and grade and brightness can be proposed per negative for the whole film. The sky is left out when the middle tone is chosen.
- **Black-and-white film as silver**: once the film base is taken away, the three colour channels of a silver negative show the same picture; BWConvert makes them agree, so the result is exactly neutral in colour too and about 11 % quieter. It also checks the exposure of the scan against the sensor's full scale and says what to change, and whether the scan is in focus (the width of its sharpest edges; `bwconvert scancontrole`).
- **Digital photos**: per folder film or digital. White balance (also measured on something grey), color filters, or only the red, green or blue pixels of the Bayer sensor for a real filter on the lens.
- **Contact sheet**: all pictures of a film side by side on an A4 or A3 PDF to print.
- **Adjust**: tone curve, zones (0 to X), clipping warnings, haze, texture, clarity, local contrast and sharpening.
- **Retouch**: dust, hairs and scratches, automatically (with a small learned model to tell dust from picture) or by hand (remove, heal, clone); dust on the sensor can be looked for in the whole film.
- **Burn & Dodge**: selections drawn on the picture (or the sky found automatically) that get more or less light, another grade, or their own zones.
- **Copy** settings to the rest of the film, **export** to PSD (with layers), TIFF, DNG or JPG, one negative or the whole film.
- Every tab has its own explanation in the built-in help (**Help**, top right, or **F1**), in Dutch and English. It opens as web pages in your browser and works offline.

## Where everything comes from

BWConvert is built on [**LightCraft**](https://github.com/storytold/lightcraft) (MIT OR Apache-2.0); most of what is underneath is theirs.
The details, with licences, are in [NOTICE.md](NOTICE.md).

| Part | Comes from |
|---|---|
| Negative conversion, RAW reading, lens correction, geometry, inpainting, TIFF writing | **LightCraft** (ArtCraft Team and the LightCraft contributors), MIT OR Apache-2.0. The 13 LightCraft crates that BWConvert needs are in [`lightcraft/`](lightcraft), unchanged (LightCraft's `main` at commit `041c8db`, 20 Nov 2026). BWConvert is two extra apps (`apps/negconvert`, `apps/negconvert-gui`) built next to them. |
| Haze, Texture, Clarity; the dust-spot detector | Re-implemented here after LightCraft's *Dehaze*, *Texture*, *Clarity* and *Find Dust Spots* (same maths), see [NOTICE.md](NOTICE.md). |
| PSD writer | `craft-psd` from [craft-libs](https://github.com/storytold/craft-libs) (MIT OR Apache-2.0), fetched by Cargo. |
| Window, file dialog | [egui / eframe](https://github.com/emilk/egui) (LightCraft's fork [storytold/egui](https://github.com/storytold/egui), fetched by Cargo) and `rfd`, through LightCraft's workspace. |
| Lens profiles | The [lensfun](https://lensfun.github.io/) files that LightCraft uses, read at run time; **not included** here. |
| Channel equalising (`mono.rs`), scan check (`scancheck.rs`), focus check (`focus.rs`), colour profile in the files (`icc.rs`) | **Written for BWConvert**, from the properties of silver, the sensor and the ICC specification (version 2.1); sRGB primaries after IEC 61966-2-1. No code or data from other programs. |
| Light field (flat field), `flatfield.rs` | **Written for BWConvert**, from the general principle of a flat-field correction (a photo of the light alone, smoothed, gives a gain map). No code from other programs. |
| Multigrade paper model, zones, sky finder, burn & dodge, retouch tools, copying, export, help | **Written for BWConvert.** The paper model uses the numbers in Ilford's MULTIGRADE IV RC data sheet (ISO R per grade) and the ISO 6846 definition of the range R. The zone system is Ansel Adams' and Fred Archer's idea. |
| Dust model (`dustmodel.json`) | **Trained by the author** with scikit-learn on candidate spots that the author judged by eye on their own scans. The file holds only decision-tree numbers, no pictures. The scripts are in [`tools/stof-test`](tools/stof-test); the Rust version is checked against the Python one by a test. |
| Icon | Drawn by the author (`icon/make_icon.py`): the outline of a Nikon F2 Photomic. |
| Written with | [Claude Code](https://claude.com/claude-code) (Anthropic), working with the author; the author tested everything on their own scans. |

Looked at for ideas (NegPy: that a flat field exists as a feature), but **no code, data or model weights are used** from: Negative Lab Pro, NegaDoctor, [NegPy](https://github.com/marcinz606/NegPy) (GPL-3.0) and
[Spotless-Film](https://github.com/yahyarahhawi/Spotless-Film) (all rights reserved). Output was compared with darktable's; darktable is not a dependency.

## Building

You need a Rust toolchain (1.95 or newer, as LightCraft asks), `git` and internet for the first build (Cargo fetches the other crates).

```bash
git clone https://github.com/srwvdm/negconvert.git
cd negconvert
./build.sh            # puts the sources into lightcraft/apps, tests, builds
```

The programs end up in `lightcraft/target/release/` (`bwconvert` and `bwconvert-gui`). The first build takes about a quarter of an
hour and 3 GB of disk. `./build.sh /path/to/lightcraft` uses a full LightCraft checkout instead of the bundled crates; `./build.sh --help` shows the other options.
For lens correction the program needs lensfun profile files, from LightCraft's configuration folder or from `NEGCONVERT_LENSFUN_DIR`.

## Use

```bash
bwconvert scan.dng               # a PSD in psd/ next to the file
bwconvert .                      # every DNG, ARW and RW2 in the folder
bwconvert-gui ~/film/roll_1      # the window, with a folder
```

The manual is [docs/handleiding.md](docs/handleiding.md) (Dutch, long); the explanation per tab is in the program (Help, or F1)
and in [`help/`](help). To change the help text, edit `help/bouw_help.py` and run it.

## License

Licensed under either of

- the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), or
- the MIT license ([LICENSE-MIT](LICENSE-MIT)),

at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in BWConvert by you,
as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
This holds for what is in this repository; LightCraft and the other things BWConvert is built on keep their own licences ([NOTICE.md](NOTICE.md)).

---

<a id="nederlands"></a>

# BWConvert (Nederlands)

[English](#bwconvert) · **Nederlands**

Maakt **zwart-witfoto's** van gescande filmnegatieven en van digitale opnames (camera-raw). Een negatief wordt gevonden, rechtgezet en
omgezet met een model van gradatiepapier (Multigrade); een digitale foto wordt eerst een zacht negatief en gaat dan door hetzelfde
papier. Je kunt retoucheren, doordrukken en tegenhouden, een contactvel maken om te printen, en een 16-bit PSD, TIFF, DNG of JPG schrijven.
Twee programma's met dezelfde kern: `bwconvert` (opdrachtregel) en `bwconvert-gui` (venster, in het Nederlands of Engels). BWConvert heette
tot december 2026 negconvert.

> **Alleen zwart-wit.** Er is geen kleuruitvoer; gebruik voor kleurennegatieven een programma dat daarvoor gemaakt is, zoals NegPy.

## Stand van zaken

- Een jong project van één persoon, dagelijks in gebruik voor zwart-wit film. Verwacht oneffenheden.
- Ontwikkeld en getest op **Linux** (Wayland en X11). Andere systemen zijn niet getest.
- De tests (`cargo test`) dekken de kern en de logica van het venster; de beelden zelf zijn met het oog beoordeeld op echte scans.

## Wat het doet

- **Kader**: vindt het kader (filmrand of houderopening) en de kanteling zelf; je kunt het met de hand verbeteren. Stroken van twee negatieven, spiegelen en draaien, het filmformaat (135, 6x4,5, 6x6, 6x7, 4x5, 6x9).
- **Conversie** met een **Multigrade-papiermodel** (gradatie 00 tot 5, naar de getallen van Ilford): zwart (de blanke filmbasis) en wit liggen vast voor de hele film, en gradatie en helderheid kunnen per negatief voor de hele film worden voorgesteld. De lucht telt niet mee bij het kiezen van de middentoon.
- **Zwart-wit film als zilver**: na aftrek van de filmbasis laten de drie kleurkanalen van een zilvernegatief hetzelfde beeld zien; BWConvert maakt ze gelijk, zodat het resultaat ook in kleur zuiver neutraal is en ongeveer 11 % rustiger. Het controleert ook de belichting van de scan tegen de volle schaal van de sensor en zegt wat je kunt veranderen, en of de scan scherp is (hoe breed de scherpste randen zijn; `bwconvert scancontrole`).
- **Digitale foto's**: per map film of digitaal. Witbalans (ook te meten op iets grijs), kleurfilters, of alleen de rode, groene of blauwe pixels van de Bayer-sensor voor een echt filter voor de lens.
- **Contactvel**: alle foto's van een film naast elkaar op een A4 of A3, als PDF om te printen.
- **Adjust**: tooncurve, zones (0 tot X), clippingwaarschuwingen, haze, texture, clarity, lokaal contrast en verscherpen.
- **Retouch**: stof, haren en krassen, automatisch (met een klein aangeleerd model dat stof van beeld onderscheidt) of met de hand (verwijderen, heal, clone); stof op de sensor kun je in de hele film laten zoeken.
- **Burn & Dodge**: selecties die je op het beeld tekent (of de lucht, automatisch gevonden) die meer of minder licht krijgen, een andere gradatie, of eigen zones.
- Instellingen **kopiëren** naar de rest van de film, **exporteren** naar PSD (met lagen), TIFF, DNG of JPG, voor één negatief of de hele film.
- Elk tabblad heeft uitleg in de ingebouwde help (**Help** rechtsboven, of **F1**), in het Nederlands en Engels. Die opent als webpagina's in je browser en werkt zonder internet.

## Waar alles vandaan komt

BWConvert is gebouwd op [**LightCraft**](https://github.com/storytold/lightcraft) (MIT OR Apache-2.0); het meeste van wat eronder zit is van hen.
De details, met licenties, staan in [NOTICE.md](NOTICE.md).

| Onderdeel | Komt van |
|---|---|
| Negatief omzetten, RAW lezen, lenscorrectie, geometrie, inpainting, TIFF schrijven | **LightCraft** (ArtCraft Team en de LightCraft-bijdragers), MIT OR Apache-2.0. De 13 LightCraft-crates die BWConvert nodig heeft staan ongewijzigd in [`lightcraft/`](lightcraft) (LightCrafts `main` op commit `041c8db`, 20 nov 2026). BWConvert is twee extra programma's (`apps/negconvert`, `apps/negconvert-gui`) die ernaast gebouwd worden. |
| Haze, Texture, Clarity; de stofvlekkendetector | Hier opnieuw gemaakt naar LightCrafts *Dehaze*, *Texture*, *Clarity* en *Find Dust Spots* (dezelfde rekenregels), zie [NOTICE.md](NOTICE.md). |
| PSD schrijven | `craft-psd` uit [craft-libs](https://github.com/storytold/craft-libs) (MIT OR Apache-2.0), door Cargo opgehaald. |
| Venster, bestandskiezer | [egui / eframe](https://github.com/emilk/egui) (LightCrafts fork [storytold/egui](https://github.com/storytold/egui), door Cargo opgehaald) en `rfd`, via de workspace van LightCraft. |
| Lensprofielen | De [lensfun](https://lensfun.github.io/)-bestanden die LightCraft gebruikt, tijdens het draaien gelezen; **niet meegeleverd**. |
| Kanalen gelijktrekken (`mono.rs`), scancontrole (`scancheck.rs`), scherptecontrole (`focus.rs`), kleurprofiel in de bestanden (`icc.rs`) | **Voor BWConvert geschreven**, uit de eigenschappen van zilver, de sensor en de ICC-specificatie (versie 2.1); sRGB-primaire kleuren volgens IEC 61966-2-1. Geen code of gegevens van andere programma's. |
| Multigrade-papiermodel, zones, luchtzoeker, burn & dodge, retouchgereedschap, kopiëren, export, help | **Voor BWConvert geschreven.** Het papiermodel gebruikt de getallen uit het gegevensblad van Ilford MULTIGRADE IV RC (ISO R per gradatie) en de ISO 6846-definitie van het bereik R. Het zonesysteem is een idee van Ansel Adams en Fred Archer. |
| Stofmodel (`dustmodel.json`) | **Door de maker aangeleerd** met scikit-learn op kandidaat-plekjes die hij met het oog heeft beoordeeld op zijn eigen scans. Het bestand bevat alleen getallen van beslisbomen, geen beelden. De scripts staan in [`tools/stof-test`](tools/stof-test); de Rust-versie wordt door een test met de Python-versie vergeleken. |
| Icoon | Getekend door de maker (`icon/make_icon.py`): de omtrek van een Nikon F2 Photomic. |
| Geschreven met | [Claude Code](https://claude.com/claude-code) (Anthropic), samen met de maker; de maker testte alles op eigen scans. |

Bekeken voor ideeën, maar **er wordt geen code, data of modelgewicht gebruikt** van: Negative Lab Pro, NegaDoctor, [NegPy](https://github.com/marcinz606/NegPy) (GPL-3.0) en
[Spotless-Film](https://github.com/yahyarahhawi/Spotless-Film) (alle rechten voorbehouden). De uitvoer is vergeleken met die van darktable; darktable is geen afhankelijkheid.

## Bouwen

Je hebt een Rust-toolchain (1.95 of nieuwer, zoals LightCraft vraagt), `git` en internet voor de eerste bouw nodig (Cargo haalt de overige crates op).

```bash
git clone https://github.com/srwvdm/negconvert.git
cd negconvert
./build.sh            # zet de bron in lightcraft/apps, test, bouwt
```

De programma's komen in `lightcraft/target/release/` (`bwconvert` en `bwconvert-gui`). De eerste bouw duurt ongeveer een kwartier en
neemt 3 GB schijfruimte. `./build.sh /pad/naar/lightcraft` gebruikt een volledige LightCraft-checkout in plaats van de meegeleverde crates; `./build.sh --help` toont de andere opties.
Voor lenscorrectie heeft het programma lensfun-profielbestanden nodig, uit de configuratiemap van LightCraft of uit `NEGCONVERT_LENSFUN_DIR`.

## Gebruik

```bash
bwconvert scan.dng               # een PSD in psd/ naast het bestand
bwconvert .                      # alle DNG, ARW en RW2 in de map
bwconvert-gui ~/film/rol_1       # het venster, met een map
```

De handleiding is [docs/handleiding.md](docs/handleiding.md) (Nederlands, uitgebreid); de uitleg per tabblad staat in het programma
(Help, of F1) en in [`help/`](help). Wil je de helptekst veranderen, pas dan `help/bouw_help.py` aan en draai het.

## Licentie

Onder een van beide licenties, naar keuze:

- de Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), of
- de MIT-licentie ([LICENSE-MIT](LICENSE-MIT)).

Tenzij je uitdrukkelijk anders zegt, valt elke bijdrage die je bewust aan BWConvert aanbiedt, in de zin van de Apache-2.0-licentie,
onder beide licenties, zonder aanvullende voorwaarden. Dit geldt voor wat in deze repository staat; LightCraft en de rest waarop BWConvert
gebouwd is houden hun eigen licenties ([NOTICE.md](NOTICE.md)).
