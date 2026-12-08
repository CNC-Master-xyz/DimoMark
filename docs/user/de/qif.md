# QIF-Prüfpläne und -Ergebnisse

QIF ist der XML-Standard für Qualitätsdaten (ISO 23952). DimoMark schreibt den Prüfplan eines
Projekts, auf Wunsch mit den Messergebnissen, als QIF-Dokument und liest die Messergebnisse eines
QIF-Dokuments in das Projekt. Das ist eine **Teilmenge**: Sie deckt ab, was ein kleiner Betrieb
braucht, um einen Plan an ein anderes System zu geben und Ergebnisse zurückzuholen. DimoMark
erhebt keinen Anspruch auf Konformität mit der Norm.

Die Dokumente werden für QIF Version 3.0 geschrieben. Die Elementnamen wurden aus dem
öffentlichen Standard geschrieben, ohne dass die offiziellen Schema-Dateien vorlagen. Diese
Alpha-Version prüft ihre Dokumente deshalb nicht gegen das offizielle Schema. Lehnt ein anderes
Programm eine Datei ab, melde uns, über welches Element es sich beschwert.

## Export

**Datei > Exportieren** hat zwei QIF-Karten:

- **Prüfplan (QIF)**: Teil, Merkmale mit Nennmaß, Grenzen und Einheit.
- **Prüfplan mit Ergebnissen (QIF)**: dasselbe, dazu ein Block mit Ergebnissen für jedes Teil, das
  Ergebnisse hat.

Die vorgeschlagenen Dateinamen sind `teil_qif-plan.qif` und `teil_qif-results.qif`. Wie bei den
anderen Listen sperrt ein Export als ausgegeben die Nummerierung.

Dasselbe Projekt und dieselbe Version ergeben dieselben Bytes: Es gibt keinen Zeitstempel und
keine Zufallskennung. Die Kennungen sind Zahlen, die sich aus der Ballonnummerierung und der
Reihenfolge der Teile ableiten, und die Dokumentkennung leitet sich vom aktuellen
Änderungsstand der Zeichnung ab.

### Was geschrieben wird

| Inhalt | Im Dokument |
|---|---|
| Teilenummer, Teilebezeichnung, Kunde, Bestellbezug, Änderungsstand der Zeichnung | Teil (Kunde und Bestellung als Attribute) |
| Längenmaße und Tiefen | Längenmerkmal |
| Durchmesser | Durchmessermerkmal |
| Radien und Kugelradien | Radiusmerkmal |
| Winkel | Winkelmerkmal |
| Geometrische Toleranzen mit Rahmen | Ein Merkmal je Symbol (Geradheit, Ebenheit, Rundheit, Zylindrizität, Linien- oder Flächenform, Parallelität, Rechtwinkligkeit, Neigung, Position, Konzentrizität, Symmetrie, Lauf) mit dem Toleranzwert; Zonenform und Bezugsbuchstaben als Attribute |
| Fasen, Gewinde, Senkungen, Oberflächenangaben, Hinweise, Fahnenhinweise, Werkstoff und Verfahren, Sonstiges | Attributmerkmal: keine typisierten Grenzen, daher stehen Nennmaß und Grenzen als Attribute |
| Nennmaß, oberes und unteres Grenzmaß | Exakter Dezimaltext wie gespeichert (`30.000` bleibt `30.000`) |
| Anforderungstext, Art, Einheit, Passung, Klassifizierung, Anzahl, Prüfmethode, Prüfmittel, Stichprobe, Häufigkeit, Kommentar | Attribute des Eintrags mit Namen `DimoMark.*` |
| Kennung des Merkmals im Projekt | Attribut `DimoMark.CharacteristicId` |
| Ergebnisse (nur beim Export mit Ergebnissen) | Ein Block je Teil mit seiner Seriennummer; je Merkmal der Wert und PASS, FAIL oder UNKNOWN, bei einem Ergebnis i. O. oder n. i. O. nur der Status; Datum, Prüfer und Prüfmittel des Teils als Attribute |

