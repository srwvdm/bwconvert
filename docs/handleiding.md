# BWConvert: handleiding

> Dit is de uitgebreide handleiding (Nederlands), geschreven tijdens het ontwikkelen. Wat BWConvert is, **dat kleur nog niet werkt**,
> waar alles vandaan komt en hoe je het bouwt staat in de [README](../README.md). De uitleg per tabblad staat ook in het programma
> zelf (Help rechtsboven, of F1) en in `help/`.

Twee programma's met dezelfde kern: `bwconvert` (commando) en `bwconvert-gui` (venster).

Zet gescande negatieven (DNG, ARW of RW2) om naar een positief, zet ze recht, snijdt het kader uit, spiegelt ze
horizontaal en schrijft een 16-bit PSD. De conversie is de film-tool van LightCraft (`crates/film`, Rust).

```bash
bwconvert bestand.dng              # PSD in psd/ naast het bestand
bwconvert ./*.dng                  # meerdere bestanden; bestaande PSD's worden overgeslagen
bwconvert .                        # alle DNG, ARW en RW2 in de map
bwconvert strook.dng --right       # rechter negatief van een strook met twee negatieven
```

Opties: `--dust N` (automatisch stof verwijderen), `--noflip` (niet spiegelen), `--rotate90|180|270`, `--color` (RGB in plaats van grijs), `--preset NAAM`,
`--exposure X`, `--brightness X`, `--contrast X`, `--darks X`, `--out MAP`, `--force`.

## Sinds december 2026: BWConvert, ook voor digitale foto's

Het programma heet nu BWConvert (`bwconvert` en `bwconvert-gui`; de oude namen blijven werken) en doet ook digitale opnames:

* **Film of digitaal** kies je per map, bovenaan het tabblad *Film*. Bij digitaal leest het programma camera-raws (DNG, ARW, RW2, NEF, RAF, CR2,
  CRW, PEF), maakt van elke foto een zacht negatief (`digitaal.rs`) en stuurt dat door dezelfde omzetting als film: Multigrade, alle schuiven,
  zones, burn & dodge, retouch. Middengrijs van de camera komt net onder zone V, bij elke gradatie; contrast, belichting en schaduwen van de
  nulstand zijn geijkt tegen filmomzettingen (`digitaal.rs`: `GAMMA`, `DARKER`, `DARKS`).
* Op het tabblad **Adjust** (heette *Licht*) staan dan: Ontwikkeling, witbalans (met meten op iets grijs), waar het grijs uit komt (oog,
  panchromatisch, alleen de rode, groene of blauwe pixels) en kleurfilters (te kiezen op een kleurenwiel) en acht schuiven die één kleur lichter of donkerder maken.
* **Camera, lens en datum** komen bij digitaal uit de raws (`digitaal::shot_of`): op *Film*, onder de bestandsnaam van elke foto (met diafragma, tijd en ISO) en
  boven het contactvel. Wat onder *Zelf invullen* staat gaat voor. Wat in de eigen notities van de fabrikant staat (lens van Pentax en Nikon,
  belichting van een Panasonic of een oude Canon) komt van Exiv2, geladen als `libgexiv2.so.2` er is (`digitaal.rs`: `mod exiv2`).
* **Kleuren per camera**: een DNG brengt zijn eigen kleurmatrix mee; een ARW, NEF, RW2, RAF, PEF, CR2 of CRW krijgt Adobe's matrix van die camera
  uit `MATRICES` in `digitaal.rs`, zoals darktable en RapidRAW doen. Een nieuwe camera is daar één regel. Staat hij er niet, dan de gemeten
  matrix van LightCraft, als die er is.
* **Contactvel**: op *Export*, of `bwconvert contactvel MAP` (`contactvel.rs`). Een PDF op A4 of A3, 300 dpi.
* **Kleuruitvoer is eruit.** Wat hieronder nog over kleur staat (preset, *Kleur tonen*, `--color`) is geschiedenis.
* Op de opdrachtregel: `--digitaal`, `--ontwikkeling N`, `--witbalans camera|daglicht|bewolkt|schaduw|gloeilamp|tl|KELVIN[,TINT]`,
  `--grijs-uit oog|pan|rood|groen|blauw`, `--filter rood` (of geel, oranje, groen, blauw, of TINT,STERKTE), `--kleuren R,O,G,G,A,B,P,M`. Een map die in het venster op digitaal staat heeft `--digitaal` niet nodig.

## Venster (`bwconvert-gui`)

```bash
bwconvert-gui                 # kies zelf een map
bwconvert-gui ~/data/Negative/Map_3/Blad_53
```

* **Onderin** de filmstrip met alle negatieven van de map (pijltjes links/rechts wisselen); "klaar" = er staat al een PSD.
* **Midden** het omgezette resultaat van het gekozen negatief, met wat er gevonden is (kader, houderopening, kanteling).
* **Kader met de hand:** kies rechts **Hele scan (kader aanpassen)**. Het gevonden kader staat als oranje rechthoek op de
  scan: sleep binnenin om het te verplaatsen, een rand of hoek om het groter of kleiner te maken, en gebruik de
  schuif **Kanteling** om het recht te zetten. Kies daarna **Uitsnede** om het resultaat te zien; het negatief krijgt
  het label "kader" in de filmstrip. **Automatisch kader terug** zet het weer op wat het programma vond. Het kader
  hoort bij één negatief en wordt standaard niet gekopieerd naar de rest (op het tabblad *Kopiëren* kun je de groep *Kader* aanvinken).
  **De verhouding blijft:** op het tabblad *Kader* houdt het kader de vorm van het **Formaat** dat je daar hebt gekozen (6x7 blijft 4:5, 135 blijft
  2:3): een hoek houdt de overstaande hoek vast en een zijde de overstaande zijde, en een liggend kader blijft liggen en een staand kader staan. Bovenin
  het beeld staat dan "de vorm 4:5 blijft". Is het formaat *automatisch*, dan is het kader vrij. Bij een digitale foto is de uitsnede vrij. Het kader stel je alleen
  op het tabblad *Kader* in; *Conversie* heeft geen schakelaar *Uitsnede / Hele scan*.
* **Bovenin** staan de tabbladen in de volgorde waarin je een negatief afwerkt: **Film** (wat de film is), **Kader** (de uitsnede, spiegelen en
  draaien, de lens van de scan), **Conversie** (hoe de scan wordt omgezet: randmarge, filmbasis, de hele film meten en instellen),
  **Licht** (toon en alles wat daarna komt), **Retouch**, **Burn & Dodge**, **Kopiëren** (de instellingen van dit negatief naar de rest),
  **Export** en **Instellingen**.
* **Rechts** de instellingen per negatief. **Kader** heeft *Kader* (met de schakelaar *Uitsnede / Hele scan*), *Beeld* (spiegelen, rechter
  negatief van een strook, draaien) en *Lens van de scan*. **Conversie** heeft *Voor de conversie (meting)*: de randmarge, de filmbasis, *Meet
  de hele film* en *Hele film instellen*. **Licht** begint met *Toon en licht* (belichting, helderheid, contrast, schaduwen oplichten), dan
  *Zones*, *Haze, texture en clarity*, *Detail*, voor een negatief op kleur *Kleur* (witbalans, temp, tint...). Instellingen naar andere negatieven kopiëren doe je op het tabblad
  **Kopiëren**. **Export** heeft wat er wordt geschreven en de knop *Dit negatief omzetten*. De hele scan met het kader zie
  je op *Kader* (en op *Conversie*, om de filmbasis in de scan te kiezen); ga je naar een ander tabblad, dan komt de uitsnede weer. Elke
  wijziging werkt het voorbeeld meteen bij.
  **Strook van twee: rechter negatief** geldt voor de hele film: zet je het bij één negatief aan of uit, dan geldt dat voor alle
  negatieven van de map. Kaders die je met de hand hebt gemaakt blijven bij de andere negatieven staan; dat van het negatief dat open
  staat maakt plaats voor het andere kader (terug met *Mijn kader terugzetten*). De miniatuur van een ander negatief verandert als je
  het opent. Later toegevoegde negatieven beginnen met de keuze uit.
  Met de muis op een schuif verandert het **muiswieltje** de waarde (een tik = 1 % van het bereik, met Shift 0,2 %), en een
  **klik met de rechtermuisknop** zet de schuif terug op 0 (bij een schuif met een andere beginwaarde, zoals Papiergamma 1,15,
  Veer naar de volgende zones 70 of de grootte van het penseel, op die beginwaarde). Ook de zone-schuiven doen dat. Een dubbelklik
  doet niets.
  Het paneel is breed en versleepbaar. In het venster staan geen uitlegteksten: wat een schuif of knop doet staat in dit bestand (bij
  sommige ook als je er met de muis boven blijft staan). Wat over het gekozen beeld gaat, zoals het dichtheidsbereik, waarschuwingen en
  waar een export heen gaat, staat er in de gewone letter.
* **Dit negatief omzetten naar PSD** schrijft alleen het gekozen negatief. Bestaat het bestand al en staat "Bestaande bestanden
  overschrijven" uit, dan blijft het staan en wordt het nieuwe `film_01-1.psd`, daarna `film_01-2.psd`, enzovoort (PSD, TIFF, DNG en JPG van
  één negatief krijgen hetzelfde nummer). Staat het vinkje aan, dan wordt het oude bestand vervangen. Onder de knop staat waar het heen gaat.
* **Hele film omzetten** (op het tabblad *Export*, onder *Dit negatief omzetten*) verwerkt alle negatieven met hun eigen instellingen. Een negatief dat al een PSD (of TIFF, DNG of JPG) heeft
  krijgt een nieuwe versie (`-1`, `-2`, ...) naast de oude, tenzij "Bestaande bestanden overschrijven" aanstaat: dan wordt het oude bestand
  vervangen. Je kunt stoppen (bovenin staan dan de voortgang en *Stop*). PSD's komen in `psd/` naast de negatieven.
  Onder de knop staat een inklapbaar blok **Negatieven kiezen voor het omzetten** (standaard dicht): met een vinkje per negatief, en *Alles* en *Niets*.
  Zijn niet alle negatieven gekozen, dan staat er op de knop "N van de M negatieven omzetten" en worden alleen die omgezet. De keuze geldt
  voor de map die open is en wordt niet bewaard.
