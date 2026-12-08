# Kommandozeilenwerkzeug

Das Kommandozeilenwerkzeug erstellt Projekte, Listen und Exporte ohne die App: für Skripte, für
einen ganzen Ordner voller Zeichnungen und für andere Systeme. Es nutzt denselben Code wie die
App: Dasselbe Projekt mit denselben Optionen ergibt byte-identische Dateien (FR-EXP-11). Es öffnet
nie ein Fenster.

Das Werkzeug gehört noch nicht zu den Installationsprogrammen. Baue es aus dem Quelltext mit
`cargo build --release -p dimo-cli`; das Programm ist `target/release/dimo-cli` (`dimo-cli.exe`
unter Windows) und nennt sich in seiner Hilfe `dimo`. Es liest Zeichnungen mit der PDF-Bibliothek
der App: Setze `DIMO_PDFIUM_PATH` auf den Ordner oder die Datei der Bibliothek, oder starte es im
Quelltextordner, in dem `vendor/pdfium` liegt. Unten steht `dimo`; nimm den Namen deines Programms.

```sh
dimo --help             # die Befehle
dimo export --help      # die Optionen eines Befehls
```

Die Hilfetexte der Befehle sind englisch.

## Befehle

| Befehl | Wirkung |
|---|---|
| `dimo new <Zeichnung> -o <Projekt.dimo>` | Erstellt ein Projekt aus einer Zeichnung (PDF, JPEG, PNG, TIFF). |
| `dimo list <Projekt.dimo>` | Gibt die Merkmalsliste aus: als Tabelle, CSV oder JSON. |
| `dimo export <Projekt.dimo> ...` | Schreibt das PDF mit Ballons und die Liste als CSV, XLSX oder JSON. |
| `dimo report <Projekt.dimo> ...` | Schreibt das Prüfblatt oder den Prüfbericht. |
| `dimo detect <Projekt.dimo oder Zeichnung.pdf>` | Führt die Erkennung aus; ein Projekt bekommt die Vorschläge zur Prüfung. |
| `dimo batch <Ordner> --out <Ordner>` | Neu, erkennen und exportieren für jede Zeichnung eines Ordners. |

**Exit-Codes** sind bei allen Befehlen gleich: `0` erledigt, `1` die Arbeit lief, aber ein Teil
ist fehlgeschlagen (eine von mehreren Ausgaben, eine Datei eines Stapellaufs), `2` Fehler bei der
Bedienung oder bei Ein- und Ausgabe (eine falsche Option, eine Datei, die sich nicht lesen lässt,
ein Ordner, den es nicht gibt). Fehler gehen auf die Standardfehlerausgabe, Ergebnisse auf die
Standardausgabe; `dimo list teil.dimo --json > liste.json` ist also unbedenklich.

**Wiederholbare Läufe.** Projekte bekommen fortlaufende IDs und die Zeit der Systemuhr. Setze die
Variable `SOURCE_DATE_EPOCH` (Sekunden seit 1970), um die Zeit festzulegen; zwei Läufe mit
derselben Zeichnung erzeugen dann dieselbe Projektdatei.

Nur `detect` ändert eine vorhandene Projektdatei: Es fügt die Vorschläge der Erkennung als offene
Vorschläge hinzu und speichert das Projekt. `new` und `batch` schreiben neue Projektdateien,
`list`, `export`, `report` und `detect --dry-run` lesen nur. Ein Projekt, das in der App geöffnet
ist, wird nicht berührt (`detect` bricht mit einem Fehler ab), und Änderungen des geöffneten
Projekts, die noch nicht gespeichert sind, sieht das Werkzeug nicht.

### new

```sh
dimo new halter.pdf -o halter.dimo
dimo new halter.pdf -o halter.dimo --general "ISO 2768-mK" --unit mm
dimo new halter.pdf -o halter.dimo --profile kunde-a.toml
```

`--general` setzt die Allgemeintoleranz so, wie sie auf der Zeichnung steht (ISO 2768, ISO 13920,
ISO 9013). `--unit mm|in` setzt die Einheit aller Blätter. `--profile` wendet eine Kundenprofil-Datei
an ([Optionen](settings.md)); eine `--general` auf der Kommandozeile hat Vorrang vor der des
Profils. Eine vorhandene Projektdatei wird nur mit `--force` ersetzt. `--json` gibt eine Übersicht
aus (`project`, `drawing`, `sha256`, `sheets`, `general`, `profile`, `unit`).

### list

