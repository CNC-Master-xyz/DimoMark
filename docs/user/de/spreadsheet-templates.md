# Tabellenvorlagen

Verwende eine eigene Excel-Datei als Formular für einen Bericht. Du schreibst Platzhalter wie
`{{part_number}}` in die Zellen einer Kopie deines Prüfblatts. DimoMark liest diese Datei und
schreibt eine neue mit den Werten des geöffneten Projekts. Layout, Formeln, Logos, andere
Tabellenblätter, Spaltenbreiten und Druckeinstellungen deiner Datei bleiben, wie sie sind.

## Eine Vorlage ausfüllen

1. Bereite eine `.xlsx`-Datei mit Platzhaltern vor (siehe unten). Dateien im alten Format `.xls`,
   mit Makros (`.xlsm`) oder mit Passwort werden nicht gelesen: Speichere zuerst eine normale
   `.xlsx`-Kopie.
2. Öffne **Datei** > **Export** und suche die Karte **Tabellenvorlage ausfüllen**.
3. Wähle **Vorlagendatei wählen**. DimoMark liest die Datei und zeigt, was es gefunden hat: die
   Platzhalter mit der Anzahl ihrer Verwendungen, die Zeilen, die für jedes Merkmal wiederholt
   werden, und Probleme.
4. Wähle **Gefüllte Kopie exportieren** und gib an, wo das Ergebnis gespeichert wird. Die Sprache des Exports
   (Option **Sprache** über den Karten) bestimmt die Wörter (`i.O.` oder `OK`) und das
   Dezimalzeichen von Zahlen, die Teil eines längeren Textes sind.

Die Vorlagendatei wird nicht verändert. Eine Vorlage darf höchstens 16 MiB groß sein.

## Platzhalter

Ein Platzhalter ist ein Name zwischen doppelten geschweiften Klammern: `{{part_number}}`.
Leerzeichen innerhalb der Klammern und Großbuchstaben werden toleriert. Schreibe ihn in den Text
einer Zelle oder in die Kopf- oder Fußzeile eines Tabellenblatts (dort sind nur Namen erlaubt, die
überall gelten).

- Eine Zelle, die nur einen Zahlenplatzhalter enthält, wird zu einer Zahlenzelle mit genau den
  Ziffern des Werts (`20.00` bleibt `20.00`). Das Zahlenformat deiner Zelle bestimmt die Anzeige.
  Zahlen in der Datei haben immer einen Dezimalpunkt.
- In allen anderen Fällen erhält die Zelle Text. Ein Platzhalter in einem längeren Text, etwa
  `Nennmaß {{c.nominal}} {{c.unit}}`, verwendet das Dezimalzeichen der Exportsprache.
- Ein Wert, den es nicht gibt, ergibt eine leere Zelle: kein Nennmaß, ein Teil, das nicht
  existiert (`{{c.result.9}}` in einem Projekt mit drei Teilen), ein nicht gelesenes Feld des
  Schriftfelds.

### Projekt und Bericht

| Platzhalter | Wert |
|---|---|
| `{{part_number}}` | Teilenummer des Projekts |
| `{{part_name}}` | Teilebezeichnung |
| `{{customer}}` | Kunde |
| `{{order_reference}}` | Auftrags- oder Bestellnummer |
| `{{drawing_file}}` | Dateiname der aktuellen Zeichnungsversion |
| `{{revision}}` | Änderungsstand der Zeichnung |
| `{{drawing_sha256}}` | SHA-256 der Zeichnungsdatei |
| `{{report_number}}` | Berichtsnummer |
| `{{report_date}}` | Berichtsdatum als `JJJJ-MM-TT` |
| `{{company}}` | Firmenname des Berichts |
| `{{inspected_by}}` | Geprüft von |
| `{{approved_by}}` | Freigegeben von |
| `{{remarks}}` | Bemerkungen des Berichts, Zeilenumbrüche bleiben |
| `{{verdict}}` | Gesamtergebnis: `i.O.`, `n.i.O.` oder `Offen` (englisch `Pass`, `Fail`, `Open`) |
| `{{characteristic_count}}` | Anzahl der Merkmale im Bericht (Zahl) |
| `{{sample_count}}` | Anzahl der Teile (Zahl) |
| `{{pass_count}}` | Ergebnisse i.O. (Zahl) |
| `{{fail_count}}` | Ergebnisse n.i.O. (Zahl) |
| `{{not_evaluated_count}}` | Werte zu Merkmalen ohne Grenzen (Zahl) |
| `{{missing_count}}` | Fehlende Ergebnisse (Zahl) |

### Schriftfeld der Zeichnung

Diese Werte stammen aus dem Schriftfeld, das DimoMark aus der Zeichnung gelesen hat (erstes
Blatt, das das Feld hat). Sie sind leer, wenn das Feld nicht gelesen wurde.

| Platzhalter | Wert |
|---|---|
| `{{title.part_number}}` | Teile- oder Zeichnungsnummer |
| `{{title.part_name}}` | Teilebezeichnung oder Benennung |
| `{{title.revision}}` | Änderungsstand |
| `{{title.material}}` | Werkstoff |
| `{{title.general_tolerance}}` | Allgemeintoleranz wie gedruckt |
| `{{title.units}}` | Einheiten wie gedruckt |
| `{{title.projection}}` | Projektionsmethode |
| `{{title.scale}}` | Maßstab wie gedruckt |
| `{{title.surface_texture}}` | Allgemeine Oberflächenangabe |

### Teile

