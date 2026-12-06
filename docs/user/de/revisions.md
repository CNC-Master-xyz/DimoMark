# Änderungsstände der Zeichnung

Wenn die Konstruktion einen neuen Änderungsstand einer Zeichnung herausgibt, die du schon
balloniert hast, importiere ihn in dasselbe Projekt. DimoMark vergleicht die neue Zeichnung mit
der alten, behält Ballons und Nummern von allem, was sich nicht geändert hat, markiert, was sich
geändert hat oder weggefallen ist, und schlägt die neuen Maße vor. Du siehst dir dann nur die
Unterschiede an.

## Einen neuen Änderungsstand importieren

1. Öffne das Projekt des alten Änderungsstands.
2. Wähle auf der Registerkarte **Zeichnung** **Neuer Änderungsstand…** (auch unter
   **Datei > Info**) und wähle das neue PDF, Foto oder den Scan.
3. DimoMark vergleicht die beiden Zeichnungen. Eine große Zeichnung braucht ein paar Sekunden;
   **Abbrechen** hält den Vergleich an und ändert nichts.
4. Der Dialog zeigt, was mit den Merkmalen geschieht und mit welchem alten Blatt jedes neue Blatt
   verglichen wird. Gib die Bezeichnung des Änderungsstands ein, zum Beispiel `C`, prüfe die
   Blattzuordnung und wähle **Importieren**.

Der Import ist ein Schritt zum Rückgängigmachen. Gleich danach speichert DimoMark das Projekt,
denn die Projektdatei enthält jetzt die neue Zeichnung; ein Projekt ohne Datei fragt zuerst nach
einem Dateinamen. Hast du das Projekt geändert, während der Vergleich lief, wird der Import
abgelehnt; starte ihn dann neu.

### Was mit jedem Merkmal geschieht

| Fall | Was DimoMark tut |
|---|---|
| Unverändert übernommen | Gleicher Text an gleicher Stelle (nachdem die Blätter ausgerichtet sind). Das Merkmal behält Nummer, Werte, Ergebnisse und Ballon; der Ballon wandert mit dem Blatt |
| Text geändert | Anderer Text an der Stelle des Merkmals. Es behält seine Nummer, wird als **Geändert** markiert und wartet darauf, dass du die neue Lesung übernimmst oder die alten Werte behältst |
| Verschoben | Derselbe Text steht an anderer Stelle des Blatts. Der Ballon wandert dorthin, und das Merkmal wird wieder auf vorgeschlagen gesetzt, damit du es prüfst |
| Nur nach Lage übernommen | DimoMark hatte keinen Text zum Vergleichen, zum Beispiel bei einem Foto oder einem von Hand gesetzten Ballon. Es bleibt, wo es war, und wird wieder auf vorgeschlagen gesetzt |
| Entfallen | Auf dem neuen Änderungsstand nicht gefunden. Es behält seine Nummer, wird als **Entfallen** markiert und fehlt in Berichten und Exporten, bis du es löschst oder behältst |
| Neue Maße gefunden | Maße, die nur der neue Änderungsstand hat. Sie erscheinen als Vorschläge; nichts kommt hinzu, bevor du sie annimmst |
| Geänderte Bereiche ohne Merkmal | Bereiche, die sich unterscheiden, in denen DimoMark aber nichts lesen konnte. Sieh sie dir im Vergleich an |
| Offene Vorschläge verworfen | Vorschläge der alten Blätter, die du noch nicht angenommen hattest |

### Blattzuordnung

DimoMark ordnet jedem neuen Blatt das alte Blatt mit dem meisten gemeinsamen Text zu und richtet
die beiden aus: an gleicher Stelle, nach dem übereinstimmenden Text oder nach der Blattgröße. Die
Spalte **Übereinstimmung** zeigt, wie viel Text gleich ist, wie die Blätter ausgerichtet wurden
und ob die Blattgröße abweicht. Ist eine Zuordnung falsch, wähle ein anderes altes Blatt oder
**Kein altes Blatt**; DimoMark plant den Import neu. Ein neues Blatt ohne altes Blatt bekommt alle
seine Maße als neue Vorschläge. Ein altes Blatt wird nur mit einem neuen Blatt verglichen: ein altes
Blatt, das ein anderes neues Blatt nutzt, lässt sich erst wählen, wenn du dieses Blatt auf
**Kein altes Blatt** setzt.