```sh
dimo list halter.dimo            # eine Tabelle für Menschen
dimo list halter.dimo --csv      # das CSV der App (--language en|de)
dimo list halter.dimo --json     # die JSON-Liste, siehe unten
```

Abgelehnte Merkmale fehlen wie bei jedem Export. Die Zeilen stehen in Nummernreihenfolge.

### export

```sh
dimo export halter.dimo --csv liste.csv --json liste.json --xlsx liste.xlsx --ballooned-pdf aus.pdf
dimo export halter.dimo --format check-sheet-pdf -o blatt.pdf --date 2026-10-13
```

`--ballooned-pdf`, `--csv`, `--xlsx` und `--json` nennen jeweils die Datei, die geschrieben wird;
gib so viele an, wie du willst. `--format <Name> -o <Datei>` schreibt eine Datei eines beliebigen
Formats der App: `ballooned-pdf`, `csv`, `xlsx`, `json`, `check-sheet-pdf`, `check-sheet-xlsx`,
`inspection-report-pdf`, `inspection-report-xlsx`, `first-article-pdf`, `first-article-xlsx`,
`initial-sample-pdf`, `initial-sample-xlsx`. Optionen: `--language en|de`, `--annotations`
(Ballons des PDFs als Anmerkungen), `--blank-columns 1..10` (Prüfblatt ohne Teile) und
`--date JJJJ-MM-TT`. Die Ordner der Dateien müssen vorhanden sein. Schlägt eine Datei fehl, werden
die anderen trotzdem geschrieben, und der Exit-Code ist 1.

### report

```sh
dimo report halter.dimo --template inspection-report --format pdf --language de \
    --date 2026-10-13 -o bericht.pdf
```

`--template` ist `check-sheet`, `inspection-report`, `first-article` (Erstteilprüfung) oder
`initial-sample` (Erstmusterprüfbericht), `--format` ist `pdf` (Vorgabe) oder `xlsx`.
`--template-set <Ordner oder Paket>` erstellt den Bericht mit einem eigenen Vorlagensatz statt
mit dem mitgelieferten ([Eigene Berichtsvorlagen](own-templates.md)).
Der Bericht wird so geschrieben wie bei **Kopie speichern** in der App: Er wird nicht ausgegeben,
im Projekt wird nichts vermerkt und die Nummerierung wird nicht gesperrt. Ein Bericht druckt das
Berichtsdatum des Projekts; ein Projekt ohne Datum braucht `--date`, weil das Werkzeug dafür die Uhr
nicht liest. Einen Bericht von der Kommandozeile auszugeben ist nicht möglich.

### detect

```sh
dimo detect halter.pdf                   # eine Übersicht für Menschen, nichts wird geschrieben
dimo detect halter.dimo                  # legt die Vorschläge im Projekt ab
dimo detect halter.dimo --sheet 1 --json --dry-run
```

Führt die Erkennung der App auf einer Zeichnung oder der Zeichnung eines Projekts aus und zeigt
je Blatt: die Art des Blatts, den Zeichnungsrahmen, das Zonenraster, die Felder des Schriftfelds,
Tabellen und Ansichten, die Zahl der Vorschläge je Art und die Zahl der Textstücke außerhalb von
Schriftfeld, Tabellen und Zonenbeschriftung, die kein Vorschlag abdeckt. Die Erkennung schlägt
Maße, Toleranzrahmen, theoretisch genaue Maße, Hinweise, Fahnenhinweise und die Angaben zu
Werkstoff und Oberfläche aus dem Schriftfeld vor und verknüpft sie: einen Toleranzrahmen mit dem
Maß, zu dem er gehört, ein Maß oder eine Fahne mit ihrem Hinweis, auch auf einem anderen Blatt. Ein
Kennzeichen für kritische Merkmale aus dem Profil des Projekts (etwa `CC`) neben einem Maß macht
den Vorschlag kritisch. Der Befehl liest PDF-Zeichnungen; für ein Foto oder einen Scan gibt es noch
keine Erkennung.

Bei einem Projekt werden die Vorschläge als offene Vorschläge abgelegt, in einem Rückgängig-Schritt,
und das Projekt wird gespeichert. Prüfe sie in der App: Das Werkzeug übernimmt nie einen Vorschlag.
Ein zweiter Lauf schlägt nichts vor, was das Projekt schon hat, als Merkmal oder als offenen oder
abgelehnten Vorschlag. Mit `--dry-run` wird das Projekt nur gelesen. Eine Zeichnungsdatei wird nie
geändert; ihre Vorschläge werden nur angezeigt. Lassen sich die Toleranztabellen des Projekts nicht
laden, bricht der Befehl mit Exit-Code 2 ab und legt nichts ab, denn die Vorschläge hätten keine
Grenzmaße.