* **Sneltoetsen.** Alle sneltoetsen van het programma gaan met de **Ctrl**-toets; een losse toets is voor koppelingen (zie *Instellingen*). **Ctrl + 1** tot en met **Ctrl + 9** kiezen de tabbladen in de volgorde van de balk; **Ctrl + J** zet de clipping aan of uit; op *Burn & Dodge* zet **Ctrl + M** de selectie op het beeld aan of uit, **Ctrl + E** draait de pen om (toevoegen of verwijderen) en **Ctrl + [** en **Ctrl + ]** maken de kwast kleiner en groter (op *Retouch* het rondje); **Ctrl + Z** haalt op *Retouch* het laatst toegevoegde plekje weg en **Ctrl + wiel** zoomt. **Ctrl + X**, **Ctrl + C** en **Ctrl + V** blijven knippen, kopiëren en plakken. Alleen de toetsen die bij het kiezen of weghalen horen staan los: de pijltjes (volgend en vorig negatief), **Delete** (het gekozen plekje weg), **Esc** (loslaten of stoppen met koppelen) en **F1** (de uitleg van het tabblad).
* Rechts in de bovenbalk staat **Help**, een link (geen tabblad): hij opent de startpagina van de uitleg in de browser, in de taal van het venster; de toets **F1** opent de pagina van het tabblad waar je bent. Die startpagina leidt naar een pagina over elk tabblad (Film, Kader, Conversie, Licht, Retouch, Burn & Dodge, Kopiëren, Export, Instellingen) en naar een korte pagina "Aan de slag". De pagina's zijn gewone webpagina's (HTML en één stijlbestand, ook voor een donkere browser) en staan in het programma ingebouwd; bij het openen worden ze naar `~/.cache/negconvert/help/` geschreven en daar met `xdg-open` geopend. Ze werken dus zonder internet.
* De tekst van de uitleg staat, in het Nederlands en het Engels naast elkaar, in `help/bouw_help.py`. Verander je iets, draai dan `python3 help/bouw_help.py` (in de map negconvert): dat maakt `help/nl/*.html`, `help/en/*.html` en `help/stijl.css` opnieuw; `../werk/bouw.sh naar-werk` en een nieuwe bouw nemen ze op. Een pagina schrijf je als kleine opmaaktekst: `## Kop`, `- punt`, `**vet**`, `` `code` `` en `[[pagina|tekst]]` voor een verwijzing. Een nieuwe pagina komt in `ORDER` en `PAGES` in het script én in de lijst `HELP_FILES` in `gui/main.rs`; de tests zeggen het als een van die drie niet klopt (een pagina per tabblad in beide talen, geen verwijzing naar een pagina die er niet is, geen overgebleven opmaaktekens, en de lijst komt overeen met de bestanden).
* Het tabblad **Kopiëren** (voor Export) zet de instellingen van het negatief dat je open hebt op de hele
  film of op één andere foto, per groep: *Spiegelen en draaien*, *Lenscorrectie*, *Film en uitvoer* (preset, grijs of kleur, tooncurve,
  Witclip en Zwartclip, meetrand, filmbasis, PSD met lagen), *Licht en toon*, *Zones*, *Kleur*, *Haze, texture en clarity*, *Detail*, *Stof en haren
  (automatisch)*, en twee die bij één foto horen en daarom eerst uit staan: *Kader* (uitsnede, zwarte filmrand, strook van twee) en
  *Plekjes en selecties* (de handmatig herstelde plekjes en de selecties van Burn & Dodge). Wil je alleen het spiegelen overnemen, kies dan
  *Niets* en vink alleen *Spiegelen en draaien* aan. De groepen die je niet aanvinkt blijven bij de andere foto's zoals ze waren; wat je
  kiest wordt bewaard in `negconvert-instellingen.json` zoals alle instellingen. (Dit vervangt de knop "Deze instellingen voor alle
  negatieven", die altijd alles kopieerde behalve kader, plekjes en selecties: dat is nu *Standaard*.) Welke instelling bij welke groep
  hoort staat in `copy.rs`, en een test zorgt dat een nieuwe instelling niet onbenoemd blijft.

## Secties inklappen

- Elke sectie van het instellingenpaneel (*Kader*, *Beeld*, *Lens van de scan*, *Voor de conversie (meting)*, *Toon en licht*, *Zones*,
  *Haze, texture en clarity*, *Detail* en *Film*) heeft een kop met een driehoek: klik erop om de
  sectie in of uit te klappen. Veel instellingen gebruik je maar één keer per film (kader, lens, meting, filmbasis); klap ze dan in en je
  scrolt minder. De schakelaar *Uitsnede / Hele scan* onder de kop *Kader* blijft zichtbaar, ook als *Kader* is ingeklapt.
- Welke secties open of dicht zijn wordt bewaard in `~/.config/negconvert/secties.json` en geldt voor alle mappen en alle negatieven:
  het venster opent zoals je het liet. Een sectie die er niet in staat is open. Verwijder het bestand om alles weer open te hebben.
- Het wijzigt niets aan de instellingen zelf: een ingeklapte sectie werkt gewoon door op het beeld. Wat een keuze vraagt blijft
  zichtbaar: heb je in de scan een filmbasis gekozen die het voorbeeld al gebruikt, dan staan *Voor de hele film*, *Alleen dit negatief* en
  *Verwerpen* onder *Voor de conversie (meting)* ook als die sectie is ingeklapt (en op het tabblad Licht bovenaan, zolang je
  niet gekozen hebt).

## Instellingen bewaren en later verder gaan

Het venster bewaart per map een bestand `negconvert-instellingen.json` naast de negatieven, met per negatief: kader,
draaien en spiegelen, de stofplekjes die je koos, en alle lichtinstellingen. Open je de map later opnieuw, dan staat alles
er weer, en zie je in de filmstrip welke negatieven al plekjes hebben ("stof 12"). Zo kun je in meerdere rondes werken:
later nog stof zien, plekjes erbij klikken en dat ene negatief opnieuw omzetten. `bwconvert ./*.dng --instellingen`
gebruikt in het commando per negatief wat in het venster is bewaard. Het bestand is gewone tekst; verwijder het om
opnieuw te beginnen.

## Instellingen wissen: een foto of de hele film

Onderaan het tabblad *Conversie* staan twee knoppen om terug te gaan naar de beginwaarden (alles op 0, Multigrade zoals bij een nieuw negatief):
- **Instellingen van deze foto wissen**: alle instellingen van dit negatief gaan terug
  naar de beginwaarden, alle schuiven in het midden op 0 (kader, plekjes, tooncurve, zones, Burn & Dodge...). Ook *Strook van twee: rechter
  negatief* gaat dan uit voor deze foto; vink je het weer aan, dan geldt het weer voor de hele film.
- **Instellingen van de hele film wissen** doet dat voor alle negatieven van de map en haalt ook de **filmbasis** van de film weg. Wat de film
  is (camera, film, ontwikkelaar, formaat...) blijft staan.
- Je krijgt eerst de vraag *Ja, wissen* of *Annuleren*. Daarna staat er **Het wissen ongedaan maken** (zolang je de map niet sluit). Voor het
  wissen van een hele film komt er in de map een kopie van de twee bestanden die de film bewaart: `negconvert-instellingen-voor-wissen.json` en
  `film-info-voor-wissen.json` (een eerdere kopie wordt vervangen). Wat nog loopt voor de film (meten, plekjes zoeken, gradatie kiezen) wordt
  gestopt. De miniaturen van de negatieven veranderen pas als je ze opent.

## Snelheid

Het voorbeeld in het venster gebruikt de snelle tabelmethode van de film-tool (verschil met de exacte berekening
hooguit 1 op 65535) en onthoudt de meting van zwart en wit zolang de randmarge, de clips en het kader gelijk blijven.
Een wijziging van een schuif staat daardoor na ongeveer 0,1 seconde in beeld. De PSD wordt altijd met de exacte
berekening gemaakt. Het eerste voorbeeld van een negatief duurt enkele seconden (inlezen van het bestand); zodra het huidige negatief in
beeld is, leest het venster het volgende alvast in (in 1 seconde in beeld in plaats van 3,5).

Een negatief van 60 megapixel openen gaat in stappen, elk met een beeld dat de vorige vervangt (60 megapixel, deze computer):
1. direct: het opgeslagen miniatuurtje, vergroot en dus wazig, met "bezig…";
2. na ongeveer 2,5 s: een eerste blik op lage resolutie (het ontwikkelde scan 4 keer kleiner gemaakt, uitgesneden en
   geconverteerd, nog zonder lenscorrectie, stof- en haarherstel en burn & dodge). Het kader ligt hooguit een procent
   anders dan straks, en een klik erop landt al op de goede plek van het negatief;
3. na ongeveer 5 s: het volledige beeld met lenscorrectie, nog zonder stof- en haarherstel;
4. na ongeveer 10 s: het beeld met het herstel. Staat het volgende negatief al voor je klaar (het wordt achter het
   huidige aan ingelezen), dan vervalt stap 2 en gaat het veel sneller.
Heeft het negatief nog geen miniatuur, dan begint het bij stap 2. `examples/drafttest` vergelijkt het kader van stap 2 met dat van stap 3.
De lenscorrectie rekent de vervorming op een raster van 8 pixels uit en vult de rest in (verschil met de exacte berekening
hooguit 0,1 %; was 4,9 s, nu 1,7 s). Een plekje verplaatsen, aanpassen of wissen kost ongeveer een seconde, want de plekjes worden opnieuw op
de schone uitsnede gemaakt (zonder het automatische stofherstel opnieuw). Met `examples/opentime` en `examples/lenscheck` meet je de stappen en dat verschil.

## Lens van de scan

Een negatief dat je met een objectief scant heeft twee reeksen fouten: die van de lens waarmee het is gemaakt (horen bij
het beeld) en die van de scanlens (horen er niet bij). Dit haalt de tweede eruit, vóór al het andere (kader zoeken,
uitsnijden, stof, meten, converteren), met dezelfde lensprofielen als LightCraft (de lensfun-bestanden in
`~/.var/app/ai.storyteller.lightcraft/config/lightcraft/lensfun`, of `NEGCONVERT_LENSFUN_DIR`).

* *Lenscorrectie aan*: vervorming en vignettering van het profiel. De lens wordt uit het bestand gehaald (hier "Sony FE
  90mm f/2.8 Macro G OSS"); zoek een andere lens in het zoekveld als dat niet klopt.
* *Kleurfout verwijderen*: de kleurzoom wordt uit de scan geschat en gecorrigeerd.
* Geldt voor alle negatieven van de map. Op de opdrachtregel: `--lenscorrectie`, `--lens "NAAM"`, `--kleurfout`.
* De helderheidscorrectie van de vignettering wordt pas bij het uitsnijden toegepast, zodat het zoeken naar het kader niet
  in de war raakt.
* De correctie verplaatst bijna elke pixel een fractie van een pixel. Dat gebeurt met een Lanczos-3-filter (zoals darktable
  voor zijn lenscorrectie): het vroegere bilineaire filter was een lichte vervaging die de fijnste details, de korrel, van de
  hele scan afhaalde. Gemeten op een pixel-shift-scan (scherpte als verhouding fijn detail tot grof detail): zonder
  lenscorrectie 0,80, met het bilineaire filter 0,60, met Lanczos-3 0,76. Het kost ongeveer 4 seconden extra bij 61 megapixel.
  Het rechtzetten van het kader (kanteling) bij het uitsnijden is nog wel bilineair.

## Lichtveld (flatfield): ongelijkmatig licht en vignettering

Een lichtbak geeft nooit overal evenveel licht, en een lens laat aan de rand van het beeld wat minder door dan in het midden. Een
**opname van het licht alleen** (de filmhouder zonder film, met dezelfde camera, lens, diafragma en hetzelfde licht als de negatieven)
laat dat zien. BWConvert maakt er een kaart van (het *lichtveld*) en vermenigvuldigt elke scan daarmee, in lineair licht, vóór de omzetting.

* **Maken**: tabblad *Kader*, sectie *Lichtveld (flatfield)*, **Nieuw lichtveld van een foto…**, of op de opdrachtregel
  `bwconvert lichtveld maak FOTO --naam "koud licht"`. Elke nieuwe opname kan een nieuw lichtveld worden (ander licht, andere lens of
  diafragma, andere dag); een lichtveld met dezelfde naam wordt vervangen. Een bestand is ongeveer 0,6 MB.
* **Waar de velden staan**: een lichtveld hoort bij een **film**, want de houder staat bij elke film anders. Het wordt daarom bewaard in de
  map `lichtveld` **naast de negatieven** (`FILM/lichtveld/NAAM.lichtveld`) en reist mee als je de map kopieert, er een back-up van maakt of een
  ander ermee werkt: het hangt niet af van welke gebruiker is ingelogd. Een kopie komt ook in de bibliotheek van de gebruiker,
  `~/.config/negconvert/lichtveld/` (`NEGCONVERT_LICHTVELD_DIR` kiest een andere map), zodat je het veld ook bij een andere film kunt kiezen.
  Bij het zoeken gaat het veld van de film voor; in het venster staat onder de keuze of het veld bij de film ligt. Een veld dat alleen in de
  bibliotheek staat gaat bij de film als de instellingen van die film in het venster worden bewaard. Op de opdrachtregel: `lichtveld maak FOTO --film MAP`
  bewaart het bij de film in MAP (zonder `--film` staat het alleen bij de gebruiker en zegt BWConvert dat), en bij het omzetten zoekt BWConvert eerst in de map van het negatief.
  Wat niet meegaat is de **opname** zelf (een veld onthoudt alleen de bestandsnaam ervan): bewaar die zelf bij de film als je het veld later opnieuw wilt maken.
* **Kiezen**: in dezelfde sectie, één keuze voor de hele film (zoals de lens); `--lichtveld "NAAM"` op de opdrachtregel. Het gaat mee met
  *Kopiëren* (groep *Lichtveld*). Met een lichtveld wordt de vignetteringscorrectie van het lensprofiel weggelaten, want de opname bevat
  die al; vervorming en kleurzoom blijven.
* **Wat er gebeurt**: de opname wordt teruggebracht tot een raster van 256 cellen op de lange zijde (exact gemiddeld per cel). Het
  verlichte deel (de opening van de houder) wordt gezocht: cellen helderder dan 0,2 maal het 90e percentiel van de helderheid, twee cellen
  van de zachte rand af. Binnen dat deel wordt het licht gladgemaakt (Gauss, 1,5 % van de lange zijde; `--glad`), per kleur, zodat de
  donkere houder de rand niet omlaag trekt. De winst per kleur is het gemiddelde van het verlichte deel gedeeld door het gladde licht,
  begrensd tot 0,25 tot 4. Buiten het verlichte deel krijgt een cel de waarde van de dichtstbijzijnde verlichte cel. Stof op de sensor en
  de korrel van de lichtbak zijn weggepoetst en worden dus niet gecorrigeerd.
* **Waar het wordt toegepast**: bij het uitsnijden, zoals de vignettering van de lens, zodat het zoeken naar het kader de scan ziet zoals hij is.
  De winsten zijn aandelen van het beeld, dus een lichtveld past ook op een scan van een andere grootte met dezelfde vorm. De filmbasis die je op
  de scan aanwijst en het meten van de film gebruiken de gecorrigeerde scan, zodat zwart en wit kloppen met wat wordt omgezet. Het wordt afgewezen,
  met de reden in de regel onderaan het beeld, bij een andere camera of een andere beeldvorm (staand tegen liggend); een andere lens of een
  ander diafragma dan de opname geeft een waarschuwing.
* **De meting** (`bwconvert lichtveld meet FOTO`, of *Meting van het licht* in het venster): de grootte van het verlichte venster, het niveau van het licht en de ruimte tot
  overbelichting (op de echte pixels), het lichtafval van de vier hoeken en vier randmidden tegen het midden in stops, vijf ringen van het midden naar de
  hoek, de donkerste en de lichtste plek, links tegen rechts en boven tegen onder, de verandering van de kleur van het licht (rood/groen,
  blauw/groen), de fijne onregelmatigheid die de gladmaker overlaat, en de spreiding van de helderheid voor en na de correctie. Het oordeel: *vrijwel
  vlak* (onder 0,05 stop), *klein* (tot 0,2), *merkbaar* (tot 0,5), *sterk*. `--kaart UIT.jpg` schrijft een plaatje van het afval (blauw = donkerder
  dan het midden, rood = lichter, tot 0,4 stop).
* **Vervorming en stand van de camera**: de opening van een filmhouder is recht. Uit de vier randen van het verlichte venster (op een kopie van
  ongeveer 1200 pixels, op een tiende pixel nauwkeurig) volgt hoeveel ze buigen als percentage van hun lengte (plus = bol naar buiten, tonvormig;
  min = kussenvormig), en hoeveel ze gedraaid staan. Boven en onder die naar elkaar toe of uit elkaar lopen betekent dat de camera niet precies haaks
  op de houder staat, of dat de opening van de houder niet exact rechthoekig is (zie *Advies bij de stand*). Het lichtveld corrigeert de helderheid; de vorm blijft het werk van de lenscorrectie.
* **Advies bij de stand** (onder de meting): wat de stand van het venster zegt, en wat niet. Het venster is de opening van de houder, niet de film, en die opening
  hoeft geen echte rechthoek te zijn. Het beeld van een scène draait de andere kant op dan de camera: staat het venster kloksgewijs gedraaid, dan zet je de camera
  recht op de houder door hem kloksgewijs te draaien (gezien van achteren), met dezelfde hoek; dat hoeft niet, want de film ligt in de houder nooit precies recht en
  BWConvert zet het kader van elk beeld zelf recht. Lopen een paar randen meer dan 0,2° uit elkaar (een trapezium, meer dan 0,35 % van de breedte), dan is het de
  camera die niet haaks op de houder staat **of** de opening van de houder zelf. Staan de horizontale en de verticale randen niet haaks (de *scheefstand*), dan is het
  zeker de houder: een kantelende camera maakt een trapezium, geen parallellogram.
* **Gemeten op de eigen opstelling (diakopieerder met de Valoi easy120-houder)**: het venster liep 0,21° (boven/onder) en 0,08° (links/rechts) uit elkaar en stond 0,12° gedraaid,
  met 0,14° scheefstand. De rand van het filmbeeld zelf liep op de scan maar 0,06° uit elkaar. Het trapezium van het venster is dus **de opening van de houder**, niet de
  camera: de camera staat haaks op de film. Dat de film dan 0,17° anders ligt dan het venster (kader -0,05° tegen venster +0,12°) is het speelruimte van de film in de houder.
  Wat je ervan leert: de stand van het venster is een eigenschap van de houder, en dat geldt per houder; de camera hoeft niet verdraaid en het trapezium niet gecorrigeerd.
  Eén ding gaat wel mee van de opstelling: met een stijve opstelling (camera, lens, buis en houder op een kolom) veranderen de metingen niet van foto tot foto.
* **Controleren of het trapezium de camera of de houder is** (`bwconvert lichtveld controleer NAAM BESTAND|MAP...`; in het venster een regel onder de keuze van het lichtveld, voor het negatief dat
  open staat): BWConvert meet de vier randen van het filmbeeld op de scan (`framecheck.rs`) en zegt wat rechtzetten ermee zou doen. De rand van een filmbeeld is waar de blanke film eromheen (het lichtste
  van een negatief) overgaat in het beeld, dat nooit lichter is dan de filmbasis; die overgang wordt op een verkleinde kopie van de uitsnede gezocht, tot een fractie van een pixel, op negen plaatsen
  langs elke rand, met een rechte lijn waaruit uitschieters worden weggelaten (het beeld heeft zelf randen vlak bij de filmrand). Daaruit volgt hoeveel boven en onder, en links en rechts, uit elkaar lopen,
  en dat wordt vergeleken met wat het venster in het lichtveld laat zien: dezelfde afbeelding verandert een paar randen met haar aandeel in de afstand (het filmbeeld is kleiner dan het venster).
  Het oordeel is *helpt* (het filmbeeld convergeert net zo: zet het aan), *slechter* (het is de houder: laat het uit) of *geen verschil*. Het geeft dezelfde getallen op een scan die al is rechtgezet
  (hooguit 0,01° verschil; getest met `examples/keystonecheck OPNAME LICHTVELD SCAN`). Op de eigen opstelling: boven en onder lopen 0,05° uit elkaar zonder rechtzetten en 0,27° met, links en rechts 0,09°
  en 0,00°: het horizontale paar is de houder (slechter), het verticale paar zou beter worden, samen *slechter*. De onzekerheid is ongeveer 0,04° per paar (negen punten per rand, ongeveer een halve pixel
  op de verkleinde kopie); kijk dus naar verschillen van meer dan 0,1°. Bij een map worden de eerste acht negatieven gemeten, met een telling onderaan. Een scan zonder filmrand om het beeld
  (het kader tegen de opening van de houder, of met de hand getekend) is niet te meten.
* **Past het lichtveld bij de scan?** (`fieldfit.rs`) De houder komt bij elke film een beetje anders te staan: opzij, of gedraaid. Een lichtveld van een andere plaatsing ligt dan naast de scan, vooral
  langs de rand van het venster. Daarom hoort er **bij elke film een eigen opname van het licht** te zijn (de houder zonder film, op dezelfde plaats) en dus een eigen lichtveld, met de film als naam. Vergeet je dat, dan
  merkt BWConvert het: op de scan zie je de opening van de houder rond de film (de donkere houder is het enige dat donkerder is dan elke film), en die wordt vergeleken met de opening in het lichtveld. Vergeleken
  worden het **midden** van het venster, de **draaiing** en de **maat**; de randen niet, want het venster van het lichtveld is op een grof raster gevonden en ligt aan elke kant een stukje te ver naar binnen, wat het
  midden laat staan. De draaiing komt alleen van de **boven- en onderrand** van het venster: de linker- en rechterrand worden op een scan vaak deels door een donkere rand van het beeld verborgen. Een waarschuwing komt als het midden meer dan 1,5 % van de lange zijde (ongeveer anderhalve millimeter op een houder van 88 mm) is verschoven, als het venster meer dan 0,3° anders staat, of als de maat
  meer dan 3 % afwijkt (een andere houder of een ander masker; het terugzetten van een houder verandert de maat niet). De waarschuwing staat onder het beeld (de regel *lichtveld: ...*), in het logboek, en in het venster onder de
  keuze van het lichtveld (oranje; als alles klopt staat er in grijs hoe dicht het erbij zit). Op de opdrachtregel staat ze in dezelfde regel en bij `bwconvert lichtveld controleer`.
  Gemeten op de eigen opnamen (dezelfde plaatsing): het midden 9 tot 10 px (0,1 %) ernaast, 0,03° gedraaid, de maat 1,2 % in de breedte en 0,9 % in de hoogte anders (dat is het grove raster); dat
  geeft geen waarschuwing. Dezelfde scan met de hand 68 px naar links en 154 px naar beneden verschoven gaf 1,76 % en dus de waarschuwing.
  De grenzen zijn gekozen met 552 negatieven van 2020 tot 2026 (alleen gelezen): bij de 241 scans met dezelfde camera en vorm als het lichtveld verschilt het gevonden midden binnen één film 0,3 tot 0,85 % van het
  middelste frame, de draaiing van boven- en onderrand 0,01° tot 0,02° (op één frame na 0,4°), en de maat niets; de houder van een andere film (andere sessie) lag er 2 tot 3 % naast en 0,3° tot 0,8° anders gedraaid.
  Alle films van andere sessies gaven dan ook een waarschuwing bij het veld "koud licht" van deze sessie, en dat hoort zo.
  De test (`a_scan_of_the_same_placement_fits_the_field_and_one_with_the_holder_moved_does_not`) laat dezelfde plaats goed en een verschoven, een gedraaide en een kleinere opening fout zijn.
* **Een stijve opstelling (diakopieerder, Valoi easy120)**: staan camera, lens, buis en houder op een stijve kolom (zoals een oude diakopieerder: camera boven, macrolens, zwarte buis, de houder
  met een gleuf voor de film), dan veranderen de metingen niet van foto tot foto, en van dag tot dag alleen als je iets verplaatst. Maak een lichtveld **per houder** en **per lichtstand** van
  de CS-LITE van de easy120 (Cool, White, Warm; voor zwart-wit past White): de lichtbak is niet te dimmen, dus de belichtingstijd bepaalt de belichting. De film loopt in die houder in een dubbele S
  langs een venster van 88 x 58 mm (of 77 x 58 mm voor 6x7), ongeveer 4 cm voor het licht; de vlakheid van de film is dus het punt om op te letten, en dat meet het lichtveld niet.
* **Trapezium rechtzetten (optioneel)**: `--trapezium` (geen: `--geentrapezium`; in het venster: *Trapezium rechtzetten met het lichtveld*, onder de keuze van het lichtveld; standaard uit;
  gaat mee met *Kopiëren* in de groep *Lichtveld*). Met een lichtveld zet het de scan in perspectief recht zodat de vier randen van het venster weer paarsgewijs evenwijdig zijn:
  een afbeelding `p / (1 + a u + b v)` om het midden van het venster (`Geometry::keystone`), die het midden en de schaal daar laat staan en niets draait (het draaien doet het kader-zoeken).
  Het gaat in dezelfde stap als de lenscorrectie, dus de scan wordt één keer bemonsterd en het kost geen extra tijd; het lichtveld wordt op dezelfde manier meegenomen
  (`LightField::rectified`). Onder 0,05° gebeurt er niets. **Zet het alleen aan als de rand van het filmbeeld net zo convergeert als het venster**, want anders maakt het het beeld scheef:
  op de eigen opstelling maakte het de rand van het filmbeeld slechter (0,06° naar 0,27°), omdat het trapezium daar de houder was. Getest: een synthetisch trapezium wordt tot onder 0,06° rechtgezet
  (beide richtingen, dus het teken klopt), een echte opname van het licht gaat van 0,21° en 0,08° naar 0,003° en 0,004° zonder dat de draaiing of de buiging verandert
  (`examples/keystonecheck`, 2,4 s bij 61 megapixel), en het lichtveld ligt na het rechtzetten op het rechtgezette licht (verschil onder 0,5 %).
* Gemeten op eigen opnamen (Sony ILCE-7CR, FE 90 mm Macro op f/8, pixel-shift): het venster is 80 % x 77 % van het beeld; het licht valt 0,10 stop af in
  de hoeken (7 %), 0,15 stop tussen de lichtste en de donkerste plek; de randen buigen hooguit 0,2 % van hun lengte; het venster staat 0,1 graden gedraaid en loopt 0,2 graden uit elkaar (de houder, zie hierboven). De correctie brengt de spreiding terug van -6,1 tot +2,7 % naar -0,5 tot +0,4 %. In de omgezette foto is het verschil met de
  lensprofiel-vignettering ongeveer 1 % van het bereik: klein, maar het is er.
* Geschreven voor BWConvert uit het algemene principe van een flat-field-correctie; er is geen code van een ander programma gebruikt
  (NegPy, GPL-3.0, is alleen als idee bekeken).

## Haze, texture en clarity (zoals in LightCraft)

- De Dehaze, Texture en Clarity van LightCraft, met dezelfde rekenregels (`effects.rs`): in het venster onder het tabblad Licht, in de
  sectie *Haze, texture en clarity* (boven *Detail*); op de opdrachtregel `--haze N`, `--texture N` en `--clarity N` (−100 tot 100,
  standaard 0 = uit). Bij 0 blijft het beeld bit voor bit zoals het was.
- Ze werken op het eindbeeld, na de tooncurve, de zones en Witclip/Zwartclip, en vóór *Detail* en Burn & Dodge. LightCraft doet ze in lineair
  licht vóór zijn tooncurve; voor een beeld dat al af is (een JPEG of TIFF) decodeert LightCraft het eerst naar lineair licht, en dat doet
  BWConvert ook met het 16-bit resultaat (het wordt overal als beeldwaarden gelezen: de sRGB-curve eraf, bewerken, er weer op). Een gelijk
  beeld door beide programma's komt gemiddeld op ongeveer een kwart niveau (van 255) overeen (de test eist minder dan 0,8): de test
  `it_gives_the_picture_what_lightcrafts_own_pipeline_gives_a_grey_one` zet de uitkomst naast LightCrafts eigen `render`.
- **Haze** (Dehaze): uit de lichtste delen van een sterk vervaagd "donkerste kanaal" (2% van de lange zijde) komt één grijze nevelwaarde; elk
  beeldpunt krijgt een sluierwaarde naar hoe dicht zijn eigen donkerste kanaal daarbij ligt. Plus keert het nevelmodel om (donkerder, meer
  contrast en kleur waar het nevelig is; wat al op nevelhoogte ligt blijft staan), min mengt tot 70% naar een grijs van 0,9 keer de nevel
  (mistlook, zwart wordt lichter). Zeer sterke plus knipt lichten: wat boven wit komt wordt naar zijn helderheid toe ontkleurd.
- **Clarity**: lokaal contrast op de middenschaal (1,2% van de lange zijde) op de helderheid alleen, met een kantbewust filter: harde
  randen krijgen bijna geen halo. Gewogen naar de middentonen. Min maakt zachter zonder gloed. **Texture**: hetzelfde op fijne schaal (0,18%
  van de lange zijde), met een rem op sterke randen; min gladstrijkt de fijne tekening. Beide zijn één winst op alle kanalen (de
  kleurverhoudingen blijven) en tellen op in stops.
- De afmetingen zijn aandelen van de lange zijde van het beeld dat bewerkt wordt: een voorbeeld en de export geven hetzelfde beeld.
- **Korrel:** Clarity en Texture versterken de filmkorrel mee, vooral in de schaduwen (op 100% bekijken). Dat doet LightCraft ook. Daarom
  is er **Korrel sparen** (`--korrelsparen N`, 0 tot 100, standaard 0; niet in LightCraft): het neemt een deel van het effect van Texture
  en Clarity weg waar het detail van een pixel niet groter is dan de korrel van zijn toon. Die korrel wordt op het beeld zelf gemeten
  (per toon de spreiding van het fijne detail: veel in de schaduwen, weinig in een heldere lucht, dus geen vaste grootte); detail dat er
  ruim bovenuit komt (drie keer de korrel), de randen en de echte structuur, houdt het hele effect. Bij 0 verandert er niets en is het
  resultaat dat van LightCraft. Op de testscan met Texture 40 en Clarity 40: de spreiding in een stuk wolk gaat van x1,47 naar x1,06 en in
  het donkere bos van x1,25 naar x1,08 (bij 100), terwijl het stuk gevel met structuur op x1,12 blijft (zonder sparen x1,15).
- De zwarte filmrand die de uitsnede meeneemt (instelling *Zwarte filmrand rondom*) is geen beeld: de platen waarmee Haze, Texture en
  Clarity meten (de nevel, de vervaagde helderheid) zien daar de dichtstbijzijnde beeldpunten in plaats van zwart, anders liep er een rand
  van het effect langs. De rand zelf blijft zwart.
- In een gelaagd bestand telt een verschil tot een kwart niveau tussen het herstelde en het onherstelde beeld niet als herstel, als Haze,
  Clarity of Detail aanstaan: die filters lezen ver en veranderen pixels ver van een gewist plekje met een paar stappen, en de laag werd
  daardoor zo groot als het beeld.
- Kosten bij 61 megapixel: ongeveer 1,5 tot 3 seconden extra voor alle drie, en nauwelijks extra geheugen (de piek zit elders).

## Detail: lokaal contrast en verscherpen

Twee optionele bewerkingen op de lichtheid van het eindbeeld (16 bit), na de tooncurve en de zones en vóór burn & dodge,
zodat de lagen van een PSD uit hetzelfde beeld zijn gemaakt. Beide uit (0) laat het beeld precies zoals het was. Beide zijn
"het beeld min een vervaagde kopie van zichzelf, terug opgeteld": een vlak vlak blijft vlak. Bij kleur beweegt alleen de
lichtheid; de kleuren behouden hun balans.

* *Lokaal contrast* (-100..100, min = zachter), met een straal in % van de lange zijde van het beeld (standaard 1; ongeveer
  75 pixels bij een scan van 7500). De straal is relatief, dus het voorbeeld laat zien wat het volle formaat wordt. Het werkt
  het meest op de middentonen; langs een harde rand wordt het verschil zacht afgekapt, zodat er geen halo ontstaat.
* *Verscherpen* (0..300 %), met een straal in pixels van het volle formaat (standaard 1, 0,3-5).
  *Detail* (0..100, standaard 25): hoeveel van de overshoot langs een harde rand mag; laag = geen halo's (het overshoot is
  hooguit hoeveelheid x 0,04 bij 0). *Masker* (0..100, standaard 0): spaart vlakke delen en korrel, scherpt randen volledig.
  Verscherpen beoordeel je op 100 %: in een verkleind voorbeeld wordt een straal onder 0,4 pixel weggelaten.
* **Vergrootglas op 100 %** (vakje bovenaan *Haze, texture en clarity* en *Detail*): een stukje van het beeld op ware grootte (een pixel van
  de scan is een pixel van het scherm), met een kader op het beeld dat laat zien waar het ligt. Verplaats het zoals je wilt: sleep het
  kader (of klik op het beeld) om elders te kijken, en sleep het venster zelf als het in de weg zit (dubbelklik erop om het terug te zetten).
  Sleep je een schuif van haze/texture/clarity of van detail en verscherpen, dan wordt alleen dat stukje berekend en volgt het hele
  beeld als je loslaat. Het stukje laat haze, de inbranding van Adams en burn & dodge weg (die hangen van het hele beeld af).
* Tijdens het slepen van een schuif voor toon (Licht en toon, zones) laat het venster een kleiner, sneller voorbeeld zien; het volle
  beeld komt als je loslaat.
* Op de opdrachtregel: `--lokaalcontrast N`, `--lokaalstraal P`, `--verscherpen N`, `--verscherpstraal P`, `--verscherpdetail N`,
  `--verscherpmasker N`. In het venster staan ze onder *Detail*, na de zones.
* Een selectie in Burn & Dodge met "licht vóór de curve" krijgt dezelfde bewerking.
* Uitgeprobeerd op `NegativeConvertTest_DSC01149` tegen de darktable-jpg (verscherpen met radius 2, sterkte 0,81, en lokaal
  contrast): met `--verscherpen 150 --verscherpstraal 1 --verscherpdetail 50` meet BWConvert 1,46 tegen 1,36 voor de jpg, en
  met `--verscherpen 150 --verscherpstraal 0.8 --verscherpdetail 100 --lokaalcontrast 40 --lokaalstraal 0.3` 1,41; zonder
  detail 0,76. Op 3x zoom zijn randen en korrel dan even scherp. Dat is op één opname afgestemd: kijk zelf naar de korrel
  voor je het overal gebruikt, en zet bij te veel korrel het masker hoger.

## Randmarge (Border Buffer)

Voor het bepalen van zwart en wit blijft een rand van het beeld buiten beschouwing (standaard 3 % van elke zijde; Negative
Lab Pro gebruikt 8 %), zodat filmrand, perforatie of houder de meting niet beïnvloeden. In het venster staat de
*Randmarge* onder "Voor de conversie"; *Toon het meetgebied* dimt in het voorbeeld de rand die niet meetelt.
Op de opdrachtregel: `--border 8`.

## Regelaars (zoals Negative Lab Pro)

De conversie is die van LightCraft (`crates/film`), met dezelfde onderdelen als het Edit-scherm van Negative Lab Pro:
Tonen (13 tooncurves), Belichting, Helderheid, Contrast, Lichten, Schaduwen, Witten, Zwarten, Lab Glow, Lab Fade,
Soft Highs en Soft Lows, Witclip en Zwartclip (die staan bij de gewone schuiven, voor zwart-wit), witbalans (preset, Auto-neutraal, Temp, Tint), verzadiging, kleurmodel
(vijf modellen; geen Frontier- of Noritsu-LUT's) en kleurbalans voor mids, highs en shadows. De kleuronderdelen
gelden voor Kleur-uitvoer. Lichten, Witten, Zwarten, Lab Glow, Lab Fade, Soft Highs en Soft Lows staan als gewone schuiven
onder het zwartniveau (niet meer in een inklapbaar blok). Niet aanwezig: scherpte (Sharpen) en een LUT-sterkte.

## Zeer grote RW2-scans (pixel-shift) worden teruggeschaald naar 47 megapixel

Een RW2-scan van veel meer pixels dan normaal, zoals een **pixel-shift van de Panasonic** (16 opnamen samen: 15556 x 10602 pixels, 165
megapixel, ruim drie keer zoveel als een gewone opname), kost veel geheugen en tijd en levert voor een negatief niets extra op. Zo'n bestand
wordt bij het openen **teruggeschaald naar de gewone resolutie van de Panasonic, 47 megapixel** (vorm blijft gelijk: 15556 x 10602 wordt
8307 x 5662), met een Lanczos-filter. Alleen **RW2-bestanden** worden zo teruggeschaald, en alleen als ze meer dan 1,4 keer 47 megapixel
hebben (een gewone RW2 van 47 megapixel blijft zoals hij is); **DNG en ARW worden nooit verkleind**, ook de 61 megapixel van een Sony niet.
Het openen van de 165-megapixel-RW2 en omzetten naar TIFF duurt ongeveer 18 seconden (was 44 seconden zonder terugschalen). Plekjes en
kaders die je bij zo'n RW2 maakt horen bij dit teruggeschaalde beeld. De regel staat in `reduced_size` en `TARGET_PIXELS` in `lib.rs`.

## Stof verwijderen

Stof op een negatief blokkeert het licht: in de scan is het een klein, zacht, rond plekje dat donkerder is dan de
omgeving (na de conversie een wit stipje). Het herstel gebeurt op de scan, **vóór** de conversie, met de stofdetector
en de inpainting van LightCraft ("Find Dust Spots" en Heal). Er wordt alleen gezocht in de donkere delen van de foto, want daar is stof zichtbaar.

* **Automatisch:** `bwconvert bestand.dng --dust 40` (gevoeligheid 0 tot 100) of in het venster *Stof verwijderen*.
  Herstelt alleen wat zeker stof is: kleine, scherpe, donkere stipjes (een paar pixels groot) en grotere plekjes met een
  scherpe rand. Zachte plekjes (een lichtvlekje in het beeld, iets buiten scherpte) laat hij staan. Mist stof met een
  ring eromheen. Standaard uit.
* **Met de hand (venster), tabblad Retouch:** de plekjes en hun rondjes zie je alleen in dit tabblad; in de andere tabbladen
  zijn ze weg (het herstel blijft wel in het beeld). In plaats van de muisaanwijzer zie je een rondje zo groot als het
  penseel; de buitenste dunne cirkel is waar de rand (*feather*) uitvloeit. **Het muiswiel maakt het rondje groter of kleiner**
  (ook **Ctrl + [** en **Ctrl + ]**), **Ctrl + wiel zoomt**, slepen verschuift het beeld.
  * Drie manieren om te herstellen: **Verwijderen** (ingevuld uit wat eromheen zit, met de korrel van de film erover),
    **Heal** (de structuur van een andere plek, de *bron*, in de toon van de omgeving van het plekje) en **Clone** (de pixels
    van de bron zoals ze zijn). Bij Heal en Clone kiest het programma zelf een schone plek vlakbij als bron (blauwgroen
    rondje met een lijntje naar het plekje); **sleep dat rondje om de bron te verplaatsen**. Klik op een plekje (oranje
    rondje) om te kiezen welk plekje je bron je ziet; *Delete* haalt het gekozen plekje weg, *Esc* laat het los.
  * **Een lijn trekken (haar, kras):** houd de muisknop ingedrukt en sleep over het haar. Er komt om de 1,2 keer de grootte van het
    penseel een plekje langs de lijn, in de gekozen modus (Verwijderen, Heal of Clone), grootte, rand en dekking; het herstel wordt
    gemaakt als je loslaat (niet tijdens het slepen). **Ctrl + Z** haalt weg wat je laatst toevoegde (een klik of een hele lijn).
    Het beeld verschuiven kan nu met **Ctrl + slepen**, de **rechter** of de **middelste** muisknop (zoals in Burn & Dodge); gewoon
    slepen trekt dus een lijn. Een klik zonder slepen blijft één plekje. Test: `NEGCONVERT_REALDRAG=1`.
  * *Grootte*, *Rand* en *Dekking* gelden voor nieuwe plekjes, en voor het gekozen plekje als je ze verschuift; ook de
    keuze Verwijderen/Heal/Clone verandert het gekozen plekje. Rechtsklik haalt een plekje weg.
  * *Zoek stof (voorstel)* tekent blauwe cirkels om plekjes die de detector vindt (ook zachtere dan bij automatisch, dus
    controleer ze): klik er een aan om hem over te nemen, of neem ze allemaal over. *Toon de plekjes* zet de rondjes uit.
  * **Slim zoeken** (vinkje onder *Zoek stof (voorstel)*, standaard uit): de gewone stofzoeker kijkt alleen waar de omgeving erg licht
    is, en mist dus een scherp donker stipje op een middengrijs deel van de scan (een grijze lucht). Slim zoeken zoekt ook daar en
    **beoordeelt elk plekje** met een klein model (een bos beslisbomen, `src/dustclass.rs` en `src/dustmodel.json`): het kijkt naar
    een stuk van 160 x 160 pixels om het plekje (hoe diep en scherp, welke vorm, hoe druk het eromheen is). De voorstellen komen
    best eerst, en *Gevoeligheid voorstel* bepaalt hoe zeker het model moet zijn (hoger = ook onzekerder). Uit het vinkje: de gewone
    stofzoeker. Het automatische herstel (`--dust`, *Stof verwijderen*) gebruikt dit **niet**; dat blijft zoals het was.
    **Alleen rustige delen (lucht)** (vinkje eronder, werkt met Slim zoeken): alleen plekjes op een vlak deel van de foto, zoals een
    lucht, waar stof meteen opvalt en waar het model het zekerst is. Getest per film (het model leert op de andere films en wordt
    getest op de film die het niet gezien heeft; 190 beoordeelde kandidaten in rustige delen, 125 stof): bij gevoeligheid 100 (score
    vanaf 0,2) is zo'n 80 % van de voorstellen stof en vindt het ruim 90 % van het stof in rustige delen; bij gevoeligheid 0
    (score vanaf 0,95) is zo'n 90 % stof en vindt het ruim 75 %. Rustig is gemeten als: hoe ruw is de omgeving (zie `QUIET` in
    `dustclass.rs`).
    **Op negatieven die het model nooit gezien had** (20 RW2-scans uit Map_2, Panasonic, Berlijn en China; *Slim zoeken* met
    *Alleen rustige delen*, gevoeligheid 50; 4 voorstellen per scan, 76 in totaal, door mij bekeken): 67 echt stof of haar, 7 niets
    zichtbaar of beelddetail, 2 onzeker; dus ruim 90 % van wat het voorstelt is stof (als je de onzekere weglaat).
    Hoe goed het is, gemeten met mijn eigen beoordeling van de plekjes en met jouw handplekken (472 over 12 negatieven):
    de gewone zoeker raakt 5 % van de handplekken (3154 kandidaten); zoeken tot grijs 0,45 raakt er 30 % (5555 kandidaten); het
    model houdt daarvan 838 voorstellen over (gevoeligheid 50) en daarmee 137 van de 140 geraakte handplekken (de handplekken zaten
    in het leren, dus dat is hoopvol). Van de voorstellen ligt 18 % op een handplek; het echte aandeel stof is hoger, want jij
    pakt niet alles. Op kandidaten die het niet gezien had haalt het ruwweg 70 % precisie bij 40 % van het stof, 90 % bij 35 % (weinig
    voorbeelden, dus onzeker). **Lichte vezels op
    donker** (zoals in Blad_52/neg_08) vindt het niet, en een voorstel kan nog steeds beelddetail zijn: kijk er dus naar.
    Het model leert van jouw handplekken. Opnieuw leren na meer retoucheerwerk: `tools/stof-test/` (`make_sheets.py` maakt contactvellen
    van kandidaten om te beoordelen, `train.py` leert en schrijft `dustmodel.json`; zie `examples/dustcands.rs`, `dustplane.rs`
    en `dustprobe.rs`).
  * Onderaan staat het automatische stof- en haarherstel (vroeger onder het tabblad Negatieven, nu Licht) en *PSD met lagen*.
  De plekjes horen bij één negatief en blijven op hun plaats als je het kader aanpast. *Mijn N plekjes wissen* haalt alle
  plekjes van dit negatief weg, maar *Mijn N plekjes terugzetten* zet ze weer terug (zolang je niet bij een ander negatief
  plekjes wist en het programma open blijft). Welke knop of klik plekjes toevoegt of wist, staat in het logboek
  `~/.cache/negconvert/log.txt` (regels met `knop:` en `klik op`). Een plekje verplaatsen, aanpassen of weghalen kost
  ongeveer een seconde, want het herstel van de plekjes wordt opnieuw op de schone uitsnede gemaakt (zonder dat het
  automatische stofherstel opnieuw hoeft).
  Plekjes van een oudere versie (zonder modus) laden gewoon, als *Verwijderen*.

### Plekjes in de hele film zoeken (stof op de sensor)

- Stof op de sensor zit in elke scan van een sessie op bijna dezelfde plaats. Kies het stof dus één keer, het liefst op een **leeg
  negatief** (een blanco beeld, daar zie je het het best), en kies dan **Deze plekjes in de hele film zoeken** (onder *Mijn N plekjes
  wissen*). Het programma neemt van elk plekje de schaduw die het op de scan geeft (het beeld van het plekje zonder de omgeving,
  op de logaritme van de helderheid, want stof dempt het licht met een vast percentage) en zoekt die in elk ander negatief, tot 20
  pixels van de oorspronkelijke plek, op een kwart van de grootte van de scan. Elk negatief wordt daarvoor helemaal gelezen: reken op
  ongeveer 5 seconden per negatief. Een voortgangsbalk en *Stoppen* staan eronder; stoppen laat alles zoals het was.
- Een plekje telt als **gevonden** als het goed lijkt op de schaduw (correlatie van minstens 0,45), ongeveer even diep is (tussen 55 en
  150 % van het origineel) en niet op de rand van het zoekgebied ligt. Een plekje dat ver ligt van waar de meeste liggen (meer dan 8
  pixels van het midden van de gevonden plaatsen, zodra het in minstens drie negatieven is gevonden) is een toevallige gelijkenis en
  valt weg. Waar het beeld druk is verbergt het stof zich: daar wordt **niets** toegevoegd, want een reparatie zou daar meer kwaad
  doen dan het stof. Is het stof er wel maar niet gevonden, dan pak je het met de hand.
- Wat gevonden is komt aan het eind bij de negatieven erbij, met dezelfde modus, grootte, rand en dekking als het origineel (een
  plekje dat al op die plek staat wordt niet nog eens toegevoegd), en de statusregel zegt hoeveel. **De N gezochte plekjes weer
  weghalen** haalt precies die plekjes weer weg (de plekjes die je er daarna aanpaste blijven staan). De miniaturen van de andere
  negatieven veranderen pas als je ze opent.
- Op de film Kentmere 400 (34 andere negatieven, twee plekjes van een leeg negatief) werden er 17 van de 68 gevonden, allemaal binnen 7
  pixels van de oorspronkelijke plek; 6 toevallige gelijkenissen verder weg vielen weg, en de rest lag in drukke delen van het beeld,
  waar het stof niet te zien is. Het zoeken duurde ruim 3 minuten. Na de reparatie is de schaduw weg (uitsneden met het contrast
  vier keer uitgerekt voor en na); een heel zwak randje kan overblijven als het plekje net iets kleiner is dan het stof.

## Filmrand wegsnijden (houderopening)

Als de rand van het beeld zelf niet te vinden is (dunne negatieven), neemt het programma de opening van de houder en snijdt
daarbinnen de filmrand weg. Die rand is licht in de scan, egaal van boven naar beneden, en het niveau ligt tussen dat van
de rand en dat van het beeld in. Eerst wordt overgeslagen wat nog geen egale rand is aan de buitenkant (de rand van de
houder, een stukje van het volgende beeld). Een boom of wolk die tegen de rand loopt is niet egaal en telt dus niet als rand.
Onbelichte film onderaan een beeld (zoals bij 15 tot 17, 20 en 21) is niet te onderscheiden van filmrand en wordt ook
weggesneden; dat deel is in de foto toch zwart.

## Filmformaat en de vorm van het kader

Elk filmformaat heeft een vaste vorm: een **135**-negatief is 24 x 36 mm (**2:3**), een **6 x 4,5** is **3:4** (het staat rechtop in de houder), een **6 x 7** is
eigenlijk **4:5** (net als een **4 x 5**), een **6 x 6** is **1:1** en een **6 x 9** is **2:3**. Dat helpt als één kant van het kader duidelijk is en de andere niet
(een dun negatief verbergt een rand, een lichte lucht een andere).
- Kies in het venster onder *Kader* het **Formaat** (het is hetzelfde veld als *formaat* in het tabblad Film, en geldt voor de hele film). Op de opdrachtregel: `--formaat 135`, en met
  `--instellingen` het formaat uit het tabblad Film. Zonder formaat doet het kader zoals voorheen.
- Het gevonden kader wordt de vorm van het formaat gegeven als het **3 tot 45 %** afwijkt (minder is meetruis, meer betekent een ander formaat of twee negatieven
  als één). Het formaat kan liggend of staand zijn: de vorm die het kader het dichtst benadert telt. Staat er rechtop 3:4 en is het kader 4:3, dan blijft het rechtop.
- Welke kant klopt, weet het niet. Een kader dat aan de **filmrand** is gevonden houdt zijn langste kant en volgt de vorm in de andere. Bij een kader uit de
  **houderopening** (de filmrand is niet te zien, waar alle kanten ruw zijn) probeert het programma alle mogelijkheden die in de opening passen: de breedte houden en de
  hoogte volgen, of de hoogte houden en de breedte volgen, elk vastgezet aan de ene kant, in het midden of aan de andere kant, en een kader dat de **hoogte van de
  opening** vult (96 %), vastgezet links, midden of rechts van het gevonden kader (een negatief en zijn houder horen bij elkaar). Het kader waarvan alle vier de randen op de
  **duidelijkste stappen in de scan** liggen (licht tegen donker: de filmrand of de houder tegen het beeld) wint; zo is één duidelijke kant genoeg. De afstanden waarop dat
  gemeten wordt zijn die van een volledige scan, dus een verkleinde scan geeft hetzelfde antwoord. Past niets in de opening, dan blijft het kader zoals het gevonden is. Een met de
  hand getekend kader blijft ongemoeid. In de regel onder het beeld staat "vorm van het filmformaat (2:3) toegepast".
- De boven- en onderrand van de houderopening wordt nu ook gemeten met de spreiding langs de rand (net als de zijkanten): een lichte voorgrond (water, zand) is geen filmrand
  meer en snijdt het kader niet meer te kort. Zet het **formaat goed**: staat er 135 bij een 6 x 7-film, dan wordt het kader in de vorm 2:3 geperst.
- De zwarte filmrand die er daarna om heen komt (*Zwarte filmrand rondom*) kan de vorm van de uitsnede weer een beetje veranderen, want hij groeit alleen zo ver als de
  opening toelaat. `examples/framecheck MAP` toont de kaders van een hele film (met `FORMAT=6x7` mét de vorm; `NEGDEBUG_FIT=1` toont de kandidaten en hun sterkte). Gemeten tegen de
  kaders die met de hand getekend waren: Blad_52 (6 x 7) en de films xx en xx+1 (6 x 7) overlappen voor 0,89 tot 0,98 (IoU); zonder formaat varieerde de verhouding van
  1,2 tot 1,8, met formaat is ze 1,25.

## Het kader opnieuw automatisch bepalen

Onder *Kader* staat de knop **Kader opnieuw automatisch bepalen**: hij zoekt het kader van het negatief op het scherm opnieuw, met het formaat en de zwarte filmrand van nu. Een
kader dat je met de hand hebt gemaakt gaat daarbij weg; **Mijn kader terugzetten** (staat er daarna naast, zolang je niet een ander kader van dit negatief wist) zet het
terug. Heeft het negatief een eigen kader, dan staat er "Dit negatief heeft een kader dat je zelf hebt gemaakt". De oude knop "Automatisch kader terug" is hiermee vervangen.

## Hoe het kader wordt gevonden

1. **Kader met filmrand:** de heldere filmrand rond een donkerder beeld; kanteling, uitsnede en filmbasis komen daaruit.
2. **Opening van de houder** (als 1 niet lukt of niet past, bijv. dunne negatieven): de lichte film binnen de ondoorzichtige
   houder, daarna ingekort met de filmrand (gemeten tegen de filmbasis).
3. **Heel beeld** als er geen rand te vinden is (bijv. een 4x5-vel zonder rand).
4. **`--right`:** de opening van de houder, het egale gat (of lege film) tussen twee negatieven, en daarvandaan het rechter beeld.

De filmbasis komt altijd uit de heldere filmrand of het gat, niet uit het beeld zelf.

## Wat je zelf moet bepalen

* Draairichting per bestand (het programma ziet niet of een scène zijwaarts of ondersteboven ligt).
* Of er gespiegeld moet worden (standaard wel; bij sommige scans niet, controleer aan tekst in het beeld).

## Bouwen

BWConvert wordt gebouwd binnen een LightCraft-checkout, als `apps/negconvert` (`lib.rs` = kern, `main.rs` = commando) en
`apps/negconvert-gui` (`gui/main.rs`, eframe/egui). `./build.sh` (zie de README) haalt LightCraft op, zet de bron op zijn plaats en bouwt;
daarna kan het ook met de hand: `cargo build --release -p negconvert -p negconvert-gui`, tests: `cargo test -p negconvert -p negconvert-gui`.
Zet `NEGDEBUG=1` om te zien hoe het kader gevonden wordt.

## Standaardwaarden

- Uitvoer is grijs; zonder eigen keuze gebruikt grijs de tooncurve **Linear** (bij kleur geldt de curve van de preset).
- Lenscorrectie van de scanlens en kleurfout verwijderen staan **aan**. Uitzetten kan in het venster of met
  `--geenlens` en `--geenkleurfout`.
- Instellingen die eerder in een `negconvert-instellingen.json` zijn bewaard houden hun eigen waarden.

## Sterren, verbergen en wissen (menu op de filmstrook)

- **Rechtermuisknop op een negatief** in de filmstrook (onderin, op elk tabblad behalve Film en Instellingen) geeft een menu met drie dingen:
  - **Sterren**: 0 tot en met 9; 0 is geen ster. Het getal staat als ★ in goud onder het plaatje. Met het gekozen negatief kan het ook met het toetsenbord:
    **Alt + 0 tot en met 9**. Alt is gekozen omdat het nooit botst met de andere toetsen: Ctrl + 1 tot 9 zijn de tabbladen en een losse toets
    is voor koppelingen (een koppeling aan een cijfer doet niets als Alt erbij zit). 1 tot 5 is gebruikelijk bij andere programma's, 1 tot 10 bij Amerikaanse; hier is het 0 tot 9, omdat dat
    met de cijfertoetsen te doen is.
  - **Verbergen**: het negatief staat niet meer in de balk en doet **nergens** meer aan mee: niet bij het volgende of vorige negatief, niet bij het omzetten van
    de hele film, het contactvel, het meten van de hele film of het zoeken naar stof. Er wordt niets gewist. Zodra er verborgen negatieven zijn staat onder de balk een vinkje
    **Verborgen negatieven tonen (n)**: dan staan ze gedimd achteraan, met het woord *verborgen*; ze zijn niet te kiezen, maar met de rechtermuisknop kies je **Weer tonen**.
  - **Wissen van de schijf…**: het negatief echt wissen. Er komt eerst een vraag (Enter doet niets, Esc breekt af); het bestand gaat **niet naar de prullenbak**. Mee gaan het
    `.xmp`-bestand ernaast (`neg_01.dng.xmp`), de instellingen en de scherpte die het programma ervan bewaarde, de sterren en de kleine plaatjes. Wat er al van gemaakt is
    (PSD, TIFF, JPG in hun mappen) blijft staan. Niet tijdens het omzetten van een film.
- De sterren en de verborgen negatieven staan in de map van de film, in `negconvert-beoordeling.json` (naam van het bestand, `sterren`, `verborgen`); een negatief zonder sterren en niet
  verborgen staat er niet in, en een map zonder beoordelingen krijgt geen bestand.
- Testhulpen: `NEGCONVERT_STRIPMENU=<nummer>` klikt met de rechtermuisknop op dat negatief van de balk, `NEGCONVERT_STRIPDO=stars:1:5,hide:0,showall,ask:2,delete:2` doet die dingen
  (nummers tellen in de map, vanaf 0) en schrijft op stderr hoe de balk eruit ziet, en `NEGCONVERT_KEYS` kent nu ook `down alt+5`.

## Miniaturen (filmstrook)

- Kleine JPEG's (260 px) staan in de map `thumbnails` naast de negatieven, als `naam.dng.jpg` (omgezet beeld) of
  `naam.dng.scan.jpg` (gewone scan, omgekeerd, tot het negatief is geopend of omgezet). Niets is ingepakt: de map mag je
  gewoon wissen, ze worden dan opnieuw gemaakt.
- De eerste (snelle) miniatuur komt uit het JPEG-voorbeeld dat de camera in het bestand zet (DNG, ARW; een RW2 van Panasonic wordt vaak verkleind gedecodeerd): alleen het begin van het bestand
  wordt gelezen. Heeft een bestand geen voorbeeld, dan wordt het negatief verkleind gedecodeerd (trager).
- Een miniatuur wordt alleen gebruikt als hij nieuwer is dan het negatief.
- Het omgezette beeld komt erin zodra je een negatief opent, bewerkt, of omzet (venster en commando).

## Haren en krassen

- Venster: vinkje "Haren en krassen verwijderen (automatisch)" met de schuif "Gevoeligheid haren" (0 tot 100, standaard 60);
  commando: `--haren N`. Hoger vindt ook zwakkere haren. Bewaard als `hair` in `negconvert-instellingen.json`.
- Een haar is lang en dun, donkerder dan de omgeving, ligt op rustige film (veel beelddetail eromheen telt niet) en heeft
  aan beide kanten dezelfde achtergrond. Randen van onderwerpen en takjes vallen daardoor af.
- Herstel: elk stuk wordt met dezelfde inhoudsbewuste inpainting als het stof hersteld, in een klein venster eromheen.
- Haren in het drukke deel van een beeld (bomen, gras) worden niet gevonden; die kun je met de hand als stof aanwijzen.

## Taal: Nederlands of Engels

- Op het tabblad **Instellingen** (*Settings*) kies je **Nederlands** of **English**. De keuze geldt voor het venster en de meldingen die
  erin verschijnen (ook de regel onder het beeld, de groepen van het tabblad *Kopiëren* en de laagnamen in een PSD die je dan maakt),
  gaat meteen in en wordt bewaard in `~/.config/negconvert/taal`. Standaard Nederlands. Wat je zelf invult en bewaarde namen (zoals een
  selectie "Lucht") veranderen niet. De opdrachtregel blijft Nederlands.
- Voor wie aan het programma werkt: elke tekst staat in beide talen bij elkaar waar hij gebruikt wordt, Nederlands eerst:
  `tr!("Uit", "Off")`, met ingevulde waarden `trf!("{n} negatieven", "{n} negatives")` (zie `lang.rs`).

## Het Loupedeck+ bij de schuiven en knoppen (MIDI)

- Het Loupedeck+ is een USB-MIDI-apparaat: Linux heeft er geen stuurprogramma voor nodig en BWConvert leest zijn poort zelf
  (`/dev/snd/midiC<n>D0`, het geluidskaartnummer vindt het programma in `/proc/asound/cards`). Een draaiknop stuurt relatieve stapjes (één stap
  vooruit of terug), een toets of het indrukken van een draaiknop stuurt een noot.
- **Op een andere computer**: het Loupedeck zelf werkt alleen op **Linux** (de poort `/dev/snd/midiC<n>D0` bestaat alleen daar; op Windows en macOS wordt
  het niet gevonden) en is tot nu toe alleen op de computer van de maker geprobeerd. Op een andere Linux-computer moet het apparaat met "Loupedeck" in de naam in
  `/proc/asound/cards` staan, de gebruiker de poort mogen lezen (de groep `audio`, als het bureaublad dat niet regelt) en geen ander programma de poort
  vasthouden. Toetsen van het toetsenbord en het muiswiel hebben geen apparaat nodig. De koppelingen staan in `~/.config/negconvert/midi.txt` (het programma
  zoekt de map via `HOME`): kopieer dat bestand naar de andere computer om ze mee te nemen. Een ander MIDI-apparaat dan het Loupedeck wordt nog niet herkend.
- Zet het aan op het tabblad **Instellingen**, bij **Loupedeck+ (MIDI)**: *Het Loupedeck+ gebruiken om schuiven en knoppen te bedienen*. Het staat standaard
  uit, want **één programma tegelijk** kan die poort lezen: staat het aan, dan krijgt bijvoorbeeld darktable de poort niet. Zet je het uit, dan laat BWConvert
  de poort los. Eronder staat of het apparaat gevonden is (*Verbonden: /dev/snd/midiC2D0*), of het niet gevonden is, of dat de poort niet te openen is
  (een ander programma heeft hem, of je mag hem niet lezen).
- **Alles koppel je op dezelfde plek**: op *Instellingen*, onder **Schuiven en knoppen koppelen**. Daar staat een kopje per onderdeel van het programma, dicht
  tot je het opent: **Algemeen** (negatieven, tabbladen, venster, zones en clipping), **Adjust**, **Kader**, **Conversie**, **Retouch**, **Burn & Dodge**, **Export** en
  **Kopiëren**. Onder elk kopje staan alle schuiven en knoppen van dat tabblad, elk met een eigen knop **koppelen**. Klik erop: een **schuif** koppel je aan
  een draaiknop door er aan te draaien, een **knop** aan een toets door erop te drukken (een draaiknop indrukken telt ook). Het nummer staat dan op de regel
  (*draaiknop 35*, *toets 95*). Klik nog eens om te stoppen zonder te koppelen (**Esc** stopt ook); **wis** haalt de koppeling weg; koppelen op een regel waar al iets staat
  vervangt het. Naast de schuiven in het venster zelf staat geen knopje meer. Een draaiknop hoort bij één schuif en een toets bij één knop; koppel je er een aan een
  tweede, dan laat hij de eerste los. Wat je koppelt wordt bewaard in `~/.config/negconvert/midi.txt` (gewone tekst, een regel per koppeling) en geldt voor alle films.
- **Een koppeling geldt alleen op het tabblad van zijn kopje**; alleen bij **Algemeen** geldt hij op elk tabblad. Zo kan dezelfde toets of draaiknop op elk tabblad iets anders doen, en heb je
  met een kleine controller met weinig knoppen genoeg: een draaiknop is op *Adjust* de belichting, op *Retouch* de penseelgrootte en op *Burn & Dodge* de kwast, een toets zet op *Retouch* een soort plekje aan
  en op *Burn & Dodge* een nieuwe selectie. Een toets onder *Algemeen* (Vorig en Volgend negatief, de tabbladen) werkt overal, behalve op een tabblad dat diezelfde toets zelf heeft gekoppeld: daar wint
  de koppeling van het tabblad. Een toets of draaiknop kan dus meerdere keren in de lijst staan, één keer per tabblad; koppel je hem op een tabblad aan een tweede knop, dan laat hij alleen op dat tabblad de eerste los.
  Op een tabblad dat bij zijn toets niets heeft staan (en niet bij *Algemeen*) doet de toets niets.
- **Schuiven**: de schuiven van *Adjust*, de kanteling en de zwarte filmrand bij *Kader*, de randmarge bij *Conversie*, de grootte, rand, dekking en gevoeligheden bij *Retouch*, en bij
  *Burn & Dodge* de kwast (grootte, hardheid, dekking) en alles wat de selectie doet (lichter of donkerder, gradatie, contrast, veer, gladstrijken, zachte rand, gaten dichten).
  Eén stap van een knop is **een honderdste van het bereik** van de schuif (net als een tik van het muiswiel); de gradatie schuift per drie stappen één gradatie op.
  Het beeld volgt snel terwijl je draait en wordt scherp een ogenblik nadat je ophoudt, zoals bij een schuif die je met de muis sleept.
- De draaiknop **indrukken** zet de schuif terug op zijn beginwaarde (0, of de waarde die een rechtsklik ook geeft; bij de gradatie de standaardgradatie). Het
  Loupedeck stuurt bij een druk op een draaiknop de noot met hetzelfde nummer als de knop. Een druk draait de knop vaak een tikje mee: de draaibewegingen van de eerste
  0,3 seconde na een druk worden daarom genegeerd. Neem je zo'n druk als toets voor een knop van het venster, dan wint de knop (de schuif gaat dan niet terug op zijn beginwaarde).
- **Knoppen**: een toets doet wat een klik op die knop doet; bij een vinkje of een keuze zet hij die om. Er staan onder meer **Vorig negatief**, **Volgend negatief** en **Vergrootglas**,
  de negen **tabbladen**, **Map openen…**, **Help** (de startpagina van de uitleg) en **Help van dit tabblad** (wat de toets **F1** op het toetsenbord ook doet), **Zones** en **Clipping** onder het beeld, bij *Adjust* de drie looks, bij *Kader* uitsnede en hele scan, kader opnieuw bepalen,
  spiegelen en draaien (0°, 90°, 180°, 270°), bij *Conversie* het kiezen van de filmbasis en het meten van de hele film, bij *Retouch* de drie soorten plekjes, stof zoeken, voorstellen overnemen of wissen
  en de plekjes wissen of terugzetten, bij *Burn & Dodge* een nieuwe, vorige en volgende selectie, de lucht, de pen en het gereedschap, de vinkjes van de selectie en het ongedaan maken, leegmaken en
  verwijderen, en bij *Export* het omzetten en het contactvel. Een knop reageert alleen als je hem op dat moment ziet: de toets voor *Burn & Dodge* doet op het tabblad *Film* niets. Het vergrootglas hoort
  bij **Adjust**: staat het venster op een ander tabblad, dan gaat de toets daarheen en zet het vergrootglas aan.
- **Zoom van het hele beeld**: bij **Algemeen** staat de zoom van het beeld, wat het muiswiel ook doet. Koppel een draaiknop: draaien zoomt in en uit (rond de muis als die op het beeld staat, anders rond
  het midden van wat je ziet), de knop **indrukken** zet het hele beeld weer in beeld. **Zoom: het hele beeld in beeld** doet dat ook als gewone toets.
- **Toetsen van het toetsenbord**: niet alleen het Loupedeck, ook de toetsen van het gewone toetsenbord kun je aan knoppen en schuiven koppelen, ook zonder Loupedeck. Het staat standaard uit: zet het vinkje
  **Toetsen van het toetsenbord aan knoppen en schuiven koppelen** aan (onder het kopje *Toetsenbord* op *Instellingen*; het Loupedeck hoeft daarvoor niet aan te staan). Dan staat in de lijst bij elke **knop** naast
  *koppelen* (de toets van het Loupedeck) een tweede knop **+ toetsenbord**: klik erop en druk op een letter, een cijfer of **F1** tot **F12**. Het wordt *toetsenbord F1*; **wis** haalt die toets weg en laat die van het Loupedeck staan.
  Zo koppel je bijvoorbeeld **Help** aan **F1**, of **Volgend negatief** aan een letter. Een toets van het toetsenbord doet wat een klik op de knop doet en hoort, zoals alle koppelingen, bij het tabblad van zijn
  kopje (bij *Algemeen*: overal). Je kunt elke letter, elk cijfer (0 tot en met 9) en F1 tot F12 nemen. De eigen sneltoetsen van het programma gaan allemaal met **Ctrl** (zie hieronder), dus een losse toets is altijd vrij voor een koppeling. Alleen **F1** is een losse toets: koppel je hem zelf aan iets, dan doet F1 dat op het tabblad waar de koppeling geldt. Er gebeurt niets zolang je in een tekstveld typt of Ctrl, Alt of Cmd ingedrukt houdt.
  **F1** doet zonder koppeling wat het al deed: de uitleg van het tabblad waar je bent openen. Koppel je F1 zelf aan iets, bijvoorbeeld aan **Help** (de startpagina), dan doet F1 dat.
- **Een toets vasthouden en draaien**: met een toets die je vasthoudt verander je met een draaiknop **of met het muiswiel** één zone of één schuif (een toets en een muis zijn genoeg, ook zonder Loupedeck; omhoog draaien is meer, een stap is een honderdste van het bereik); zonder toets doet de draaiknop gewoon wat er op het tabblad aan gekoppeld is. Zo is een
  controller met weinig draaiknoppen genoeg. De toets mag een toets van het **toetsenbord** zijn (zet het vinkje hierboven aan) of een toets van het Loupedeck. Er zijn twee dingen te koppelen:
  - **De draaiknop** voor vasthouden en draaien: onder het kopje **Toets vasthouden en draaien (de zones en elke schuif)**, bovenste regel. Je mag een draaiknop nemen die al ergens anders aan gekoppeld is, bijvoorbeeld
    draaiknop 33 (*Exposure* op het Loupedeck): die koppeling blijft staan. Kies je geen draaiknop, dan doet elke draaiknop mee zolang een toets vast is.
  - **De toets** zelf. Bij **elke schuif** staat naast *koppelen* (de eigen draaiknop van de schuif) een tweede knop **+ toets vasthouden**: klik erop en druk op een letter, een cijfer of F-toets van het toetsenbord (als dat aan staat)
    of op een toets van het Loupedeck. Het wordt *houd toetsenbord B* of *houd toets 95*; **wis** haalt alleen die toets weg, de draaiknop van de schuif blijft. Zo onthoud je dat **B** Blacks is en **H** Lichten, zonder dat de
    draaiknop een opschrift nodig heeft. Het kopje **Toets vasthouden en draaien** heeft verder elf regels **Zone 0** tot en met **Zone X**: dezelfde vasthoudtoets voor de elf zones.
  - Zolang de toets vast is, staat de naam van de schuif in kleur, en een stap is een honderdste van het bereik (bij de zones twee honderdste). De draaiknop **indrukken** terwijl je de toets vasthoudt (alleen als je hierboven
    een draaiknop koos) zet de schuif of zone terug op de beginwaarde. Bij de zones is het cijfer onder de schuifjes onderstreept. Het beeld laat de zone in kleur zien zodra je er **Shift** bij indrukt; zonder Shift zie je de foto veranderen terwijl je draait. De sectie **Zones** moet open staan.
  - Een toets om vast te houden hoort bij het tabblad van zijn schuif: dezelfde letter kan op Retouch iets anders vasthouden dan op Adjust. De zonetoetsen werken op Adjust en bij de selecties van Burn & Dodge.
- Welke kant op is vooruit hangt van de knop: staat het verkeerd om, zet dan **Draairichting omkeren** aan (geldt voor alle draaiknoppen). **Alle koppelingen wissen**
  maakt de hele lijst leeg.
- Voor wie aan het programma werkt: `NEGCONVERT_MIDI=<bestand of poort>` leest dat in plaats van het Loupedeck (een gewoon bestand met MIDI-bytes werkt als testhulp),
  `NEGCONVERT_MIDI_CONFIG=<bestand>` kiest een ander bestand voor de koppelingen en `NEGCONVERT_MIDI_OPEN=1` laat de kopjes op de instellingenpagina open beginnen. Een nieuwe knop of schuif met een
  naam (`mslider!`, `slider_k`, `midi_press`) moet ook in `midi_actions()` staan, anders slaat een test alarm.

## Kleur: preset en Grijs / Kleur op het tabblad Film

- De **preset** en de keuze **Grijs / Kleur** staan op het tabblad **Film**, onderaan, in het blok *Kleur*, en gelden voor de hele film (elk negatief
  van de map krijgt ze). Je ziet dat blok alleen als je op het tabblad **Instellingen** het vinkje **Kleur tonen op het tabblad Film** aanzet
  (bewaard in `~/.config/negconvert/kleur`); standaard is het uit, want standaard is zwart-wit. Zonder het blok blijft de preset *Standard*.
- Een film waarvan een negatief op kleur staat laat het blok altijd zien, zodat je het op grijs terug kunt zetten. Aan de omzetting verandert
  het vinkje niets.
- De kleurinstellingen zelf (witbalans, temp, tint, verzadiging, kleurmodel, kleurbalans) staan op het tabblad **Licht**, in de sectie *Kleur*, en
  alleen bij een negatief dat op kleur staat: ze gaan over het beeld en je ziet daar het voorbeeld.

## Tabbladen: Film, Kader, Conversie, Licht, Retouch, Burn & Dodge, Kopiëren, Export, Instellingen

De volgorde is die waarin je een negatief afwerkt. (Het oude tabblad *Negatieven* heet nu **Licht**, en *Kader & conversie* is gesplitst in
**Kader** en **Conversie**.) Het venster begint op *Film*, de eerste stap; de tabbladen *Film* en *Instellingen* laten geen beeld zien, dus kies voor het beeld een van de andere.
Op *Kopiëren* (net voor *Export*) kies je van welk negatief (het open negatief), naar welke (alle andere of één) en wat (de groepen).
De knoppen *Standaard* (*Reset*) en *Instellingen kopiëren…* onderaan *Licht* zijn weg: *Instellingen van deze foto wissen* (bij *Conversie*) doet wat *Reset*
deed, met een vraag vooraf en ongedaan maken, en kopiëren gaat via het tabblad.


- **Kader**: *Kader* (uitsnede en hele scan, formaat, kanteling, zwarte filmrand), *Beeld* (spiegelen, strook van twee, draaien) en *Lens van de
  scan*. Onderaan de knoppen om de instellingen van een foto of van de hele film te wissen.
- **Conversie**: *Voor de conversie (meting)*: randmarge, filmbasis (met de hand kiezen in de scan, of meten), *Meet de hele film* en *Hele film
  instellen: gradatie en helderheid*. Onderaan dezelfde wisknoppen.
- **Licht**: *Toon en licht* (tooncurve, gradatie, belichting, helderheid, contrast, clips...), *Zones*, *Haze, texture en clarity*, *Detail* en
  voor een negatief op kleur *Kleur*.
- **Film**: gegevens per film (per map), niet per foto: camera, film, filmformaat, datum (jaar of jaar-maand), methode
  (Hand of Jobo), ontwikkelaar, verdunning, temperatuur, tijd en opmerkingen. Ze worden direct bewaard in
  `film-info.json` in de map. De knop "Kies" naast een veld toont wat je eerder hebt ingevuld (bewaard in
  `~/.config/negconvert/geschiedenis.json`). Onderaan, alleen als kleur aan staat, het blok *Kleur* met preset en Grijs / Kleur voor de hele film.
- **Burn & Dodge**: selecties tekenen op het beeld en die lichter of donkerder maken, of het contrast aanpassen (zie hieronder).

## Burn & Dodge

- Teken met de muis op het beeld (elke beweging wordt gevolgd, niet van punt naar punt). Waar lijnen elkaar kruisen, of dicht bij
  elkaar of bij hun eigen begin komen, is het omsloten gebied de selectie. Meerdere lijnen samen kunnen één gebied insluiten.
- Na het tekenen: **Gladstrijken** (rondt de omtrek af), **Zachte rand** (veer) en **Gaten dichten** (hoe ver lijnen uit elkaar
  mogen eindigen en toch sluiten). Per selectie: **Lichter/donkerder in stops**, **Andere papiergraad voor deze selectie (Multigrade)**, **Contrast (rekt de tonen, geen papier)** en **Omkeren**.
- Gebeurt bij het omzetten vanuit het RAW-bestand, als laatste stap, na alle globale correcties: het licht wordt in lineair
  licht toegevoegd (een stop is een stop; met **Licht vóór de toonkromme** juist vóór de kromme, zie hieronder), met een andere papiergraad wordt het negatief voor de selectie
  opnieuw op het papier gezet; het contrast draait om de gemiddelde toon van de selectie. De selecties staan per negatief in `negconvert-instellingen.json`; er wordt niets in het
  RAW-bestand of de PSD achteraf aangepast. Zonder selecties is de uitvoer ongewijzigd.
- Pen **Toevoegen** (oranje lijnen) maakt de selectie, pen **Verwijderen** (cyaan lijnen) haalt een omsloten gebied er weer uit.
  Shift = tijdelijk de andere pen. "Laatste lijn ongedaan" neemt de laatst getekende lijn terug, welke pen het ook was.
- Scrollen = zoomen; rechtermuisknop of Ctrl+slepen = verschuiven. De lijn die je op dat moment tekent is rood.

- De knop **Selectie tonen (Ctrl+M)** bovenaan het tabblad (en de toets **Ctrl + M**) zet de oranje vlek en de lijnen van alle selecties op het
  beeld uit of aan, om te zien wat je wijzigingen met het beeld doen. Het ronde kwastje en de streek of lijn die je op dat moment maakt blijven
  zichtbaar.

### De kwast

- Naast **Lijn (omsluiten)** heeft elke selectie het gereedschap **Kwast (verven)**: je verft over het beeld zoals je in het
  masker van Photoshop of GIMP verft, en wat je verft wordt aan de selectie toegevoegd (oranje pen) of eruit gehaald (cyaan pen;
  Shift of **Ctrl + E** = tijdelijk de andere pen). Een klik is een stip. Tijdens het verven zie je de streek meteen zoals hij
  wordt: een zachte vlek in de kleur van de pen, zonder lijnen of randen. Het beeld met de nieuwe selectie volgt even later.
- **Kwastgrootte** loopt van 10 tot 1000 pixels van de scan (de straal van de kwast; toets **[** en **]**). De ronde cursor op het
  beeld laat zien hoe ver de kwast reikt en, als hij zacht is, met een tweede cirkel waar het volle deel ophoudt.
- **Hardheid** (0 tot 100 %) is het deel van de straal dat vol is; daarbuiten loopt de kwast zacht uit tot de rand. Bij 100 % is de
  rand scherp (op ongeveer een pixel na), bij 0 % loopt hij van het midden naar de rand geleidelijk uit.
- **Dekking** (1 tot 100 %; toets **1** t/m **0** voor 10 tot 100 %) is wat één keer over een plek gaan geeft waar de kwast vol is.
  Elke keer dat de kwast er weer overheen komt bouwt voort op wat er al is, zoals in Photoshop en GIMP: met 10 % geeft de eerste keer
  10 %, de tweede keer 19 % en tien keer 65 % (`1 − 0,9^10`); het wordt nooit meer dan 100 %. Je hoeft de muisknop daarvoor niet los
  te laten: ga je in één streek heen en weer over dezelfde plek, dan telt elke keer dat de kwast de plek verlaat en terugkomt
  als een nieuwe keer. Eén keer langs, hoe langzaam ook, geeft niet meer dan de dekking, en een klein kringeltje binnen de breedte
  van de kwast telt als één keer (de kwast is dan de hele tijd op de plek gebleven). Met de pen Verwijderen werkt het omgekeerd:
  50 % laat van wat er staat de helft over. Dekking en hardheid worden per streek bewaard, dus je kunt in één selectie met
  verschillende kwasten werken, en latere streken veranderen de eerdere niet.
- De selectie met de kwast is een masker met waarden van 0 tot 100 %: dat is wat ervan in het beeld komt en wat als laagmasker in
  de PSD terechtkomt. De schuif **Zachte rand** werkt alleen op de lijnen; bij de kwast bepaalt de hardheid de rand.
- De kwast werkt in elke selectie: een zelf getekende, een automatisch gevonden lucht (om een tak, een gebouw of een wolk bij te
  werken), of een lege selectie waarin je alles met de kwast verft. De kwast gaat boven de lijnen (eerst de lijnen, dan de
  streken in de volgorde waarin je ze maakte); Gladstrijken, Gaten dichten en Zachte rand werken op de lijnen.
- **Laatste streek ongedaan** neemt de laatste lijn of streek terug, in de volgorde waarin ze zijn gemaakt; **Selectie leegmaken**
  haalt alle lijnen en streken weg. Streken staan met de lijnen in `negconvert-instellingen.json` (`paint`).
- Zolang een schuif ingedrukt is, toont het venster elk tussenresultaat dat nieuwer is dan wat er staat (een voorbeeld kost een
  halve seconde of meer, en bij elke beweging komt een nieuwe vraag); het beeld volgt de schuif dus in stappen, in plaats van pas
  te veranderen als je loslaat.

### De lucht automatisch selecteren

- De knop **Lucht automatisch selecteren** zoekt het gladde gebied dat aan de bovenkant van het beeld hangt en maakt er een
  selectie "Lucht" van (ongeveer 0,15 seconde, ook op een scan van 40 megapixel). Daarna werkt de selectie als elke andere: de
  omtrek bestaat uit gewone lijnen, dus je kunt hem bijwerken met de pennen, de zachte rand veranderen of hem weer verwijderen.
  De selectie verandert zelf niets aan het beeld tot je het licht verandert (bijvoorbeeld −1 stop). De rand is zacht (Zachte rand
  10) en ligt een klein stukje over het land (gebouwen, bomen), zodat het zachte deel van de overgang op het land valt en er
  geen lichte gloed langs de skyline ontstaat; wil je een zachtere of strakkere overgang, dan verander je "Zachte rand (veer)".
- De oranje waarschuwing "De lijnen sluiten nog niet" heeft een vaste plek in het tabblad (het tabblad springt niet meer als ze
  komt of gaat) en verschijnt pas als de lijnen na anderhalve seconde nog niets omsluiten.
- Hoe het zoekt: de scan wordt verkleind (korrel verdwijnt) en omgezet in dichtheid; waar die langzaam verandert (lucht en
  wolken) is het kandidaat, waar die snel verandert (een skyline, een tak, een gebouw) niet. Wat daaraan vastzit vanaf de
  bovenkant is lucht; een wolk met een scherpe rand binnen de lucht wordt weer opgevuld (wat helemaal door lucht omsloten is en
  de rand van het beeld niet raakt, kan geen land zijn); een donker, vlak gebied (de rand van de houder, zwart film) is geen
  lucht. De bovenkant volgt de draaiing van het beeld (Draaien 90°, 180°, 270°).
- De selectie blijft kloppen als je daarna het kader verandert (een ander filmformaat, "Kader opnieuw automatisch bepalen", een
  zelf getekend kader): waar de omtrek het beeld verlaat loopt hij langs de rand van het beeld verder, dus hij sluit altijd. Een
  selectie die je bij een groter kader maakte, wordt niet langer leeg. Dit geldt voor alle selecties met lijnen, ook zelf getekende.
- Het zoekt niets als er geen groot gebied (minder dan 5 % van het beeld) aan de bovenkant hangt, of als het gladde gebied ook
  de onderkant vult (mist, sneeuw, een donkere ruimte, een witte muur): dan staat er in de statusregel dat er geen lucht is
  gevonden en teken je de selectie met de muis. Getest op zestien negatieven (xx en xx+1, de China-foto): de skyline,
  boomtoppen en gebouwen worden gevolgd, wolken en de zon zitten erin, de zwarte houderrand en kale takken niet. Twee
  scènes (een donker bos en een nachtfoto) leveren geen lucht op, zoals de bedoeling is.
- **Licht vóór de toonkromme** (vinkje per selectie, standaard aan voor een nieuwe selectie; een bewaarde selectie blijft zoals ze was): het licht gaat naar het negatief,
  vóór de toonkromme, zoals onder een vergroter. Een heldere lucht die door belichting, helderheid of contrast is afgeknepen
  heeft in de scan nog wolken: met het licht vóór de kromme komen die terug. Met het vinkje uit gaat het licht naar het klare
  beeld: wat al wit was wordt dan alleen grijs en vlak, en de korrel komt niet terug (de lichten van een dicht negatief liggen onder de
  tenen van de papierkromme en zijn zonder doordrukken al een vlak plateau; pas met het licht vóór de kromme komt de korrel erin terug,
  en een doordruk van −0,2 stop is daarvoor te zwak, rond −1 stop werkt het). De korrel is wat een analoog negatief van een digitale foto
  onderscheidt, daarom staat het vinkje standaard aan. Een selectie met dit vinkje laat het hele beeld
  nog een keer omzetten (de selectie neemt zijn pixels uit die tweede omzetting); contrast en zones van de selectie werken daarna.
  Voorbeeld (china 028, belichting +0,9, helderheid 50, contrast 69): −1 stop op de lucht na de kromme geeft een vlak grijs vlak,
  −1 stop ervoor geeft de wolken terug.

## Zwarte filmrand en randmarge

- De uitsnede neemt een stukje van de zwarte rand van het negatief mee: standaard 3% van de beeldgrootte aan elke kant
  (venster: "Zwarte filmrand rondom (%)", commando: `--rand N`). Dit gaat niet verder dan de holderopening en geldt alleen voor
  een automatisch kader; een kader dat je zelf tekent is precies wat je tekende. Gemeten aan het LightCraft-handkader van
  `Film_54_03` (zelfde scan): 3% rondom komt daar op ±0,7% na mee overeen.
- De randmarge van de meting (Border Buffer) staat nu standaard op 10% (was 3%), zodat de zwarte rand en de kant van het beeld
  de meting van zwart en wit niet beïnvloeden.

## PSD met lagen

- Standaard schrijft een omzetting een PSD met lagen zodra er retouch of burn & dodge is (uitzetten: vinkje in het venster, of
  `--vlak`): **Basis** (na de globale correcties, zonder retouch), **Retouch: stof en krassen** (de gerepareerde versie, met een
  laagmasker dat precies het herstelde gebied beslaat: stof, haren en handmatige plekjes), en per selectie
  **Burn & Dodge: naam (stops, contrast)** met de selectie als laagmasker. De samengevoegde afbeelding in het bestand is het
  eindresultaat, dus programma's die lagen negeren tonen hetzelfde.
- In PhotoCraft kun je zo een verkeerd gerepareerde plek uit het masker schilderen, de dekking van een laag verlagen of een laag
  uitzetten. Met retouch duurt een omzetting ongeveer twee keer zo lang (de afbeelding wordt ook zonder retouch gemaakt).

## DNG om verder te werken in darktable of LightCraft

- Naast de PSD en de TIFF kan BWConvert het eindbeeld schrijven als **lineaire DNG**: in het venster het vinkje *DNG: lineair, 16-bit float, om
  verder te werken in darktable of LightCraft* op het tabblad Export, op de opdrachtregel `--dng` (ook) of `--alleen-dng`. Het bestand komt in `dng/` naast
  de negatieven, met `-positief` achter de naam (zo gaat het nooit over de scan, die zelf ook een DNG kan zijn).
- Het is het soort bestand dat LightCraft zelf een gerenderde DNG noemt (dezelfde schrijver): 16-bit float, drie kanalen (`LinearRaw`, geen
  mozaïek), lineair licht met de primaire kleuren van sRGB (`ColorMatrix1` en `ForwardMatrix1`), een neutraal wit (`AsShotNeutral` 1-1-1) en een
  rechte profiel-tooncurve, bedoeld om een raw-programma zijn eigen curve niet over het afgewerkte beeld te laten leggen (LightCraft
  doet dat zo; darktable leest die curve niet, zie *Darktable* hieronder). Het 16-bit resultaat wordt in BWConvert overal als
  beeldwaarden gelezen (de zones, het voorbeeld, de TIFF), dus het gaat met de sRGB-curve naar lineair licht voor het in de DNG komt. Een
  zwart-wit resultaat is drie gelijke kanalen.
- **Wat erin zit is wat het venster laat zien**: tooncurve, zones, Witclip en Zwartclip, Haze, texture en clarity, Detail, Burn & Dodge. Wil je
  de tonen liever in darktable of LightCraft doen, zet dan hier de *Tooncurve* op *Linear* (vlak) en laat contrast en zones op 0, en schrijf dat.
  De lenscorrectie en de filmbasis zijn altijd verwerkt; die doe je niet nog eens.
- **De scancamera en de lens staan er niet in** (geen merk, model of lens): de lens is al gecorrigeerd en een programma mag dat niet nog eens
  doen. Wat je zelf schreef (titel, bijschrift, trefwoorden, auteur, rechten) en het tijdstip van de opname gaan wel mee; als software staat er
  BWConvert.
- Gecontroleerd: LightCraft's eigen raw-lezer opent de DNG van een echte scan van 7549 x 5856 en geeft hetzelfde beeld als de TIFF van dezelfde
  export (de grootste afwijking 16 stappen van 65535, gemiddeld 1,9: de nauwkeurigheid van een half float); `examples/dngcheck` doet die
  vergelijking.
- **Darktable** (5.6.1, uitgeprobeerd met `darktable-cli` op een scan met en zonder tooncurve): het bestand opent goed, met neutrale grijzen en
  de juiste afmetingen, maar darktable behandelt het als een raw-bestand en legt zijn eigen standaardwerkstroom erover. Bij de
  standaardinstelling (*scene-referred (filmic)*) wordt het beeld lichter en worden de hoge lichten ingedrukt: de mediaan van de
  helderheid ging van 82 naar 103 (op 255) en het 99,9e percentiel van 255 naar 235. Met *scene-referred (sigmoid)* (mediaan 100) en
  *display-referred (legacy)* (mediaan 110) komt het ook niet overeen. Het DNG-label *BaselineExposure* en een belichtingscorrectie in de
  metagegevens veranderen daar niets aan: beide geprobeerd (+0,7 en -0,7 stop), de uitvoer was gelijk. De profiel-tooncurve leest darktable
  niet.
- **Zet in darktable de werkstroom op *geen***: *Voorkeuren*, tabblad *processing* (verwerking), *auto-apply pixel workflow defaults*
  (*standaardwaarden voor pixel workflow aut. toepassen*), kies *none* (*geen*). Dan geeft darktable het beeld van de TIFF terug: gemiddeld
  0,06 verschil van 255 per kanaal, het grootste 7 stappen. De instelling geldt voor foto's die je daarna voor het eerst opent; een foto die
  darktable al kent, houdt wat hij ervoor bewaarde (in een geopende foto zet je *exposure* en *filmic rgb* of *sigmoid* uit). Daarna werk je
  er in darktable gewoon verder aan.
- Gebruik je liever darktable's eigen filmic of sigmoid, schrijf dan de DNG met *Tooncurve Linear* en contrast en zones op 0, zodat er geen
  tweede tooncurve overheen komt. Ook dan maakt darktable het beeld bij de standaardwerkstroom lichter (de mediaan van een vlakke scan ging
  van 96 naar 120), omdat hij een raw-bestand verwacht.
- Kosten bij 61 megapixel: een bestand van ongeveer 100 MB, ongeveer 1 seconde extra en 0,4 GB meer geheugen bovenop de piek.

## JPG (om te delen of te versturen)

- Het vinkje *JPG* op het tabblad Export schrijft het eindbeeld (zoals de vlakke TIFF: met retouch, burn & dodge en alle correcties) als
  **8-bit JPEG** op volle grootte in `jpg/<naam>.jpg` naast de negatieven. Zwart-wit wordt één grijs kanaal, kleur wordt RGB; het bestand
  draagt het sRGB-profiel (zie *Kleurprofiel in de bestanden*).
- **Kwaliteit** stel je in van 1 tot 100 % (begint op 90 %). Hoger bewaart meer detail en korrel en geeft een groter bestand; boven 90 %
  groeit het bestand snel met weinig zichtbaar verschil.
- Versienummers werken zoals bij de andere bestanden (`film_01-1.jpg`).
- Alleen in het venster: de opdrachtregel heeft nog geen optie voor JPG.

## Kleurprofiel in de bestanden

De waarden die BWConvert schrijft zijn beeldwaarden op de sRGB-curve (zoals het hele programma ze leest). Een bestand zonder profiel laat een
ander programma raden, en een programma dat voor een grijs bestand een eigen grijsprofiel kiest (een puntvergroting, bijvoorbeeld) toont de
tonen anders. Daarom zit er nu in elk bestand een profiel:
- **PSD** (plat en met lagen), **TIFF** en **JPG**: het sRGB-profiel bij drie kanalen, een grijsprofiel met dezelfde sRGB-curve bij één kanaal. De
  DNG heeft zijn eigen kleurgegevens (lineair licht met de primaire kleuren van sRGB).
- De profielen worden door BWConvert zelf gemaakt (`icc.rs`, ICC-versie 2.1, die elk programma leest): een matrix/curve-profiel met de sRGB-primaire
  kleuren (IEC 61966-2-1, voor D50 aangepast met Bradford) en de sRGB-curve als tabel van 1024 stappen; het grijsprofiel is alleen de curve. Er is
  geen profielbestand van een ander programma gebruikt.
- Nagekeken met een tweede lezer (Pillow/LittleCMS): beide profielen worden herkend (`RGB`, `GRAY`), en een omzetting van het profiel naar het
  ingebouwde sRGB geeft hooguit 1 trap verschil op 255 (afronding).
- Het beeld zelf verandert niet; alleen wat een programma ervan denkt. De tests (`every_file_carries_the_profile...`) controleren dat elk
  bestandstype het juiste profiel draagt.

## Vlakke TIFF (voor het printen)

Naast de PSD (of in plaats ervan) schrijft een omzetting een **vlakke TIFF**: het eindresultaat zoals de PSD het samengevoegd toont,
dus mét retouch, burn & dodge en alle correcties, maar zonder lagen. Het bestand komt in `tiff/<naam>.tif` naast de negatieven.
- **16-bit RGB**, ook voor een zwart-wit beeld (drie gelijke kanalen): het printprogramma van de gebruiker leest een 16-bit TIFF met
  één grijs kanaal niet, wel RGB. Wil je toch één grijs kanaal, kies dan *Kanalen: Grijs* (opdrachtregel: `--tiffgrijs`). Het bestand draagt
  het sRGB-profiel (bij één kanaal een grijs profiel met dezelfde curve); er zit geen resolutie in, net als in de PSD.
- Standaard **ZIP** (Adobe Deflate), dat werkt in het printprogramma van de gebruiker (kleur, 16-bit). **LZW** en **geen** compressie
  zijn ook te kiezen. Alle drie verliezen niets. Een kleurenbeeld van 4118 x 2738 px: 68 MB onverpakt, 53 MB met ZIP; filmkorrel pakt
  slecht in, en LZW wordt zelfs groter dan onverpakt. Een zwart-wit beeld als RGB is ongeveer 1,3 keer zo groot als als grijs kanaal.
- **Wat er wordt geschreven staat standaard uit.** Op het tabblad **Export** staan de vinkjes *PSD*, *TIFF*, *DNG* en *JPG*
  (met *Kanalen* en *Compressie*), allemaal uit bij het starten; ze worden niet per negatief bewaard. **Hele film omzetten** vraagt
  altijd eerst wat het moet worden (PSD, TIFF, DNG, JPG of een combinatie), met de vinkjes zoals ze staan. **Dit negatief omzetten** doet het meteen als
  er iets aanstaat, en vraagt het anders ook.
- "Klaar" in de filmstrook betekent dat er een PSD, een TIFF, een DNG of een JPG van is.
- Op de opdrachtregel blijft de PSD de standaard: `--tiff` (ook een TIFF), `--alleen-tiff` (geen PSD), `--dng` (ook een DNG),
  `--alleen-dng`, `--tiffcompressie zip|lzw|geen`, `--tiffgrijs`. Wat er geschreven wordt komt altijd van de opdrachtregel, ook met
  `--instellingen`: de bewaarde instellingen van een negatief bepalen het beeld, niet het bestandstype. `examples/exportas` zet één negatief met zijn bewaarde instellingen om naar een TIFF (kleur of grijs, elke compressie).
- Instellingenbestanden van versie 4 en ouder hadden de keuze PSD/TIFF wel bewaard; die wordt bij het laden weggelaten.

## Zones (zonesysteem)

- Balk onder het beeld (tabbladen Licht en Burn & Dodge): **Zones: Uit / Kleur / Grijs / Raster**.
  Elke toon valt in een van de elf zones, 0 (zwart) tot X (wit), met V als middengrijs (18% reflectie): van zwart tot middengrijs
  in vijf gelijke stappen van de helderheid van het beeld, van middengrijs tot wit in vijf stappen. Zo lees je de zone direct af
  van de afdruk.
- **Kleur**: de zones als kleuren over de foto (zwart, blauw, turkoois, groen, geel, oranje, roze, wit) met het zonenummer op de
  grote vlakken. **Grijs**: de foto in de grijstinten van de zones. **Raster**: grove vakjes (24 langs de lange zijde) met het
  zonenummer.
- De legenda toont per zone het aandeel van het beeld; beweeg over een vakje om alleen die zone te zien. Onder de muis staat de
  zone van het punt waar je wijst. Een lichte vervaging (tegen korrel) voorkomt dat de zones spikkelen.

### Zones lichter of donkerder maken

- **Hele beeld** (tabblad Licht, onder "Toon en licht"): elf lange verticale schuiven, één per zone, van −1,0 tot +1,0 *zone* (1,0 is precies een stap van de zonebalk, ongeveer een stop: die toon zit dan in de naastgelegen zone).
  1,0 is één stap van de zonebalk onder het beeld (op dezelfde schaal als de overlay). Een zone die je verschuift neemt de
  zones ernaast een stukje mee: **Veer naar de volgende zones** (0 tot 100%, standaard 70) bepaalt hoe zacht dat gaat; bij 0 is
  het hard, bij 100 loopt het van het midden van de ene zone naar het midden van de volgende. Beweeg over een schuif om alleen
  die zone op het beeld te zien (ook als de overlay uit staat). Dit is een globale correctie, vóór retouch en burn & dodge.
- **In een selectie** (tabblad Burn & Dodge, "Zones in deze selectie"): dezelfde elf schuiven, maar alleen binnen de selectie, met
  een eigen veer. Zo kun je in een stuk lucht de zones van de rest van de lucht lager zetten en de zones van de wolken op 0
  laten, zodat de wolken blijven zoals ze zijn. De zonecorrectie komt eerst, daarna het licht (stops) en het contrast van de
  selectie. De zones van de selectie gaan ook mee in de laag met laagmasker in de PSD.

## Icoon

- Het icoon is een Nikon F2 Photomic met de DP-12-zoeker (getekend naar een foto) en een Nikkor 50mm f/1.4 (met het opschrift rond de
  lens), van voren, in de map `icon/`: `negconvert.svg`, PNG's van 16 tot 1024 pixels en `make_icon.py` waarmee ze worden gemaakt (alleen Pillow nodig;
  aanpassen kan in de lijst `SHAPES`).
