# Vorschläge und Abdeckung überprüfen

Im Reiter **Überprüfen** prüfst du, was DimoMark von der Zeichnung gelesen hat, bevor der Bericht
rausgeht. Er listet die Vorschläge, über die noch nicht entschieden ist, und die Merkmale, die
noch niemand verifiziert hat, die unsichersten zuerst. Mit der Abdeckung zeigt er außerdem
Zeichnungstext, den kein Merkmal abdeckt, damit nichts auf der Zeichnung vergessen wird.

Jede Entscheidung in diesem Reiter ist eine normale Änderung am Projekt: ⌘Z nimmt sie zurück, und
eine Entscheidung über mehrere Einträge auf einmal (zum Beispiel **Ab Schwelle übernehmen**) ist
ein Rückgängig-Schritt.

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
