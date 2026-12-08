# Eigene Berichtsvorlagen

Die Berichte von DimoMark (Prüfblatt, Prüfbericht, Formblätter der Erstteilprüfung und
Erstmusterprüfbericht) entstehen aus einem **Vorlagensatz**. DimoMark bringt einen Satz mit, die
mitgelieferte Vorlage. Du kannst stattdessen einen eigenen Satz verwenden, zum Beispiel mit dem
Kopf und dem Layout deiner Firma, und du kannst einen Satz als eine Datei weitergeben, als
**Vorlagenpaket**.

Eine Vorlage bestimmt nur, wie die Daten des Projekts auf dem Blatt stehen. Sie kann keinen Wert,
keine Grenze und kein Urteil ändern: DimoMark druckt sie so, wie sie sind ([Exporte](exports.md)).

## Eine Vorlage wählen

Öffne den Reiter **Bericht**. Das Feld rechts hat die Karte **Berichtsvorlage**:

- **Vorlage für die Berichte** listet die mitgelieferte Vorlage und jede eigene Vorlage. Die Wahl
  gilt für die Vorschau, **Kopie speichern**, **Bericht ausgeben** und **Drucken**, für alle vier
  Berichte. Die Vorschau zeigt den Bericht in der gewählten Vorlage.
- Deine Wahl bleibt für den nächsten Start erhalten.
- Unter der Liste zeigt die Karte als Text den Ordner, in dem DimoMark nach Vorlagen sucht.
  DimoMark kann keine Ordner für dich öffnen; kopiere den Pfad in deinen Dateimanager.

Dasselbe Projekt und dieselbe Vorlage ergeben dieselben Bytes, wie bei der mitgelieferten
Vorlage. Ein Bericht, den du ausgibst, vermerkt Kennung und Version der Vorlage. Berichte, die du
früher ausgegeben hast, behalten die Vorlage, mit der sie erstellt wurden.

Ist eine gewählte Vorlage nicht mehr installiert (der Ordner wurde entfernt, oder das Projekt eines
Kollegen nennt sie), nimmt DimoMark die mitgelieferte Vorlage und sagt es auf der Karte. Nichts
bricht ab, und im Projekt wird nichts geändert.

## Pakete: importieren und exportieren

Ein Paket ist eine Datei mit der Endung `.dimopack`. Sie enthält einen oder mehrere
Vorlagensätze.

| Schaltfläche          | Was sie tut                                                                                            |
| --------------------- | ------------------------------------------------------------------------------------------------------ |
| **Paket importieren** | Fragt nach einer Paketdatei und installiert ihre Sätze im Vorlagenordner                               |
| **Paket exportieren** | Schreibt den Satz dieser Zeile als Paketdatei, die du wählst, zum Weitergeben an einen Kollegen        |
| **Entfernen**         | Löscht den Ordner des Satzes nach deiner Bestätigung. Exportiere ihn vorher, wenn du eine Kopie willst |

Ein Satz eines Pakets, der nicht benutzbar ist, wird ausgelassen und mit dem Grund aufgeführt,
zum Beispiel wenn ein anderer Satz dieselbe Kennung hat. Die übrigen werden installiert. Eine
Datei, die kein Paket ist, wird mit einer Meldung und einer Zeile **Details** abgelehnt.

Du kannst auch die mitgelieferte Vorlage exportieren. Sie ist der beste Anfang für eine eigene
Vorlage: exportiere sie, entpacke die Datei (ein Paket ist ein ZIP-Archiv ohne Kompression), ändere
die Dateien und die Kennung und kopiere den Ordner in den Vorlagenordner. Eine eigene Vorlage darf
nicht die Kennung `dimo-default` tragen.

## Der Vorlagenordner

Jede Vorlage ist ein Ordner im Vorlagenordner, mit den Dateien des Satzes:

```
acme-forms/
  template.toml          Kennung, Version, Dokumente, optional eine Beschriftungsdatei
  labels.toml            die Wörter des Berichts auf Englisch und Deutsch
  main.typ               ein Dokument, geschrieben in Typst
```

DimoMark liest den Ordner, wenn die Karte geöffnet wird und nach jedem Import und jedem Entfernen.
Ein Ordner, der nicht benutzbar ist, bleibt mit dem Grund in der Liste, und die anderen
funktionieren weiter. Mögliche Gründe: keine `template.toml`, eine `template.toml`, die nicht
gültig ist, eine Kennung, die nicht erlaubt oder schon vergeben ist, ein Dokument, das nicht
bekannt oder doppelt aufgeführt ist, eine fehlende Datei, ein nicht erlaubter Pfad, eine
ungültige Beschriftungsdatei, eine Datei, die sich nicht lesen lässt, oder ein zu großer Satz (128
Dateien, 4 MB je Datei, 16 MB insgesamt). Wähle **Details** für die genaue Datei und den Schlüssel.

