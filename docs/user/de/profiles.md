# Kundenprofile

Ein Kunde verlangt oft auf jeder Zeichnung dasselbe: eine Nummerierungsreihenfolge, einen
Ballonstil, eine Allgemeintoleranz, Kennzeichen für kritische Merkmale und einen bestimmten
Bericht. Ein **Profil** hält diese Einstellungen unter einem Namen fest. Du stellst sie einmal ein
und wendest sie auf jedes Projekt dieses Kunden an.

Ein Profil legt fest:

| Teil | Inhalt |
|---|---|
| Nummerierung | Strategie, Nummerierung wiederholter Elemente (4X), ob das Ausgeben eines Berichts die Nummerierung sperrt, und wie Merkmale nummeriert werden, die bei Sperre hinzukommen |
| Ballonstil | Form, Größe, Farbe und ob eine Bezugslinie gezeichnet wird |
| Toleranzvorgaben | Die Allgemeintoleranz, zum Beispiel `ISO 2768-mK`, und die Dezimalregeln |
| Klassifizierung | Kennzeichen, die ein Merkmal zum kritischen Merkmal machen, zum Beispiel `CC` |
| Berichtsvorlagen | Die Berichte, mit denen der Reiter Bericht startet |

Ein Profil enthält weder Teil noch Kundennamen, weder Ergebnisse noch andere Daten eines einzelnen
Projekts.

## Die Bibliothek

**Datei > Profile** zeigt deine Bibliothek: die Profile, die du gespeichert, importiert oder
angelegt hast. Die Bibliothek ist ein Ordner mit Dateien im DimoMark-Datenordner deines Benutzers
(`profiles`), eine Datei je Profil. Sie gehört dir und nicht einem Projekt.

| Schaltfläche | Wirkung |
|---|---|
| **Neues Profil…** | Öffnet den Editor mit den Vorgaben eines neuen Projekts |
| **Importieren…** | Fügt eine Profildatei hinzu, die du erhalten hast. Ein Profil mit dem Namen eines vorhandenen wird abgelehnt |
| **Anwenden…** | Wendet das Profil auf das offene Projekt an, siehe unten |
| **Bearbeiten…** | Öffnet den Editor |
| **Umbenennen** | Gibt dem Profil einen anderen Namen. Namen sind eindeutig, Groß- und Kleinschreibung zählt nicht |
| **Exportieren…** | Schreibt das Profil in eine Datei deiner Wahl, um es an Kollegen weiterzugeben |
| **Löschen** | Entfernt die Datei nach deiner Bestätigung. Projekte behalten die Kopie, die sie erhalten haben |

Eine Datei im Ordner, die nicht verwendet werden kann (keine Profildatei, ein Tippfehler, zu
groß), bleibt mit dem Grund und einer Zeile **Details** für die genaue Stelle in der Liste. Sie
hindert die anderen Profile nicht. Du kannst sie in der Liste löschen.

### Aktuelle Einstellungen speichern

Unter der Liste speichert **Aktuelle Einstellungen speichern** die Einstellungen des offenen
Projekts als neues Profil: Nummerierung, Ballonstil, Allgemeintoleranz und Dezimalregeln. Der
Bericht, den du im Reiter Bericht gewählt hast, wird die Berichtsvorlage des Profils. Gib dem
Profil einen Namen und wähle **Als Profil speichern**. Angaben, die eine Profildatei nicht
aufnehmen kann, zum Beispiel eine Allgemeintoleranz, die sich nicht als Bezeichnung schreiben
lässt, stehen nach dem Speichern unter "Nicht übernommen".

### Der Editor

**Bearbeiten…** und **Neues Profil…** öffnen einen Dialog mit denselben Feldern wie die
Projektdialoge: Nummerierung, Ballonstil, Allgemeintoleranz und Dezimalregeln, kritische
Kennzeichen und Berichtsvorlagen. Gespeichert wird erst mit **Speichern**. Ein Name, den ein
anderes Profil schon hat, wird im Dialog abgelehnt.

Die Liste der Allgemeintoleranzen zeigt die Bezeichnungen, für die diese Version von DimoMark
Tabellen hat. Eine Bezeichnung in einer Datei, die diese Version nicht kennt, bleibt erhalten und
wird als "in dieser Version nicht verfügbar" angezeigt.

## Ein Profil anwenden

Es gibt drei Wege:

- **Neues Projekt**: Der Bereich "Zeichnung einrichten" hat vor der Allgemeintoleranz eine Liste
  **Kundenprofil (optional)**. Mit der Wahl eines Profils wird es sofort angewendet; die Antworten
  darunter zeigen, was es eingestellt hat. **Keines** nimmt das Profil wieder weg.
- **Reiter Zeichnung > Profil…**: öffnet den Dialog **Profil anwenden** für das offene Projekt.
- **Datei > Info > Kundenprofil > Ändern…**: derselbe Dialog.

Der Dialog nennt vor dem Anwenden, was sich ändert und was nicht übernommen wird. Das Anwenden ist
ein Rückgängig-Schritt. **Rückgängig** stellt die vorherigen Einstellungen wieder her und nimmt
das Profil vom Projekt.