- Het venster zelf gebruikt `gui/icon-256.rgba` (ingebouwd in het programma). Voor het startmenu en de taakbalk staan de PNG's en de
  SVG in `~/.local/share/icons/hicolor/` en wijst `~/.local/share/applications/negconvert.desktop` ernaar (`Icon=negconvert`).

## Clipping-indicator

- In de balk onder het beeld (tabbladen Licht en Burn & Dodge), tweede rij "Clipping:": twee knoppen die je los van elkaar aan en
  uit zet. **Hoge lichten (wit)** tekent zuiver wit rood op het beeld, **Schaduwen (zwart)** tekent zuiver zwart blauw. Op de knop staat
  het aandeel van het beeld dat geclipt is; **Ctrl + J** zet beide aan of uit.
- Wit is: alle kanalen 254 of 255 in het voorbeeld; zwart: alle kanalen 0 of 1. Het voorbeeld is het 16-bit resultaat naar 8 bit, dus
  dit zijn de waarden die het uiteinde van het bereik bereiken. Eén geclipte pixel blijft zichtbaar als het beeld wordt verkleind.
- Is er niets geclipt (geen wit en geen zwart), dan staat naast de knoppen een melding dat het beeld waarschijnlijk flets is; ontbreekt
  alleen wit of alleen zwart, dan zegt de melding dat dat uiteinde waarschijnlijk flets is. De percentages staan altijd op de knoppen,
  ook als de indicator op het beeld uit staat.