### template.toml

```toml
id = "acme-forms"
version = 3
labels = "labels.toml"

[[documents]]
name = "inspection-report"
main = "inspection-report.typ"

[[documents]]
name = "check-sheet"
main = "check-sheet.typ"
```

| Schlüssel       | Bedeutung                                                                                                                                                                             |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`            | Name des Satzes: 1 bis 64 Zeichen aus `a` bis `z`, `0` bis `9`, `.`, `_` und `-`. Er darf nicht die Kennung des mitgelieferten Satzes sein und muss unter deinen Sätzen einmalig sein |
| `version`       | Eine ganze Zahl. Erhöhe sie, wenn sich die Ausgabe ändert: ausgegebene Berichte vermerken nur Kennung und Version, nicht die Dateien, eine Änderung ohne neue Version lässt sich später nicht unterscheiden                                                                                       |
| `labels`        | Optionale Datei mit den Wörtern des Berichts. Für Excel-Berichte wird sie gebraucht                                                                                                   |
| `[[documents]]` | Ein Eintrag je Bericht, den der Satz liefert: `name` ist `check-sheet`, `inspection-report`, `first-article` oder `initial-sample`, und `main` ist die Typst-Datei dazu               |

Ein Satz darf nur einen Teil der Berichte liefern. Wählst du einen Bericht, den der Satz nicht hat,
zeigt die Vorschau einen Fehler mit dem Grund; wähle eine andere Vorlage oder einen anderen
Bericht.

### Die Dokumente

Ein Dokument ist eine Typst-Datei. Sie liest die Berichtsdaten aus
`/data.json`, die Sprache aus `sys.inputs.lang` (`en` oder `de`) und darf andere Dateien des
eigenen Satzes einbinden. Sie kann nichts außerhalb ihres Ordners lesen, keine Pakete und keine
Uhr benutzen und nicht ins Netz. `data.json` ist ein reservierter Name. Das Datenformat steht in
`data/templates/README.md` und in `docs/schema/report-data.schema.json` des Quellcodes, und die
mitgelieferten Dateien (`data/templates/dimo-default`) sind ein vollständiges Beispiel.

Regeln für eine Vorlage:

- Drucke die Werte so, wie sie kommen. Jeder gedruckte Wert ist schon Text, von DimoMark
  formatiert.
- Rechne nicht mit Messwerten oder Grenzen und entscheide nicht über gut oder schlecht.
- Kennzeichne jedes Urteil durch eine Form und eine Farbe, damit ein Schwarzweißdruck richtig zu
  lesen ist.

Hat eine Typst-Datei einen Fehler, sagen es die Vorschau und der Export mit Datei und Zeile unter
**Details**. Dieser Text stammt vom Compiler und ist englisch.

### labels.toml

Zwei Tabellen, `[en]` und `[de]`, mit denselben Schlüsseln. Die Schlüssel sind die der
mitgelieferten Datei `data/templates/dimo-default/labels.toml`; beginne mit einer Kopie davon und
ändere die Wörter. Fehlt ein Schlüssel, schlägt der Excel-Bericht fehl, mit dem Namen des
Schlüssels in den Details.

## Kundenprofile

Ein [Kundenprofil](profiles.md) nennt in `[export] templates` die Berichte, mit denen der Reiter
Bericht beginnt. Ein Eintrag ist der Name eines Dokuments der mitgelieferten Vorlage, wie bisher,
oder `<Kennung>/<Dokument>` für ein Dokument einer deiner Vorlagen:

```toml
[export]
templates = ["acme-forms/inspection-report"]
```

Wird das Profil angewendet, sind diese Vorlage und dieser Bericht für die laufende Sitzung
gewählt. Ist die Vorlage nicht installiert, gilt die mitgelieferte, und die Karte sagt, dass das
Profil eine andere verlangt hat.

## Kommandozeile

```sh
dimo report halter.dimo --template inspection-report --template-set ./acme-forms -o bericht.pdf
dimo report halter.dimo --template inspection-report --template-set acme.dimopack -o bericht.pdf
```

`--template-set` nimmt einen Vorlagenordner oder ein Paket mit einem Satz; `--template` nennt das
Dokument, das der Satz liefern muss. Ein Satz, der nicht benutzbar ist, beendet den Befehl mit dem
Grund ([Kommandozeilenwerkzeug](cli.md)).
