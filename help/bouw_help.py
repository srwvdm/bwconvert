#!/usr/bin/env python3
"""Bouwt de hulppagina's van negconvert (help/nl, help/en en help/stijl.css) uit de tekst hieronder.

Gebruik:  python3 help/bouw_help.py        (vanuit de map negconvert)

De pagina's worden in het programma ingebouwd (include_str! in gui/main.rs) en door de knop Help in een browser geopend. Een pagina
schrijf je als kleine opmaaktekst: "## Kop", "- punt", een lege regel tussen alinea's, **vet**, `code` en [[pagina|tekst]] voor een
verwijzing naar een andere pagina. Elke pagina staat in het Nederlands (nl) en in het Engels (en); beide talen hebben dezelfde pagina's.
"""
import html, os, re, sys

HIER = os.path.dirname(os.path.abspath(__file__))

# de volgorde waarin je een negatief afwerkt (ook de volgorde van vorige/volgende)
ORDER = ["general", "film", "frame", "conversion", "light", "retouch", "burn-dodge", "copy", "export", "settings"]

TEXT = {
"nl": {
  "site": "BWConvert hulp", "home": "Start", "prev": "Vorige", "next": "Volgende", "other": "English", "other_lang": "en",
  "index_title": "BWConvert: hulp",
  "index_lead": "BWConvert maakt zwart-witfoto's van gescande negatieven en van digitale opnames. Hier staat per tabblad wat je ermee doet, in de volgorde waarin je een negatief afwerkt.",
  "index_order": "De tabbladen, in werkvolgorde",
  "index_more": "Eerst lezen",
  "index_note": "De tabbladen staan bovenin het venster in dezelfde volgorde (je kiest ze ook met **Ctrl + 1** tot en met **Ctrl + 9**). Rechtsboven in het venster opent **Help** deze pagina; de toets **F1** opent de uitleg van het tabblad waar je bent.",
  "foot": "BWConvert, de hulp hoort bij de versie van het programma waarmee je hem opende.",
},
"en": {
  "site": "BWConvert help", "home": "Start", "prev": "Previous", "next": "Next", "other": "Nederlands", "other_lang": "nl",
  "index_title": "BWConvert: help",
  "index_lead": "BWConvert makes black-and-white pictures from scanned negatives and from digital photos. Here is what you do on each tab, in the order in which you finish a negative.",
  "index_order": "The tabs, in the order of work",
  "index_more": "Read first",
  "index_note": "The tabs are at the top of the window in the same order (you also choose them with **Ctrl + 1** to **Ctrl + 9**). **Help**, top right in the window, opens these pages; the key **F1** opens the explanation of the tab you are on.",
  "foot": "BWConvert: this help belongs to the version of the program you opened it from.",
},
}

PAGES = {}