### batch

```sh
dimo batch zeichnungen/ --out projekte/ --export csv,json --report inspection-report \
    --date 2026-10-13 --general "ISO 2768-mK"
```

Für jede PDF-, JPEG-, PNG- und TIFF-Datei des Ordners (Unterordner werden nicht gelesen), in der
Reihenfolge der Dateinamen: erstellt `<out>/<Name>.dimo` wie `new`, führt die Erkennung aus und legt
ihre Vorschläge als offene Vorschläge im Projekt ab, damit du sie in der App prüfst (das Werkzeug
übernimmt sie nie), und schreibt daneben die gewünschten Dateien: `--export` nimmt `ballooned-pdf`,
`csv`, `xlsx` und `json` (durch Kommas getrennt), `--report` nimmt `check-sheet`,
`inspection-report`, `first-article` und `initial-sample`, das Dateiformat steht in `--report-format pdf|xlsx`. Die Dateien heißen wie die
Vorschläge der App: `<Name>_characteristics.json`, `<Name>_check-sheet.pdf` und so weiter. Die
Optionen von `new` (`--general`, `--unit`, `--profile`, `--force`) und von `export` (`--language`,
`--annotations`, `--blank-columns`, `--date`) gelten für jede Datei.

Eine Datei, die fehlschlägt, stoppt den Lauf nicht. Der Lauf endet mit einer Tabelle (mit `--json`
mit der Übersicht unten), den Fehlern auf der Standardfehlerausgabe und dem Exit-Code 1, wenn eine
Datei fehlgeschlagen ist oder der Ordner keine Zeichnung enthält. Zwei Zeichnungen mit demselben
Namen und verschiedenen Endungen in einem Ordner würden dieselben Dateien schreiben; die zweite
wird als fehlgeschlagen gemeldet.

## Die JSON-Liste

`dimo list --json` und `dimo export --json` schreiben ein Dokument mit dem Formatnamen
`dimo.characteristics` und `format_version` 1. Das Format beschreibt das JSON-Schema
[`docs/schema/characteristics.schema.json`](../../schema/characteristics.schema.json). Ein neuer
Schlüssel ändert die Version nicht; ein entfernter Schlüssel oder einer mit anderer Bedeutung
schon. Ein lesendes Programm prüft also die Version und ignoriert Schlüssel, die es nicht kennt.
Die Schlüssel sind englisch. Ein Beispiel:

```json
{
  "format": "dimo.characteristics",
  "format_version": 1,
  "project": { "part_number": "BR-2041", "part_name": "Bracket, left", "customer": "...", "order_reference": "..." },
  "drawing": {
    "file_name": "bracket_rev-B.pdf",
    "sha256": "3f9a...0615",
    "revision": "B",
    "sheets": [ { "number": 1, "width": 1191.0, "height": 842.0, "unit": "mm" } ]
  },
  "characteristics": [
    {
      "id": "00000000-0000-0000-0000-000000000004",
      "number": "1",
      "kind": "diameter",
      "role": "normal",
      "requirement_text": "⌀30 H7",
      "nominal": "30",
      "upper_deviation": "0.021",
      "lower_deviation": "0",
      "upper_limit": "30.021",
      "lower_limit": "30.000",
      "unit": "mm",
      "fit": "H7",
      "tolerance_rule": "fit",
      "tolerance_draft": true,
      "geometric": null,
      "quantity": 1,
      "classification": "none",
      "inspection": { "method": "CMM", "gauge": "", "sampling": "", "frequency": "" },
      "result_type": "variable",
      "inspect": true,
      "status": "accepted",
      "origin": "manual",
      "revision_state": "unchanged",
      "parent": null,
      "comment": "",
      "sheet": 1,
      "zone": { "label": "B3", "column": "3", "row": "B" },
      "balloons": [ { "sheet": 1, "zone": { "label": "B3", "column": "3", "row": "B" },
                      "position": { "x": 700.0, "y": 300.0 }, "anchor": { "x": 690.0, "y": 320.0 } } ],
      "source": { "sheet": 1, "region": { "center": { "x": 100.0, "y": 100.0 },
                  "size": { "width": 40.0, "height": 10.0 }, "angle": 0.0 },
                  "text_source": { "type": "pdf_text" }, "raw_text": "⌀30 H7" },
      "confidence": null
    }
  ]
}
```

