# DimoMark Benutzerhandbuch

DimoMark versieht jedes zu prüfende Merkmal einer technischen Zeichnung mit einem nummerierten
Ballon, führt die Merkmalsliste, nimmt die Werte auf, die du an deinen Teilen gemessen hast, und
entscheidet über i.O. oder n.i.O. Es exportiert ein Prüfblatt, einen Prüfbericht, ein PDF mit
Ballons und eine Merkmalsliste. Alles bleibt auf deinem Computer.

> **Alpha.** Dies ist die Vorabversion 0.2.0-alpha.1. Bekannte Grenzen und was zu testen ist,
> steht in den Release Notes (`docs/release/0.2.0-alpha.1.md` im Repository, englisch).

**Erkennen** im Reiter **Überprüfen** durchsucht den PDF-Text der Zeichnung und legt die Funde als
Vorschläge in die [Überprüfungsliste](review.md). Nichts wird zum Merkmal, bevor du es annimmst. Scans
und Fotos haben keinen PDF-Text, dort findet die Erkennung in dieser Version nichts.

Du kannst auch von Hand ballonieren: Du ziehst einen Rahmen um ein Maß und DimoMark
liest seinen PDF-Text, oder du klickst ein Merkmal an und tippst den Wert so, wie er aufgedruckt
ist. DimoMark liest Nennmaß, Passung und aufgedruckte Toleranzen aus dem Text, bestimmt die
Grenzwerte (zuerst aufgedruckte Toleranzen, dann die Passungstabelle nach ISO 286, dann
Allgemeintoleranz und Regeln des Projekts), erklärt, woher sie stammen, und übernimmt
Nummerierung, Liste, Speichern und Exporte. Ohne Allgemeintoleranz im Projekt wird ein Maß ohne Toleranz als "Keine Toleranz
festgelegt" markiert; wähle eine im Feld **Allgemeintoleranz** des Reiters **Start** oder
**Zeichnung**, oder trage seine Grenzwerte in der Merkmalstabelle ein.

## Seiten

| Seite | Inhalt |
|---|---|
| [Erster Start, Beispielzeichnung und geführtes Beispiel](first-steps.md) | Dialog beim ersten Start, Beispielzeichnung, Beispielprojekt, die sechs Schritte des geführten Beispiels |
| [Eine Zeichnung ansehen](drawing-view.md) | Zoomen, Verschieben, Blätter, Eigenschaftenbereich |
| [Eine Zeichnung ballonieren](ballooning.md) | Ballons setzen, auswählen, verschieben, gestalten und löschen |
| [Merkmalstabelle](characteristics.md) | Werte, Auswahl, Bearbeiten, Reihenfolge ändern |
| [Blätter: Drehung, Einheit und Maßstab](sheets.md) | Eigenschaften jedes Blatts |
| [Nummerierungsstrategien, Zonen und Ansichten](numbering.md) | Nach Zone, Ansicht oder Art nummerieren, Vorschau, Unternummern, gesperrte Nummerierung |
| [Vorschläge und Abdeckung überprüfen](review.md) | Überprüfungsliste, Überprüfungskarte, Tasten, mehrere auf einmal, Text ohne Merkmal |
| [Projekt- und Berichtsdaten](project-details.md) | Teil, Kunde, Änderungsstand, Zeichnungs-Hash, Berichtskopf und Freigabefelder |
| [Ergebnisse eingeben](measuring.md) | Teile, Messwerttabelle, Eingabe mit der Tastatur, Einfügen, Markierungen für i.O. und n.i.O., Ergebnisarten |
| [Projekte](projects.md) | Neu, öffnen, speichern, automatische Sicherung, Wiederherstellung |
| [Zeichnungen aus Fotos und Scans](photos.md) | Tipps für das Foto, Foto oder Scan öffnen, Bild anpassen (drehen, Ecken, zuschneiden, Papier) |
| [Änderungsstände der Zeichnung](revisions.md) | Neuen Änderungsstand importieren, was übernommen wird, Vergleich und Durchgehen, Änderungsstände unter Datei > Info |
| [Exporte](exports.md) | Prüfblatt und Prüfbericht, PDF mit Ballons, CSV- und Excel-Liste, ausgegebene Zeichnungen und Berichte |
| [Kommandozeilenwerkzeug](cli.md) | Neu, Liste, Export, Bericht, Erkennung und Stapellauf ohne die App, Exit-Codes, die JSON-Merkmalsliste |
| [Toleranzen](tolerances.md) | Regeln, Allgemeintoleranz, Firmentabellen, Erklärungen, Entwurfstabellen, Verlauf |
| [Datei-Seite, Optionen und Über DimoMark](settings.md) | Projektinfo, zuletzt geöffnete Projekte, Optionen (Farbschema, Sprache, Benutzername, Firmenname, Vorgaben für Exporte), Projekteinstellungen im Reiter Zeichnung, Lizenzen |
| [Kundenprofile](profiles.md) | Einstellungen für einen Kunden speichern, auf ein Projekt anwenden, das Format der Profildatei |
| [Tabellenvorlagen](spreadsheet-templates.md) | Das eigene Excel-Prüfblatt mit Platzhaltern ausfüllen: Projekt- und Teilewerte, Schriftfeld, eine Zeile je Merkmal, Ergebnisse je Teil |
| [QIF-Prüfpläne und -Ergebnisse](qif.md) | Prüfplan oder Prüfplan mit Ergebnissen als QIF-Dokument exportieren, Ergebnisse aus einer QIF-Datei lesen, was abgedeckt ist und was nicht |
| [Tastenkürzel](shortcuts.md) | Alle Tasten für macOS sowie Windows und Linux |
| [Eigene Berichtsvorlagen](own-templates.md) | Vorlage wählen, Pakete importieren und exportieren, Vorlagenordner und Dateiformat, Profile, Kommandozeile |

