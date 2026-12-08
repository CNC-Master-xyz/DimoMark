# Vorschläge und Abdeckung überprüfen

Im Reiter **Überprüfen** prüfst du, was DimoMark von der Zeichnung gelesen hat, bevor der Bericht
rausgeht. Er listet die Vorschläge, über die noch nicht entschieden ist, und die Merkmale, die
noch niemand verifiziert hat, die unsichersten zuerst. Mit der Abdeckung zeigt er außerdem
Zeichnungstext, den kein Merkmal abdeckt, damit nichts auf der Zeichnung vergessen wird.

Jede Entscheidung in diesem Reiter ist eine normale Änderung am Projekt: ⌘Z nimmt sie zurück, und
eine Entscheidung über mehrere Einträge auf einmal (zum Beispiel **Ab Schwelle übernehmen**) ist
ein Rückgängig-Schritt.

## Erkennen: DimoMark Merkmale vorschlagen lassen

**Erkennen** liest die Zeichnung und legt, was es findet, als Vorschläge in die
Überprüfungsliste. Ein Vorschlag wird erst zum Merkmal, wenn du ihn übernimmst.

1. Wähle **Erkennen** im Reiter **Überprüfen** oder im Reiter **Start** neben den Ballonwerkzeugen.
2. Wähle **Dieses Blatt** oder **Alle Blätter**, dann **Erkennen**.
3. Ein Balken zeigt den Fortschritt. **Abbrechen** beendet den Lauf; dann wird nichts hinzugefügt.
4. Am Ende zeigt der Dialog, wie viele Vorschläge hinzugekommen sind, je Blatt, und
   **Überprüfungsliste öffnen** führt zu ihnen.

Alle Vorschläge eines Laufs sind ein Rückgängig-Schritt: ⌘Z entfernt sie alle. Ein zweiter Lauf
schlägt nur Neues vor. Angaben, die das Projekt schon als Merkmal, als offenen oder als
abgelehnten Vorschlag hat, werden übersprungen, und der Dialog zählt sie als „schon im Projekt“.
Neue Ballons werden so gesetzt, dass sie die Ballons auf dem Blatt nicht überdecken.

Änderst du das Projekt, während die Erkennung läuft, fügt der Lauf nichts hinzu und sagt das.
Starte ihn dann erneut.

Was die Erkennung aus dem PDF-Text der Zeichnung liest:

- Maße mit Toleranzen und Passungen, auch Winkel, Radien, Durchmesser und Gewinde,
- Form- und Lagetoleranzrahmen und theoretisch genaue Maße (der Rahmen wird mit seinem Maß
  verknüpft),
- Hinweise und Fahnenhinweise (eine Fahne wird mit ihrem Hinweis verknüpft),
- das Schriftfeld: Teilenummer, Benennung, Allgemeintoleranz und weitere Felder.

Was sie in dieser Version nicht liest:

- **Scans, Fotos und Text als Kurven.** Sie haben keinen PDF-Text, und der Dialog sagt für jedes
  solche Blatt, dass die Erkennung in dieser Version PDF-Text braucht. Setze ihre Ballons von
  Hand oder versuche die experimentelle Texterkennung unten.
- **Gezeichnete Symbole**, zum Beispiel Oberflächensymbole oder Schweißsymbole. Die Zahl neben
  einem Oberflächensymbol kann allein vorgeschlagen werden, als Maß ohne Toleranz. Lehne sie ab
  oder ändere sie auf der Überprüfungskarte.

Die Erkennung kann sich verlesen. Prüfe jeden Vorschlag auf der Zeichnung, bevor du ihn
übernimmst: Die Liste zeigt die unsichersten Vorschläge zuerst.

### Texterkennung (OCR, experimentell)