Merkmale, die verworfen, durch einen Änderungsstand entfernt oder nicht zu prüfen sind
(Referenz- und Basismaße), gehören nicht zum Plan.

Die Datei rechnet in Millimeter und Grad. Ein Merkmal in Zoll wird exakt in Millimeter
umgerechnet (25,4 mm je Zoll), die ursprüngliche Einheit steht in einem Attribut.

### Was nicht geschrieben wird

Bezugsrahmen als QIF-Strukturen (die Bezugsbuchstaben sind nur Text), Zusätze der
Toleranzzonen, Toleranzklassen, die Zeichnung und die Ballonpositionen, Definitionen von
Geometrieelementen und Messmitteln, Prüfschritte und ein Stichprobenplan. Der Plan ist die Liste
der Merkmale mit ihren Grenzen, kein vollständiger QIF-Plan.

## Import von Ergebnissen

**Messen > Ergebnisse importieren…** nimmt neben CSV- und Excel-Dateien auch QIF-Dateien an. Ein
QIF-Dokument beschreibt sich selbst, daher zeigt der Dialog keine Zuordnung: Er zeigt die Datei,
die Wahl, was mit Zellen geschieht, die schon ein Ergebnis haben, und die Vorschau. Vorschau,
Konfliktregeln und Rückgängig-Schritt sind dieselben wie bei CSV- und Excel-Dateien: Nichts wird
stillschweigend überschrieben, ein Rückgängig-Schritt nimmt den Import zurück, und jedes Ergebnis
merkt sich den Dateinamen und die Nummer der Messung in der Datei.

Zuordnung einer Messung zu einem Merkmal:

1. Über die Kennung, die diese App geschrieben hat (`DimoMark.CharacteristicId`). Eine
   Ergebnisdatei, die aus dem Plan dieses Projekts entstanden ist, findet ihre Merkmale daher
   immer, auch nach einer neuen Nummerierung.
2. Sonst über den Namen des Merkmalseintrags, gelesen als Ballonnummer.

Teile werden über die Seriennummer des Messblocks zugeordnet. Eine Seriennummer, die es im
Projekt nicht gibt, wird wie bei den anderen Importen ein neues Teil.

### Was gelesen wird

- Messeinträge mit einem Wert, in der Einheit der Datei. Die Werte werden in die Einheit des
  zugeordneten Merkmals umgerechnet. Ein Dokument in Zoll, gelesen in ein Merkmal in Millimeter,
  wird exakt umgerechnet; umgekehrt wird der Quotient auf 8 Nachkommastellen gerundet. Werte mit
  Exponent (`1.2E1`) werden ausgeschrieben.
- Bei einem Merkmal, das mit i. O. oder n. i. O. beurteilt wird, der Status PASS oder FAIL.
- Längeneinheiten aus dem Umrechnungsfaktor oder dem Einheitennamen (Millimeter, Zentimeter,
  Meter, Zoll); Winkel nur in Grad.

### Was nicht gelesen wird

Datum, Prüfer und Prüfmittel des Teils, Messungen von Geometrieelementen, Punktdaten,
Messunsicherheit, Statistiken und alle anderen Teile des Dokuments. Ein Eintrag ohne Wert und
ohne Status PASS oder FAIL wird übersprungen. Ein Dokument mit Winkeln im Bogenmaß oder in einer
unbekannten Längeneinheit wird abgelehnt.

### Ablehnungen

Der Dialog zeigt, warum eine Datei nicht gelesen wird:

- größer als 16 MiB oder mehr als 100000 Messungen;
- kein wohlgeformtes XML, kein QIF-Dokument oder Elemente tiefer als 128 Ebenen verschachtelt;
- eine Dokumenttyp-Deklaration: Sie wird abgelehnt, damit keine Entität aufgelöst wird und
  nichts außerhalb der Datei gelesen wird;
- keine Messergebnisse (ein Plan hat nichts zu importieren);
- eine Einheit, die nicht gelesen wird.