Drücke in der App jederzeit **?**, um die Tastenkürzel zu sehen.

## Erste Schritte: deine erste Zeichnung ballonieren

Diese Anleitung führt eine PDF-Zeichnung vom ersten Klick bis zu den exportierten Dateien. Sie
verwendet jede Funktion dieser Version einmal, in der Reihenfolge, in der du sie normalerweise
brauchst. Die Tasten sind für macOS geschrieben; unter Windows und Linux nimmst du Ctrl statt ⌘
und Alt statt ⌥.

### 1. Ein Projekt aus einer Zeichnung anlegen

Starte DimoMark. Ohne offenes Projekt zeigt es den Startbildschirm: **Neues Projekt aus Zeichnung**,
**Projekt öffnen**, die Beispielzeichnung und das Beispielprojekt, die DimoMark mitbringt
([Erster Start, Beispielzeichnung und geführtes Beispiel](first-steps.md)), die fünf zuletzt geöffneten Projekte und die drei Schritte der Arbeit. Klicke **Neues Projekt aus Zeichnung** (oder
drücke ⌘N) und wähle das PDF der Zeichnung. DimoMark kopiert die Zeichnung in das Projekt, das
Projekt hängt danach also nicht mehr von der Originaldatei ab, und zeigt das erste Blatt
eingepasst ins Fenster. Hat die Zeichnung mehrere Blätter (Seiten), zeigt
die Statusleiste unten einen Reiter pro Blatt.

Das Projekt hat noch keine Datei. Die Titelleiste zeigt "Unbenannt"; du speicherst es in
Schritt 9, aber DimoMark hält schon jetzt eine wiederherstellbare Kopie von allem, was du tust
([Projekte](projects.md)).

Rechts öffnet DimoMark **Zeichnung einrichten**. Beantworte es aus dem Schriftfeld (Schritt 3) und
klicke **Ballonieren starten**, oder klicke **Überspringen** und stelle alles später ein. Liegt
das Blatt quer, drehe es mit **Links drehen** oder **Rechts drehen** im Reiter
**Zeichnung**, wie in Schritt 8.

### 2. Sich umsehen