- **Exakte Zahlen.** `nominal`, die Abmaße und die Grenzen sind Dezimalzahlen als Text, genau wie
  in der Projektdatei, mit der gespeicherten Stellenzahl (`"30.000"` bleibt `"30.000"`), oder
  `null`. Lies sie mit einem Dezimaltyp ein, nicht als Gleitkommazahl.
- `number` ist die angezeigte Nummer als Text (`"12"`, `"12.1"`, `"12A"`). `id` ändert sich nie, die
  Nummer schon.
- `kind`: `linear`, `diameter`, `radius`, `spherical_radius`, `angle`, `chamfer`, `thread`,
  `counterbore`, `countersink`, `depth`, `surface_texture`, `geometric`, `note`, `flag_note`,
  `material_process`, `other`. `role`: `normal`, `basic`, `reference`. `unit`: `mm`, `in`, `deg`
  oder `null`.
- `tolerance_rule` nennt die Regel, aus der die Grenzen stammen: `explicit`, `fit`, `drawing_rule`,
  `general`, `decimal_rule`, `custom_table`, `manual`, `no_tolerance_defined` oder `null`.
  `tolerance_draft` ist wahr, wenn die Grenzen aus einer Toleranztabelle stammen, die noch ein
  Entwurf ist.
- `geometric` ist der Toleranzrahmen einer Form- oder Lagetoleranz im Format der Projektdatei
  (`kind` und `segments` mit Symbol, Zonenform, Toleranz, Modifikatoren und Bezügen) oder `null`.
- `classification`: `critical`, `major`, `minor`, `key`, `none`. `status`: `proposed`, `accepted`,
  `verified` (abgelehnte Merkmale stehen nicht in der Liste). `result_type`: `variable` oder
  `attribute`.
- `sheet` ist die Seite der Zeichnung ab 1. `zone` ist die Zone des ersten Ballons im Zonenraster
  des Blatts, sonst die der Mitte des Quellbereichs, und `null` ohne Zonenraster oder außerhalb.
  `label` ist die Zeilenbezeichnung gefolgt von der Spaltenbezeichnung, wie sie auf dem Rahmen
  steht.
- Positionen liegen im Blattraum: PDF-Einheiten (1/72 Zoll), Ursprung oben links auf dem Blatt,
  y nach unten, wie auf dem ungedrehten Blatt. Ein Merkmal kann mehrere Ballons haben.
- `confidence` ist die Konfidenz der Erkennung (`overall` und `fields`, in Promille, 0 bis 1000)
  oder `null` bei einem von Hand angelegten Merkmal.

Der Text ist mit zwei Leerzeichen eingerückt und endet mit einem Zeilenumbruch. Dasselbe Projekt
ergibt immer dieselben Bytes.

## Der Bericht von detect

`dimo detect --json` gibt ein Dokument mit `format` `dimo.detect` und `format_version` 1 aus:
`source` (`kind` `project` oder `drawing`, `file`, `sha256`), `detection` (`sheet`), `sheets`,
`links` und `stored`. `links` sind die Verknüpfungen zwischen den Vorschlägen (`from`, `to`,
`kind` `parent` oder `flag_note`), als Position in den Vorschlägen aller Blätter in
Blattreihenfolge, gezählt ab 0. `stored` ist die Zahl der im Projekt abgelegten Vorschläge (0 bei
einer Zeichnung und mit `--dry-run`). Jedes Blatt hat `sheet` (ab 1), `sheet_id`, `layout`, `proposals` und
`uncovered_text`. `layout` hat `kind` (`vector_text`, `vector_outlined`, `raster`), `frame`,
`zone_grid`, `title_block` (mit `fields`, jedes mit `kind`, `text`, `value`, `region` und
`confidence`), `loose_fields`, `tables` und `views`; nicht gefundene Teile sind `null` oder leer.
`proposals` haben das Format der offenen Vorschläge der Projektdatei
(`docs/schema/project.schema.json`, `Proposal`), einschließlich `confidence`.

## Die Übersicht von batch

`dimo batch --json` gibt `format` `dimo.batch`, `format_version` 1, `folder`, `out`, `ok`, `failed`
und `files` aus. Jede Datei hat `file`, `status` (`ok` oder `failed`), `project`, `sheets`,
`proposals` (im Projekt abgelegt), `uncovered_text`, `detection` (`sheet` oder `skipped`), `outputs` (`format`, `path`, `bytes`, `sha256` jeder geschriebenen Datei) und `errors`.