`N` ist die Position des Teils im Projekt, von 1 bis 200. Ein Teil, das es nicht gibt, ergibt eine
leere Zelle, daher kann eine Vorlage mehr Spalten haben, als das Projekt Teile hat.

| Platzhalter | Wert |
|---|---|
| `{{sample.N.serial}}` | Seriennummer von Teil N |
| `{{sample.N.date}}` | Messdatum |
| `{{sample.N.inspector}}` | Prüfer |
| `{{sample.N.gauges}}` | Prüfmittel |
| `{{sample.N.comment}}` | Kommentar |
| `{{sample.N.verdict}}` | Ergebnis des ganzen Teils: i.O., n.i.O. oder offen |

### Merkmale

Eine Zeile, die einen der folgenden Platzhalter enthält, wird für jedes Merkmal einmal
geschrieben, in der Nummernfolge der Berichte. Abgelehnte Merkmale und Merkmale, die nicht
geprüft werden (Referenzmaße), fehlen wie in den Berichten. Die Zeilen darunter rutschen nach
unten.

| Platzhalter | Wert |
|---|---|
| `{{c.index}}` | Position in der Liste ab 1 (Zahl) |
| `{{c.number}}` | Ballonnummer (Zahl, wenn sie eine einfache Zahl ist) |
| `{{c.kind}}` | Art wie `linear`, `diameter` oder `thread` |
| `{{c.requirement}}` | Anforderungstext wie auf der Zeichnung |
| `{{c.quantity}}` | Anzahl der Elemente (Zahl) |
| `{{c.nominal}}` | Nennmaß (Zahl) |
| `{{c.upper_deviation}}` | Oberes Abmaß (Zahl, das `+` entfällt) |
| `{{c.lower_deviation}}` | Unteres Abmaß (Zahl) |
| `{{c.lower_limit}}` | Untere Grenze (Zahl) |
| `{{c.upper_limit}}` | Obere Grenze (Zahl) |
| `{{c.unit}}` | Einheit: `mm`, `in` oder `°` |
| `{{c.fit}}` | Passung wie `H7` |
| `{{c.rule}}` | Welche Regel die Grenzen ergeben hat, als Wort |
| `{{c.rule_detail}}` | Quelle der Regel wie `ISO 286 H7` |
| `{{c.method}}` | Prüfmethode |
| `{{c.gauge}}` | Prüfmittel |
| `{{c.classification}}` | Klassifizierung: `critical`, `major`, `minor`, `key` oder `none` |
| `{{c.verdict}}` | Ergebnis des Merkmals über alle Teile |
| `{{c.result.N}}` | Ergebnis von Teil N: eine Zahl, oder `i.O.` bzw. `n.i.O.` bei einem Attribut |
| `{{c.result_verdict.N}}` | i.O., n.i.O., nicht bewertet oder fehlt für dieses Ergebnis |

Regeln für die wiederholten Zeilen:

- Direkt aufeinanderfolgende Zeilen mit solchen Platzhaltern werden zusammen als Block
  wiederholt. Eine Vorlage mit zwei Zeilen je Merkmal hat zwei solche Zeilen.
- Ohne Merkmal bleibt der Block einmal stehen, seine Zellen sind leer.
- Formeln im Block folgen ihrer Kopie: `=C5*2` in Zeile 5 wird in der zweiten Kopie zu `=C6*2`.
  Eine Formel unter dem Block, die darüber summiert (`=SUM(C5:C5)`), umfasst alle Kopien.
  Bezüge auf Zellen außerhalb des Blocks bleiben bei denselben Zellen, wie nach dem Einfügen von
  Zeilen.
- Verbundene Zellen, bedingte Formate, Datenüberprüfung, der Druckbereich, definierte Namen,
  Formeln anderer Tabellenblätter und die Anker von Bildern wandern mit den Zeilen. Gespeicherte
  Formelergebnisse der wiederholten Zeilen werden verworfen, und die Datei bittet das
  Tabellenprogramm, beim Öffnen zu rechnen.
- Neben wiederholten Zeilen nicht unterstützt und als Problem angezeigt, das den Export stoppt:
  Excel-Tabellen, Zellkommentare, Diagramme und Formularsteuerelemente auf diesem Blatt,
  verbundene Zellen, die aus dem Block herausreichen, Hyperlinks und Matrixformeln im Block sowie
  erweiterte bedingte Formate. Verschiebe sie auf ein anderes Blatt oder entferne sie.

## Angezeigte Probleme

DimoMark listet diese vor dem Export auf. Nur die letzte Art stoppt den Export.

- **Unbekannter Platzhalter**: ein Name, den diese Version nicht kennt, zum Beispiel ein
  Tippfehler. Der Text bleibt genau so in der Zelle, wie du ihn geschrieben hast. Prüfe die
  Schreibweise anhand der Tabellen oben.
- **Unvollständiger Platzhalter**: `{{` ohne schließendes `}}`, oder etwas, das kein Name ist. Der
  Text bleibt.
- **Platzhalter durch Formatierung geteilt**: ein Platzhalter, in dem ein Teil des Textes eine
  andere Schrift hat. Die Zelle bleibt, wie sie ist. Tippe den Platzhalter in einem Zug neu.
- **Lässt sich nicht mit den Zeilen verschieben**: siehe die Liste oben.

## Identische Dateien

Dieselbe Vorlage und dasselbe Projekt ergeben byte-identische Dateien. Die Teile der Datei, die
keine Änderung brauchen (Formate, Bilder, andere Blätter), werden kopiert, ohne entpackt zu
werden.