Zoome mit dem Mausrad oder durch Spreizen und Zusammenziehen auf dem Trackpad (der Punkt unter dem
Zeiger bleibt, wo er ist), oder mit **+** und **-**. **0** passt das ganze Blatt wieder ins
Fenster ein. Verschiebe die Zeichnung mit den Pfeiltasten, mit der mittleren Maustaste oder mit
gedrückter Leertaste und Ziehen. Bild auf und Bild ab wechseln die Blätter. Einzelheiten:
[Eine Zeichnung ansehen](drawing-view.md).

### 3. Die Allgemeintoleranz des Projekts wählen

Die meisten Zeichnungen geben im Schriftfeld eine Allgemeintoleranz an, zum Beispiel
ISO 2768-mK: der kleine Buchstabe ist die Klasse nach ISO 2768-1. DimoMark liest das Schriftfeld noch
nicht, du sagst es ihm also einmal in **Zeichnung einrichten**:

1. **Allgemeintoleranz**: wähle **Keine** oder die Klasse nach ISO 2768-1 aus der Zeichnung
   (f fein, m mittel, c grob, v sehr grob).
2. **Einheit und Maßstab**: Millimeter oder Zoll und der Maßstab aus dem Schriftfeld. Sie gelten
   für alle Blätter der Zeichnung; einzelne Blätter änderst du später im Reiter **Zeichnung**.
3. **Teil (optional)**: Teilenummer und Kunde, für die Berichte.

**Ballonieren starten** speichert die Angaben (Rückgängig nimmt sie zurück, die Allgemeintoleranz
als eigenen Schritt) und schaltet **Ballon setzen** ein. Später änderst du sie im Reiter
**Zeichnung**: **Allgemeintoleranz**, **Einheit** und **Maßstab**, oder **Zeichnung einrichten**,
das denselben Bereich wieder öffnet. Das Feld **Allgemeintoleranz** steht auch im Reiter **Start**.
Ein Maß ohne Toleranz erhält seine Grenzwerte danach aus dieser
Tabelle. Ohne Allgemeintoleranz wird so ein Maß als **Keine Toleranz festgelegt** markiert und hat
keine Grenzwerte. Die mit DimoMark gelieferten Tabellen ISO 2768-1 und ISO 286 sind
geprüft. Einzelheiten: [Toleranzen](tolerances.md).

### 4. Ballons setzen und Werte erfassen

1. Drücke **B** (das Werkzeug **Ballon setzen**).
2. Ziehe einen Rahmen um den Maßtext. Eine Karte zeigt, was DimoMark gelesen hat: Art, Nennmaß,
   Grenzwerte, die Regel, aus der die Grenzwerte stammen, und eine Erklärung. **Enter**
   übernimmt sie. Oder klicke das Maß oder den Hinweis an, tippe den Wert so, wie er aufgedruckt
   ist, zum Beispiel `Ø8 f7`, und drücke **Enter**. DimoMark liest getippten Text wie einen Rahmen.
3. **Escape** verwirft eine Karte, die du nicht willst.
4. Ziehe oder klicke das nächste Merkmal an. Du kannst gleich nach dem Klick oder dem Rahmen
   tippen.

Die Ballons werden in der Reihenfolge des Setzens mit 1, 2, 3 nummeriert. Hast du dich vertan,
drücke ⌘Z. Mit **V** wechselst du zurück zum Werkzeug **Auswählen**. Einzelheiten:
[Eine Zeichnung ballonieren](ballooning.md). Klicke einen Ballon oder eine Zeile, um Regel,
Erklärung und Verlauf eines Merkmals im Eigenschaftenbereich rechts zu sehen
([Toleranzen](tolerances.md)).

### 5. Die Werte in der Merkmalstabelle vervollständigen