Ein Build von DimoMark mit Texterkennung kann Blätter ohne PDF-Text lesen: Scans, Fotos und
PDF-Seiten, deren Text als Kurven gezeichnet ist. Der Standard-Build hat keine Texterkennung. Wo
ein Build sie hat, ist sie aus, bis du in den [Optionen](settings.md#texterkennung-ocr-experimentell)
**Blätter ohne PDF-Text mit OCR lesen** einschaltest. Alles läuft auf deinem Computer.

Mit dem Schalter liest die Erkennung jedes Blatt ohne PDF-Text per OCR und schlägt vor, was sie
findet, so wie auf einem Blatt mit PDF-Text. Scans werden vorher gerade gerichtet und gesäubert.
Der Dialog sagt für jedes solche Blatt, dass OCR es gelesen hat. Was du erwarten kannst:

- OCR verliest Zeichen, zum Beispiel 0 und O, 1 und l oder ein Toleranzzeichen. Ein Vorschlag aus
  OCR ist nie sicherer, als die Zeichenerkennung war, deshalb stehen diese Vorschläge früh in der
  Liste. Prüfe jeden auf der Zeichnung.
- Rahmen, Fahnen und Tabellenlinien werden auf Scans nicht gefunden. Eine Zahl, die allein steht,
  bekommt eine niedrige Sicherheit.
- Kopfstehender Text wird nur in senkrechten Zeilen richtig gelesen. Kopfstehender waagerechter
  Text kommt verdreht heraus.
- Eine Textzeile, die länger als etwa 40 mm ist, kann fehlen, wo das Blatt in Teilen gelesen wird
  (große Blätter werden in überlappenden Quadraten von etwa 17 cm gelesen).
- Die Abdeckung zeigt keinen OCR-Text.
- Eine PDF-Seite mit Text als Kurven liest OCR als Ganzes. Den wenigen PDF-Text, den eine solche
  Seite haben kann, nutzt die Erkennung nicht.
- Ein Blatt, das OCR nicht lesen kann, behält die Zeile, dass PDF-Text gebraucht wird. Der Grund
  steht in der Protokolldatei.

### Das Schriftfeld

Hat die Erkennung ein Schriftfeld gelesen, das das Projekt noch nicht gespeichert hat, listet der
Dialog seine Felder unter **Schriftfeld**. Eine Teilenummer, eine Benennung oder eine
Allgemeintoleranz, die vom Projekt abweicht, bekommt ein Kästchen, mit dem Wert, den das Projekt
bisher hat. Es ändert sich nichts, bis du **Für das Projekt verwenden** wählst. Dann:

- kommen die angekreuzten Einstellungen in die Teileangaben und die Toleranzeinstellungen des
  Projekts,
- werden die Schriftfeldangaben jedes Blatts beim Blatt gespeichert (Werkstoff, Änderungsstand,
  Maßstab, Projektionsmethode, Einheiten und Oberflächenangabe haben im Projekt keinen eigenen
  Platz),
- werden offene Vorschläge mit der neuen Allgemeintoleranz neu gelesen,

alles als ein Rückgängig-Schritt. Bekämen Merkmale durch die neue Allgemeintoleranz andere
Grenzwerte, bietet DimoMark an, sie anzupassen, wie wenn du sie im Reiter **Zeichnung** änderst.

Eine Allgemeintoleranz, die DimoMark nicht versteht oder deren Tabelle diese Version nicht hat,
wird angezeigt, lässt sich aber nicht ankreuzen. Die Einheit eines Blatts wird nie aus dem
Schriftfeld übernommen; stelle sie im Reiter **Zeichnung** ein.

Die Kommandozeile führt dieselbe Erkennung aus: siehe `dimo detect` unter
[Kommandozeile](cli.md).

## Zustände

| Zustand | Bedeutung |
|---|---|
| Vorgeschlagen | DimoMark hat das von der Zeichnung gelesen. Es ist noch kein Merkmal und hat keine Ballonnummer. |
| Übernommen | Ein Merkmal mit Ballon. Seine Werte hat noch niemand ein zweites Mal angesehen. |
| Verifiziert | Jemand hat das Merkmal mit der Zeichnung verglichen. |
| Abgelehnt | Kein Merkmal. Ein abgelehnter Vorschlag bleibt im Projekt, bis du ihn verwirfst, du kannst ihn also später noch übernehmen. |

Vorgeschlagene und übernommene Einträge sind **offen**. Die Liste zeigt die offenen Einträge,
solange du unter **Anzeigen** keinen anderen Zustand wählst.

## Die Überprüfungsliste

Wähle den Reiter **Überprüfen** (⌘2, unter Windows und Linux Strg+2). Die Liste steht unter der
Zeichnung, wo in den anderen Reitern die Merkmalstabelle steht, die Überprüfungskarte rechts.

- Jede Zeile zeigt das Zeichen des Zustands, die Ballonnummer eines Merkmals, die Art, den Text
  und die Erkennungssicherheit: wie sicher DimoMark ist, richtig gelesen zu haben, in Prozent. Ein
  ⚠ und die Zeile „Unsicher: ...“ nennen die Werte, bei denen DimoMark unsicher ist (unter 80 %).
- Die Liste ist nach Erkennungssicherheit sortiert, die niedrigste zuerst. Einträge mit gleicher
  Sicherheit folgen Blatt und Lage auf dem Blatt, von oben nach unten und von links nach rechts.
  Von Hand gesetzte Merkmale haben keine Erkennungssicherheit und stehen vorn.
- **Blatt** beschränkt die Liste auf ein Blatt, **Anzeigen** auf einen Zustand. Die Zahlen über
  der Liste zählen jeden Zustand auf dem gewählten Blatt oder auf allen Blättern.
- Wählst du eine Zeile, zeigt die Zeichnung ihre Quelle: Die Ansicht fährt hin, zoomt bei einer
  kleinen Quelle hinein und umrandet sie.

## Die Überprüfungskarte

Die Karte zeigt den aktiven Eintrag:

- **Quelle**: der Ausschnitt der Zeichnung, aus dem der Eintrag gelesen wurde, gut lesbar
  vergrößert, mit Zustand und Erkennungssicherheit.
- **Gelesene Werte**: Anforderungstext, Art, Nennmaß, Abmaße, Passung und Anzahl. Felder, bei
  denen DimoMark unsicher ist, sind mit „unsicher“ markiert. Ändere ein Feld und drücke Enter oder
  verlasse es, um die Änderung zu speichern. Die Grenzmaße darunter kommen aus den
  Toleranzregeln, wie in der Merkmalstabelle.
- **Toleranz**: woher die Grenzmaße kommen, dieselbe Erklärung wie im Eigenschaftenbereich.
- **Entscheiden**: Übernehmen, Ablehnen, Verifizieren und Ignorieren.

## Tasten

Die Tasten wirken, solange die Liste oder die Karte den Fokus hat, und auf der Zeichnung im
Reiter Überprüfen. Klicke zum Beginnen auf eine Zeile der Liste.

| Taste | Aktion |
|---|---|
| Enter oder A | Übernehmen und zum nächsten Eintrag |
| E | Bearbeiten: ins erste unsichere Feld der Karte. Esc geht zurück zur Liste. |
| R oder Entf | Ablehnen und zum nächsten Eintrag |
| V | Merkmal als verifiziert markieren und zum nächsten Eintrag. Bei einem verifizierten Merkmal nimmt V die Markierung zurück. |
| I | Text eines Vorschlags ignorieren |
| J oder ↓ | Nächster Eintrag |
| K oder ↑ | Vorheriger Eintrag |

Ein typischer Durchgang: Lies die Karte, drücke E, wenn ein Wert falsch ist, dann Enter zum
Übernehmen. Im zweiten Durchgang wählst du **Anzeigen: Übernommen** und drückst V bei jedem
Merkmal, das du geprüft hast.

Was die Tasten jeweils tun:

- **Übernehmen** macht aus einem Vorschlag ein Merkmal mit der nächsten freien Ballonnummer. Bei
  einem übernommenen oder verifizierten Merkmal geht es nur weiter.
- **Ablehnen** markiert einen Vorschlag oder ein Merkmal als abgelehnt. Gelöscht wird nichts.
- **Verifizieren** gilt nur für Merkmale. Übernimm einen Vorschlag zuerst, dann verifiziere ihn.
- **Ignorieren** gilt nur für Vorschläge: Es verwirft den Vorschlag und merkt sich seinen Text als
  Text, der kein Merkmal braucht, sodass die Abdeckung ihn nicht mehr zählt.

## Mehrere auf einmal

Die Gruppe **Mehrere auf einmal** im Menüband:

- **Ab Schwelle übernehmen** übernimmt alle offenen Vorschläge, deren Erkennungssicherheit die
  Schwelle im Feld daneben erreicht, in Lesereihenfolge. Die Schwelle steht anfangs auf 90 %. Die
  Schaltfläche zeigt, wie viele Vorschläge sie übernehmen würde. Ist unter **Blatt** ein Blatt
  gewählt, zählt nur dieses Blatt.
- **Blatt ablehnen** lehnt alle offenen Vorschläge auf dem Blatt unter **Blatt** ab, sonst auf dem
  angezeigten Blatt.
- **Abgelehnte verwerfen** entfernt die abgelehnten Vorschläge aus dem Projekt.

## Abdeckung: Text ohne Merkmal

Wähle **Abdeckung** im Menüband. Auf dem angezeigten Blatt ist jeder Zeichnungstext, der nicht
abgedeckt ist, in der Warnfarbe hervorgehoben, und die Karte listet ihn unter **Nicht erfasster
Text**. Ein Text gilt als abgedeckt, wenn mindestens die Hälfte davon in der Quelle eines
Merkmals, eines offenen Vorschlags oder eines ignorierten Texts liegt. Der Text eines abgelehnten
Vorschlags erscheint wieder: Ablehnen sagt, dass es nicht dieses Merkmal ist, Ignorieren sagt, dass
er keins braucht. Die
Buchstaben und Zahlen des Zonenrasters zählen nie.

Für jeden nicht erfassten Text:

- **Auf der Zeichnung zeigen** fährt die Ansicht hin.
- **Merkmal anlegen** setzt einen Ballon und liest den Text, wie eine Rahmenauswahl.
- **Ignorieren** merkt sich den Text als Text, der kein Merkmal braucht, zum Beispiel eine
  Anmerkung, das Schriftfeld oder eine Tabelle. **Ignorierter Text** listet ihn wieder auf;
  **Zurücknehmen** zählt ihn wieder.

Solange die Abdeckung an ist, zeigen die Blattreiter in der Statusleiste die Zahl der nicht
erfassten Texte jedes Blatts, oder ✓, wenn jeder Text abgedeckt ist.

Die Abdeckung braucht den Text eines PDFs. Ein Scan oder Foto hat keinen Text zum Vergleichen, und
die Karte sagt das. Schriftfeld und Tabellen zählen als nicht erfasst, bis du sie ignorierst.

## Bevor der Bericht rausgeht

Sind Merkmale nicht verifiziert oder Vorschläge noch offen,

- listet der Bereich **Bevor du den Bericht ausgibst** im Reiter **Bericht** „Noch nicht
  überprüft“ mit den Zahlen und einem Link zur Liste,
- fragt der Export eines ausgegebenen Berichts noch einmal nach, bevor er rausgeht,
- zeigt **Datei > Exportieren** die Zahlen mit **Überprüfungsliste öffnen**.

Nichts davon hält dich auf: Du entscheidest, ob der Bericht rausgehen kann.