# ------------------------------------------------------------------------------------------------------------------ Algemeen
PAGES["general"] = {
"nl": {"title": "Aan de slag", "short": "Een map openen, het venster, en hoe je instellingen bewaard worden.",
"lead": "BWConvert maakt zwart-witfoto's van gescande negatieven en van digitale opnames (camera-raw), door een model van gradatiepapier (Multigrade). Het zet negatieven om, snijdt het kader uit en schrijft een PSD, TIFF, DNG of JPG, of een contactvel om te printen.",
"body": """
## Een map openen

Kies **Map openen…** links boven. De negatieven van de map staan onderin het venster als filmstrook; kies er een met de muis, of met de pijltjestoetsen links en rechts. Onder elk plaatje staat de naam, en soms een label: **kader** (een kader dat je met de hand hebt gemaakt), **stof 3** (drie plekjes met de hand gemaakt) **★5** (de sterren die je het negatief gaf) en **klaar** (er is een PSD, TIFF, DNG of JPG van).

Met de **rechtermuisknop** op een negatief komt een menu: **sterren** geven (0 tot en met 9; 0 is geen ster), **Verbergen** en **Wissen van de schijf…**. Verbergen haalt het negatief uit de balk: het doet dan nergens meer aan mee (ook niet bij het omzetten van de hele film, het contactvel en het meten), en er wordt niets gewist; onder de balk staat dan een vinkje **Verborgen negatieven tonen**, waarmee ze gedimd achteraan staan en met *Weer tonen* terug te halen zijn. Wissen haalt het bestand echt van de schijf (met het .xmp-bestand ernaast en wat het programma ervan bewaarde), na een vraag; het gaat niet naar de prullenbak. De sterren geef je ook met **Alt + 0 tot en met 9** op het gekozen negatief. De sterren, de verborgen negatieven en de rest blijven in de map staan (`negconvert-beoordeling.json`).

Midden in het venster staat het omgezette beeld van het gekozen negatief, met onder het beeld een regel over wat het programma heeft gevonden (kader, houderopening, kanteling, lens). Rechts staan de instellingen van het tabblad waar je bent.

## De werkvolgorde

De tabbladen bovenin staan in de volgorde waarin je een negatief afwerkt:

- [[film|Film]]: wat de film is (camera, film, ontwikkeling).
- [[frame|Kader]]: de uitsnede, spiegelen en draaien, de lens van de scan, het lichtveld.
- [[conversion|Conversie]]: randmarge, filmbasis en de hele film instellen.
- [[light|Adjust]]: toon, zones, haze, texture, clarity en detail.
- [[retouch|Retouch]]: stof, haren en krassen.
- [[burn-dodge|Burn & Dodge]]: delen van het beeld lichter of donkerder maken.
- [[copy|Kopiëren]]: instellingen naar de rest van de film.
- [[export|Export]]: PSD, TIFF, DNG of JPG schrijven.
- [[settings|Instellingen]]: taal, kleur en het Loupedeck+.

## Hulp

**Help** rechtsboven in het venster opent deze uitleg in je browser. De toets **F1** opent meteen de pagina over het tabblad waar je bent.

## Wat bewaard wordt

Alles wat je instelt wordt vanzelf bewaard, per negatief, in `negconvert-instellingen.json` in de map. Wat voor de hele film geldt (camera, film, ontwikkeling en de filmbasis) staat in `film-info.json`. Open je de map later opnieuw, dan staat alles er weer. Een negatief zonder bewaarde instellingen begint met de beginwaarden: Multigrade, gradatie 2, alle schuiven op 0.

## Schuiven en secties

- Met de muis op een schuif verandert het **muiswiel** de waarde (een tik is 1 % van het bereik, met Shift 0,2 %). Een **klik met de rechtermuisknop** zet de schuif terug op de beginwaarde.
- Elke sectie heeft een kopje met een pijltje: klik erop om de sectie in of uit te klappen. Het venster onthoudt wat open en dicht is.
- Het paneel rechts is breed en versleepbaar; de schuifbalk er rechts van blijft zichtbaar.

## Onder het beeld

- **Zones**: *Uit*, *Kleur*, *Grijs* of *Raster* laat zien in welke zone (0 zwart tot X wit, V is middengrijs) elk deel van het beeld valt.
- **Clipping**: *Hoge lichten (wit)* tekent zuiver wit rood op het beeld, *Schaduwen (zwart)* zuiver zwart blauw. Op de knoppen staat het aandeel van het beeld; **Ctrl + J** zet beide aan of uit. Kies *Conversie* of *Beeld* om te zien waar de conversie zelf afknipt, of het eindresultaat.

## Opdrachtregel

Naast het venster is er het commando `bwconvert`: `bwconvert bestand.dng` schrijft een PSD naast het bestand, `bwconvert map/` doet een hele map, en met `--instellingen` gebruikt het wat in het venster is bewaard. `bwconvert --help` toont alle opties. Wat je in het venster instelt kan het commando dus ook gebruiken.
""", },
"en": {"title": "Getting started", "short": "Opening a folder, the window, and how your settings are kept.",
"lead": "BWConvert turns scanned negatives (DNG, ARW or RW2) into positives, straightens them, cuts out the frame and writes a PSD, TIFF, DNG or JPG. For black and white it works with a model of graded paper (Multigrade).",
"body": """
## Opening a folder

Choose **Open folder…** at the top left. The negatives of the folder are at the bottom of the window as a film strip; pick one with the mouse, or with the left and right arrow keys. Under each picture is its name, and sometimes a label: **frame** (a frame you made by hand), **dust 3** (three spots made by hand) **★5** (the stars you gave the negative) and **done** (a PSD, TIFF, DNG or JPG of it exists).

Click a negative with the **right mouse button** for a menu: give it **stars** (0 to 9; 0 is none), **Hide** and **Delete from the disk…**. Hiding takes the negative out of the strip: it then takes part in nothing (not in converting the whole film, the contact sheet or the measuring), and nothing is deleted; a tick **Show hidden negatives** then appears below the strip, which shows them dimmed at the end, where *Show again* brings them back. Deleting really removes the file from the disk (with the .xmp file beside it and what the program kept of it), after a question; it does not go to the waste bin. The stars can also be given with **Alt + 0 to 9** on the negative that is selected. The stars and the hidden negatives are kept in the folder (`negconvert-beoordeling.json`).

The middle of the window shows the converted picture of the chosen negative, with a line below it about what the program found (frame, holder opening, tilt, lens). On the right are the settings of the tab you are on.

## The order of work

The tabs at the top are in the order in which you finish a negative:

- [[film|Film]]: what the film is (camera, film, development).
- [[frame|Frame]]: the crop, mirroring and rotating, the scanning lens, the light field.
- [[conversion|Conversion]]: border buffer, film base and setting the whole film.
- [[light|Adjust]]: tone, zones, haze, texture, clarity and detail.
- [[retouch|Retouch]]: dust, hairs and scratches.
- [[burn-dodge|Burn & Dodge]]: making parts of the picture lighter or darker.
- [[copy|Copy]]: settings to the rest of the film.
- [[export|Export]]: writing PSD, TIFF, DNG or JPG.
- [[settings|Settings]]: language, color and the Loupedeck+.

## Help

**Help**, top right in the window, opens this explanation in your browser. The key **F1** opens the page about the tab you are on at once.

## What is kept

Everything you set is kept by itself, per negative, in `negconvert-instellingen.json` in the folder. What holds for the whole film (camera, film, development and the film base) is in `film-info.json`. Open the folder again later and everything is back. A negative without saved settings starts at the beginning values: Multigrade, grade 2, every slider at 0.

## Sliders and sections

- With the mouse on a slider, the **mouse wheel** changes the value (a notch is 1 % of the range, with Shift 0.2 %). A **right click** puts the slider back at its beginning value.
- Every section has a heading with an arrow: click it to fold or unfold the section. The window remembers what is open and what is folded.
- The panel on the right is wide and can be dragged wider; the scroll bar next to it stays visible.

## Under the picture

- **Zones**: *Off*, *Color*, *Grey* or *Grid* shows in which zone (0 black to X white, V is middle grey) every part of the picture falls.
- **Clipping**: *Highlights (white)* draws pure white in red on the picture, *Shadows (black)* pure black in blue. The buttons show the share of the picture; **Ctrl + J** switches both on or off. Choose *Conversion* or *Picture* to see where the conversion itself clips, or the end result.

## Command line

Besides the window there is the command `bwconvert`: `bwconvert file.dng` writes a PSD next to the file, `bwconvert folder/` does a whole folder, and with `--instellingen` it uses what was saved in the window. `bwconvert --help` shows all options (the command line stays Dutch).
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Film
PAGES["film"] = {
"nl": {"title": "Film", "short": "Film of digitaal, en gegevens over de film: camera, film, ontwikkeling.",
"lead": "Het eerste tabblad is voor wat je van de hele film weet. Het geldt voor de hele map, niet voor één foto.",
"body": """
## Film of digitaal

Bovenaan kies je wat er in de map staat: **Film (gescande negatieven)** of **Digitaal (foto's uit de camera)**. De keuze wordt bij de map bewaard. Bij digitaal wordt elke foto eerst een zacht 'negatief' en gaat daarna door hetzelfde programma: Multigrade, de schuiven, de zones, Burn & Dodge en Retouch werken zoals bij film. Wat alleen bij film hoort (filmbasis, kader zoeken, lichtveld, ontwikkeling) is dan weg, en op [[light|Adjust]] komt **Digitale foto** erbij met ontwikkeling, witbalans en kleurfilters. Alleen camera-raw (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF), geen JPG of TIFF.

## Uit de foto's (bij digitaal)

Camera, lens en datum hoef je bij digitale foto's niet in te vullen: ze worden uit de raws gelezen en staan onder **Uit de foto's**, met de datum van de eerste tot de laatste foto. Ze komen ook boven het contactvel. Bij elke foto staat onder de bestandsnaam wanneer en hoe hij is gemaakt: datum, brandpuntsafstand, diafragma, sluitertijd en ISO, voor zover de camera dat opschrijft (een lens zonder contacten heeft geen naam). Wat de fabrikant in zijn eigen hoekje van het bestand zet, zoals de lens van een Pentax of een Nikon, leest BWConvert met Exiv2; dat staat op de meeste Linux-computers al. Moet er iets anders staan, tik het dan onder **Zelf invullen**; leeg is wat de foto's zeggen.

## Opname (bij film)

- **Camera**, **Film** en **Filmformaat** (bijvoorbeeld *135*, *6x4,5*, *6x7*) en de **Datum** (meestal jaar en maand).
- De knop **Kies** naast een veld toont wat je eerder hebt ingevuld, zodat je het niet steeds opnieuw typt.

## Ontwikkeling

- **Methode** (*Hand* of *Jobo*), **Ontwikkelaar**, **Verdunning** (bijvoorbeeld 1+1), **Temperatuur** in graden Celsius en **Tijd** in minuten of als m:ss.
- **Opmerkingen** voor al het andere.

Alles wordt direct bewaard in `film-info.json` in de map.

## Het filmformaat doet meer dan een notitie

Het formaat bepaalt de vorm van het kader: een 135-negatief is 2:3, een 6x4,5 is 3:4, een 6x6 is 1:1, een 6x7 en een 4x5 zijn 4:5 en een 6x9 is 2:3. Heeft het programma één kant van het kader gevonden en de andere niet goed, dan geeft het formaat het kader zijn vorm. Het is hetzelfde veld als *Formaat* op [[frame|Kader]]. Zet het goed: staat er 135 bij een 6x7-film, dan wordt het kader in de vorm 2:3 geperst.
""", },
"en": {"title": "Film", "short": "Film or digital, and what the film is: camera, film, development.",
"lead": "The first tab is for what you know about the whole film. It holds for the whole folder, not for one picture.",
"body": """
## Film or digital

At the top you choose what is in the folder: **Film (scanned negatives)** or **Digital (photos from the camera)**. The choice is kept with the folder. With digital every photo first becomes a soft 'negative' and then goes through the same program: Multigrade, the sliders, the zones, Burn & Dodge and Retouch work as with film. What only belongs to film (film base, finding the frame, light field, development) is gone, and [[light|Adjust]] gets **Digital photo** with development, white balance and color filters. Camera raws only (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF), no JPG or TIFF.

## From the photos (digital)

With digital photos you do not have to fill in camera, lens or date: they are read from the raws and shown under **From the photos**, with the date from the first photo to the last. They also go above the contact sheet. With every photo, under its file name, it says when and how it was taken: date, focal length, aperture, shutter speed and ISO, as far as the camera wrote it down (a lens without contacts has no name). What the maker keeps in its own corner of the file, like the lens of a Pentax or a Nikon, BWConvert reads with Exiv2, which most Linux computers already have. If it should say something else, type it under **Fill in yourself**; empty is what the photos say.

## Shooting (film)

- **Camera**, **Film** and **Film format** (for example *135*, *6x4.5*, *6x7*) and the **Date** (usually year and month).
- The **Choose** button next to a field shows what you filled in before, so you do not type it again.

## Development

- **Method** (*Hand* or *Jobo*), **Developer**, **Dilution** (for example 1+1), **Temperature** in degrees Celsius and **Time** in minutes or as m:ss.
- **Notes** for everything else.

Everything is kept at once in `film-info.json` in the folder.

## The film format does more than a note

The format decides the shape of the frame: a 135 negative is 2:3, a 6x4.5 is 3:4, a 6x6 is 1:1, a 6x7 and a 4x5 are 4:5 and a 6x9 is 2:3. If the program found one side of the frame and not the other well, the format gives the frame its shape. It is the same field as *Format* on [[frame|Frame]]. Set it right: with 135 on a 6x7 film the frame is squeezed into the shape 2:3.
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Kader
PAGES["frame"] = {
"nl": {"title": "Kader", "short": "De uitsnede, spiegelen en draaien, de lens van de scan.",
"lead": "Hier bepaal je welk deel van de scan het beeld is, hoe het staat, en haal je de fouten van de scanlens eruit. Het kader hoort bij één negatief.",
"body": """
## Kader

- **Uitsnede** toont het resultaat; **Hele scan (kader aanpassen)** toont de hele scan met het gevonden kader als oranje rechthoek. Sleep binnenin om het te verplaatsen, een rand of hoek om het groter of kleiner te maken. Is hieronder een **Formaat** gekozen, dan blijft de vorm van het kader (6x7 blijft 4:5) terwijl je het groter of kleiner maakt. Het kader wordt zelf gevonden (de filmrand of de opening van de houder); je past het alleen aan als het niet klopt.
- **Formaat** is het filmformaat van de film (hetzelfde veld als op [[film|Film]]). Eronder staat welke vorm het gevonden kader heeft en op welk formaat dat lijkt.
- **Kanteling (graden)** zet het kader recht. Wat je met de hand wijzigt, wordt een eigen kader van dit negatief.
- **Kader opnieuw automatisch bepalen** haalt een kader dat je zelf maakte weg en zoekt het opnieuw; **Mijn kader terugzetten** brengt het terug.
- **Zwarte filmrand rondom (%)**: een stukje van de zwarte rand van het negatief blijft in de uitsnede (alleen bij een automatisch kader). Zo kan het zwart van de film worden gemeten.

## Beeld

- **Horizontaal spiegelen** staat standaard aan, want een film wordt meestal met de emulsiezijde boven gescand.
- **Strook van twee: rechter negatief (hele film)**: bij een strook met twee negatieven neemt dit het rechter. De keuze geldt voor alle negatieven van de map.
- **Draaien** (0°, 90°, 180°, 270°) draait rechtsom, vóór het spiegelen. Een staande foto die in de scan op zijn kant ligt, draai je hier. Staat het beeld goed, dan werkt ook de herkenning van de lucht (zie [[conversion|Conversie]]).

## Lens van de scan

Een negatief dat je met een objectief scant heeft de fouten van de scanlens, die er niet bij horen. Dit haalt ze eruit, vóór al het andere.

- **Lenscorrectie aan (vervorming en vignettering)**: de lens wordt uit het bestand gehaald; zoek in het veld een andere lens als dat niet klopt.
- **Kleurfout verwijderen**: de kleurzoom wordt uit de scan geschat en gecorrigeerd.
- De keuze geldt voor alle negatieven van de map.

## Lichtveld (flatfield)

Het licht van een lichtbak is nooit helemaal gelijk, en een lens laat aan de rand van het beeld wat minder licht door dan in het midden. Dat geeft een langzaam verloop van de helderheid over het hele beeld, dat bij zwart-wit een toonverloop wordt dat niet in het negatief zit (je ziet het in een egale lucht). Met een **foto van het licht alleen** (de filmhouder zonder film, met dezelfde camera, lens, diafragma en hetzelfde licht als de negatieven) haalt BWConvert dat eruit.

- **Lichtveld**: kies een bewaard lichtveld voor de hele film, of *geen*. Met een lichtveld laat BWConvert de vignetteringscorrectie van het lensprofiel weg, want het lichtveld bevat die al. De vervorming en de kleurzoom van de lenscorrectie blijven werken.
- **Nieuw lichtveld van een foto…**: kies een foto (DNG, ARW of RW2) van het licht. BWConvert meet hem, bewaart hem onder de naam die je intikte (leeg = de naam van de foto) en kiest hem voor de hele film. Elke nieuwe foto kan een nieuw lichtveld worden: een ander licht (koud licht, licht voor zwart-wit), een andere lens, een ander diafragma of een andere dag. Een lichtveld met dezelfde naam wordt vervangen.
- **Meting van het licht**: hoeveel het licht in de hoeken en aan de randen afvalt (in stops), hoe de kleur van het licht over het beeld verandert, hoeveel ruimte er is tot overbelichting, en wat de randen van het venster (de rechte opening van de houder) zeggen over de vervorming van de lens en de stand van de camera. Het plaatje toont het afval: blauw is donkerder dan het midden, rood lichter.
- **Advies bij de stand**: onder de meting staat wat de stand van het venster zegt, en wat niet. Het venster is de opening van de houder, niet de film, en die opening hoeft geen echte rechthoek te zijn. Het beeld draait de andere kant op dan de camera: staat het venster kloksgewijs gedraaid, draai de camera dan kloksgewijs (gezien van achteren) om hem recht op de houder te zetten. Dat hoeft niet: de film ligt in de houder nooit precies recht en BWConvert zet het kader van elk beeld toch recht. Lopen de randen meer dan 0,2° uit elkaar (een trapezium), dan is het de camera die niet haaks op de houder staat of de opening van de houder zelf; kijk op een scan of de rand van het filmbeeld net zo convergeert.
- **Waar het lichtveld staat**: een lichtveld hoort bij een film en wordt bewaard in de map `lichtveld` naast de negatieven, zodat het meegaat als je de map kopieert of een back-up maakt, ongeacht wie is ingelogd. Een kopie staat ook in de bibliotheek van de gebruiker (`~/.config/negconvert/lichtveld`). Onder de keuze staat of het veld bij de film ligt; een veld dat alleen in de bibliotheek staat gaat erheen zodra de instellingen worden bewaard. Op de opdrachtregel: `lichtveld maak FOTO --film MAP`.
- **Past het lichtveld bij de scan?** De houder komt bij elke film een beetje anders te staan, dus maak bij elke film een eigen opname van het licht (de houder zonder film) en een eigen lichtveld, met de film als naam. BWConvert vergelijkt de opening van de houder op de scan met die in het lichtveld (het midden, de draaiing en de maat) en waarschuwt onder het beeld, in het logboek en onder de keuze van het lichtveld als het veld naast de scan ligt: het midden meer dan 1,5 % van de lange zijde verschoven, meer dan 0,3° gedraaid (de draaiing komt van de boven- en onderrand van het venster), of een andere maat.
- **Trapezium rechtzetten met het lichtveld** (onder de keuze van het lichtveld, standaard uit; `--trapezium`): zet de scan in perspectief recht zodat de randen van het venster weer evenwijdig zijn, in dezelfde stap als de lenscorrectie en dus zonder extra tijd. Zet het alleen aan als de rand van het filmbeeld net zo convergeert als het venster. Onder de keuze van het lichtveld staat een regel die dat voor het negatief dat open staat meet en zegt of rechtzetten helpt of het slechter maakt (op de opdrachtregel: `bwconvert lichtveld controleer NAAM BESTAND|MAP`). Op de eigen opstelling was het trapezium de houder, en maakte rechtzetten de rand van het filmbeeld slechter.
- **Een stijve opstelling** (een diakopieerder, de Valoi easy120): de metingen veranderen dan niet van foto tot foto. Maak een lichtveld per houder en per lichtstand van de lichtbak (voor zwart-wit: White); de lichtbak is niet te dimmen, dus je regelt de belichting met de tijd.
- Alleen het verlichte deel van de foto telt (de opening van de houder; de houder zelf is donker). Stof op de sensor en de korrel van de lichtbak worden gladgemaakt en niet gecorrigeerd.
- Een lichtveld past bij scans van dezelfde camera met dezelfde beeldvorm. Een andere camera of een staande opname wordt geweigerd, met de reden onderin het beeld; een andere lens of een ander diafragma geeft een waarschuwing.
- Op de opdrachtregel: `bwconvert lichtveld maak FOTO`, `meet`, `lijst`, `toon` en `wis`, en `--lichtveld "NAAM"` bij het omzetten.
""", },
"en": {"title": "Frame", "short": "The crop, mirroring and rotating, the scanning lens.",
"lead": "Here you decide which part of the scan is the picture and how it sits, and you remove the errors of the scanning lens. The frame belongs to one negative.",
"body": """
## Frame

- **Crop** shows the result; **Whole scan (adjust frame)** shows the whole scan with the frame found as an orange rectangle. Drag inside it to move it, an edge or corner to make it bigger or smaller. When a **Format** is chosen below, the frame keeps its shape (6x7 stays 4:5) while you size it. The frame is found by itself (the film edge or the opening of the holder); you only adjust it when it is wrong.
- **Format** is the film format of the film (the same field as on [[film|Film]]). Under it is the shape of the frame that was found and which format that looks like.
- **Tilt (degrees)** straightens the frame. What you change by hand becomes a frame of its own for this negative.
- **Find the frame again automatically** takes away a frame you made yourself and looks for it again; **Put my frame back** brings it back.
- **Black film edge around (%)**: a strip of the black edge of the negative stays in the crop (automatic frame only). That way the black of the film can be measured.

## Picture

- **Mirror horizontally** is on by default, because a film is usually scanned emulsion side up.
- **Strip of two: right-hand negative (whole film)**: on a strip of two negatives this takes the right one. The choice holds for all negatives of the folder.
- **Rotate** (0°, 90°, 180°, 270°) turns clockwise, before mirroring. A portrait picture that lies on its side in the scan you turn here. When the picture is upright, the recognition of the sky also works (see [[conversion|Conversion]]).

## Scanning lens

A negative that you scan with a lens has the errors of the scanning lens, which do not belong to it. This removes them, before anything else.

- **Lens correction on (distortion and vignetting)**: the lens is taken from the file; search for another lens in the field if that is wrong.
- **Remove color fringing**: the color fringes are estimated from the scan and corrected.
- The choice holds for all negatives of the folder.

## Light field (flat field)

The light of a light box is never perfectly even, and a lens lets a little less light through at the edge of the frame than in the middle. That gives a slow change of brightness over the whole picture, which in black and white becomes a tone gradient that is not in the negative (you see it in an even sky). With a **photo of the light alone** (the film holder without film, made with the same camera, lens, aperture and light as the negatives) BWConvert takes it out.

- **Light field**: choose a kept light field for the whole film, or *none*. With a light field BWConvert leaves out the lens profile's vignetting correction, because the light field holds it already. The distortion and the color fringing of the lens correction keep working.
- **New light field from a photo…**: choose a photo (DNG, ARW or RW2) of the light. BWConvert measures it, keeps it under the name you typed (empty = the name of the photo) and chooses it for the whole film. Every new photo can become a new light field: another light (cold light, light for black and white), another lens, another aperture or another day. A light field of the same name is replaced.
- **Measurement of the light**: how much the light falls off in the corners and at the edges (in stops), how the color of the light changes over the picture, how much room there is before overexposure, and what the edges of the window (the straight opening of the holder) say about the distortion of the lens and the position of the camera. The map shows the falloff: blue is darker than the middle, red lighter.
- **Advice on the position**: under the measurement it says what the position of the window tells, and what it does not. The window is the holder's opening, not the film, and that opening need not be a true rectangle. The picture turns the other way than the camera: if the window is turned clockwise, turn the camera clockwise (seen from behind) to put it square to the holder. You need not: the film never lies exactly straight in the holder and BWConvert straightens the frame of every picture anyway. If the edges run more than 0.2° out of parallel (a trapezium), it is the camera not square to the holder or the holder's opening itself; look on a scan whether the edge of the film frame converges the same way.
- **Where the light field is kept**: a light field belongs to a film and is kept in the folder `lichtveld` next to the negatives, so it goes along when you copy or back up the folder, whoever is logged in. A copy also lies in the user's library (`~/.config/negconvert/lichtveld`). Under the choice it says whether the field lies with the film; one that lies only in the library goes there as soon as the settings are saved. On the command line: `lichtveld maak PHOTO --film FOLDER`.
- **Does the light field fit the scan?** The holder is put back a little differently for every film, so make a recording of the light (the holder without film) and a light field for each film, named after the film. BWConvert compares the holder's opening on the scan with the one in the light field (the middle, the turn and the size) and warns under the picture, in the log and under the light field choice when the field lies beside the scan: the middle moved more than 1.5 % of the long side, turned more than 0.3° (the turn comes from the top and bottom edges of the window), or another size.
- **Straighten the trapezium with the light field** (under the light field choice, off by default; `--trapezium`): puts the scan right in perspective so the edges of the window are parallel again, in the same step as the lens correction and so at no extra time. Only turn it on if the edge of the film frame converges as the window does. Under the light field choice a line measures that for the negative that is open and says whether straightening helps or makes it worse (on the command line: `bwconvert lichtveld controleer NAME FILE|FOLDER`). On the author's own set-up the trapezium was the holder, and straightening made the edge of the film frame worse.
- **A rigid set-up** (a slide duplicator, the Valoi easy120): the measurements then do not change from photo to photo. Make a light field per holder and per light mode of the light box (for black and white: White); the light box cannot be dimmed, so you set the exposure with the time.
- Only the lit part of the photo counts (the opening of the holder; the holder itself is dark). Dust on the sensor and the grain of the light box are smoothed away and not corrected.
- A light field fits scans from the same camera with the same shape of picture. Another camera or a portrait shot is refused, with the reason at the bottom of the picture; another lens or aperture gives a warning.
- On the command line: `bwconvert lichtveld maak PHOTO`, `meet`, `lijst`, `toon` and `wis`, and `--lichtveld "NAME"` when converting.
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Conversie
PAGES["conversion"] = {
"nl": {"title": "Conversie", "short": "Randmarge, filmbasis, en gradatie en helderheid voor de hele film.",
"lead": "Hier bepaal je hoe de scan wordt omgezet: wat zwart is (de filmbasis), welk deel van het beeld meetelt, en je laat het programma gradatie en helderheid voor de hele film voorstellen.",
"body": """
## Voor de conversie (meting)

- **Randmarge (%) (Border Buffer)**: de rand van het beeld die niet meetelt bij het bepalen van zwart en wit, zodat de filmrand, perforatie of houder de meting niet beïnvloeden. **Toon het meetgebied in het voorbeeld** dimt die rand op het beeld.

## Filmbasis: de zwartpunt

De filmbasis is de blanke film, het onbelichte negatief, zoals dat tussen twee foto's of langs de rand ligt. Dat is het zwart van de conversie, en het is voor een hele film hetzelfde.

- Het programma zoekt per negatief zelf een stuk blanke film (filmrand of houderopening). Lukt dat niet, dan neemt het het dunste deel van het beeld zelf, en dat is niet de filmbasis; het venster waarschuwt daarvoor.
- Beter is het zelf te kiezen: **Kies filmbasis in de scan** opent de hele scan (de knop heet dan **Stop met kiezen**). Sleep een kader over een stuk blanke film (tussen twee foto's, langs de rand). Daarna kies je **Voor de hele film**, **Alleen dit negatief** of **Verwerpen**.
- **Filmbasis van de film wissen** haalt hem weg; **Dit negatief terug naar de film** laat een negatief weer de filmbasis van de film gebruiken.
- **Zwart-wit film: kanalen gelijktrekken op de filmbasis** (standaard aan, onder *Voor de conversie (meting)*; `--geenmono` zet het uit): zilver is grijs, dus na aftrek van de filmbasis laten rood, groen en blauw hetzelfde beeld zien. Het programma schat hun verhouding uit het beeld en maakt de kanalen gelijk. Zo is het beeld ook in kleur zuiver neutraal (er is geen kleurtemperatuur te kiezen) en rustiger: ongeveer 11 % minder ruis dan met alleen de helderheid van de ruwe waarden. Zet het uit voor kleurenfilm.
- **Controle van de scanbelichting**: onder de filmbasis staat hoe ver de filmbasis van de volle schaal van de sensor ligt (doel 85 %) en wat je kunt veranderen in derde stops en in stappen van je camera, met de winst in ruis. Op de opdrachtregel: `bwconvert scancontrole BESTAND|MAP`.
- **Meet de hele film** leest alle negatieven (ongeveer 3 seconden per negatief) en zoekt het lichtste; dat is de filmbasis. **Gebruik dit zwart voor de hele film** zet hem. Bij elk negatief staat ook het bereik in stops. Een echt stuk blanke film met de hand kiezen blijft nauwkeuriger.

## Gradatie en helderheid voor de hele film

De knop **Hele film instellen: gradatie en helderheid** staat er zodra de filmbasis voor de hele film is gekozen. Hij werkt alleen voor negatieven op Multigrade (zie [[light|Adjust]]).

- Het programma meet elk negatief (ongeveer 6 seconden per negatief) en stelt per negatief een **gradatie**, een **Helderheid** en **vaste zwart- en witpunten** voor.
- **Zwart en wit liggen vast**: zwart is de filmbasis, maar niet bij een plat negatief; ligt het dunste deel van het beeld meer dan 0,1 boven de filmbasis, dan ligt zwart een stapje onder dat dunste deel. Wit is het dichtste deel van het negatief, waar geen onderscheid meer te maken is. De afdruk haalt precies zuiver zwart en zuiver wit, welke gradatie je ook kiest.
- De **gradatie** volgt de regel van Ilford voor het bereik van zwart tot wit.
- De **Helderheid** zet de middentoon van het beeld op middengrijs (zone V), met een curve die zwart en wit laat staan. Lichter maken doet het voorstel tot hooguit +20, want meer tilt de schaduwen zo ver op dat een zachte gradatie flets wordt; een donker beeld blijft dus onder middengrijs. Met de hand kan de schuif verder. **De lucht telt niet mee**: is er veel lucht, dan bepaalt het land de middentoon en blijft de lucht licht. De lucht wordt herkend aan de bovenkant van het beeld, dus draai het negatief eerst goed.
- Een leeg negatief (alleen filmbasis) en negatieven op een ander profiel blijven zoals ze zijn.
- **Helderheid voorstellen alleen uit delen met detail** (optioneel, standaard uit): vlakke delen (een heldere lucht, een muur, een zwarte achtergrond) tellen dan niet mee voor de middentoon. Op tien negatieven verschoof het voorstel gemiddeld een kwart stop, hooguit een derde stop.
- Je krijgt eerst een **voorstel**. Er verandert niets voordat je **Gradaties overnemen** kiest; **Verwerpen** gooit het weg, en **Gradatie en helderheid van N negatieven terugzetten** zet de oude waarden terug.

## Aanbevolen volgorde

1. Kies de filmbasis voor de hele film (met de hand in de scan, of met **Meet de hele film**).
2. Kies **Hele film instellen** en neem het voorstel over.
3. Werk afwijkende negatieven bij op [[light|Adjust]] met **Helderheid** (de middentoon) of **Belichting** (alles lichter of donkerder): zwart en wit blijven vast.

## Wissen

Onderaan staan **Instellingen van deze foto wissen** en **Instellingen van de hele film wissen**; ze staan alleen op dit tabblad. Je krijgt eerst een vraag, en daarna kun je het wissen ongedaan maken. Alles gaat terug naar de beginwaarden: alle schuiven in het midden, op 0. Bij de hele film gaat ook de filmbasis weg; wat de film is (camera, film...) blijft. Voor het wissen van een hele film komt er in de map een kopie van de twee bestanden.
""", },
"en": {"title": "Conversion", "short": "Border buffer, film base, and grade and brightness for the whole film.",
"lead": "Here you decide how the scan is converted: what is black (the film base), which part of the picture counts, and you let the program propose grade and brightness for the whole film.",
"body": """
## Before the conversion (measuring)

- **Border buffer (%)**: the edge of the picture that does not count when black and white are determined, so that the film edge, perforation or holder do not influence the measuring. **Show the measured area in the preview** dims that edge on the picture.

## Film base: the black point

The film base is the clear film, the unexposed negative, as it lies between two pictures or along the edge. That is the black of the conversion, and it is the same for a whole film.

- For each negative the program looks for a piece of clear film itself (film edge or holder opening). If that fails it takes the thinnest part of the picture itself, and that is not the film base; the window warns about it.
- It is better to choose it yourself: **Pick the film base on the scan** opens the whole scan (the button is then called **Stop picking**). Drag a frame over a piece of clear film (between two pictures, along the edge). Then choose **For the whole film**, **This negative only** or **Discard**.
- **Clear the film's base** takes it away; **Back to the film's for this negative** lets a negative use the film base of the film again.
- **Black and white film: make the channels agree on the film base** (on by default, under *Before the conversion (measuring)*; `--geenmono` turns it off): silver is grey, so once the film base is taken away, red, green and blue show the same picture. The program estimates their ratio from the picture and makes the channels equal. The picture is then exactly neutral in color too (there is no color temperature to choose) and quieter: about 11 % less noise than with the brightness of the raw values alone. Turn it off for color film.
- **Check of the scan exposure**: under the film base it shows how far the film base is from the sensor's full scale (target 85 %) and what you can change, in thirds of a stop and in steps of your camera, with the gain in noise. On the command line: `bwconvert scancontrole FILE|FOLDER`.
- **Measure the whole film** reads all negatives (about 3 seconds each) and looks for the lightest; that is the film base. **Use this black for the whole film** sets it. Each negative also shows its range in stops. Choosing a real piece of clear film by hand stays more accurate.

## Grade and brightness for the whole film

The button **Set the whole film: grade and brightness** is there as soon as the film base is chosen for the whole film. It works only for negatives on Multigrade (see [[light|Adjust]]).

- The program measures every negative (about 6 seconds each) and proposes for each a **grade**, a **Brightness** and **fixed black and white points**.
- **Black and white are fixed**: black is the film base, but not for a flat negative; if the thinnest part of the picture lies more than 0.1 above the film base, black lies a step below that thinnest part. White is the densest part of the negative, where no tones can be told apart any more. The print reaches pure black and pure white exactly, whatever grade you choose.
- The **grade** follows Ilford's rule for the range from black to white.
- The **Brightness** puts the middle tone of the picture at middle grey (zone V), with a curve that leaves black and white where they are. The proposal lightens by +20 at most, as more lifts the shadows until a soft grade looks flat; a dark picture therefore stays below middle grey. By hand the slider goes further. **The sky does not count**: with much sky the land decides the middle tone and the sky stays light. The sky is recognised at the top of the picture, so turn the negative the right way first.
- A blank negative (only film base) and negatives on another profile stay as they are.
- **Propose the brightness from parts with detail only** (optional, off by default): flat parts (a clear sky, a wall, a black background) then do not count for the middle tone. On ten negatives the proposal moved a quarter of a stop on average, a third of a stop at most.
- You first get a **proposal**. Nothing changes until you choose **Take the grades**; **Discard** throws it away, and **Put back grade and brightness of N negatives** puts the old values back.

## Recommended order

1. Choose the film base for the whole film (by hand on the scan, or with **Measure the whole film**).
2. Choose **Set the whole film** and take the proposal.
3. Adjust deviating negatives on [[light|Adjust]] with **Brightness** (the middle tone) or **Exposure** (everything lighter or darker): black and white stay fixed.

## Clearing

At the bottom are **Clear the settings of this picture** and **Clear the settings of the whole film**; they are on this tab only. You are asked first, and afterwards you can undo the clearing. Everything goes back to its beginning values: all sliders in the middle, at 0. For a whole film the film base goes too; what the film is (camera, film...) stays. Before a whole film is cleared, a copy of the two files is made in the folder.
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Licht
PAGES["light"] = {
"nl": {"title": "Adjust", "short": "Toon, zones, haze, texture, clarity en detail; bij digitaal ook witbalans en kleurfilters.",
"lead": "Hier maak je het beeld af: de toon, de zones, en de laatste lokale correcties. De curve laat zien wat je instellingen met de toon doen.",
"body": """
## Digitale foto

Dit blok staat er alleen in een map die op [[film|Film]] op **Digitaal** staat.

- **Ontwikkeling** (−100 tot +100): hoe hard het 'negatief' van de foto is, naar rechts meer contrast en naar links vlakker. Op 0 is het zachter dan een gewone film, ongeveer N−1, want een digitale opname heeft meer bereik dan een negatief. Wat de camera als middengrijs mat, komt in zone V. Elke camera legt dat middengrijs ergens anders in zijn raw (er zit meer dan een stop verschil tussen), dus BWConvert houdt dat per camera bij; een camera die het niet kent neemt het als een Sony of Nikon. Alle schuiven werken vanaf daar.
- **Grijs maken uit**: *Zoals het oog* (standaard), *Zoals panchromatische film* (rood, groen en blauw even zwaar; ook met een echt geel of oranje filter voor de lens), of **alleen de rode, groene of blauwe pixels** van de Bayer-sensor. Die laatste drie zijn voor een echt, sterk filter voor de lens: daarachter komt bijna al het licht op één soort pixel. Witbalans en de filterschuiven doen dan niets.
- **Witbalans**: zoals de camera stond, Daglicht, Bewolkt, Schaduw, Gloeilamp, Tl-licht, of zelf met kleurtemperatuur en tint. **Meet op iets grijs in de foto** en klik op een stoep, beton of een grijze muur: het programma rekent temperatuur en tint uit. Ook in zwart-wit maakt de witbalans uit: ze verandert hoe licht elke kleur als grijs wordt.
- **Kleurfilter**: werkt op de kleurenfoto, voordat die zwart-wit wordt, als een filter voor de lens: het bepaalt hoeveel rood, groen en blauw meetellen in het grijs. De eigen kleur wordt lichter, de tegenovergestelde donkerder. *Geel* maakt een blauwe lucht iets donkerder, *Oranje* meer, *Rood* veel, met witte wolken; rood maakt ook rode bessen licht en hun blad donker. *Groen* maakt blad lichter en rood donkerder, *Blauw* maakt de lucht licht. Of kies zelf op het **kleurenwiel**: de richting is de kleur van het filter, en hoe verder van het midden, hoe sterker. Dubbelklik voor geen filter. Onder het wiel staan **Kleurtoon** (welke kleur), **Verzadiging** (hoe sterk het filter) en **Luminantie** (de gekozen kleur zelf lichter of donkerder). Grijs blijft grijs, dus de belichting loopt niet weg.
- **Per kleur lichter of donkerder**: acht schuiven, van rood tot magenta, die alleen die kleur lichter of donkerder maken: Blauw naar links voor een donkerder lucht, Oranje naar rechts voor een lichter gezicht. Makkelijker: klik op **Sleep in de foto**, houd de muisknop in op de kleur die je bedoelt en sleep omhoog of omlaag. De schuiven gaan vanzelf mee.

## Toon en licht

- **Tooncurve (Tone Profile)**: **Multigrade** is de standaard, een model van gradatiepapier voor zwart-wit. Daarnaast staan Linear, Linear + Gamma en de profielen van LightCraft (Lab, Cinematic...).
- **Gradatie (00 = zacht, 5 = hard)** bij Multigrade: de gradatie van het papier. Onder de schuif staat het dichtheidsbereik van dit negatief en welke gradatie Ilford daarbij adviseert; de middentoon blijft staan als je van gradatie wisselt. Bij een leeg negatief staat er dat het wordt afgedrukt als een gewoon negatief van de film: zwart, zoals de filmrand. Bij Linear + Gamma staan **Papiergamma** en een **Gradatie** die het beeld harder of zachter maakt rond zijn eigen midden.
- **Zachte aanloop in de lichten** bij Multigrade (0 = zoals voorheen): echt papier loopt langzamer op uit papierwit dan het diept in het zwart. Meer geeft zachtere lichten. Zonder *zwart en wit vast* worden ook de schaduwen dieper en blijft de middentoon ongeveer staan; met *zwart en wit vast* blijven de schaduwen ongeveer en wordt de middentoon iets lichter. Op de opdrachtregel: `--papierzacht X` (0 tot 1).
- De **curve** toont de invoer onderaan en de uitvoer opzij, met het histogram erachter. Alles wat als curve werkt zit erin: Belichting, Helderheid, Contrast, Schaduwen, Witclip, Zwartclip, de zones en meer. Linksboven staat het aandeel zwart, rechtsboven het aandeel wit.
- **Belichting (Exposure)** loopt van −1,5 tot +1,5 stops en maakt alles lichter of donkerder.
- **Helderheid (Brightness)** verplaatst de middentonen langs een curve die zwart en wit laat staan. Bij Multigrade loopt ze van −100 tot +100, bij de andere profielen van −50 tot +50.
- **Contrast** (−100 tot +100) en **Schaduwen (Darks)**.
- **Witclip**: lichten herstellen (+) of meer afknippen (−). **Zwartclip**: de donkerste tonen oplichten (+) of meer afknippen (−).
- **Salgado**: een knop bovenaan. Hij maakt de schaduwen en middentonen zo donker als in *Amazônia* van Sebastião Salgado en laat de lichten staan: het onderste deel van het beeld zakt ongeveer een zone, alles vanaf het lichte grijs blijft waar het was. Met **Sterkte van Salgado** neem je minder. Nog een keer klikken zet hem uit.
- **McCullin**: een knop naast Salgado. Het hele beeld wordt veel donkerder, zoals in *The Landscape* van Don McCullin: middengrijs zakt van ongeveer 120 naar 66 (bij Salgado naar 98) en alleen de kleine lichten blijven helder. De looks sluiten elkaar uit: een klik op een andere zet de eerste uit. Met **Sterkte van McCullin** neem je minder.
- **Adams**: een knop naast McCullin. De afdruk van Ansel Adams, die bijna elke foto over het hele beeld dodgede en brandde: een zachte S-curve, de schaduwen geopend, grote lichte vlakken vastgehouden, de lucht ingebrand vanaf de bovenkant, de randen ingebrand en meer lokaal contrast. Bij een foto zonder lucht bovenin gebruik je hem niet of brand je met de hand. Met **Sterkte van Adams** neem je minder.
- **Zwartniveau voor de printer** (donkerste waarde, 0 tot 40 van 255): het donkerste van het beeld ligt op dit niveau in plaats van op zuiver zwart, voor een printer die de donkerste tonen als één zwart afdrukt. Standaard 0.
- **Lichten, Witten, Zwarten, Lab Glow, Lab Fade, Soft Highs en Soft Lows**: gewone schuiven, altijd zichtbaar, direct onder het zwartniveau (Lichten het eerst).

## Zones

Elf lange schuiven, één per zone van 0 (zwart) tot X (wit), met V als middengrijs. 1,0 is precies een stap van de zonebalk onder het beeld, ongeveer een stop. Een zone die je verschuift neemt de zones ernaast mee; **Veer naar de volgende zones (%)** bepaalt hoe zacht (standaard 70). Beweeg over een schuif om alleen die zone op het beeld te zien. **Zones terug op 0** zet ze terug.

## Zonekaart

De zones zijn die van Ansel Adams, van 0 tot en met X (Chris Johnson telt in *The Practical Zone System* tot IX). De waarde is het midden van de zone in een 8-bits beeld, van 0 (zwart) tot 255 (wit); daarnaast staat van welke tot welke waarde BWConvert iets in die zone telt. Zone V is 18% grijs, en dat is in sRGB 118. Van zwart tot V zijn het vijf gelijke stappen, en van V tot wit nog eens vijf.

@@zonekaart nl@@

Met **Zones** onder het beeld zie je in welke zone elk deel van je foto ligt.

## Haze, texture en clarity

Dezelfde bewerkingen als in LightCraft, op het eindbeeld: **Haze** haalt nevel weg (+) of voegt hem toe (−), **Texture** werkt op fijn detail, **Clarity** op lokaal contrast zonder halo. **Korrel sparen** haalt een deel van het effect weg waar het detail zo klein is als korrel. Bij 0 blijft het beeld precies zoals het was.

## Detail: lokaal contrast en verscherpen

- **Lokaal contrast** (min = zachter) met een **straal** in procenten van de lange zijde.
- **Verscherpen (%)** met een **straal** in pixels van het volle formaat, **Detail** (laag = geen halo's langs harde randen) en **Masker** (spaart vlakke delen en korrel).
- Verscherpen beoordeel je op 100 %: in een verkleind voorbeeld doet een straal onder de 0,4 pixel niets. Zet daarom het **vergrootglas** aan (vakje bovenaan dit blok en bij Haze, texture en clarity): een stukje van het beeld op ware grootte, bijgewerkt terwijl je schuift. Sleep het kader op het beeld (of klik op het beeld) om elders te kijken, en sleep het venster zelf als het in de weg zit. Het laat haze, de inbranding van Adams en burn & dodge weg.

## Onder het beeld

De balk met **Zones** en **Clipping** (zie [[general|Aan de slag]]) helpt bij het beoordelen: rood is wit zonder tekening, blauw is zwart zonder tekening. Staat er "waarschijnlijk flets", dan heeft het beeld geen zuiver wit of zwart.
""", },
"en": {"title": "Adjust", "short": "Tone, zones, haze, texture, clarity and detail; for digital also white balance and color filters.",
"lead": "Here you finish the picture: the tone, the zones and the last local corrections. The curve shows what your settings do to the tone.",
"body": """
## Digital photo

This block is only there in a folder that is set to **Digital** on [[film|Film]].

- **Development** (−100 to +100): how hard the 'negative' of the photo is, to the right more contrast and to the left flatter. At 0 it is softer than a normal film, about N−1, because a digital photo has more range than a negative. What the camera measured as middle grey comes out in zone V. Every camera puts that middle grey somewhere else in its raw (more than a stop apart), so BWConvert keeps it per camera; a camera it does not know is taken as a Sony or Nikon. All sliders work from there.
- **Make the grey from**: *As the eye sees it* (default), *As panchromatic film* (red, green and blue alike; also with a real yellow or orange filter on the lens), or **only the red, green or blue pixels** of the Bayer sensor. Those last three are for a real, strong filter on the lens: behind it nearly all the light lands on one kind of pixel. White balance and the filter sliders do nothing then.
- **White balance**: as the camera was set, Daylight, Cloudy, Shade, Tungsten, Fluorescent, or by hand with temperature and tint. **Measure on something grey in the photo** and click on a pavement, concrete or a grey wall: the program works out temperature and tint. In black and white the white balance matters too: it changes how light every color becomes as grey.
- **Color filter**: works on the color photo, before it becomes black and white, like a filter on the lens: it sets how much red, green and blue count in the grey. Its own color gets lighter, the opposite darker. *Yellow* makes a blue sky a little darker, *Orange* more, *Red* a lot, with white clouds; red also makes red berries light and their leaves dark. *Green* makes leaves lighter and red darker, *Blue* makes the sky light. Or pick your own on the **color wheel**: the direction is the color of the filter, and the further from the middle, the stronger. Double-click for no filter. Under the wheel are **Hue** (which color), **Saturation** (how strong the filter is) and **Luminance** (the chosen color itself lighter or darker). Grey stays grey, so the exposure does not wander.
- **Each color lighter or darker**: eight sliders, from red to magenta, that make only that color lighter or darker: Blue to the left for a darker sky, Orange to the right for a lighter face. Easier: click **Drag in the photo**, hold the mouse button on the color you mean and drag up or down. The sliders move along.

## Tone and light

- **Tone curve (Tone Profile)**: **Multigrade** is the default, a model of graded paper for black and white. Next to it are Linear, Linear + Gamma and LightCraft's profiles (Lab, Cinematic...).
- **Grade (00 = soft, 5 = hard)** on Multigrade: the grade of the paper. Under the slider is the density range of this negative and which grade Ilford advises for it; the middle tone stays where it is when you change grade. For a blank negative it says it is printed as a normal negative of the film: black, like the film edge. On Linear + Gamma there are **Paper gamma** and a **Grade** that makes the picture harder or softer around its own middle.
- **Soft toe in the highlights** on Multigrade (0 = as before): real paper climbs from paper white more slowly than it closes into the black. More gives gentler highlights. Without *black and white fixed* the shadows get deeper too and the middle tone stays about where it is; with *black and white fixed* the shadows stay about the same and the middle tone gets a little lighter. On the command line: `--papierzacht X` (0 to 1).
- The **curve** shows the input along the bottom and the output up the side, with the histogram behind it. Everything that acts as a curve is in it: Exposure, Brightness, Contrast, Darks, White clip, Black clip, the zones and more. Top left is the share of black, top right the share of white.
- **Exposure** runs from −1.5 to +1.5 stops and makes everything lighter or darker.
- **Brightness** moves the middle tones along a curve that leaves black and white where they are. On Multigrade it runs from −100 to +100, on the other profiles from −50 to +50.
- **Contrast** (−100 to +100) and **Darks**.
- **White clip**: recover highlights (+) or clip more (−). **Black clip**: lift the darkest tones (+) or clip more (−).
- **Salgado**: a button at the top. It makes the shadows and midtones as dark as in Sebastião Salgado's *Amazônia* and leaves the highlights: the lower part of the picture drops about a zone, everything from light grey up stays where it was. **Strength of Salgado** gives less of it. Click again to turn it off.
- **McCullin**: a button next to Salgado. The whole picture gets much darker, as in Don McCullin's *The Landscape*: middle grey drops from about 120 to 66 (Salgado: 98) and only the small lights stay bright. The looks exclude each other: a click on another one turns the first off. **Strength of McCullin** gives less of it.
- **Adams**: a button next to McCullin. Ansel Adams' print, which dodged and burnt nearly every picture all over: a gentle S-curve, the shadows opened, large light areas held back, the sky burnt in from the top, the edges burnt in and more local contrast. For a picture without sky at the top, do not use it, or burn by hand. **Strength of Adams** gives less of it.
- **Black level for the printer** (darkest value, 0 to 40 out of 255): the darkest part of the picture lies at this level instead of pure black, for a printer that prints the darkest tones as one black. Default 0.
- **Lights, Whites, Blacks, Lab Glow, Lab Fade, Soft Highs and Soft Lows**: plain sliders, always visible, directly under the black level (Lights first).

## Zones

Eleven long sliders, one per zone from 0 (black) to X (white), with V as middle grey. 1.0 is exactly one step of the zone bar under the picture, about a stop. A zone you move takes its neighbours along; **Feather to the next zones (%)** sets how softly (default 70). Move over a slider to see only that zone on the picture. **Zones back to 0** puts them back.

## Zone chart

The zones are those of Ansel Adams, from 0 to X (Chris Johnson counts to IX in *The Practical Zone System*). The value is the middle of the zone in an 8-bit picture, from 0 (black) to 255 (white); next to it is from which value to which BWConvert counts something in that zone. Zone V is 18% grey, which is 118 in sRGB. From black to V there are five equal steps, and from V to white five more.

@@zonekaart en@@

With **Zones** under the picture you see in which zone every part of your photo lies.

## Haze, texture and clarity

The same operations as in LightCraft, on the finished picture: **Haze** removes haze (+) or adds it (−), **Texture** works on fine detail, **Clarity** on local contrast without a halo. **Spare grain** takes part of the effect away where the detail is as small as grain. At 0 the picture stays exactly as it was.

## Detail: local contrast and sharpening

- **Local contrast** (minus = softer) with a **radius** in percent of the long side.
- **Sharpening (%)** with a **radius** in pixels at full size, **Detail** (low = no halos along hard edges) and **Masking** (spares flat areas and grain).
- Judge sharpening at 100 %: in a reduced preview a radius under 0.4 pixel does nothing. Turn on the **loupe** (the box at the top of this block and at Haze, texture and clarity): a piece of the picture at full size, updated while you drag. Drag the frame on the picture (or click the picture) to look elsewhere, and drag the window itself if it is in the way. It leaves out haze, the burning-in of Adams and burn & dodge.

## Under the picture

The bar with **Zones** and **Clipping** (see [[general|Getting started]]) helps you judge: red is white without detail, blue is black without detail. If it says "probably flat", the picture has no pure white or black.
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Retouch
PAGES["retouch"] = {
"nl": {"title": "Retouch", "short": "Stof, haren en krassen.",
"lead": "Hier haal je stof, haren en krassen weg, met de hand of automatisch. De plekjes hoor je bij één negatief; het herstel gebeurt op de scan, vóór de conversie.",
"body": """
## Plekjes met de hand

Kies eerst hoe een plekje wordt hersteld:

- **Verwijderen**: ingevuld uit wat eromheen zit, met de korrel van de film erover.
- **Heal**: de structuur van een andere plek (de bron), in de toon van de omgeving van het plekje. Het programma kiest zelf een schone bron vlakbij; sleep het blauwgroene rondje om de bron te verplaatsen.
- **Clone**: de pixels van de bron zoals ze zijn.

Klik op stof om het te herstellen. Wil je een haar of kras weghalen, houd dan de muisknop ingedrukt en sleep erlangs: er komt een rij plekjes langs de lijn en het herstel wordt gemaakt als je loslaat.

- **Grootte (px)**, **Rand (feather)** en **Dekking (opacity)** gelden voor nieuwe plekjes en voor het gekozen plekje.
- **Toon de plekjes** zet de rondjes uit of aan; het herstel blijft in het beeld.

## Bediening

- Het **muiswiel** maakt het rondje groter of kleiner (ook **Ctrl + [** en **Ctrl + ]** boven het beeld); **Ctrl + wiel** zoomt.
- Het beeld verschuiven kan met **Ctrl + slepen**, de rechter of de middelste muisknop; gewoon slepen trekt een lijn.
- **Rechtsklik** haalt een plekje weg, **Delete** het gekozen plekje, **Escape** laat het gekozen plekje los en **Ctrl + Z** haalt weg wat je laatst toevoegde (een klik of een hele lijn).

## Stof laten zoeken

- **Zoek stof (voorstel)** tekent blauwe cirkels om wat de detector vindt; klik er een aan om hem over te nemen, of neem ze allemaal over met **Alle N voorstellen overnemen**. Controleer ze: een voorstel kan ook beelddetail zijn. **Voorstellen wissen** gooit ze weg.
- **Slim zoeken** zoekt ook op middengrijze delen (een grijze lucht) en beoordeelt elk plekje met een klein model; **Alleen rustige delen (lucht)** beperkt het tot vlakke delen, waar stof het best te zien is. **Gevoeligheid voorstel** bepaalt hoe streng.
- **Mijn N plekjes wissen** haalt alle plekjes van dit negatief weg; **Mijn N plekjes terugzetten** zet ze terug.

## Stof op de sensor: in de hele film zoeken

Stof op de sensor zit in elke scan van een sessie op bijna dezelfde plaats. Kies het stof dus één keer, liefst op een leeg negatief (een blanco beeld, daar zie je het het best), en kies **Deze plekjes in de hele film zoeken**. Het programma zoekt de schaduw van elk plekje in de andere negatieven, tot ongeveer 20 pixels van de oorspronkelijke plek (ruim 3 minuten voor een film van 35 negatieven). Wat het vindt komt aan het eind bij de negatieven erbij, met dezelfde instellingen als het origineel; waar het beeld druk is wordt niets toegevoegd, want een reparatie zou daar meer kwaad doen dan het stof. **De N gezochte plekjes weer weghalen** haalt ze weer weg.

## Automatisch (voor de conversie)

- **Stof verwijderen** herstelt wat zeker stof is (kleine, scherpe, donkere stipjes), met een eigen gevoeligheid. **Haren en krassen verwijderen** doet hetzelfde voor haren en krassen.
- **PSD met lagen**: een PSD krijgt de lagen **Basis**, **Retouch: stof en krassen** (met een laagmasker precies over het herstelde gebied) en per selectie van [[burn-dodge|Burn & Dodge]] een laag. Zo kun je later een verkeerd herstelde plek uit het masker schilderen.
""", },
"en": {"title": "Retouch", "short": "Dust, hairs and scratches.",
"lead": "Here you remove dust, hairs and scratches, by hand or automatically. The spots belong to one negative; the repair is made on the scan, before the conversion.",
"body": """
## Spots by hand

First choose how a spot is repaired:

- **Remove**: filled in from what surrounds it, with the film grain on top.
- **Heal**: the texture of another place (the source), in the tone of the spot's surroundings. The program picks a clean source nearby itself; drag the blue-green circle to move the source.
- **Clone**: the pixels of the source as they are.

Click on dust to repair it. To remove a hair or scratch, hold the mouse button down and drag along it: a row of spots is placed along the line and the repair is made when you let go.

- **Size (px)**, **Edge (feather)** and **Opacity** hold for new spots and for the chosen spot.
- **Show the spots** switches the circles off or on; the repair stays in the picture.

## Controls

- The **mouse wheel** makes the circle bigger or smaller (also **Ctrl + [** and **Ctrl + ]** over the picture); **Ctrl + wheel** zooms.
- You can move the picture with **Ctrl + drag**, the right or the middle mouse button; plain dragging draws a line.
- **Right click** removes a spot, **Delete** the chosen spot, **Escape** lets the chosen spot go and **Ctrl + Z** takes away what you added last (a click or a whole line).

## Having dust looked for

- **Find dust (proposal)** draws blue circles around what the detector finds; click one to take it, or take them all with **Take all N proposals**. Check them: a proposal can also be picture detail. **Clear proposals** throws them away.
- **Smart search** also looks on mid-grey parts (a grey sky) and judges each spot with a small model; **Quiet parts only (sky)** limits it to flat parts, where dust shows best. **Sensitivity of the proposal** sets how strict.
- **Clear my N spots** takes all spots of this negative away; **Put back my N spots** puts them back.

## Dust on the sensor: looking in the whole film

Dust on the sensor sits at nearly the same place in every scan of a session. So pick the dust once, preferably on a blank negative (a clear frame, where you see it best), and choose **Find these spots in the whole film**. The program looks for the shadow of each spot in the other negatives, up to about 20 pixels from the original place (a little over 3 minutes for a film of 35 negatives). What it finds is added to the negatives at the end, with the same settings as the original; where the picture is busy nothing is added, because a repair would do more harm than the dust there. **Remove the N spots that were found** takes them away again.

## Automatic (before the conversion)

- **Remove dust** repairs what is surely dust (small, sharp, dark specks), with its own sensitivity. **Remove hairs and scratches** does the same for hairs and scratches.
- **Layered PSD**: a PSD gets the layers **Base**, **Retouch: dust and scratches** (with a layer mask exactly over the repaired area) and a layer for every selection of [[burn-dodge|Burn & Dodge]]. That way you can later paint a wrongly repaired spot out of the mask.
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Burn & Dodge
PAGES["burn-dodge"] = {
"nl": {"title": "Burn & Dodge", "short": "Delen van het beeld lichter of donkerder maken.",
"lead": "Net als in de donkere kamer maak je een deel van het beeld donkerder (burn) of lichter (dodge). Je maakt een selectie en zegt wat er mee moet gebeuren. Het gebeurt als laatste stap, na alle andere correcties.",
"body": """
## Een selectie maken

- **Nieuwe selectie** begint een selectie. Elke selectie heeft het gereedschap **Lijn (omsluiten)**: teken met de muis om het gebied heen; waar lijnen elkaar kruisen, of dicht bij elkaar of bij hun eigen begin komen, is het omsloten gebied de selectie.
- Of kies **Kwast (verven)**: je verft over het beeld, zoals je in het masker van Photoshop of GIMP verft. Wat je verft komt in de selectie, zacht uitlopend aan de rand en zonder lijnen: je ziet het meteen op het beeld zoals het wordt. **Kwastgrootte** loopt van 10 tot 1000 pixels van de scan (toets **[** en **]**), **Hardheid** bepaalt hoeveel van de kwast vol is en hoe zacht hij daarbuiten uitloopt, en **Dekking** is wat één keer over een plek gaan geeft. Elke keer dat je er weer over gaat bouwt voort op wat er al is: met 10 % dekking geeft de eerste keer 10 %, de tweede keer 19 %, en tien keer samen 65 %. Je hoeft de muisknop daarvoor niet los te laten: ga je in één streek heen en weer over dezelfde plek, dan telt elke keer mee. Een keer er langs, hoe langzaam ook, geeft niet meer dan de dekking, en een klein kringeltje binnen de kwast telt als één keer. De toetsen **1** t/m **0** zetten de dekking op 10 % t/m 100 %.
- De pen **Toevoegen** (oranje) maakt de selectie, de pen **Verwijderen** (cyaan) haalt een gebied er weer uit; met de kwast haalt hij ook met de ingestelde dekking weg, dus 50 % maakt wat er staat half zo sterk. Shift of **Ctrl + E** = tijdelijk de andere pen.
- **Laatste streek ongedaan** neemt het laatste terug; **Selectie leegmaken** haalt alles weg; **Selectie verwijderen** gooit de hele selectie weg.
- Scrollen zoomt; de rechtermuisknop of Ctrl + slepen verschuift het beeld. **Selectie tonen (Ctrl+M)** (ook de toets **Ctrl + M**) zet de oranje vlek en lijnen op het beeld uit of aan, om te zien wat je wijzigingen doen.
- **Lucht automatisch selecteren** zoekt het gladde gebied dat aan de bovenkant van het beeld hangt en maakt er een selectie van, die je daarna met de pennen kunt bijwerken. Het zoekt niets als er geen groot gebied aan de bovenkant hangt, of als het gladde gebied ook de onderkant vult (mist, een witte muur).

## De selectie bijwerken

- **Gladstrijken** rondt de omtrek af, **Zachte rand (veer)** maakt de overgang zacht en **Gaten dichten** bepaalt hoe ver lijnen uit elkaar mogen eindigen en toch sluiten. Deze drie werken op de lijnen; de rand van een streek met de kwast volgt uit de hardheid van die kwast.
- **Omkeren** neemt alles behalve de selectie.

## Wat er met de selectie gebeurt

- **Lichter/donkerder in stops**: een stop is een stop; het licht wordt in lineair licht toegevoegd.
- **Andere papiergraad voor deze selectie (Multigrade)**: dit deel van de afdruk op zachter of harder papier, zoals in de doka met een ander filter. Kies met de grote schuif een gradatie van 00 (zacht) tot 5 (hard). Het negatief wordt voor dit deel opnieuw op het papier gezet: de middentoon blijft staan, het contrast wordt zachter of harder. Zet je later de gradatie van de hele foto om, dan houdt de selectie haar eigen gradatie. Werkt bij zwart-wit met het tooncurveprofiel Multigrade.
- **Contrast (rekt de tonen, geen papier)**: het contrast draait om de gemiddelde toon van de selectie; een eenvoudige rek van het eindbeeld.
- **Licht vóór de toonkromme (houdt tekening in lichten)** (bij een lucht-selectie standaard aan): het licht gaat naar het negatief, zoals onder een vergroter. Een heldere lucht die door belichting, helderheid of contrast is afgeknepen heeft in de scan nog wolken; met het licht vóór de curve komen die terug.
- **Zones in deze selectie**: dezelfde elf zoneschuiven als op [[light|Adjust]], maar alleen binnen de selectie, met een eigen veer. Zo kun je in een stuk lucht de zones van de rest van de lucht lager zetten en de zones van de wolken op 0 laten.

## Opgeslagen en geëxporteerd

De selecties staan per negatief in `negconvert-instellingen.json`; er wordt niets in het RAW-bestand of de PSD achteraf aangepast. Zonder selecties is de uitvoer ongewijzigd. In een PSD met lagen krijgt elke selectie een laag **Burn & Dodge: naam (stops, gradatie, contrast)** met de selectie als laagmasker ([[export|Export]]).
""", },
"en": {"title": "Burn & Dodge", "short": "Making parts of the picture lighter or darker.",
"lead": "As in the darkroom you make a part of the picture darker (burn) or lighter (dodge). You make a selection and say what should happen to it. It happens as the last step, after all other corrections.",
"body": """
## Making a selection

- **New selection** starts a selection. Every selection has the tool **Line (enclose)**: draw around the area with the mouse; where lines cross, or come close to each other or to their own start, the enclosed area is the selection.
- Or choose **Brush (paint)**: you paint over the picture as you paint in the mask of Photoshop or GIMP. What you paint goes into the selection, fading out softly at the edge and without lines: you see it on the picture at once, as it will be. **Brush size** runs from 10 to 1000 pixels of the scan (keys **[** and **]**), **Hardness** sets how much of the brush is solid and how softly it fades out beyond that, and **Opacity** is what one pass over a spot gives. Every time you go over it again it builds on what is there: at 10 % opacity the first pass gives 10 %, the second 19 %, and ten passes together 65 %. You do not have to let go of the mouse button for that: going back and forth over the same spot in one stroke counts every time. One pass along it, however slowly, never gives more than the opacity, and a small wiggle within the brush counts as one pass. The keys **1** to **0** set the opacity to 10 % to 100 %.
- The pen **Add** (orange) makes the selection, the pen **Remove** (cyan) takes an area out again; with the brush it takes away at the opacity that is set, so 50 % makes what is there half as strong. Shift or **Ctrl + E** = the other pen for a moment.
- **Undo last stroke** takes the last one back; **Clear selection** removes everything; **Delete selection** throws the whole selection away.
- Scrolling zooms; the right mouse button or Ctrl + drag moves the picture. **Show selection (Ctrl+M)** (also the key **Ctrl + M**) switches the orange patch and lines on the picture off or on, to see what your changes do.
- **Select the sky automatically** looks for the smooth area that hangs from the top of the picture and makes a selection of it, which you can then adjust with the pens. It finds nothing if no large area hangs from the top, or if the smooth area also fills the bottom (fog, a white wall).

## Adjusting the selection

- **Smooth** rounds the outline, **Soft edge (feather)** makes the transition soft and **Close gaps** sets how far lines may end apart and still close. These three work on the lines; the edge of a brush stroke follows from the hardness of that brush.
- **Invert** takes everything except the selection.

## What happens to the selection

- **Lighter/darker in stops**: a stop is a stop; the light is added in linear light.
- **Another paper grade for this selection (Multigrade)**: this part of the print on a softer or a harder paper, as in the darkroom with another filter. Choose a grade from 00 (soft) to 5 (hard) with the large slider. The negative is put on the paper again for this part: the middle tone stays, the contrast gets softer or harder. If you change the grade of the whole picture later, the selection keeps its own grade. Works for black and white with the Multigrade tone profile.
- **Contrast (stretches the tones, no paper)**: the contrast turns round the average tone of the selection; a plain stretch of the finished picture.
- **Light before the tone curve (keeps detail in highlights)** (on by default for a sky selection): the light goes to the negative, as under an enlarger. A bright sky that exposure, brightness or contrast clipped still has clouds in the scan; with the light before the curve they come back.
- **Zones in this selection**: the same eleven zone sliders as on [[light|Adjust]], but only inside the selection, with a feather of their own. That way, in a piece of sky you can lower the zones of the rest of the sky and leave the zones of the clouds at 0.

## Kept and exported

The selections are kept per negative in `negconvert-instellingen.json`; nothing in the RAW file or the PSD is changed afterwards. Without selections the output is unchanged. In a layered PSD every selection gets a layer **Burn & Dodge: name (stops, grade, contrast)** with the selection as layer mask ([[export|Export]]).
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Kopiëren
PAGES["copy"] = {
"nl": {"title": "Kopiëren", "short": "Instellingen van het open negatief naar de rest van de film.",
"lead": "Heb je één negatief goed staan, dan zet je hier (een deel van) zijn instellingen op de hele film of op één andere foto.",
"body": """
## Zo gebruik je het

1. **Van** is het negatief dat open staat.
2. Kies bij **Naar** alle andere negatieven van de film, of één negatief.
3. Kies bij **Wat** de groepen die mee moeten. Beweeg over een groep voor een uitleg. De groepen zijn: *Spiegelen en draaien*, *Lenscorrectie*, *Film en uitvoer* (preset, tooncurve, gradatie, clips, meetrand, filmbasis), *Licht en toon*, *Zones*, *Digitale foto*, *Haze, texture en clarity*, *Detail*, *Stof en haren (automatisch)*, *Kader* en *Plekjes en selecties*.
4. Klik op **Kopiëren**. De statusregel zegt naar hoeveel negatieven het ging en hoeveel instellingen veranderden.

## Handige knoppen

- **Alles**, **Niets** en **Standaard**. *Standaard* is alles behalve *Kader* en *Plekjes en selecties* (de handmatige plekjes en de selecties van [[burn-dodge|Burn & Dodge]]): die horen bij één foto en staan daarom eerst uit. Wil je ze toch meenemen, vink dan die groepen aan.
- Wil je alleen het spiegelen overnemen, kies dan **Niets** en vink alleen **Spiegelen en draaien** aan.

## Goed om te weten

De groepen die je niet aanvinkt blijven bij de andere foto's zoals ze waren. Wat je kopieert wordt, zoals alle instellingen, bewaard in `negconvert-instellingen.json`.
""", },
"en": {"title": "Copy", "short": "Settings of the open negative to the rest of the film.",
"lead": "When one negative is right, here you put (part of) its settings on the whole film or on one other picture.",
"body": """
## How to use it

1. **From** is the negative that is open.
2. Under **To** choose all other negatives of the film, or one negative.
3. Under **What** choose the groups that should come along. Move over a group for an explanation. The groups are: *Mirror and rotate*, *Lens correction*, *Film and output* (preset, tone curve, grade, clips, measuring border, film base), *Light and tone*, *Zones*, *Digital photo*, *Haze, texture and clarity*, *Detail*, *Dust and hairs (automatic)*, *Frame* and *Spots and selections*.
4. Click **Copy**. The status line says to how many negatives it went and how many settings changed.

## Useful buttons

- **All**, **None** and **Default**. *Default* is everything except *Frame* and *Spots and selections* (the hand-picked spots and the selections of [[burn-dodge|Burn & Dodge]]): those belong to one picture and are therefore off at first. To take them along anyway, tick those groups.
- To take over only the mirroring, choose **None** and tick only **Mirror and rotate**.

## Good to know

The groups you do not tick stay as they were on the other pictures. What you copy is kept, like all settings, in `negconvert-instellingen.json`.
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Export
PAGES["export"] = {
"nl": {"title": "Export", "short": "PSD, TIFF, DNG of JPG schrijven, voor één negatief of de hele film.",
"lead": "Hier schrijf je de resultaten. Wat er geschreven wordt staat standaard uit: je kiest het zelf, en het wordt niet per negatief bewaard.",
"body": """
## Wat er geschreven wordt

- **PSD**: 16-bit, met lagen voor retouch en burn & dodge (zie [[retouch|Retouch]] en [[burn-dodge|Burn & Dodge]]). De samengevoegde afbeelding is het eindresultaat, dus programma's die lagen negeren tonen hetzelfde. Komt in `psd/`.
- **TIFF**: 16-bit en vlak (zonder lagen), met alle correcties. Bij zwart-wit standaard drie gelijke kanalen (RGB), omdat sommige printprogramma's een 16-bit TIFF met één grijs kanaal niet lezen; kies *Kanalen: Grijs* voor één kanaal. Compressie is standaard *ZIP*; *LZW* en *geen* kunnen ook. Komt in `tiff/`.
- **DNG**: lineair, 16-bit float, om verder te werken in darktable of LightCraft. Komt in `dng/`.
- **JPG**: 8-bit, klein bestand om te delen of te versturen, op volle grootte. **Kwaliteit** van 1 tot 100 % (begint op 90 %): hoger bewaart meer detail en korrel, boven 90 % groeit het bestand snel met weinig zichtbaar verschil. Komt in `jpg/`.
- **Kleurprofiel**: PSD, TIFF en JPG dragen het sRGB-profiel (bij één kanaal een grijsprofiel met dezelfde curve), zodat elk programma de tonen hetzelfde toont. Het beeld zelf verandert er niet door.

## Bestaande bestanden

**Bestaande bestanden overschrijven** staat standaard uit. Bestaat het bestand dan al, dan blijft het staan en wordt het nieuwe `film_01-1.psd`, daarna `film_01-2.psd`, enzovoort (PSD, TIFF, DNG en JPG van één negatief krijgen hetzelfde nummer). Staat het vinkje aan, dan wordt het oude bestand vervangen. Onder de knoppen staat waar het heen gaat.

## Omzetten

- **Dit negatief omzetten** schrijft alleen het negatief dat open staat. Staat er niets aangevinkt, dan vraagt het programma eerst wat het moet worden.
- **Hele film omzetten** verwerkt alle negatieven met hun eigen instellingen; het vraagt altijd eerst wat er geschreven moet worden. Bovenin staan dan de voortgang en een knop **Stop**.
- Het blok **Negatieven kiezen voor het omzetten** (standaard dicht) klapt uit tot een lijst met een vinkje per negatief, met **Alles** en **Niets**. Zijn niet alle negatieven gekozen, dan staat er op de knop "N van de M negatieven omzetten" en worden alleen die omgezet. De keuze geldt voor de map die open is en wordt niet bewaard.
- In de filmstrook betekent **klaar** dat er een PSD, TIFF, DNG of JPG van is.

## Contactvel om te printen

Onder **Contactvel om te printen** maak je een vel met alle foto's van de map klein naast elkaar, elk zoals hij met zijn eigen instellingen wordt: het kader, de gradatie, de schuiven, burn & dodge. Boven staan de map en wat je op [[film|Film]] hebt ingevuld, onder elke foto de bestandsnaam.

1. Kies **A4** of **A3** en hoeveel er **naast elkaar** staan. Met 6 naast elkaar past een film van 36 op één A4; past het niet, dan komen er meer bladzijden.
2. Wil je er maar een paar op, vink de rest uit bij *kiezen voor het omzetten en het contactvel*.
3. **Contactvel maken** duurt ongeveer een minuut voor een film. De PDF (300 dpi) komt in de map `contactvel` naast de foto's; een vel dat er al is blijft staan. **Openen om te printen** opent hem.

Stofverwijdering en verscherpen zitten niet in een contactvel. Op de opdrachtregel: `bwconvert contactvel MAP` (met `--a3`, `--kolommen N`, `--zonder-namen`, `--out BESTAND.pdf`).
""", },
"en": {"title": "Export", "short": "Writing PSD, TIFF, DNG or JPG, for one negative or the whole film.",
"lead": "Here you write the results. What is written is off by default: you choose it yourself, and it is not kept per negative.",
"body": """
## What is written

- **PSD**: 16-bit, with layers for retouch and burn & dodge (see [[retouch|Retouch]] and [[burn-dodge|Burn & Dodge]]). The merged image is the end result, so programs that ignore layers show the same. Goes in `psd/`.
- **TIFF**: 16-bit and flat (no layers), with all corrections. For black and white three equal channels (RGB) by default, because some print programs do not read a 16-bit TIFF with one grey channel; choose *Channels: Grey* for one channel. Compression is *ZIP* by default; *LZW* and *none* are possible too. Goes in `tiff/`.
- **DNG**: linear, 16-bit float, to go on with in darktable or LightCraft. Goes in `dng/`.
- **JPG**: 8-bit, a small file to share or send, at full size. **Quality** from 1 to 100 % (starts at 90 %): higher keeps more detail and grain, above 90 % the file grows quickly with little visible difference. Goes in `jpg/`.
- **Color profile**: PSD, TIFF and JPG carry the sRGB profile (a grey profile with the same curve for one channel), so every program shows the tones the same. The picture itself does not change.

## Existing files

**Overwrite existing files** is off by default. If the file already exists it stays and the new one becomes `film_01-1.psd`, then `film_01-2.psd`, and so on (PSD, TIFF, DNG and JPG of one negative get the same number). With the box ticked the old file is replaced. Under the buttons is where it goes.

## Converting

- **Convert this negative** writes only the negative that is open. If nothing is ticked, the program first asks what it should be.
- **Convert whole film** processes all negatives with their own settings; it always asks first what should be written. At the top you then see the progress and a **Stop** button.
- The block **Choose the negatives to convert** (closed by default) unfolds to a list with a tick per negative, with **All** and **None**. If not all negatives are chosen, the button says "Convert N of the M negatives" and only those are converted. The choice holds for the folder that is open and is not kept.
- In the film strip **done** means a PSD, TIFF, DNG or JPG of it exists.

## Contact sheet to print

Under **Contact sheet to print** you make a sheet with all pictures of the folder small and side by side, each as it comes out with its own settings: the frame, the grade, the sliders, burn & dodge. Above them are the folder and what you filled in on [[film|Film]], under every picture the file name.

1. Choose **A4** or **A3** and how many go **side by side**. With 6 side by side a film of 36 fits on one A4; if it does not fit, there are more pages.
2. If you want only some on it, untick the rest under *choose for converting and for the contact sheet*.
3. **Make contact sheet** takes about a minute for a film. The PDF (300 dpi) goes into the folder `contactsheet` next to the pictures; a sheet that is already there stays. **Open to print** opens it.

Dust removal and sharpening are not in a contact sheet. On the command line: `bwconvert contactvel FOLDER` (with `--a3`, `--kolommen N`, `--zonder-namen`, `--out FILE.pdf`).
""", },
}

# ------------------------------------------------------------------------------------------------------------------ Instellingen
PAGES["settings"] = {
"nl": {"title": "Instellingen", "short": "De taal van het venster en het Loupedeck+.",
"lead": "De instellingen van het venster zelf, niet van een negatief of een film.",
"body": """
## Taal / Language

Kies **Nederlands** of **English**. De keuze geldt voor het venster en de meldingen (ook de regel onder het beeld en de laagnamen in een PSD die je dan maakt), gaat meteen in en wordt bewaard. Wat je zelf invult en bewaarde namen (zoals een selectie "Lucht") veranderen niet. De opdrachtregel blijft Nederlands. De Help opent in de taal van het venster.

## Loupedeck+ (MIDI)

Met een Loupedeck+ bedien je schuiven en knoppen van het programma. Het is een USB-MIDI-apparaat: er is geen stuurprogramma nodig, BWConvert leest zijn poort zelf. Zet het aan met **Het Loupedeck+ gebruiken om schuiven en knoppen te bedienen**. Het staat standaard uit, want maar één programma tegelijk kan die poort lezen (darktable bijvoorbeeld krijgt hem niet zolang dit aan staat); zet je het uit, dan laat BWConvert hem los. Eronder staat of het apparaat gevonden is.

Alles koppel je hier, onder **Schuiven en knoppen koppelen**. Er staat een kopje per onderdeel (**Algemeen**, **Adjust**, **Kader**, **Conversie**, **Retouch**, **Burn & Dodge**, **Export**, **Kopiëren**) met daaronder alle schuiven en knoppen van dat tabblad, elk met een eigen knop **koppelen**. Klik erop en draai aan een draaiknop (bij een schuif) of druk op een toets (bij een knop; een draaiknop indrukken telt ook). Het nummer staat er dan bij; **wis** haalt de koppeling weg en Esc stopt het wachten. Bij de schuiven in het venster zelf staat niets. **Een koppeling geldt alleen op het tabblad van zijn kopje** (bij **Algemeen**: op elk tabblad), dus dezelfde draaiknop of toets kan op elk tabblad iets anders doen en een kleine controller met weinig knoppen is genoeg. Een toets onder Algemeen, zoals Vorig en Volgend negatief, werkt overal, behalve op een tabblad dat diezelfde toets zelf heeft gekoppeld. De koppelingen staan in `~/.config/negconvert/midi.txt` en gelden voor alle films.

Een stap van een draaiknop is een honderdste van het bereik van de schuif; de gradatie springt per drie stappen. De draaiknop indrukken zet de schuif terug op zijn beginwaarde (net als een rechtsklik op de schuif). Het beeld volgt snel terwijl je draait en wordt scherp als je ophoudt. Staat een knop verkeerd om, kies dan **Draairichting omkeren**; **Alle koppelingen wissen** maakt de lijst leeg.

Een toets doet wat een klik op de knop doet, ook bij een vinkje of een keuze. Er staan onder meer Vorig en Volgend negatief, het Vergrootglas, de negen tabbladen, Map openen…, Help, de knoppen Zones en Clipping onder het beeld, het draaien en spiegelen bij Kader, de plekjes en voorstellen bij Retouch, de selecties en de kwast bij Burn & Dodge en het omzetten bij Export. Voor het zoomen van het hele beeld koppel je een draaiknop: draaien zoomt, indrukken zet het hele beeld weer in beeld. Een knop reageert alleen als je hem op dat moment ziet; het vergrootglas hoort bij Adjust en brengt je vanaf een ander tabblad daarheen.

**Toetsen van het toetsenbord.** Ook de toetsen van het gewone toetsenbord kun je koppelen, zonder Loupedeck. Zet het vinkje **Toetsen van het toetsenbord aan knoppen en schuiven koppelen** aan (standaard uit). Dan staat in de lijst bij elke knop naast *koppelen* een tweede knop **+ toetsenbord**: klik erop en druk op een letter, een cijfer of F1 tot F12. Zo koppel je bijvoorbeeld Help aan F1. Een toets van het toetsenbord doet wat een klik op de knop doet en hoort bij het tabblad van zijn kopje. Je kunt elke letter, elk cijfer en F1 tot F12 nemen. De eigen sneltoetsen van het programma gaan allemaal met **Ctrl** (zoals Ctrl + J), dus een losse toets is altijd vrij voor een koppeling; Ctrl + X, C en V blijven knippen, kopiëren en plakken. Alleen **F1** (de uitleg van het tabblad waar je bent) is een losse toets: koppel je hem zelf aan iets, dan doet F1 dat op het tabblad waar de koppeling geldt. Er gebeurt niets terwijl je in een tekstveld typt.

**Een toets vasthouden en draaien.** Met een toets die je vasthoudt verander je met een draaiknop **of het muiswiel** één schuif of één zone (een toets en een muis zijn genoeg, ook zonder Loupedeck); zonder toets doet de draaiknop wat er op het tabblad aan gekoppeld is. Zo is een controller met weinig draaiknoppen genoeg. De toets mag een toets van het toetsenbord zijn (B voor Blacks, H voor Lichten: handig als de knoppen van je controller geen tekst hebben) of van het Loupedeck. Onder het kopje **Toets vasthouden en draaien (de zones en elke schuif)** koppel je bovenaan de draaiknop daarvoor (een draaiknop die al ergens anders aan gekoppeld is mag, die koppeling blijft staan; kies je er geen, dan doet elke draaiknop mee) en daaronder elf toetsen voor de zones 0 tot en met X. Bij **elke schuif** staat naast *koppelen* een knop **+ toets vasthouden**: druk daarop en dan op een toets. Houd de toets vast en draai: dan verandert alleen die schuif (de naam kleurt), bij de zones is het cijfer van de zone onderstreept, en het beeld laat de zone in kleur zien zodra je er **Shift** bij indrukt: zonder Shift zie je de foto veranderen terwijl je draait. De draaiknop indrukken terwijl je de toets vasthoudt zet de schuif of zone terug op de beginwaarde. Een toets hoort bij het tabblad van zijn schuif. De zones werken op Adjust en bij de selecties van Burn & Dodge, als de sectie Zones open staat.

De toets **F1** op het toetsenbord opent de uitleg van het tabblad waar je bent, en onder Algemeen kun je **Help van dit tabblad** aan een toets van het Loupedeck of het toetsenbord koppelen. **Help** doet de startpagina.
**Help** doet de startpagina.
""", },
"en": {"title": "Settings", "short": "The language of the window and the Loupedeck+.",
"lead": "The settings of the window itself, not of a negative or a film.",
"body": """
## Language / Taal

Choose **Nederlands** or **English**. The choice holds for the window and its messages (also the line under the picture and the layer names in a PSD you make then), takes effect at once and is kept. What you fill in yourself and saved names (such as a selection "Sky") do not change. The command line stays Dutch. Help opens in the language of the window.

## Loupedeck+ (MIDI)

With a Loupedeck+ you operate sliders and buttons of the program. It is a USB MIDI device: no driver is needed, BWConvert reads its port itself. Switch it on with **Use the Loupedeck+ to operate sliders and buttons**. It is off by default, because only one program at a time can read that port (darktable does not get it while this is on); switch it off and BWConvert lets it go. Below it you see whether the device was found.

You couple everything here, under **Couple sliders and buttons**. There is a heading per part (**General**, **Adjust**, **Frame**, **Conversion**, **Retouch**, **Burn & Dodge**, **Export**, **Copy**) with below it all sliders and buttons of that tab, each with a **couple** button of its own. Click it and turn a dial (for a slider) or press a key (for a button; pressing a dial counts too). The number is then shown; **clear** removes the coupling and Esc stops waiting. The sliders in the window itself have nothing by them. **A coupling works on the tab of its heading only** (under **General**: on every tab), so the same dial or key can do something else on every tab and a small controller with few keys is enough. A key under General, such as Previous and Next negative, works everywhere, except on a tab that has coupled that same key itself. The couplings are kept in `~/.config/negconvert/midi.txt` and hold for all films.

One step of a dial is a hundredth of the range of the slider; the grade jumps one grade per three steps. Pressing the dial sets the slider back to its start (as a right click on the slider does). The picture follows quickly while you turn and becomes sharp when you stop. If a dial works the wrong way round, choose **Reverse the direction of the dials**; **Clear all couplings** empties the list.

A key does what a click on the button does, also for a tick box or a choice. Among them are Previous and Next negative, the Loupe, the nine tabs, Open folder…, Help, the Zones and Clipping buttons under the picture, rotating and mirroring on Frame, the spots and proposals on Retouch, the selections and the brush on Burn & Dodge and converting on Export. For the zoom of the whole picture you couple a dial: turning zooms, pressing shows the whole picture again. A button only responds when you can see it at that moment; the loupe belongs to Adjust and takes you there from another tab.

**Keys of the keyboard.** The keys of the ordinary keyboard can be coupled too, without a Loupedeck. Switch on the tick **Couple keys of the keyboard to buttons and sliders** (off by default). The list then has by every button, next to *couple*, a second button **+ keyboard**: click it and press a letter, a digit or F1 to F12. This is how you couple Help to F1, for example. A key of the keyboard does what a click on the button does and belongs to the tab of its heading. You can take any letter, any digit and F1 to F12. The own shortcuts of the program all use **Ctrl** (such as Ctrl + J), so a key on its own is always free for a coupling; Ctrl + X, C and V stay cut, copy and paste. Only **F1** (the explanation of the tab you are on) is a key on its own: if you couple it to something yourself, F1 does that on the tab where the coupling works. Nothing happens while you type in a text field.

**Hold a key and turn.** With a key that you hold, a dial **or the mouse wheel** changes one slider or one zone (a key and a mouse are enough, with or without a Loupedeck); without a key the dial does what is coupled to it on the tab. A controller with few dials is then enough. The key can be a key of the keyboard (B for Blacks, H for Lights: useful when the buttons of your controller have no text) or of the Loupedeck. Under the heading **Hold a key and turn (the zones and every slider)** you couple the dial for it at the top (a dial that is coupled elsewhere already may be used, that coupling stays; choose none and any dial takes part) and below it eleven keys for the zones 0 to X. At **every slider**, next to *couple*, is a button **+ key to hold**: click it and press a key. Hold the key and turn: only that slider changes (its name is coloured), and for the zones the number of the zone is underlined, and the picture shows the zone in colour as soon as you press **Shift** as well: without Shift you see the photo change while you turn. Pressing the dial while you hold the key sets the slider or zone back to its start. A key belongs to the tab of its slider. The zones work on Adjust and on the selections of Burn & Dodge, when the Zones section is open.

The key **F1** on the keyboard opens the explanation of the tab you are on, and under General you can couple **Help of this tab** to a key of the Loupedeck or the keyboard. **Help** gives the start page.
**Help** gives the start page.
""", },
}

CSS = """
:root { --fg: #1b1b1b; --bg: #fafaf7; --muted: #5f5f5a; --line: #dcdcd3; --link: #0b5aa6; --card: #ffffff; --code: #eeeee6; }
@media (prefers-color-scheme: dark) { :root { --fg: #e6e6e0; --bg: #17181a; --muted: #a0a09a; --line: #34363a; --link: #7db7f0; --card: #1f2124; --code: #2a2c30; } }
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--fg); font: 17px/1.6 system-ui, -apple-system, "Segoe UI", Roboto, Ubuntu, sans-serif; }
header.top { border-bottom: 1px solid var(--line); background: var(--card); }
header.top .in, main, footer.bot .in { max-width: 780px; margin: 0 auto; padding: 0 20px; }
header.top .in { display: flex; justify-content: space-between; align-items: center; gap: 16px; padding-top: 12px; padding-bottom: 12px; flex-wrap: wrap; }
header.top a.site { color: var(--fg); font-weight: 650; text-decoration: none; }
header.top nav a { margin-left: 16px; }
a { color: var(--link); }
main { padding-top: 28px; padding-bottom: 40px; }
h1 { font-size: 2rem; line-height: 1.2; margin: 0 0 8px; }
h2 { font-size: 1.25rem; margin: 2rem 0 .5rem; padding-top: .5rem; border-top: 1px solid var(--line); }
p.lead { font-size: 1.1rem; color: var(--muted); margin: 0 0 1rem; }
ul { padding-left: 1.3rem; }
li { margin: .3rem 0; }
code { background: var(--code); padding: 1px 5px; border-radius: 4px; font: .92em ui-monospace, "SF Mono", Menlo, Consolas, monospace; }
table.zonekaart { border-collapse: collapse; width: 100%; margin: 1rem 0; font-size: .95rem; line-height: 1.4; }
table.zonekaart th, table.zonekaart td { border: 1px solid var(--line); padding: 7px 10px; text-align: left; vertical-align: middle; }
table.zonekaart th { color: var(--muted); font-weight: 600; }
table.zonekaart td.vlak { width: 4.2em; text-align: center; font-weight: 650; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
table.zonekaart td.getal { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
ol.modules, ul.modules { list-style: none; padding: 0; margin: 1rem 0; display: grid; gap: 10px; }
ol.modules { counter-reset: stap; }
ol.modules li, ul.modules li { margin: 0; background: var(--card); border: 1px solid var(--line); border-radius: 10px; padding: 12px 16px; }
ol.modules li { counter-increment: stap; }
ol.modules li::before { content: counter(stap); float: left; margin-right: 12px; width: 1.6em; height: 1.6em; border-radius: 50%; background: var(--link); color: var(--bg); text-align: center; line-height: 1.6em; font-size: .9rem; font-weight: 650; }
.modules a { font-weight: 650; text-decoration: none; display: block; }
.modules a:hover { text-decoration: underline; }
.modules span { color: var(--muted); font-size: .95rem; }
.modules li > div { overflow: hidden; }
.pager { display: flex; justify-content: space-between; gap: 12px; margin-top: 2.5rem; padding-top: 1rem; border-top: 1px solid var(--line); }
.pager a { text-decoration: none; padding: 8px 14px; border: 1px solid var(--line); border-radius: 8px; background: var(--card); }
footer.bot { border-top: 1px solid var(--line); color: var(--muted); font-size: .9rem; padding: 14px 0 28px; }
"""

def inline(text):
    t = html.escape(text, quote=False)
    t = re.sub(r"`([^`]+)`", lambda m: "<code>" + m.group(1) + "</code>", t)
    t = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", t)
    t = re.sub(r"\[\[([a-z\-]+)\|([^\]]+)\]\]", lambda m: '<a href="' + m.group(1) + '.html">' + m.group(2) + "</a>", t)
    t = re.sub(r"(?<![\w*])\*([^*\n]+)\*(?![\w*])", r"<em>\1</em>", t)
    return t

ZONEKAART = {
  "nl": (("Zone", "Waarde", "Van tot", "Zo hoort het eruit te zien"), [
    "Zwart, zonder enige tekening.",
    "Bijna zwart, nog geen structuur: diepe kieren.",
    "Zwart met een eerste spoor van structuur: zwarte stof, zwart haar, diepe schaduw.",
    "Donkergrijs met volle tekening, de belangrijke schaduwen: donker blad, bruin haar, een spijkerbroek.",
    "Donker middengrijs: een donkere huid, schaduw in een landschap.",
    "**Middengrijs, de grijskaart van 18%**: steen, verweerd hout, een diepblauwe lucht.",
    "Licht middengrijs: een lichte huid in het licht.",
    "Lichtgrijs met volle tekening, de belangrijke lichten: beton in de zon, lichte kleding.",
    "Wit met structuur: sneeuw, papier, een witte muur.",
    "Wit, bijna zonder tekening.",
    "Papierwit, zonder tekening: lampen, schittering.",
  ]),
  "en": (("Zone", "Value", "From to", "What it should look like"), [
    "Black, without any detail.",
    "Nearly black, no texture yet: deep cracks.",
    "Black with a first trace of texture: black cloth, black hair, deep shadow.",
    "Dark grey with full detail, the important shadows: dark leaves, brown hair, blue jeans.",
    "Dark middle grey: dark skin, shadow in a landscape.",
    "**Middle grey, the 18% grey card**: stone, weathered wood, a deep blue sky.",
    "Light middle grey: light skin in the light.",
    "Light grey with full detail, the important highlights: concrete in the sun, light clothes.",
    "White with texture: snow, paper, a white wall.",
    "White, with hardly any detail.",
    "Paper white, without detail: lamps, glints.",
  ]),
}

def zonekaart(lang):
    # the same sums as zones.rs: five equal steps from black to 18% grey (sRGB), five more from there to white
    mid = 1.055 * 0.18 ** (1 / 2.4) - 0.055
    def zone_of(v): return 5 * v / mid if v <= mid else 5 + 5 * (v - mid) / (1 - mid)
    def value_of(z): return mid * z / 5 if z <= 5 else mid + (1 - mid) * (z - 5) / 5
    head, texts = ZONEKAART[lang]
    rows = []
    for z, roman in enumerate(["0", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"]):
        inside = [v for v in range(256) if z - 0.5 <= zone_of(v / 255) < z + 0.5 or (z == 10 and v == 255)]
        value = int(value_of(z) * 255 + 0.5)
        ink = "#fff" if value < 128 else "#000"
        rows.append('<tr><td class="vlak" style="background:rgb(%d,%d,%d);color:%s">%s</td><td class="getal">%d</td><td class="getal">%d&ndash;%d</td><td>%s</td></tr>' % (value, value, value, ink, roman, value, inside[0], inside[-1], inline(texts[z])))
    return '<table class="zonekaart">\n<thead><tr>%s</tr></thead>\n<tbody>\n%s\n</tbody>\n</table>' % ("".join("<th>%s</th>" % h for h in head), "\n".join(rows))

def body_html(text):
    out, para, items = [], [], []
    def flush_p():
        nonlocal para
        if para: out.append("<p>" + inline(" ".join(para)) + "</p>"); para = []
    def flush_l():
        nonlocal items
        if items: out.append("<ul>\n" + "\n".join("<li>" + inline(i) + "</li>" for i in items) + "\n</ul>"); items = []
    numbered = []
    def flush_n():
        nonlocal numbered
        if numbered: out.append("<ol>\n" + "\n".join("<li>" + inline(i) + "</li>" for i in numbered) + "\n</ol>"); numbered = []
    for line in text.strip().split("\n"):
        s = line.rstrip()
        if not s: flush_p(); flush_l(); flush_n(); continue
        if s.startswith("@@zonekaart "): flush_p(); flush_l(); flush_n(); out.append(zonekaart(s.split()[1].strip("@"))); continue
        if s.startswith("## "): flush_p(); flush_l(); flush_n(); out.append("<h2>" + inline(s[3:]) + "</h2>"); continue
        if s.startswith("- "): flush_p(); flush_n(); items.append(s[2:]); continue
        m = re.match(r"(\d+)\. (.*)", s)
        if m: flush_p(); flush_l(); numbered.append(m.group(2)); continue
        flush_l(); flush_n(); para.append(s)
    flush_p(); flush_l(); flush_n()
    return "\n".join(out)

def page(lang, slug, title, inner, prev=None, nxt=None, index=False):
    T = TEXT[lang]
    other = "../" + T["other_lang"] + "/" + ("index" if index else slug) + ".html"
    pager = ""
    if not index:
        left = '<a href="%s.html">&larr; %s</a>' % (prev[0], prev[1]) if prev else '<a href="index.html">&larr; %s</a>' % T["home"]
        right = '<a href="%s.html">%s &rarr;</a>' % (nxt[0], nxt[1]) if nxt else '<a href="index.html">%s</a>' % T["home"]
        pager = '<div class="pager">%s%s</div>' % (left, right)
    return """<!doctype html>
<html lang="%s">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>%s: %s</title>
<link rel="stylesheet" href="../stijl.css">
</head>
<body>
<header class="top"><div class="in"><a class="site" href="index.html">%s</a><nav><a href="index.html">%s</a><a href="%s">%s</a></nav></div></header>
<main>
%s
%s
</main>
<footer class="bot"><div class="in">%s</div></footer>
</body>
</html>
""" % (lang, html.escape(TEXT[lang]["site"]), html.escape(title), html.escape(T["site"]), T["home"], other, T["other"], inner, pager, html.escape(T["foot"]))

def build(out_dir):
    names = {}
    for lang in ("nl", "en"):
        os.makedirs(os.path.join(out_dir, lang), exist_ok=True)
        for slug in ORDER:
            assert set(PAGES[slug]) == {"nl", "en"}, slug
        names[lang] = {slug: PAGES[slug][lang]["title"] for slug in ORDER}
    for lang in ("nl", "en"):
        T = TEXT[lang]
        # start page
        order_list = "".join('<li><div><a href="%s.html">%s</a><span>%s</span></div></li>' % (s, html.escape(names[lang][s]), html.escape(PAGES[s][lang]["short"])) for s in ORDER[1:])
        general = PAGES["general"][lang]
        inner = "<h1>%s</h1>\n<p class=\"lead\">%s</p>\n<h2>%s</h2>\n<ul class=\"modules\"><li><div><a href=\"general.html\">%s</a><span>%s</span></div></li></ul>\n<h2>%s</h2>\n<ol class=\"modules\">%s</ol>\n<p>%s</p>" % (
            html.escape(T["index_title"]), html.escape(T["index_lead"]), html.escape(T["index_more"]), html.escape(general["title"]), html.escape(general["short"]),
            html.escape(T["index_order"]), order_list, inline(T["index_note"]))
        with open(os.path.join(out_dir, lang, "index.html"), "w", encoding="utf-8") as f:
            f.write(page(lang, "index", T["index_title"], inner, index=True))
        for i, slug in enumerate(ORDER):
            p = PAGES[slug][lang]
            prev = (ORDER[i - 1], names[lang][ORDER[i - 1]]) if i > 0 else None
            nxt = (ORDER[i + 1], names[lang][ORDER[i + 1]]) if i + 1 < len(ORDER) else None
            inner = "<h1>%s</h1>\n<p class=\"lead\">%s</p>\n%s" % (html.escape(p["title"]), inline(p["lead"]), body_html(p["body"]))
            with open(os.path.join(out_dir, lang, slug + ".html"), "w", encoding="utf-8") as f:
                f.write(page(lang, slug, p["title"], inner, prev, nxt))
    with open(os.path.join(out_dir, "stijl.css"), "w", encoding="utf-8") as f:
        f.write(CSS.strip() + "\n")

if __name__ == "__main__":
    build(HIER)
    print("hulppagina's gebouwd in", HIER)