Die Tabelle unter der Zeichnung hat eine Zeile pro Ballon. Der gelesene oder getippte Text steht in
der Spalte **Anforderung**, Art, Nennmaß, Passung und aufgedruckte Toleranzen sind schon
ausgefüllt. Ergänze, was die Prüfung braucht: **Art**, **Nennmaß**, **Ob. Abmaß** und
**Unt. Abmaß** (DimoMark berechnet **Obere Grenze** und **Untere Grenze**), **Einheit**,
**Passung**, **Anzahl**, **Klasse** sowie die Spalten für Prüfmethode, Prüfmittel, Stichprobe und
Häufigkeit. Doppelklicke eine Zelle oder beginne zu tippen, bestätige mit Enter, gehe mit Tab
weiter. Nimm bei Hilfsmaßen und theoretisch genauen Maßen, die nicht gemessen werden, das Häkchen
bei **Prüfen** weg. Zahlen tippst du mit Punkt, und die Ziffern, die du tippst, werden genau so
gespeichert und exportiert (`90.0` bleibt `90.0`). Einzelheiten:
[Merkmalstabelle](characteristics.md).

Klicke eine Zeile, um ihren Ballon in der Zeichnung zu sehen, und klicke einen Ballon, um seine
Zeile zu sehen.

### 6. Die Reihenfolge und die Nummerierung ändern

Ziehe den Griff ⠿ einer Zeile, oder wähle Zeilen aus und drücke ⌥↑ oder ⌥↓. Alle Merkmale werden
neu nummeriert, und die Ballons auf der Zeichnung folgen. Ein ⌘Z stellt alles wieder her.

Um nach Zone, Ansicht oder Art zu nummerieren, nimm die Gruppe **Nummerierung** im Reiter
Start: Wähle die Reihenfolge, wähle **Nummern-Vorschau**, um das Ergebnis auf der Zeichnung und
in der Tabelle zu sehen, und wähle **Neu nummerieren**. Zonenraster und Ansichten zeichnest du
von Hand mit **Zonenraster** und **Ansicht zeichnen** im Reiter Zeichnung. Einzelheiten:
[Nummerierungsstrategien, Zonen und Ansichten](numbering.md).

### 7. Die Ballons gestalten

Wähle Ballons aus und drücke **S**: Form (Kreis, Fahne, Rechteck), Bezugslinie, Größe und Randfarbe.
Der Stil des ganzen Projekts ist **Ballonstil des Projekts** im Reiter **Zeichnung**. Der Status
wird neben der Farbe auch über die Form gezeigt. Einzelheiten: [Eine Zeichnung ballonieren](ballooning.md),
[Datei-Seite, Optionen und Über DimoMark](settings.md).

### 8. Drehung, Einheit und Maßstab des Blatts einstellen

In der Gruppe **Blatt** des Reiters **Zeichnung**: Drehe das Blatt in 90-Grad-Schritten (**R** und
**Shift+R**), wähle Millimeter oder Zoll und den Maßstab aus dem Schriftfeld. Jedes Blatt hat
eigene Werte. Einzelheiten: [Blätter](sheets.md).

### 9. Speichern

Wähle **Speichern** (⌘S). Da das Projekt noch keine Datei hat, fragt DimoMark nach Name und Ort und
schreibt eine `.dimo`-Datei, die die Zeichnung, die Merkmale, die Ballons und das Protokoll aller
Änderungen enthält. Danach speichert ⌘S in diese Datei. **Speichern unter** (⇧⌘S) speichert unter
einem anderen Namen.

Zwischen dem Speichern schreibt DimoMark jede Änderung in ein Sicherungsjournal. Nach einem Absturz oder
Stromausfall stellt das erneute Öffnen des Projekts (oder der Start von DimoMark, bei einem nie
gespeicherten Projekt) die Arbeit wieder her, mit einem Hinweis über der Zeichnung. Beim Schließen
des Fensters oder beim Anlegen oder Öffnen eines anderen Projekts mit ungespeicherten Änderungen
fragt DimoMark zuerst nach. Einzelheiten: [Projekte](projects.md).

### 10. Die Ergebnisse eingeben