Ein Projekt, das schon Merkmale hat, behält ihre Grenzmaße. Die Nummern folgen der neuen
Nummerierungsstrategie, wie nach **Neu nummerieren**, sofern die Nummerierung nicht gesperrt ist.

**Gesperrte Nummerierung.** Solange die Nummerierung eines Projekts gesperrt ist, kann das Profil
weder die Strategie noch die Nummerierung wiederholter Elemente ändern: Beides bleibt, wie es
ist, und der Dialog führt es als nicht übernommen auf, weil die Nummerierung gesperrt ist. Alles
andere wird angewendet, auch die Nummerierung von Merkmalen, die bei Sperre hinzukommen.

**Eine Allgemeintoleranz, die diese Version nicht auflösen kann.** Nennt das Profil eine Tabelle,
die diese Version von DimoMark nicht hat (zum Beispiel eine Entwurfstabelle in einer
Release-Version), wird das Profil ohne diesen Teil angewendet, und der Dialog nennt den Teil, der
nicht übernommen wurde.

Ein Projekt behält eine Kopie des Profils, das es erhalten hat, und zeigt den Namen unter
**Datei > Info > Kundenprofil**. Eine Änderung oder das Löschen des Profils in der Bibliothek
ändert das Projekt nicht. **Entfernen** nimmt die Kopie vom Projekt; die Einstellungen, die sie
gesetzt hat, bleiben.

## Was ein Profil nach dem Anwenden bewirkt

- **Sperre beim Ausgeben.** Die Einstellungen des Profils bestimmen, ob das Exportieren eines
  Berichts als ausgegeben die Nummerierung sperrt ([Exporte](exports.md)). Ohne Profil sperrt es.
- **Kritische Kennzeichen.** Wenn du mit dem Rahmenwerkzeug ein Maß auswählst, wird ein Maß mit
  einem der Kennzeichen, zum Beispiel `<CC>` oder `CC`, ein Merkmal mit der Klassifizierung
  kritisch. Das Kennzeichen wird aus dem Anforderungstext entfernt, die Toleranz wird wie
  gewohnt gelesen. Die Erkennung ganzer Blätter (`dimo detect`) macht es ebenso: Ein Kennzeichen
  im Text eines Maßes oder als eigener Text direkt daneben macht den Vorschlag kritisch.
- **Berichtsvorlagen.** Wird ein Profil angewendet, startet der Reiter Bericht mit der ersten
  Vorlage, die das Profil nennt: **Prüfblatt** (`check-sheet`), **Prüfbericht**
  (`inspection-report`), **Erstteilprüfung** (`first-article`) oder **Erstmusterprüfbericht**
  (`initial-sample`). Du kannst weiterhin eine andere wählen. Ein Eintrag `<Kennung>/<Dokument>`
  nennt ein Dokument einer eigenen Vorlage ([Eigene Berichtsvorlagen](own-templates.md)).

## Das Dateiformat

Ein Profil ist eine einfache Textdatei im Format TOML. Du kannst sie mit jedem Texteditor von Hand
schreiben oder ändern. Was du weglässt, bekommt den Wert eines neuen Projekts. Ein Abschnitt oder
Schlüssel, den DimoMark nicht kennt, ist ein Fehler, damit ein Tippfehler nicht unbemerkt bleibt.
Nur der Name ist Pflicht.

```toml
[profile]
name = "Kunde A, Luftfahrt"

[numbering]
strategy = "sheet_zone"         # sheet_zone, view, view_clockwise, kind oder manual
multi_instance = "sub_number"   # quantity oder sub_number
lock_on_issue = true
insert_when_locked = "next_free" # next_free, sub_number oder letter_suffix

[balloon]
shape = "circle"                # circle, flag oder rectangle
size_mm = 7.0
color = "#0057B8"
leader = true

[tolerance]
default_general = "ISO 2768-mK"
decimal_rules = [ { places = 1, tol = "0.1" }, { places = 2, tol = "0.05" } ]

[classification]
critical_markers = ["CC"]

[export]
templates = ["check-sheet"]
```

- `name` ist höchstens 200 Byte lang und nicht leer.
- `size_mm` ist eine positive Zahl. `color` hat die Form `#RRGGBB`.
- `default_general` ist eine Bezeichnung, wie sie auf Zeichnungen steht: `ISO 2768-mK`,
  `ISO 2768-f`, `ISO 13920-BF`, `ISO 9013-2`. Leer heißt keine Allgemeintoleranz.
- Toleranzen in `decimal_rules` sind Text in Anführungszeichen, nie Zahlen ohne Anführungszeichen,
  damit die Werte exakt bleiben.
- `critical_markers` und `templates` sind Listen von Text ohne Wiederholungen. Ein Vorlagenname,
  den diese Version nicht hat, bleibt erhalten und wird ignoriert.
- Eine Datei über 1 MB wird nicht gelesen.

Der Dateiname eines Profils in der Bibliothek entsteht aus seinem Namen
(`kunde-a-luftfahrt.toml`). Du kannst Dateien von Hand in den Ordner kopieren; die Liste zeigt sie,
sobald du die Seite wieder öffnest.