## Witclip en Zwartclip

- **Omhoog is minder clipping**, omlaag is meer. 0 is de gewone normalisatie (ongeveer 0,3% van het beeld mag aan elk uiteinde
  wegvallen). **Onder 0** wordt meer afgeknipt, 1% extra per stap, voor een hardere, afdrukachtige toonomvang. Boven 0 blijven het
  witpunt en het zwartpunt waar de meting ze zette: wat gebeurt aan de uiteinden, gebeurt zonder de rest van het beeld te raken.
- **Witclip boven 0 herstelt de lichten met een zachte schouder.** De allerlichtste tonen worden voor de conversie naar beneden
  gebogen: een kwart stop onder wit per stap boven 0 (bij +1 de lichtste kwart stop, bij +5 de lichtste 1,25 stop van de 3 stops tussen
  zwart en wit). Alles daaronder blijft bit voor bit hetzelfde; wat voorbij wit lag (en afgeknipt zou zijn) behoudt zijn verschillen en
  komt net onder wit uit, want daar zit informatie. Alle kanalen gaan evenveel stops omlaag, dus de kleuren houden hun balans. Het
  afknippen begint waar de conversie echt knipt: na Belichting, Witten en de kleurcorrectie (Temp, Tint, look, verzadiging); de schouder
  rekent daarmee en schuift mee. Ook de selecties van Burn & Dodge met "licht vóór de curve" krijgen de schouder.