Öffne den Reiter **Messen** (⌘3). Gib unter **Anzahl** ein, wie viele Teile du misst, und wähle
**Teile hinzufügen**. Klicke auf die erste Zelle eines Teils, tippe den Wert, drücke **Enter** und
mach in der Spalte nach unten weiter: DimoMark speichert den Wert, geht zum nächsten Merkmal und
markiert das Ergebnis mit ✓ (i.O.), ✗ (n.i.O.) oder ○ (Wert ohne Grenzmaße). Bei Gewinden und
Hinweisen drückst du **O** für i.O. oder **N** für n.i.O. Ein aus einer Tabellenkalkulation
kopierter Bereich wird mit ⌘V eingefügt. Die Grenzmaße gehören dazu, und DimoMark entscheidet für dich
über i.O. oder n.i.O. Einzelheiten: [Ergebnisse eingeben](measuring.md).

### 11. Exportieren

Trage zuerst Teil, Änderungsstand der Zeichnung und die Berichtsfelder unter **Datei** > **Info**
ein ([Projekt- und Berichtsdaten](project-details.md)). Öffne dann den Reiter **Bericht** (⌘E).
Wähle **Prüfblatt** oder **Prüfbericht**; der Arbeitsbereich zeigt eine Vorschau des Dokuments,
und der Bereich rechts listet, was du vor dem Ausgeben prüfen solltest.

- **Prüfblatt** (PDF oder Excel): die Merkmale mit leeren Ergebnisspalten, zum Ausdrucken vor dem
  Messen.
- **Prüfbericht** (PDF oder Excel): Übersicht, Teile, Ergebnisse mit Bewertungen und
  Unterschriftenblock.
- **PDF mit Ballons**, **Merkmalsliste (CSV)** und **(Excel)**: unter **Datei** > **Exportieren**
  (oder **Zeichnung und Liste** im Reiter Bericht). Das PDF ist die Zeichnung mit eingezeichneten
  Ballons; die Listen haben eine Zeile pro Merkmal, in Ballonreihenfolge, mit der Regel, die jedes
  Grenzmaß ergeben hat.

Wähle im Menüband Format und Sprache des Berichts. **Kopie speichern** schreibt die Datei,
**Drucken** öffnet sie in deinem PDF-Programm. Für einen Bericht, der an einen Kunden geht, wähle
**Bericht ausgeben**: Es sperrt die Nummerierung, die Nummern ändern sich danach nie mehr, auch
wenn du Merkmale hinzufügst oder löschst, und der Bericht wird im Projekt vermerkt. Jeder Export
fragt, wo die Datei gespeichert wird, und läuft im Hintergrund; **Export abbrechen** stoppt ihn.
Einzelheiten: [Exporte](exports.md).

### 12. Optionen

Unter **Datei** > **Optionen** (⌘,) wählst du das Farbschema (hell, dunkel oder wie das System),
die Sprache der App, den Benutzernamen, der in das Änderungsprotokoll jedes Projekts geschrieben
wird, den Firmennamen für Berichte und die Vorgaben für Exporte. Die Optionen bleiben für den
nächsten Start erhalten und gehören dir, nicht einem Projekt. Das Projekt selbst (Teil,
Toleranzen, Berichtskopf, Fortschritt) fasst **Datei** > **Info** zusammen, und **Datei** >
**Projekt öffnen** listet deine zuletzt geöffneten Projekte. Einzelheiten:
[Datei-Seite, Optionen und Über DimoMark](settings.md).

### Wie es weitergeht

- Öffne das Projekt später mit **Projekt öffnen** (⌘O) und mache weiter. Jede Änderung, die du
  gemacht hast, steht im Änderungsprotokoll im Projekt.
- Gib die gemessenen Werte deiner Teile im Reiter **Messen** (⌘3) ein, siehe
  [Ergebnisse eingeben](measuring.md).
- Ändern sich Grenzmaße, nachdem du Ergebnisse eingegeben hast, bleiben die Ergebnisse, und die
  Bewertungen folgen den neuen Grenzmaßen
  ([Ergebnisse eingeben](measuring.md#wenn-sich-grenzmaße-ändern)).
- Noch nicht in dieser Version: automatisches Durchsuchen der Zeichnung. Der Reiter **Überprüfen**
  zeigt einen Hinweis, dass diese Funktion in einer späteren Version folgt.