Die Zuordnung, die du wählst, gilt für den Import. Der Vergleich, den du später öffnest, ordnet
die Blätter nach ihrer Reihenfolge zu.

## Die Änderungsstände vergleichen

Nach dem Import öffnet sich der Vergleich über der Zeichnung. **Änderungsstände vergleichen** auf
der Registerkarte **Zeichnung** öffnet ihn später wieder; dafür braucht es mindestens zwei
Änderungsstände.

- Der alte Änderungsstand ist orange gezeichnet, der neue blau, übereinander. Linien, die sich
  nicht geändert haben, erscheinen dunkel.
- Geänderte Bereiche sind violett umrandet.
- Der Schieberegler **Alter Stand** blendet die alte Zeichnung ein und aus; **Alt ausblenden** und
  **Alt einblenden** schalten sie sofort.
- Ballons entfallener Merkmale erscheinen durchgestrichen dort, wo sie auf dem alten Blatt
  standen.
- Bei mehreren Blättern wechseln die Pfeile neben dem Blattnamen zwischen ihnen.

### Die Änderungen durchgehen

Die Liste rechts enthält alles, was noch anzusehen ist: geändert, neu, Lage prüfen und entfallen.
Klicke in die Liste und nutze die Tastatur:

| Taste | Aktion |
|---|---|
| ↑ ↓ | Vorheriger oder nächster Eintrag; die Zeichnung zeigt seine Stelle |
| Enter | Erste Aktion des Eintrags |
| Rücktaste oder Entf | Zweite Aktion des Eintrags |

| Eintrag | Enter | Rücktaste |
|---|---|---|
| Geändert | **Neu übernehmen**: DimoMark liest den neuen Text und übernimmt seine Werte | **Alt behalten**: die alten Werte bleiben, die Markierung geht |
| Neu | **Annehmen**: der Vorschlag wird ein Merkmal und bekommt eine Nummer | **Ablehnen** |
| Lage prüfen | **Geprüft** | (keine) |
| Entfallen | **Behalten**: es bleibt im Projekt und außerhalb der Berichte | **Merkmal löschen** |

Jede Aktion ist ein Schritt zum Rückgängigmachen. **Behalten** bei einem entfallenen Merkmal geht
nur weiter: es bleibt in der Liste, damit du es später noch löschen kannst. Ist die Liste leer
oder sind nur noch entfallene Merkmale übrig, die du behältst, ist alles geprüft.
**Schließen** führt zurück zur Zeichnung.

## Die Merkmalstabelle

Sobald ein Projekt mehr als einen Änderungsstand hat, zeigt die Tabelle im Kopf den Filter
**Änderungsstatus**: alle, unverändert, geändert, neu oder entfallen. Geänderte Zeilen tragen ◆,
neue +, entfallene ✕ neben der Nummer.

## Änderungsstände unter Datei > Info

**Datei > Info** listet jeden Änderungsstand der Zeichnung mit Bezeichnung, Dateiname, dem Anfang
seines SHA-256-Fingerabdrucks und dem Importdatum. Der aktuelle ist mit **Aktuell** markiert.

- **Als aktuell setzen** schaltet die Zeichnung auf einen anderen Änderungsstand um, zum Beispiel
  um den alten noch einmal anzusehen. Das ist ein Schritt zum Rückgängigmachen.
- **Entfernen** löscht einen Änderungsstand, auf den im Projekt nichts mehr verweist. DimoMark
  lehnt ab, solange ein Merkmal, ein Ballon, ein Vorschlag oder ein ausgegebener Bericht ihn
  nutzt, zum Beispiel ein entfallenes Merkmal, das du behalten hast.

## Berichte

Berichte und Exporte nutzen immer den aktuellen Änderungsstand: seine Zeichnung, seine
Bezeichnung und seinen Fingerabdruck. Entfallene Merkmale werden nicht gedruckt. Berichte, die du
vor dem Import ausgegeben hast, behalten ihren Nachweis mit dem Änderungsstand, aus dem sie
entstanden sind.