- **Zwartclip boven 0 tilt de allerdonkerste tonen een beetje op.** Onder het zwartpunt valt niets te herstellen (een leeg negatief heeft
  geen informatie), dus dit herstelt niets: het maakt de donkerste tonen lichter, zodat zwart niet meer pure zwart is en ook zone I iets
  lichter wordt. Het gebeurt op het resultaat, in de 255 niveaus van het 8-bit beeld, na de tooncurve en de zones en vóór Burn & Dodge: de knik ligt 8 niveaus
  boven zwart per stap boven 0 (bij +5 op 38). Zwart komt op een derde daarvan (bij +5 op ongeveer 14, bij +3 op 8, bij +1 op 2), zone I
  komt een paar niveaus omhoog, en alles boven de knik verandert niet. De volgorde van de tonen blijft, en van elke stap blijft minstens
  een derde over. (Vroeger schoof Zwartclip boven +1 het zwartpunt naar buiten, wat de hele foto vlakker maakte, en op een negatief waarvan
  het zwart al op de filmbasis ligt deed het niets.) Het printerzwart (**Zwartniveau**) blijft een apart, groffer middel dat alles omhoog
  schuift; ze tellen op.
- Beide sliders: de clipping-indicator volgt. Bij Witclip boven 0 wordt er niets meer afgeknipt aan de lichtkant, dus het rood bij
  *Conversie* verdwijnt. Bij Zwartclip verliest een pixel de markering "afgeknipt op het zwartpunt" zodra de lift hem minstens 2% van
  het bereik lichter maakt; wat daarna nog in zone 0 valt (de laagste 11 van 255), blijft blauw omdat het nog altijd zwart zonder
  tekening is. Het zwartste zwart komt bij +1 tot +4 op 2 tot 11, dus nog in zone 0: het blauw wordt kleiner naarmate de lift meer tonen boven de
  11 tilt (op de testscan van 2,7% naar 1,4% bij +3) maar blijft staan; pas bij +5 (zwart op 14) valt er niets meer in zone 0. *Beeld* telt altijd wat het beeld echt is. De gele aanwijzing over de meting ("De conversie knipt … %
  af, ingesteld is …") telt wat de conversie op het zwartpunt afknipt ook als de lift het opgetild heeft: ze gaat over de meting
  (verklein de Randmarge), die Zwartclip niet verandert.
- Dit is omgekeerd aan hoe het eerst werkte (toen was de waarde het percentage dat mocht wegvallen). Bestaande
  `negconvert-instellingen.json`-bestanden (versie 1) worden bij het openen automatisch omgezet; bij het opslaan worden ze versie 2. Op de
  opdrachtregel: `--whiteclip` en `--blackclip` met dezelfde waarden (−5 tot 5).

## Clipping-indicator: conversie en beeld

- Rij "Clipping:" onder het beeld: **Conversie** toont wat de conversie zelf afknipt: pixels van het negatief waarvan de belichting op
  of voorbij de witpunt valt (rood, te dicht in het negatief) of voorbij de zwartpunt (blauw, te dun). Onbelichte film (op de
  filmbasis) telt niet mee, want daar gaat niets verloren. **Beeld** toont zuiver wit en zuiver zwart in het voorbeeld, na alle
  correcties (tooncurve, zones, Burn & Dodge). De percentages staan op de knoppen.
- **Burn & Dodge telt mee in beide.** Maak je de lichten met een selectie donkerder, dan verdwijnt het rood daar uit de indicator (ook bij
  Conversie: een pixel waarvan het lichtste kanaal minstens 2% van het bereik donkerder wordt, is geen afgeknipt wit meer). Opgehelderde schaduwen laten het blauw
  van zone 0 los. Wat de conversie op de zwartpunt afknipt is nul: een gewone dodge maakt daar niets van en laat de markering staan
  (alleen een selectie die de zwarten echt optilt, zoals met zones of contrast, of Zwartclip boven 0 haalt hem weg). Een burn voegt nooit een markering toe aan
  Conversie (die zegt wat de conversie afknipt); wat een burn zwart maakt zie je bij **Beeld**. De gele aanwijzingen onder de rij ("De
  conversie knipt … % af, ingesteld is …") gaan over de meting en tellen dus wat de conversie afknipt vóór burn & dodge. Met "licht vóór de curve" komt
  het detail van afgeknipte lichten echt terug.
- **De filmrand telt niet mee, maar alleen zoveel er echt in de uitsnede zit.** De uitsnede neemt een strook zwarte filmrand mee (instelling
  *Zwarte filmrand rondom*), voor zover die binnen de verlichte opening van de houder past; dat kan per kant minder zijn dan ingesteld, of niets.
  Alleen die strook blijft buiten de indicator, per as apart. Eerder viel daar altijd het ingestelde percentage af, ook als de uitsnede de
  rand niet bevatte: de indicator liet dan een rand van het beeld zonder waarschuwing, ook bij lichten die daar echt wit waren.
- **Zone 0 en zone X zijn clipping.** In het zonesysteem is zone 0 zwart zonder tekening en zone X wit zonder tekening: wat in zone 0 valt, wordt
  zwart op de foto en op papier, wat in zone X valt wit. Voor de computer zijn die zones geen enkele waarde maar een heel bereik (alles binnen een
  halve zone van het uiteinde: waarde 0 tot en met 11 van 255 voor zwart, 242 tot en met 255 voor wit), en dat hele bereik telt als clipping,
  aan beide kanten op dezelfde manier. Papier clipt veel sneller dan een monitor.
  - **Beeld**: blauw is alles met alle kanalen op of onder de zwartwaarde, rood alles met alle kanalen op of boven de witwaarde. Rechts in de
    rij staat **Papier: zwart tot [11] · wit vanaf [242]**; de zwartwaarde staat standaard op het eind van zone 0 (11), de witwaarde op het begin
    van zone X (242), de tooltips zeggen in welke zone het ingestelde ligt. Zet je ze op 1 en 254, dan telt alleen zuiver zwart en zuiver wit.
    De waarden worden niet bewaard.
  - **Conversie**: blauw is wat de conversie op de zwartpunt afknipt (te dun in het negatief) **en alles wat na de conversie in zone 0 valt**,
    rood is wat de conversie op de witpunt afknipt (te dicht in het negatief) **en alles wat na de conversie in zone X valt**. Burn & Dodge
    haalt de rode markering weg waar je de lichten omlaag brengt, tot buiten zone X. De melding dat de conversie meer afknipt dan met de
    Witclip of Zwartclip is ingesteld telt alleen wat op het witpunt of zwartpunt wordt afgeknipt, en de gele melding bij papier ("wordt
    zuiver papierwit") ook: zone X is wel rood in het beeld maar geen zuiver wit.
  - **Veel rood in de lichten?** Zone X is wit zonder tekening en in het negatief de dichtste plek: daar valt niets meer uit terug te halen.
    Meestal is het negatief te lang ontwikkeld of te ruim belicht, of had het onderwerp meer contrast dan de film aankan; ook een te donker
    belichte scan kan het geven. Op een spiegeling of een lichtbron is zone X gewoon normaal. De tooltip van "Hoge lichten (wit)" zegt dit ook.
    Burn & Dodge (tegenhouden en doordrukken) haalt de rode markering weg waar je de lichten omlaag brengt, maar brengt geen tekening terug
    in lichten die in het negatief al dichtgelopen waren: de markering verdwijnt dan, de tekening komt niet terug. Het werkt wel bij een vlak,
    contrastarm negatief waar de tekening nog in zit; dat laat zich in de afdruk oplossen met tegenhouden en doordrukken.
  - Het is een waarschuwing: er wordt niets aan het beeld veranderd. Je maakt soms bewust dingen zwart of wit, en dat blijft kunnen. De
    meldingen "Geen echt zwart" en "Geen echt wit in het beeld" blijven over zuiver zwart en zuiver wit gaan.
- Knipt de conversie meer af dan met Witclip of Zwartclip is ingesteld (de witpunt is gemeten in het midden van het beeld en de randen
  zijn lichter), dan staat er een melding met de tip de Randmarge te verkleinen of de clip omhoog te schuiven.

## Filmbasis: de zwartpunt van de conversie

Het zwart (de nul) van een negatief is de **blanke film**: het onbelichte negatief, zoals dat tussen twee foto's of langs de rand ligt. Programma's als
Negative Lab Pro, NegaDoctor en NegPy laten je die waarde met de hand kiezen; ze is voor een hele film dezelfde. Wat BWConvert doet:
- Per negatief zoekt het zelf een stuk blanke film (de filmrand of de opening van de houder) en neemt dat als zwartpunt. Lukt dat niet, dan neemt
  het de dunste 0,3 % van het beeld zelf, en dat is niet de filmbasis. In het venster staat onder *Voor de conversie (meting)* welke van de twee
  het is, met de gemeten waarde.
- **Kies filmbasis in de scan** opent de hele scan: **sleep een kader over een stuk blanke film** (tussen twee foto's, langs de rand, waar geen beeld is), of klik
  erop. Wil je toch niet kiezen, dan staat op die plek de knop **Stop met kiezen** (ook een ander tabblad kiezen stopt het). De waarde is de mediaan over dat stuk (een stofje telt niet mee). Daarna staat onder Filmbasis **Gekozen: …** en laat het voorbeeld het
  al zien; kies dan **Voor de hele film** (voor alle negatieven van de map, bewaard in `film-info.json`), **Alleen dit negatief** (bewaard bij de
  instellingen van dit negatief, en gaat boven die van de film) of **Verwerpen**. *Filmbasis van de film wissen* en *Dit negatief terug naar de film*
  halen het weer weg. Op de opdrachtregel: `--filmbasis R,G,B` (lineaire scanwaarden), en met `--instellingen` de waarde die voor de film in het venster is gekozen.
- Een te donkere filmbasis (te dicht gekozen) knipt de schaduwen af: alles wat lichter is dan de basis wordt zwart. Bij de eigen opdrachten op
  Film_54_15 gaf de automatische basis (uit de houderopening) 12 % zuiver zwart (waarde 0 of 1) en 26 % op of onder 12; met een lichtere,
  echte blanke film (0,09 0,22 0,15) 0,0 % en 3,5 %. Kies dus de lichtste blanke film die je vindt.
- **Zwart is vast, wit is per foto.** Het zwart (de nul) is de blanke film en is voor de hele film hetzelfde. De bovengrens, het wit, is variabel: ze hangt per
  foto af van de belichting en de ontwikkeling (een film is nooit met dezelfde belichting gemaakt). Haalt een negatief de hoge lichten niet, dan was
  er langer te ontwikkelen of ruimer te belichten geweest: meer contrast. Daarom blijft het wit **per negatief** gemeten (en met de Witclip, Belichting en de
  zones in te stellen); alleen het zwart wordt voor de hele film vastgezet.
- **Meet de hele film** (zelfde blok in het venster) leest alle negatieven van de map (ongeveer 3 seconden per negatief, op de achtergrond) en zoekt het
  **lichtste** van alle negatieven, per negatief het beeld zelf met zijn kader en randmarge (de dunste 0,1 %) en de blanke film rond het kader als die er is.
  Dat is de filmbasis, het zwart van de film: **Gebruik dit zwart voor de hele film** zet het voor alle negatieven (het komt in `film-info.json`).
  Daarbij staat per negatief welk **bereik** het haalde, in stops (lichtste tot donkerste): een laag getal betekent dat de hoge lichten niet zijn
  gehaald, ter beoordeling van de belichting en ontwikkeling. In Blad_52 loopt dat van 3,5 tot 7,7 stops. Ligt één negatief meer dan een stop boven alle
  andere, dan waarschuwt het venster dat dat geen blanke film hoeft te zijn. Een echt stuk blanke film met de hand kiezen blijft nauwkeuriger.
  `examples/filmlevels MAP` drukt dezelfde meting af. De sensor heeft een groter bereik dan de film (de films hier halen ongeveer 8 stops); alleen het bereik van de film telt.
- **Let op**: de lichtste waarde van een beeld is de film plus de dunste schaduw. Bij een film met verschillend belichte negatieven (in Blad_54 liggen de lichtste
  waarden meer dan twee stops uiteen) is het lichtste van alle negatieven dus de beste schatting van de filmbasis, maar nog steeds een ondergrens.
- Met een filmbasis telt de conversie op de zwartpunt niets af (zwart is het onbelichte film); de wit-, de contrast- en de zone-instellingen blijven.

## Zwart-wit film: de kanalen gelijktrekken (neutraal in kleur)

Een zwart-wit negatief is van zilver, en zilver is grijs. Scan je het met een kleurencamera, dan ziet elk kanaal (rood, groen, blauw) hetzelfde beeld,
alleen met een iets andere dichtheid: na aftrek van de filmbasis was op een eigen negatief (Sony ILCE-7CR, koud licht) D(rood) = 0,991 x D(groen) en D(blauw) =
1,014 x D(groen), vast over het hele beeld. Het vinkje **Zwart-wit film: kanalen
gelijktrekken op de filmbasis** (tabblad *Conversie*, bij *Voor de conversie (meting)*; `--mono` en `--geenmono`; standaard **aan**) doet daarmee twee dingen:
- **Neutraal in kleur.** Het programma schat die verhoudingen uit het beeld zelf (een lijn door de oorsprong over blokken van 6 x 6 pixels met een
  dichtheid tussen 0,15 en 1,3; minstens 3000 blokken; blijft de spreiding boven 0,30 of vallen de verhoudingen buiten 0,8 tot 1,25, dan wordt er niets
  veranderd) en schrijft één transmissie naar alle drie de kanalen. De filmbasis blijft zoals ze was. De uitvoer is daardoor ook in kleur
  exact neutraal: het grootste verschil tussen de kanalen was 0,004 op 255, en het grijze resultaat bleef vrijwel gelijk (gemiddeld 0,45 op 255 verschil).
  Het kiezen van de filmbasis zet zo ook meteen de kleurtemperatuur goed; er is geen witbalans meer te kiezen.
- **Rustiger.** De drie kanalen worden gemiddeld met gewichten naar het aantal fotosites en het licht (rood : groen : blauw ongeveer 1 : 2 : 1 maal de
  filmbasis). Dat geeft 0,742 % ruis tegen 0,832 % voor Rec.709-helderheid op de ruwe waarden, bijna 11 % minder.
- Zet het uit voor kleurenfilm: het vinkje kijkt niet naar de film, alleen naar het beeld. Heeft een beeld te weinig bereik of te weinig bruikbare blokken
  (een plat of leeg negatief) of is er geen bruikbare filmbasis bekend, dan verandert er niets. In het logboek staat "kanalen gelijkgetrokken (rood 0,991, blauw 1,014 x groen)".
- De berekening staat in `mono.rs` (5 tests: de verhoudingen worden teruggevonden, een vlak of wild beeld geeft geen schatting, de kanalen zijn gelijk en de
  filmbasis ongewijzigd, het gemiddelde is rustiger dan groen alleen, een onbruikbare basis verandert niets) en in `lib.rs` (een test dat zilver in kleur
  neutraal is: spreiding hooguit 256 van 65535 met het vinkje, meer dan 4 keer zoveel zonder).
- **Let op**: dit verandert bestaande resultaten een heel klein beetje (het grijze beeld ruim 0,4 op 255). Wil je een oud resultaat precies terug, gebruik dan `--geenmono`.

## Controle van de scanbelichting

Een goede scan is zo licht als de sensor aankan zonder dat de filmbasis (het lichtste van het negatief) overbelicht: dan is de ruis het kleinst en gaat er
geen licht verloren. BWConvert meet dat voor je, bij elke scan, en zegt er iets over onder *Filmbasis* in het venster (en op de opdrachtregel met
`bwconvert scancontrole BESTAND|MAP [--filmbasis R,G,B] [--lichtveld NAAM]`):
- Het meet het niveau van de filmbasis (het helderste kanaal) ten opzichte van de volle schaal van de sensor, en welk deel van het kader overbelicht is.
- Het doel is 85 % van de volle schaal. Boven 95 % ("te licht") loop je kans op afknippen, onder 60 % ("donker") laat je ruis liggen. Meer dan 0,05 % van
  het kader op de volle schaal is een waarschuwing.
- Het advies is in derde stops en in de stappen van je camera: bijvoorbeeld "Filmbasis op 49 % van de volle schaal (1,0 stop onder vol)... 0,7 stop langer
  belichten (1/30 s naar 1/20 s) ... 21 % minder ruis". De ruiswinst is 1 - 2^(-stops/2). 
- De lichtbak van de Valoi easy120 is niet te dimmen: je stelt de belichtingstijd of het diafragma bij, niet het licht.
- Het is een meting van de scan zoals de camera hem opnam: het advies is voor de volgende scan, de huidige is al gemaakt. Er moet een filmbasis bekend zijn
  (gekozen of in de blanke film rond het beeld gevonden).
- De berekening staat in `scancheck.rs` (5 tests).

## Controle van de scherpte

Hetzelfde venster en dezelfde opdracht (`bwconvert scancontrole`) controleren ook of de scan **scherp** is. De korrel en elke rand van het beeld liggen in het
vlak van de film: staat de camera op iets naast dat vlak scherp, dan zijn ze allemaal breder. BWConvert meet die breedte op de scherpste randen van het beeld,
zodat je meteen weet of je opnieuw moet scherpstellen en scannen.
- Het beeld wordt in blokken van 256 bij 256 pixels gesneden. Blokken met zwarte filmrand, houder of blanke film (de lichtbak) tellen niet mee. In elk
  blok zijn de steilste pixels de randen; over elke rand wordt de helderheid gelezen in de richting van de steilste helling, en de breedte is de stap in
  helderheid gedeeld door de steilste helling erin (bij een onscherpe rand is dat de stijging van 10 naar 90 %). Het scherpste kwart van de randen van een
  blok is de breedte van het blok; het midden van alle blokken is die van de scan. Randen die niet 12 keer boven de ruis uitkomen tellen niet.
- Een beeld heeft diepte: een scherp onderwerp voor een zachte achtergrond is in de meeste blokken zacht, hoe de scan ook is scherpgesteld. Daarom krijgt de
  scan twee getallen: het **midden van alle blokken** en het **scherpste vijfde deel** ervan. Staat de scan scherp, dan is een deel van het beeld zo scherp als
  een scan maar kan worden; staat hij onscherp, dan is geen enkel deel dat.
- De uitspraak: **scherp** als het scherpste vijfde 1,8 pixels of smaller is, of het midden 2,3 pixels of smaller; **onscherp** als het midden breder is dan
  2,8 pixels én het scherpste vijfde breder dan 2,0; alles daartussen is **twijfel** (kijk op 100 % naar een scherpe rand). Op 247 negatieven van de maker
  (61 megapixel met pixel-shift, middenformaat 6x4,5 tot 6x9 op ongeveer 0,4× tot 0,55×, f/5.6 en f/8) bleven de rollen die goed scherp waren vrijwel
  zonder waarschuwing (Blad_51, 54, 55, 58 en Page_1: 0 van 139); in twee rollen die volgens de gebruiker niet scherp stonden kreeg 15 van 16 (Blad_53) en
  7 van 10 (Blad_52) een waarschuwing. Dat zijn de eigen cijfers van een enkele machine en een enkele opstelling: een andere camera of vergroting kan
  andere grenzen vragen.
- Een beeld zonder één scherpe rand (een effen lucht, mist, een onderwerp dat met opzet onscherp is) is niet te beoordelen: dan staat er "niet te beoordelen" en
  zegt het venster niets. Is het beeld zelf zacht en de rand dus breed, dan klopt de waarschuwing niet: kijk op 100 %.
- De meting geeft een breedte in scanpixels. Door de bemonstering komt een zeer scherpe scan niet onder ongeveer 1,3 pixels; de maat kan dus niet zeggen of
  16-shot pixel-shift (halve pixels) iets toevoegt, alleen of de scherpstelling klopt.
- Je ziet de uitkomst op elk tabblad van het venster behalve *Film* en *Instellingen*: in de zwarte balk onder het beeld, vóór de zones, staat bijvoorbeeld
  "Scherpte 1,8 / 1,6 px: scherp" (groen; geel bij twijfel, rood bij onscherp), met erachter de melding over het beeld (kader, kanteling, lens). Houd de muis
  erboven voor de uitleg en het advies. In het tabblad *Conversie*, in het blok *Voor de conversie (meting)*, staat de volledige tekst. In de strook met foto's
  onderin staat onder een negatief dat niet (zeker) scherp is *onscherp* of *scherpte?*, zodat je in één blik ziet welke je opnieuw moet scannen.
- De scherpte is een eigenschap van de scan en wordt daarom bewaard, in `negconvert-scherpte.json` in de map met de negatieven. De volgende keer dat je de map
  opent staat ze er meteen, ook bij negatieven die je nog niet hebt bekeken. Ze geldt zolang het bestand hetzelfde is (dezelfde grootte en tijd van laatste
  wijziging): scan je opnieuw onder dezelfde naam, dan wordt ze opnieuw gemeten, en ook als de uitsnede verandert.
- Het is een meting van deze scan, en niet van de korrel: de korrel meten op een natuurlijk beeld blijkt te veel te zwalken (dichtheid, ruis en lichtval spelen
  mee), de randen niet. De berekening staat in `focus.rs` (12 tests, met kunstmatige randen van bekende onscherpte, ook een beeld met een scherpe en een zachte helft).

## Salgado

De knop *Salgado* bovenaan *Toon en licht* (opdrachtregel: `--salgado N`, 0 tot 100) legt één curve over het omgezette beeld: de schaduwen
en middentonen worden zo donker als in *Amazônia* van Sebastião Salgado, en alles vanaf 205 van 255 blijft precies zoals het was. Een toon
van 106 wordt 82, een van 65 wordt 42. De curve komt na de gradatie en het contrast en voor de zones, en is te zien in de curve van het blok.

## McCullin

Naast *Salgado* staat de knop *McCullin* (opdrachtregel: `--mccullin N`, 0 tot 100): het hele beeld veel donkerder, zoals in *The Landscape* van Don McCullin.
De curve is bepaald aan de foto's uit dat boek (dertig miniaturen gemeten): de middengrijze waarde ligt daar rond 65 van 255 (een gewone omzetting hier:
120 tot 126), het onderste kwart rond 25 tot 50, de diepste schaduwen zijn zwaar maar niet dicht, en de lichten zijn weinig en klein (water, een pad, een
opening in de wolken). Daarom zakt het hele beeld: 120 wordt ongeveer 66 (bij Salgado 98), 65 wordt 29, 188 wordt 142. De lichten blijven bovenaan in een
steile stijging staan (230 wordt 208, 255 blijft 255), zodat de kleine lichten helder blijven. De curve staat op dezelfde plek als die van Salgado. Een
globale curve kan zijn donkere, dreigende lucht niet zelf maken: brand die in met burn & dodge. De looks sluiten elkaar uit in het venster (een klik op een
andere zet de eerste uit); op de opdrachtregel kun je ze achter elkaar leggen.

## Adams

De knop *Adams* (opdrachtregel: `--adams N`, 0 tot 100) maakt de afdruk van Ansel Adams na. Hij dodgede en brandde bijna elke afdruk over het hele beeld, en dat
kan geen curve zijn. De knop doet daarom twee dingen:
- **Een zachte S-curve** (`zones::adams_curve`): onder het midden iets dieper (65 wordt 55), erboven iets lichter (188 wordt 198), de uiteinden blijven.
- **Zijn doka-werk uit de eigen tonen van het beeld** (`effects.rs`, op het afgewerkte beeld, in dezelfde ronde als Haze, Texture en Clarity). De vlakken zijn een
  randbewuste uitvlakking van de log-luminantie (4 % van de lange zijde, het snelle geleide filter van LightCraft), zodat de verschuivingen de vormen volgen en
  er geen gloed langs een rand komt: de **schaduwen worden geopend** (een vlak donkerder dan zone III wordt tot 0,6 stop lichter, vol bij zone I),
  **grote lichte vlakken worden vastgehouden** (vanaf zone VI tot een halve stop donkerder), de **lucht wordt ingebrand** (waar het licht is en in de bovenste helft,
  tot 0,8 stop bovenaan), de **randen worden ingebrand** (0,35 stop in de hoeken) en het detail rond elk vlak krijgt **meer lokaal contrast** (0,25, het sterkst
  in de middentonen).
- Dit is een lookalike van de aanpak, geen kopie van een afdruk. De lucht wordt van de **bovenkant van het beeld** af ingebrand: bij een opname zonder lucht
  bovenin (een portret, een gevel) kies je Adams niet of gebruik je een handmatige selectie met burn & dodge. De sterkte-schuif zet alles tegelijk lichter of
  zwaarder.

## Zwartniveau voor de printer (optioneel)

Wil je dat het donkerste van het eindbeeld niet op zuiver zwart ligt, voor een printer die de donkerste tonen als één zwart afdrukt, dan is er na de
conversie, na de tooncurve, de zones en burn & dodge, een **zwartniveau**: schuif *Zwartniveau voor de printer* onder *Toon en licht* (opdrachtregel:
`--zwartniveau N`).
- Standaard **0**: er wordt niets opgetild, zodat je bewust zwart in zone 0 kunt laten (de clipping-indicator laat zien wat daar valt). Dit is een
  keuze die je zelf maakt; een eerdere versie zette het standaard op 14, dat is teruggedraaid.
- Het donkerste van het eindbeeld ligt dan op dit niveau (0 tot 255): elke waarde v wordt `niveau + v × (255 − niveau) / 255`. Wit blijft wit, elke toon houdt
  zijn plaats en zijn stappen (iets dichter bij elkaar), er wordt niets afgeknipt. Met 14 (ongeveer 5,5 %) lag op neg_09 en Film_54_15 niets meer
  onder 14 en werd de middentoon ongeveer 12 waarden lichter.
- Het werkt in de PSD met lagen op de basis en op elke laag, zodat de lagen nog optellen tot het beeld, en in de TIFF. Het verandert niets aan de
  Zwartclip. De rechtermuisknop op de schuif zet hem terug op 0.

## Histogram achter de curve

- In het blok "Toon en licht" staat de tooncurve met erachter de verdeling van het licht over het omgezette beeld (grijze vlakken; de
  hoogte is de wortel van het aantal pixels, zodat een paar grote pieken de rest niet platdrukken). **Blauw** is alles wat de
  clipping-indicator (Beeld) als zwart telt, standaard heel zone 0 (waarde 0 tot en met 11), **rood** alles wat als wit telt (standaard heel zone X, waarde 242 tot en met 255);
  de grens volgt de waarden "Papier: zwart tot / wit vanaf" onder het beeld. Een balk die boven de grafiek uitsteekt krijgt een witte rand,
  en linksboven staat het aandeel zwart ("zwart 11,5 %") en rechtsboven het aandeel wit. De schaal wordt bepaald door de tonen die niet geclipt
  zijn, zodat de ophoping in zone 0 de rest niet platdrukt. Onder de grafiek staan de zones, op dezelfde as.

## De curve in Toon en licht

- De curve laat zien wat de conversie met de toon doet: de invoer onderaan, de uitvoer opzij, de rechte lijn ter vergelijking en het
  histogram erachter. **Elke schuif die als curve werkt zit erin**: Belichting, Helderheid, Witten, Zwarten, Contrast (ook boven 50), Schaduwen, Lichten,
  Lab Fade en Glow, Soft Highs en Lows, de papiergamma en de gradatie, de zones, Zwartclip boven 0 (de lift) en het Zwartniveau, en bij
  Multigrade ook Witclip en Zwartclip (boven en onder 0) en de vaste zwart- en witpunten. Wat van de plek in het beeld afhangt (Burn &
  Dodge, Haze, Texture, Clarity, lokaal contrast en verscherpen) kan niet in een curve.
- Bij Multigrade is de invoer het negatief, van zwart (de filmbasis, of een stapje onder het dunste deel bij een plat negatief) tot het dichtste
  deel; bij de andere profielen de helderheid van het omgezette beeld.
- Een test zet de curve naast de afdruk van een negatief met een gelijkmatige helling, in 17 combinaties van schuiven (Helderheid van −80 tot
  +100, Belichting, Contrast, zones, Zwartniveau, Witclip en Zwartclip...): ze wijken minder dan 3 van 255 af.
- Snelheid: de curve wordt per keer dat het venster tekent gemaakt met een kleinere tabel dan de conversie (1200 stappen in plaats van 12000):
  gemeten 2 ms bij een zware combinatie van schuiven en 0,3 ms voor alleen het papier. Het venster wordt er niet merkbaar trager van.

## Multigrade per selectie

In de doka druk je een deel van de foto soms op zachter of harder papier af, met een ander filter. Dat kan in Burn & Dodge: zet bij een
selectie **Andere papiergraad voor deze selectie (Multigrade)** aan en kies met de grote schuif een gradatie van 00 (zacht) tot 5
(hard). Het negatief wordt voor dat deel opnieuw op het papier gezet, met hetzelfde papiermodel als de hele foto: de middentoon blijft
staan, het contrast wordt zachter of harder, en de schaduwen en lichten vallen zoals op dat papier. De gradatie is een eigen
gradatie: zet je later de gradatie van de hele foto om, dan houdt de selectie de hare. De gradatie van de foto zelf kiezen is niets
doen. Licht (stops), zones en de contrastschuif van de selectie komen erbovenop. Het werkt bij zwart-wit met het tooncurveprofiel
Multigrade; bij kleur of Linear + Gamma staat de keuze uit. Een selectie met een eigen gradatie krijgt in een PSD met lagen een laag
**Burn & Dodge: naam (gradatie 4)**.

## Contrast tot ±100

- De schuif **Contrast** (tabblad Licht) en **Contrast (rekt de tonen, geen papier)** (Burn & Dodge, per selectie) lopen van −100 tot +100. De conversie
  zelf gaat tot ±50; wat daarboven komt (de laatste 50) is dezelfde S-curve, in BWConvert zelf, als onderdeel van de conversie en vóór
  de zones. De curve in "Toon en licht" toont dat mee. Op de opdrachtregel: `--contrast` tot ±100.
- Een zoneschuif laat bij het slepen niet meer de kleur van die zone op het beeld zien: je ziet direct het effect van de correctie. De
  zonekleuren zet je zelf aan en uit met de balk "Zones" onder het beeld.

## Tooncurve Linear + Gamma (voor zwart-wit)

- De openbare B+W-handleiding van Negative Lab Pro raadt als beginpunt voor zwart-wit **Linear + Gamma** aan: een gammacurve die gelijk is
  aan die van zwart-wit fotopapier en de gamma van de film omkeert. De pagina noemt geen getal.
- BWConvert heeft dit profiel nu, direct onder Linear in de lijst (`linear_gamma`, commando: `--tone linear_gamma`). Het is de gewone Linear
  met daarbovenop de gamma van het papier: het licht van de omgezette positief tot de macht *papiergamma*, zodat zwart en wit blijven staan
  en de middentonen en schaduwen donkerder en contrastrijker worden. De schuif **Papiergamma** (1,0 = geen, tot 2,0; commando:
  `--papiergamma X`) staat onder de tooncurve zodra het profiel actief is. Ik heb 1,15 als standaard gekozen (op een proefbeeld zakt de
  middentoon dan van 61 naar 48 van 255, de lichten blijven gelijk); een hogere waarde is meer afdrukachtig.
- Een negatief begint nu op **Multigrade** (zie hieronder). Negatieven met instellingen die eerder zijn bewaard zonder gekozen profiel
  blijven op Linear + Gamma; voor een ander negatief kies je het in de lijst. Wil je de vlakke start, kies dan "Linear".

## Gradatie bij Linear + Gamma

- Bij **Linear + Gamma** staat onder Papiergamma de schuif **Gradatie** 00, 0, ½, 1 tot en met 5
  (rechtermuisknop: terug naar 2, muiswiel: een halve gradatie). Op de opdrachtregel: `--gradatie 3`.
- **Gradatie 2 laat het beeld precies zoals het is.** Hoger maakt het harder, lager zachter. **Het midden van het beeld** (de mediaan: de
  helft is donkerder, de helft lichter) blijft staan, zwart en wit ook: harder trekt de donkere tonen omlaag en de lichte omhoog, zachter
  brengt beide naar dat midden. Het midden wordt per negatief gemeten in het meetgebied (zonder de rand), na belichting en de andere
  conversie-instellingen en voor de zones en Burn & Dodge; ook een brede zwarte filmrand telt niet mee. Voorbeeld, export en de lagen van de PSD gebruiken
  hetzelfde midden.
- Het is een eigen instelling (`gamma_grade`), los van de gradatie van het Multigrade-papier hieronder: wisselen van tooncurve neemt de
  een niet mee naar de ander. (`--gradatie` zet beide.)
- Hoe sterk: rond het midden is de kromme 110 / R keer zo steil, met R de ISO R van Ilford voor die gradatie (00 = 0,61x, 4 = 1,83x,
  5 = 2,75x). Elke helft is een vloeiende bocht, aan het uiteinde net zo veel vlakker als ze in het midden steiler is: niets wordt
  afgeknipt. Wat al zuiver zwart of wit was, blijft dat ook bij een zachte gradatie.
- De gradatie komt na Papiergamma en voor contrast boven 50, de zones en Burn & Dodge; de curve in "Toon en licht" toont haar mee. Bij
  andere tooncurven en bij kleur doet ze niets.

## Multigrade: zwart-wit op gradatiepapier

- **Multigrade is de standaard**: elk negatief zonder bewaarde instellingen begint ermee, ook na *Instellingen van deze foto wissen* en op de
  opdrachtregel. Een negatief waarvoor al instellingen bewaard waren (van vóór versie 6 van `negconvert-instellingen.json`) houdt zijn
  tooncurve; zonder gekozen profiel is dat Linear + Gamma, met dezelfde uitkomst als voorheen. Heb je een negatief eerder met alleen de
  standaardinstellingen geëxporteerd, dan is er niets bewaard en opent het nu in Multigrade (het geëxporteerde bestand verandert niet);
  kies **Linear + Gamma** voor het oude beeld.
- Bij **Tooncurve** staat het profiel **Multigrade** (`multigrade`). Bij een grijs resultaat drukt het het negatief af op een
  model van multigradepapier, met de schuif **Gradatie** 00, 0, ½, 1 tot en met 5 (rechtermuisknop: terug naar 2, muiswiel: een halve
  gradatie). Op de opdrachtregel: `--tone multigrade --gradatie 2.5` (of `00`, `3`, ...). Dit is iets anders dan de gradatie bij
  Linear + Gamma hierboven: hier wordt het negatief zelf op een papiermodel gedrukt.
- De **dichtheid van het negatief** bepaalt het licht op het papier; de printdichtheid volgt een S-kromme met een zachte voet en
  schouder, van papierwit tot een diepste zwart van 2,1. De **ISO R** van de gradatie zegt hoeveel dichtheidsverschil van het negatief
  daartussen past: 00 = 180, 0 = 160, 1 = 130, 2 = 110, 3 = 90, 4 = 60, 5 = 40 (Ilford, technisch blad van MULTIGRADE IV RC); de halve
  gradaties liggen ertussenin. De vorm van de kromme, de diepste zwarting en het vaste punt zijn keuzes van BWConvert, niet gemeten
  aan papier: een echte afdruk kan afwijken, en een camerascan meet een negatief anders dan een vergroter.
- De **belichting volgt per negatief uit het beeld**: het midden van zijn dichtheidsbereik komt bij elke gradatie op printdichtheid 0,6
  (136 van 255). Een andere gradatie verandert dus het contrast en laat de middentoon staan; **Belichting** maakt lichter (+) of donkerder
  (−), in stops. De gekozen filmbasis speelt in dit profiel niet mee voor de belichting.
- Onder de schuif staat het **dichtheidsbereik** van het negatief en welke gradatie daar volgens de regel van Ilford bij past (de ISO R
  die het dichtst bij 100 keer het bereik ligt).
- Een zachte gradatie geeft op een normaal negatief geen zuiver zwart of wit, een harde loopt in zwart en wit vast: net als op papier.
- **Helderheid laat de uiteinden staan**, ook als *zwart en wit vast* uit staat (de standaard): ze buigt de tonen tussen het dunste en het
  dichtste deel van het negatief, en wat het papier daar afdrukt blijft zoals het was (belichting verschuift die wel, dat is zijn werk). Vroeger
  stond bij Multigrade zonder vaste uiteinden Helderheid als macht op de ruwe papierwaarden, en die schoof het begin- en eindpunt van de curve
  mee, als de belichting. De curve in *Toon en licht* en het beeld volgen dit allebei; met vaste uiteinden was het al zo (zwart 0, wit 1).
- **De toonschuiven werken door**, na het papier: Helderheid, Contrast, Schaduwen, Lichten, Witten, Zwarten, Glow, Fade, Soft Highs
  en Lows, Zones, Zwartniveau, Haze, Texture, Clarity, lokaal contrast, verscherpen en Burn & Dodge (met "licht voor de tooncurve" is dat
  licht op het papier). **Witclip boven 0** houdt de lichten onder papierwit: het dichtste deel van het negatief drukt per stap 2,5 % van papierwit lager af
  (+5: 12,5 %), en de tonen daaronder worden zo samengeperst dat ze van elkaar te onderscheiden blijven; de middentoon en alles
  daaronder blijven gelijk.
  **Zwartclip boven 0** tilt de donkerste op zoals anders. **Onder 0** gaat wat meer wordt afgeknipt naar papierwit of zwart; de
  middentoon blijft daarbij staan, en belichting en burn werken er nog op. **Papiergamma** hoort bij een ander profiel. De
  **kleurinstellingen** (witbalans, temp, tint, verzadiging, voor-verzadiging, kleurmodel, kleurbalans van de middentonen) doen op dit
  papier niets: het ziet alleen de helderheid van de scan. Bij kleur geldt de tooncurve van de preset (in de lijst *Volgens preset*). De andere profielen zijn niet veranderd.
- **Een leeg negatief** (alleen filmbasis: een beeld met de lensdop erop, of niet belicht) heeft geen beeld om op te middelen: het midden
  van wat er te meten valt is korrel, en zou op middengrijs uitkomen (en bij andere tooncurven een beeld van uitgerekte korrel). Het
  programma herkent het als het dichtheidsbereik van het beeld kleiner is dan 0,15 en het dunste deel binnen 0,15 van de filmbasis ligt
  (de filmbasis moet bekend zijn: voor de hele film gekozen, of gemeten in de blanke film rond het beeld). Het wordt dan afgedrukt als
  een gewoon negatief van die film: het dunste deel van zo'n beeld ligt ongeveer 0,08 boven de filmbasis en het bereik is 1,4 (wat een
  rol Kentmere 400 gaf, gemeten in `Map_4/Page_1`). De blanke film komt zo uit zoals de filmrand van elk beeld: zwart, zone 0. Bij
  Multigrade en Linear + Gamma getest: 100 % van een leeg beeld valt in zone 0. Onder *Toon en licht* staat dan "Leeg negatief" in
  plaats van het dichtheidsbereik. Een evenwichtig beeld ver boven de filmbasis (een grijskaart) telt niet als leeg.
- **Scherpte**: het papier is een tooncurve, elke pixel wordt op zichzelf omgezet; er gaat geen detail verloren. Vergeleken met
  Linear + Gamma (zonder verscherpen, op volle grootte) was het beeld, met dezelfde tonen, niet van elkaar te onderscheiden. Wel oogt
  Multigrade soms zachter: het beeld is meestal lichter, en dicht bij papierwit drukt de schouder van de kromme de korrel en fijne
  tekening in de lichten samen. Belichting omlaag of een andere gradatie brengt die tekening terug.
- **Zachte aanloop in de lichten** (optioneel; schuif onder de gradatie, `--papierzacht X` met X van 0 tot 1; standaard 0): echt papier loopt
  langzamer op uit papierwit dan het diept in het zwart. De kromme was symmetrisch (een logistische S); met de schuif wordt ze `D_MAX x (1 + e^-x)^-v`
  met v = 1 - 0,4 x schuif: de weg omhoog uit papierwit wordt langer en zachter, de weg het zwart in korter. Op het papier zelf blijven de gradatie (het bereik,
  de ISO R) en het ankerpunt (printdichtheid 0,6) waar ze waren. Wat je in het beeld ziet hangt af van *zwart en wit vast*. Zonder: de schaduwen worden dieper
  (op vier negatieven ongeveer 7 grijsniveaus van de 255), de lichten iets donkerder, de middentoon blijft ongeveer staan. Met: de twee uiteinden worden opnieuw
  op zwart en wit gelegd, de schaduwen blijven ongeveer en de middentoon wordt 0 tot 6 grijsniveaus lichter. Met 0 is het beeld het oude (grootste verschil
  0,004 grijsniveau). Test: bij elke gradatie en elke stand blijft het bereik en het ankerpunt gelijk, en de weg terug (`exposure_for`) klopt.
  Dit is een keuze van BWConvert, niet gemeten aan papier.
- De berekening staat in `paper.rs`.

## Papier voor de hele film: zwart en wit vast, gradatie en helderheid automatisch

Dit is de knop **Hele film instellen: gradatie en helderheid** op het tabblad *Conversie*, bij *Voor de conversie (meting)*. Hij
staat er zodra de **filmbasis voor de hele film** is gekozen.

**Wat het doet.** Het programma meet elk negatief (de volle scan, het eigen kader, de randmarge en de clips, met de plekjes hersteld; ongeveer 6
seconden per negatief, met een voortgangsbalk en *Stoppen*) en stelt per negatief voor:
- **Zwart en wit liggen vast** (de instelling `fixed_ends`, mee te kopiëren met de groep *Film en uitvoer*): de afdruk haalt precies zuiver
  zwart (zone 0) en zuiver wit (zone 10), welke gradatie je ook kiest; het papier wordt daarvoor een klein beetje opgerekt. **Zwart is de
  filmbasis** (de blanke film, voor de hele film vast), maar niet bij een plat negatief: ligt het dunste deel van het beeld meer dan 0,1 (zone I)
  boven de filmbasis, dan ligt zwart 0,1 onder het dunste deel van het beeld en valt de filmbasis voorbij zwart. Anders kwam een plat
  negatief, dat gradatie 4 nodig heeft, helemaal grijs uit. **Wit is het dichtste deel van het negatief** (de dichtste 0,3 % van het beeld),
  per negatief, waar geen onderscheid meer te maken is.
- **De gradatie** volgens de regel van Ilford voor het bereik van zwart tot wit (de ISO R die het dichtst bij 100 keer het bereik ligt: het getal
  dat onder de gradatieschuif staat).
- **De Helderheid** (Brightness) die de middentoon van het beeld (de mediaan) op middengrijs zet, zone V: 18 % van het licht, 118 van 255.
  **Lichter maken doet het voorstel tot hooguit +20** (`AUTO_BRIGHTNESS_MAX`): een donker beeld zou anders +40 tot +90 krijgen, en dat tilt de
  schaduwen zo ver op dat een afdruk op een zachte gradatie flets wordt. Een donker beeld blijft dus onder middengrijs. Donkerder maken heeft
  die grens niet, en met de hand loopt de schuif gewoon door.
  **De lucht telt niet mee.** Is er veel lucht in het beeld, dan is de mediaan van het hele beeld de lichte middentoon van de lucht, en zou
  een Helderheid voor middengrijs het hele beeld donker maken, de lucht grijs. Daarom wordt de lucht herkend (het gladde deel dat aan de
  bovenkant van het beeld hangt: dezelfde herkenning als *Lucht automatisch selecteren* bij Burn & Dodge) en telt alleen het land mee voor
  de middentoon; de lucht blijft zo licht als hij is. Dat gebeurt vanaf 5 % lucht, en alleen als er minstens 8 % land is. Het voorstel zegt
  bij hoeveel negatieven de lucht is weggelaten. De lucht wordt gezocht op het beeld zelf (zonder de randmarge en de zwarte filmrand: die
  verborg de lucht bovenaan, en dan werd er niets gevonden) en op een verkleining van ongeveer twee miljoen pixels. Het negatief moet goed
  staan: de lucht hangt aan de bovenkant van het beeld zoals het getoond wordt, dus na *Draaien*.
  Op de film Kentmere 400: Film_01-24 (45 % lucht) kreeg eerst een Helderheid van −91, waarmee het land zwart werd; zonder de lucht is het
  +3 en is het land te zien. Film_01-27 (53 % lucht) ging van −52 naar −15, Film_01-34 (30 %) van −48 naar −7. Negatieven zonder lucht
  veranderen niet. Een groot glad vlak aan de bovenkant telt ook als lucht (de onscherpe achtergrond van Film_01-36, een portret, voor 44 %);
  dan bepaalt het gezicht de middentoon, wat daar ook goed werkt.
  Helderheid is een curve met zwart en wit vast, geen verschuiving: ze verplaatst alleen de tonen ertussen. Is de middentoon ver van het
  midden, dan haalt het voorstel zijn grens (+20 bij een donker beeld, −100 bij een heel licht beeld) en komt de middentoon er niet helemaal. Bij Multigrade loopt
  Helderheid van −100 tot +100 (bij de andere profielen van −50 tot +50, zoals de motor van LightCraft); waarden tot ±50 zijn zoals ze waren.
- **Helderheid alleen uit delen met detail** (optioneel; vinkje *Helderheid voorstellen alleen uit delen met detail*, `detail_middle`; standaard uit): een
  vlak deel (een heldere lucht, een muur, een zwarte achtergrond) zegt niets over de tonen van het beeld en trekt de middentoon naar zich toe. Met het
  vinkje tellen alleen vierkantjes van 16 x 16 monsters mee waarvan de vier kwarten meer dan 0,05 in dichtheid verschillen; heeft minder dan 10 % van de
  vierkantjes detail (een mistig of leeg beeld), dan telt alles mee, zoals voorheen. Op tien negatieven van Blad_52 verschoof de middentoon gemiddeld 0,02 D
  (een kwart stop), hooguit 0,06 D; de voorgestelde Helderheid verschoof bij de zeven negatieven waar ze niet tegen de rand zat 0,5 tot 12 punten, naar beide kanten. Dat is te weinig om het standaard aan te zetten; probeer het bij
  een film met veel vlak beeld.
- **De Belichting** maakt nog steeds alles lichter of donkerder: dan schuift de hele afdruk langs zwart en wit, die dan niet meer op hun plaats
  liggen (de lichten knippen af, of het zwart komt boven nul).

**Eerst een voorstel.** Er staat: "Voorstel: gradatie en helderheid voor N negatieven, met zwart en wit vast (gradatie 0 × 9, ...). Niet
veranderd: ...". Er verandert niets voordat je **Gradaties overnemen** kiest; **Verwerpen** gooit het voorstel weg. Daarna zet **Gradatie en
helderheid van N negatieven terugzetten** de oude gradatie, helderheid en vaste punten terug (zolang je de map niet sluit).
Alleen negatieven op **Multigrade** krijgen dit. Een leeg negatief (zie bij Multigrade), een negatief op Linear + Gamma of een ander profiel,
en een negatief dat niet te lezen is blijven zoals ze zijn; de statusregel zegt hoeveel. Negatieven die je er niet mee instelt blijven op de
oude manier: de belichting uit het midden van het dichtheidsbereik van het beeld.

**Op de film Kentmere 400** in `Map_4/Page_1` (34 negatieven, camerascans) gaf het voorstel: gradatie 00 voor 5 negatieven, 0 voor 9, ½ voor 4, 1
voor 3, 1½ voor 4, 2 voor 4 en 2½ voor 3 (32 negatieven; het lege negatief blijft staan), en een Helderheid die bij de eerste versie (schuif tot ±50) voor 10 van de 32 negatieven de rand haalde; daarom loopt de schuif nu
tot ±100. Op een contactvel (voor en na) kwamen de zwarten en de lichten van alle beelden vol uit, een licht beeld met een grote lucht werd
donkerder en het lege negatief bleef zwart. Vooral zachte gradaties, omdat een camerascan een groter dichtheidsbereik laat zien dan het papier
van Ilford aankan (1,0 tot 2,1 tegen 1,1 voor gradatie 2). Het meten van de hele film duurde 6 minuten.

### Wat doet **Meet de hele film**?

| Knop (tabblad *Conversie*) | Wat het meet | Wat het instelt |
|---|---|---|
| **Meet de hele film** | Leest alle negatieven (ongeveer 3 seconden per negatief) en zoekt het lichtste van alle, ook van de blanke film rond elk kader; per negatief ook het bereik in stops. | Niets, tot je **Gebruik dit zwart voor de hele film** kiest: dan wordt dat de filmbasis voor de hele film (`film-info.json`). Meer niet: gradatie, helderheid en belichting blijven zoals ze zijn. |
| **Hele film instellen: gradatie en helderheid** (alleen als de filmbasis voor de hele film is gekozen) | Elk negatief nog eens, nu het dichtheidsbereik van zwart tot wit en de middentoon (ongeveer 6 seconden per negatief). | Eerst alleen een voorstel; bij **Gradaties overnemen** krijgt elk negatief op Multigrade zijn gradatie, zijn Helderheid en vaste zwart en wit, en is er een knop om terug te zetten. |

De volgorde is dus: filmbasis kiezen (met de hand in de scan, of **Meet de hele film** en dan **Gebruik dit zwart voor de hele film**), daarna
**Hele film instellen**. Past een negatief je daarna niet, dan stel je het bij met **Helderheid** (de middentoon langs de curve) of
**Belichting** (alles lichter of donkerder), of kies je zelf een andere gradatie: zwart en wit blijven vast.

## Korrel in gerepareerde plekken

- De inpainting middelt de patches die ze gebruikt, waardoor een gerepareerde plek een glad grijs vlak zonder korrel werd. Nu wordt over elke
  reparatie (stof, haren en handmatige plekjes) echte korrel gelegd: het verschil tussen de pixels van een schone plek vlakbij en hun lokale
  gemiddelde, als relatieve verandering (korrel volgt het niveau). De reparatie neemt de korrel van de dichtstbijzijnde plek
  zonder stof of gat, met één verschuiving voor het hele gat zolang die bestaat (een plekje of een kort spoor: de korrel komt dan van één
  stuk film en is net zo klonterig als de film); een bron die geen korrel is (een rand, een vlek: een verandering ver boven de korrel van die
  plek) wordt overgeslagen. Een test
  controleert dat de reparatie ongeveer even korrelig is als de omgeving (0,02 zonder, 0,08 in de omgeving, daarmee ongeveer gelijk).
- **Lange herstellingen (een haar, een kras, een lijn van plekjes) hadden toch geen korrel**, goed te zien als een glad V-vormig spoor in een
  lucht. Eerder werd voor het hele gat één verschuiving gezocht waarbij alle punten tegelijk op schone film vielen; voor een lang gat bestaat
  die niet, en dan bleef de reparatie zonder korrel (op een proefbeeld met een V-vormige haar: 0,47 keer de korrel van de film, nu 0,98). Is er
  zo'n verschuiving niet, dan neemt elk beeldpunt zijn eigen, en houdt de verschuiving van het punt naast zich aan zolang die nog op schone
  film landt, zodat ook een lange haar klonterige korrel krijgt (naburige punten lijken op elkaar: 0,34 tegen 0,50 in de film voor een haar,
  0,43 voor een lijn van plekjes). Een test met een V-vormige haar en met een lijn van plekjes (drie penseelgroottes) bewaakt zowel de
  hoeveelheid korrel als de klonters.
- Het gelaagde PSD is gecontroleerd met de commandoregelversie van PhotoCraft (`photocraft-cli convert`): met de retouchlaag aan is het beeld
  gelijk aan de platte versie, en met de laag uit veranderen precies de herstelde plekken.

## Logboek van het venster

- Het venster schrijft op wat het doet met voorbeelden en gekozen stofplekjes naar `~/.cache/negconvert/log.txt` (hoogstens een halve
  megabyte; het wordt leeg begonnen als het groter wordt): elke klik (waar, en of het een nieuw plekje werd), elke vraag om een voorbeeld,
  wanneer het klaar was en of een resultaat is weggegooid, en elke keer dat het aantal plekjes van het negatief op het scherm verandert.
  Als er iets raars gebeurt (bijvoorbeeld een reparatie die weer verdwijnt) staat daar in welke volgorde het ging.
- Testhulp: `NEGCONVERT_HEAL=x,y,r,heal|clone|remove` zet één plekje (scanpixels) zoals een klik, met een gevonden bron, en zoomt erop in (met `NEGCONVERT_SHOT_TAB=retouch` en `NEGCONVERT_SHOT=…`); `NEGCONVERT_PLAY=wis:0.5,terug:3` drukt de knoppen wissen en terugzetten achter elkaar; `NEGCONVERT_REALCLICKS_CTRL=1` laat de wielgebeurtenissen met Ctrl komen.
- Testhulp met echte muisgebeurtenissen: `NEGCONVERT_REALCLICKS=N` start het venster, laat het stofvoorstellen zoeken en "klikt" via
  egui zelf op de eerste N (`NEGCONVERT_REALCLICKS_ZOOM=1`: eerst inzoomen met het scrollwiel, klikken, weer uitzoomen).
