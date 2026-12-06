# Entscheidungen

Kleinere Entscheidungen, die während der Entwicklung getroffen wurden. Neueste unten.

## Meilenstein 1 – Gerüst

| Thema | Entscheidung | Begründung |
|---|---|---|
| Name | Die App heißt **GodGrader** (Auftrag sprach von „GodKorrektur“). Crate `godgrader-core`, Header `X-Title: GodGrader`, Datenordner `%APPDATA%\GodGrader`. | Wunsch von Felix. |
| Repo | `FelixZiesche/godgrader` (privat). | Arbeitsumgebung von Claude ist flüchtig, daher Remote nötig. |
| Windows-Installer | wird über **GitHub Actions** (Windows-Runner) gebaut, nicht lokal. | Felix muss nichts installieren; Entwicklung läuft unter Linux. |
| Datenordner | `data_dir()/GodGrader` statt Tauri-`app_data_dir()` (das wäre `%APPDATA%\de.felixziesche.godgrader`). | Auftrag verlangt `%APPDATA%\GodGrader\…`. |
| Speicherung | Einstellungen als JSON mit atomarem Schreiben (temporäre Datei + Umbenennen). Für Projekte ab M2/M4 **eine SQLite-Datenbank pro Projekt** (`rusqlite`, gebündelt) plus Ordner für Bilder. | SQLite-Transaktionen machen jeden Pipeline-Schritt einzeln absturzsicher und fortsetzbar. |
| Schlüsselbund | `keyring` **3.x** (nicht 4.x). | 4.x hat ein neues Store-Konzept, 3.x ist erprobt und deckt Windows/Linux/macOS ab. Für Android wird später ein eigener `SecretStore` ergänzt (Trait ist schon vorhanden). |
| HTTP | `reqwest` 0.13 mit rustls. | Wie empfohlen, keine OpenSSL-Abhängigkeit unter Windows. |
| Datenschutz-Felder | Jede Chat-Anfrage enthält `provider.data_collection = "deny"`; mit der Einstellung „Nur Anbieter ohne Datenspeicherung (ZDR)“ zusätzlich `provider.zdr = true`. Der Client **verweigert** Chat-Anfragen ohne `data_collection: "deny"`. | OpenRouter-Doku „Provider Routing“, Stand 11/2026. Doppelte Absicherung im Code. |
| Verbindung prüfen | nutzt `GET /api/v1/key` (zeigt Verbrauch und Limit, kostet nichts). | Keine Klausurdaten, keine Kosten. |
| Wiederholungen | exponentieller Backoff ab 1 s (max. 120 s), `Retry-After` wird beachtet, Standard 4 Wiederholungen. Nur bei 429, 5xx und Verbindungsfehlern. | |
| Drag & Drop der Modellkarten | eigene Umsetzung mit Zeiger-Ereignissen statt HTML5-Drag-and-Drop. Zusätzlich: Karte anklicken, dann Slot anklicken. | Tauris natives Datei-Drop (für PDFs in M3, liefert echte Dateipfade) blockiert unter Windows HTML5-Drag-and-Drop. So funktioniert beides. |
| Slug-Prüfung | Fehlt ein Standardmodell, wird das neueste Modell desselben Anbieters mit denselben Familien-Wörtern vorgeschlagen (z. B. `gemini` + `pro`, `claude` + `opus`); feste Slugs vor `~`-Aliasen. Abschreiben nur mit Bildmodellen. | |
| Schrift | `'Google Sans', 'Google Sans Flex', system-ui, sans-serif`; **keine Schriftdatei gebündelt**. | Lizenz von Google Sans erlaubt das Bündeln nicht. |
| Netzwerk in der Oberfläche | Die Weboberfläche darf laut CSP nur mit dem Rust-Teil sprechen; alle OpenRouter-Aufrufe laufen im Rust-Teil. | Keine Netzwerkaufrufe außer zu OpenRouter, Schlüssel bleibt im Backend. |
| Entwicklungstests | Keine echten OpenRouter-Aufrufe während der Entwicklung, nur `wiremock`. Die Adresse lässt sich für Tests über `GODGRADER_OPENROUTER_URL` umstellen. | |
| Installer | NSIS, Sprache Deutsch, Installation pro Benutzer (keine Adminrechte nötig). | Schulrechner/Dienstlaptops haben oft keine Adminrechte. |

## Erwartungshorizont (Vorbereitung M2)

| Thema | Entscheidung | Begründung |
|---|---|---|
| Formate | Import aus **Word (.docx) und PDF**. | Wunsch von Felix. Word liefert Fettdruck und Tabellenstruktur zuverlässiger; PDF wird über Textlage rekonstruiert und landet immer in der Prüfansicht. |
| BE-Angaben | Neben „(x BE)“ am Elementende werden auch BE in Tabellenköpfen („Indikator (1 BE)“) und Sammelangaben („je 1 BE, 6 BE“) erkannt. | So sieht der echte Beispiel-Erwartungshorizont 11.1 aus. |
| Pseudonyme | **Optional statt Pflicht** (Wunsch von Felix, 18.11.2026). Jede Klausur hat eine frei wählbare Bezeichnung (Pseudonym aus der Liste, Nummer oder Name). Die Pseudonymliste ist ein optionaler Import. Die Bezeichnung wird nie an OpenRouter gesendet; Schwärzen bleibt. In Exporten heißt das Feld weiter „Pseudonym:“, wenn eine Pseudonymliste genutzt wird, sonst „Name:“. | Änderung gegenüber Auftrag Abschnitt 2.1. |
| Schwärzen | **Optional, pro Projekt schaltbar** (Wunsch von Felix, 18.11.2026). Ist es aus, erscheint vor der ersten Übertragung ein kurzer Hinweis, aber nichts wird gesperrt. | Änderung gegenüber Auftrag Abschnitt 2.2. |

## Meilenstein 2 – Erwartungshorizont

| Thema | Entscheidung | Begründung |
|---|---|---|
| Zwischenform | Word und PDF werden zuerst in dieselbe Zwischenform (Absätze mit fett/kursiv, Tabellen mit grau hinterlegten Zellen) übersetzt; danach arbeitet **ein** godtest-Parser. | Beide Formate liefern dasselbe Ergebnis; Tests prüfen das am Nachbau des Erwartungshorizonts 11.1. |
| PDF-Tabellen | Tabellen werden aus den Linien erkannt (Word zeichnet sie als dünne gefüllte Rechtecke in `A6A6A6`), der graue Kopf (`E6E6E6`) aus Flächen. Tabellen über einen Seitenumbruch werden zusammengeführt, wiederholte Kopfzeilen entfernt. | Funktioniert mit „Als PDF speichern“ aus Word. Eingescannte PDFs werden abgelehnt (kein Text). |
| PDF-Bibliothek | PDFium **chromium/8125** (passend zu `pdfium-render` 0.9, Feature `pdfium_8125`), wird mit dem Installer ausgeliefert (`resources/pdfium`). Skript: `scripts/pdfium-holen.sh`. | Wird in M3 ohnehin für das Rendern der Scans gebraucht. |
| Bewertungselemente | Ein Element entsteht aus „(x BE)“ im Absatz, aus Tabellen mit „(x BE)“ im Spaltenkopf (eine Zelle je Zeile und BE-Spalte), aus Rasterzeilen und aus „je“-Angaben: „drei Ziele, je Ziel Indikator (1 BE) und Zielerreichung (1 BE)“ → zwei Elemente mit je 3 BE; die Beispieltabelle hängt als „Mögliche Lösungen“ daran. „(je 1 BE, 6 BE)“ → ein Element mit 6 BE. Ein Absatz wie „Kein vollkommener Wettbewerb (2 BE):“ mit passenden Unterpunkten wird zur Überschrift. „(je 1 BE)“ ohne Anzahl gilt als Hinweis, nicht als Element. | So ergibt der echte Erwartungshorizont 11.1 genau 31 Elemente mit den richtigen Summen. |
| Titel der Elemente | fetter Anfang („**Formel:**“, „**Vergleich** (1 BE)“), sonst der Text vor der BE-Angabe, gekürzt auf etwa 65 Zeichen. | |
| Musterlösung | Die vollständige Lösung einer Aufgabe (auch Hinweise ohne BE, z. B. „Ebenfalls voll richtig: …“) wird als Markdown gespeichert und später dem Bewerten-Modell mitgegeben. | Nichts aus dem Erwartungshorizont geht verloren. |
| Material in Aufgaben | Tabellen ohne BE und „Quelle: …“ direkt nach dem Aufgabentext gehören zum Aufgabentext (z. B. Fälle A–C in 1b). Eine These „…“ direkt vor einer Aufgabe ebenfalls. | |
| AFB | Aus der AFB-Übersicht je Aufgabe, auch geteilt (Aufgabe 6: 2 BE AFB II „Fachbegriffe“, 12 BE AFB III). Elemente erben den AFB der Aufgabe; „(AFB II)“ im Elementtext hat Vorrang. | Für die Statistik je AFB in M6. |
| Notenschlüssel | Exakt in Ganzzahlen gerechnet (kein Gleitkomma-Rundungsfehler bei x,5). Unit-Tests mit allen Prüfwerten (30, 50 BE) und dem Schlüssel aus 11.1 (52 BE). | |
| Speichern | Änderungen im Editor werden nach 0,6 s automatisch gespeichert, Prüfungen laufen bei jeder Änderung. Element-IDs (`2a-1` …) werden beim Speichern neu vergeben. | Kein Datenverlust durch vergessenes Speichern. |
| Projekte | Ein Ordner pro Projekt mit `projekt.sqlite` (WAL-Modus). Projekt-IDs sind UUIDs; Pfade werden gegen Manipulation geprüft. „Löschen“ entfernt den ganzen Ordner. | |
| Testdateien | `samples/generator/bauen.js` erzeugt Word-Testdateien mit den Bausteinen aus godtest: Nachbau 11.1 (Oberstufe, 52 BE) und eine erfundene Klassenarbeit Klasse 9 (Sek I, 50 BE, 5 Aufgaben, mit und ohne Notenschlüssel). | Parser ohne echte Dateien testbar. |
| KI-Hilfe beim Import | kommt mit Meilenstein 4, weil sie den OpenRouter-Chat-Aufruf braucht. | |

## Meilenstein 3 – Scans

| Thema | Entscheidung | Begründung |
|---|---|---|
| Bildformat | 300 dpi, Graustufen, **JPEG Qualität 90** (statt PNG). | Rund ein Zehntel der PNG-Größe, Handschrift bleibt scharf; kleinere Anfragen an OpenRouter, also geringere Kosten. |
| Kontrast | Papierweiß wird am 90-%-Quantil der Helligkeit gemessen und auf Weiß gehoben (Faktor höchstens 1,4), danach Gamma 1,2. Kein Histogramm-Strecken. | Leere oder fast leere Seiten werden so nicht schwarz; Bleistift wird dunkler. |
| Schwärzen | Rechtecke werden relativ zur Seite gespeichert (0–1) und mit Seitenauswahl je Klausur („alle“ oder „1, 3“). Die Balken werden **in die Bilddatei eingebrannt**; ungeschwärzte Bilder gibt es im Projekt nicht. Vorlage zum Zeichnen ist die erste Seite des gewählten PDFs. | Was an die KI geht, ist exakt das gespeicherte Bild. |
| Originale | Die importierten PDFs werden ins Projekt kopiert (`scans/original/`). Ändert sich die Schwärzung später, erzeugt „Seiten neu erzeugen“ alle Bilder neu. Wird die letzte Klausur aus einem PDF gelöscht, wird auch dessen Kopie gelöscht. | Nachträgliches Korrigieren ohne neuen Import; „Projekt löschen“ entfernt alles. |
| Stapel-PDF | Trennstellen ergeben sich aus „Seiten pro Klausur“ und lassen sich per Klick zwischen zwei Miniaturen setzen oder entfernen. Bei ungleich langen Klausuren erscheint ein Hinweis. Vorgabe-Bezeichnung „Klausur 1, 2, …“, nicht automatisch aus der Liste. | Reihenfolge im Stapel ist unbekannt; falsche automatische Zuordnung wäre schlimmer als keine. |
| Ein PDF pro Schüler | Bezeichnung aus dem Dateinamen; mit Pseudonymliste wird der längste passende Listeneintrag gewählt (Groß-/Kleinschreibung, Umlaute, Trennzeichen egal), sonst der Dateiname ohne Endung. | |
| Pseudonymliste | CSV (Semikolon, Tab oder Komma) oder XLSX; Spalte „Pseudonym“, sonst die erste Spalte. Vergebene Einträge werden in der Liste durchgestrichen und nicht mehr vorgeschlagen. Doppelte Bezeichnungen werden vor dem Import gemeldet. | |
| Seite teilen | Option je Import: obere und untere Hälfte mit 3 % Überlappung, damit keine Zeile zerschnitten wird. | Auftrag 4.3. |

## Meilenstein 4 – KI-Pipeline

| Thema | Entscheidung | Begründung |
|---|---|---|
| Strikte Trennung | Eigene Typen: `AbschreibAnfrage` entsteht nur aus Seitenbildern und `aufgabennummern()`; sie hat kein Feld für Texte aus dem Erwartungshorizont. `BewertAnfrage` hat nur Text, der Nachrichteninhalt ist ein String (Bilder technisch ausgeschlossen). Unit-Tests und der Fake-OpenRouter-Test prüfen jede gesendete Anfrage. | Auftrag 4.4. |
| Abschreiben | **Ein Aufruf pro Klausur** mit allen Seiten (beschriftet „Seite 2“ bzw. „Seite 2, obere Hälfte“). | Antworten gehen oft über Seitengrenzen; die Zuordnung zu Aufgaben klappt mit allen Seiten besser. |
| Bewerten | Ein Aufruf pro Aufgabe; das Modell bekommt Aufgabentext, Elemente mit element_id und max. BE, die vollständige Musterlösung, den Gleichwertigkeitshinweis und die Abschrift. Zweitmeinung genauso, mit dem Modell aus Slot 4. | |
| Antwortformat | `response_format: json_schema` (strict), wenn das Modell es laut Modellliste kann; sonst JSON aus dem Text (auch in ```json-Blöcken). Ungültige Antworten werden **einmal** wiederholt, danach ist der Schritt „Fehler“. | |
| Prüfung der Bewertung | Fehlt ein Element, ist die Antwort ungültig. Vorschläge über dem Maximum werden begrenzt, krumme Werte auf ganze (bzw. halbe) BE **abgerundet**; das steht als Hinweis beim Schritt. `haengt_an_unsicherer_stelle` setzt die Sicherheit immer auf „niedrig“. | Im Zweifel nicht zugunsten der KI. |
| Leere Antworten | Ohne Abschrift zu einer Aufgabe wird nichts gesendet: alle Elemente 0 BE, Sicherheit „niedrig“, Hinweis „Bitte auf dem Scan prüfen“. | Spart Kosten; die Lehrkraft prüft, ob das Abschreiben etwas übersehen hat. |
| Speicherung | Tabellen `schritte`, `abschriften` (mit KI-Fassung für das Änderungsprotokoll), `bewertungen` (KI-, Zweit- und finale BE) und `aufrufe` (Kostenprotokoll). Jeder Schritt wird sofort gespeichert. Beim nächsten Start werden „läuft“-Reste auf „offen“ gesetzt. | Fortsetzen nach Absturz. |
| Neu bewerten | Eine neue Erstbewertung setzt Bestätigungen der Lehrkraft für diese Aufgabe zurück. | Sonst stünde eine alte Bestätigung neben einem neuen Vorschlag. |
| Kosten | `usage.cost` aus der Antwort (Anfrage mit `usage.include`); fehlt der Wert, aus Tokens × Preisliste (in der App mit * markiert). Auch fehlgeschlagene und abgeschnittene Antworten werden verbucht. Das Protokoll bleibt erhalten, wenn eine Klausur gelöscht wird. Abgebrochene Anfragen: Kosten unbekannt, nicht verbucht. | |
| Kostenschätzung | Vor jedem Start, nur für noch offene Schritte. Ab drei echten Aufrufen einer Art gilt deren Durchschnitt (Spanne 0,75–1,4×), sonst Preisliste mit groben Tokenzahlen: 1 800 je Seitenbild, 650 Ausgabe je Seite, Denkaufwand ×1,5 bis ×5 (Spanne 0,5–2×). | |
| Budget | Vor jeder Anfrage: bisherige Kosten + geschätzte Kosten laufender Anfragen + diese Anfrage > Budget → Lauf hält an (laufende Anfragen werden fertig). Erhöhen und erneut starten macht weiter. | Auftrag 3. |
| Anhalten / Abbrechen | „Anhalten“ startet nichts Neues, laufende Anfragen enden normal. „Abbrechen“ beendet auch laufende Anfragen sofort; ihre Schritte bleiben „offen“. | Auftrag 7: „Pause/Abbrechen“. |
| Parallelität | Eine Grenze für alle Anfragen eines Laufs (Einstellung, Standard 3). Abschriften kommen zuerst an die Reihe, Bewertungen folgen, sobald die Abschrift einer Klausur da ist. | |
| Freigegebene Klausuren | Werden nie neu verarbeitet. | Freigabe ist endgültig, bis die Lehrkraft sie zurücknimmt (M5). |
| Prompt-Vorlagen | Vier Vorlagen (Abschreiben, Bewerten/Zweitmeinung, Feedback, KI-Hilfe) als `prompts/*.md` im **App-Ordner**, Editor unter „Einstellungen“ mit „Vorlage zurücksetzen“. Startfassungen wörtlich aus dem Auftrag, ergänzt um kurze Schema-Hinweise. Fehlende Platzhalter werden angezeigt. | Eine Vorlage für alle Projekte ist einfacher zu pflegen; projektbezogene Vorlagen ließen sich später ergänzen. |
| KI-Hilfe beim Import | Button bei Aufgaben mit Warnungen im Erwartungshorizont. Das Bewerten-Modell schlägt Elemente vor, die Lehrkraft übernimmt oder verwirft. Kosten werden im Projekt verbucht. | Auftrag 4.2. |
| Schwärzen aus | Hinweis auf der Seite „Verarbeitung“ und im Startdialog, nichts wird gesperrt. | Entscheidung zu M2. |

## Meilenstein 5 – Prüfansicht

| Thema | Entscheidung | Begründung |
|---|---|---|
| Aufbau | Drei Spalten: Seitenbild (Seitenwahl, Zoom mit Buttons oder Strg + Mausrad, Verschieben mit der Maus), Abschrift der gewählten Aufgabe, Bewertungselemente aller Aufgaben. Wählt man ein Element, springt das Seitenbild zur ersten Seite dieser Antwort. | Auftrag 4.5. |
| Tastatur | J/K nächstes/voriges Element, 0–9 setzt BE, Enter bestätigt und springt zum nächsten unbestätigten Element. Bei halben BE setzt Komma oder Punkt „+0,5“. In Eingabefeldern sind die Tasten aus. | Zifferntaste ändert nur, erst Enter bestätigt: so bleibt jede Bestätigung eine bewusste Entscheidung. |
| Unsicher | Ein Element gilt als unsicher bei Sicherheit „niedrig“, „hängt an unsicherer Stelle“, Abweichung zur Zweitmeinung ab 1 BE oder fehlendem KI-Vorschlag. Rot markiert; Filter „nur Unsicheres“. | |
| Ohne KI-Vorschlag | Die Lehrkraft kann jedes Element selbst bewerten, auch wenn die KI-Bewertung fehlgeschlagen ist. | Ein Fehler darf die Korrektur nicht blockieren. |
| Status | Erste Änderung setzt „in Prüfung“. Freigabe nur, wenn jedes Element des Erwartungshorizonts bestätigt ist. Freigegebene Klausuren sind gesperrt, bis die Freigabe zurückgenommen wird. | |
| Abschrift ändern | Wird beim Verlassen des Feldes gespeichert; die KI-Fassung bleibt erhalten. „Diese Aufgabe neu bewerten“ ruft nur das Bewerten-Modell (und ggf. die Zweitmeinung) für diese Aufgabe auf und setzt deren Bestätigungen zurück. Kosten werden normal verbucht. | |
| Protokoll | Jede Änderung (BE oder Bestätigung) wird mit KI-Vorschlag, altem und neuem Wert gespeichert und ist je Klausur einsehbar. Für die Statistik zählt „geändert“, wenn die finale BE vom KI-Vorschlag abweicht. | Auftrag 4.5, Statistik in M6. |
| Live-Anzeige | Summe aus finalen BE, sonst KI-Vorschlag; Prozent und NP bzw. Note nach dem Notenschlüssel des Erwartungshorizonts. | |
| Seitenbilder | Kommen als rohe Bytes über die Tauri-Schnittstelle (kein Dateizugriff aus der Oberfläche, kein Asset-Protokoll nötig). | Weniger freigegebene Pfade. |

## Meilenstein 6 – Feedback und Exporte

| Thema | Entscheidung | Begründung |
|---|---|---|
| Feedback | Slot 3, nur für freigegebene Klausuren. Das Modell bekommt Stufe, Erwartungshorizont der Aufgaben, finale BE mit Begründungen und die (ggf. korrigierte) Abschrift, aber weder Bilder noch Name oder Pseudonym. Schüler werden immer gesiezt, auch in der Sek I (Felix, 2026-12-06). Der Text ist frei bearbeitbar; „Neu erzeugen“ fragt vorher, weil eigene Änderungen verloren gehen. Kosten werden im Projekt verbucht, das Budget gilt. | Auftrag 4.6. |
| Nur Freigegebenes | Notenliste, Korrekturbögen, Rückmeldungen und Statistik enthalten nur freigegebene Klausuren und nur die finalen BE. Fehlende werden in der App und im Exportbericht genannt. | „Keine Note ohne meine Freigabe exportieren.“ |
| Kurzbegründung | Im Korrekturbogen steht die Begründung der KI nur, wenn die finale BE dem KI-Vorschlag entspricht. Hat die Lehrkraft geändert, bleibt das Feld leer. | Sonst stünde eine Begründung neben einer Punktzahl, zu der sie nicht passt. |
| Bewertungsraster | Aufgaben im AFB III bekommen im Korrekturbogen das ausgefüllte Raster (Element, max. BE, erreichte BE). | Auftrag. |
| Kopf | Wie im Erwartungshorizont, „Erwartungshorizont“ wird durch „Korrekturbogen“, „Rückmeldung“ bzw. „Statistik“ ersetzt. „Pseudonym:“, wenn das Projekt eine Pseudonymliste hat, sonst „Name:“ (die Bezeichnung ist dann frei gewählt). | Pseudonyme sind optional (Entscheidung zu M3). |
| Sammeldatei | `Korrekturboegen_{Projekt}.docx`, alle Bögen mit Seitenumbruch. | Ohne Umlaut, damit der Name überall funktioniert. |
| Dateinamen | Zeichen, die Windows nicht erlaubt (`\ / : * ? " < > \|`), werden entfernt, Leerzeichen zu `_`. Vorhandene Dateien gleichen Namens werden ersetzt. | |
| Notenliste | Excel mit den Blättern „Notenliste“ und „Statistik“, dazu CSV (Semikolon, UTF-8 mit BOM, Dezimalkomma), damit Excel sie direkt richtig öffnet. | Auftrag. |
| Schlechte Noten | Oberstufe: unter 5 NP. Sek I: Noten 5 und 6. Warnschwelle je Projekt (unter „Projekte“ → Bearbeiten), überschritten wird sie bei einem höheren Anteil. | Übliche Genehmigungsgrenze; die Schwelle selbst legt die Lehrkraft fest. |
| Kennzahlen | Durchschnitt, Median, Spannweite in NP (Oberstufe) bzw. Notenzahl ohne Tendenz (Sek I). Lösungsquote = erreichte BE / mögliche BE aller freigegebenen Klausuren. Die drei schwächsten Elemente nach Lösungsquote. „Geändert“ zählt Elemente, deren finale BE vom KI-Vorschlag abweicht. | |
| Notenspiegel in Word | Als Tabelle mit grau gefüllten Zellen statt als eingebettetes Diagramm. | Bleibt schwarz-weiß, druckt sauber und braucht kein Diagrammobjekt. |
| Exportordner | Frei wählbar, wird je Projekt auf diesem Rechner gemerkt. „Ordner öffnen“ öffnet ihn im Dateimanager. | |

## Automatische Namenserkennung (Dezember 2026)

| Thema | Entscheidung | Begründung |
|---|---|---|
| Klassenliste | CSV oder Excel. Spalten „Vorname“/„Nachname“ (auch „Name“ als Nachname), sonst eine Spalte „Name“ („Butzert, Maria“ oder „Maria Butzert“). Ohne Kopfzeile: zwei Textspalten = Nachname, Vorname; Nummernspalten werden übersprungen. Liegt nur lokal im Projekt (`kv: klassenliste`). | So exportieren die gängigen Schulverwaltungen. |
| Pseudonyme | Jeder Schüler bekommt beim Import ein Pseudonym: zuerst freie Einträge der Pseudonymliste, sonst zufällig aus „Adjektiv + Tier“ (über 700 Paare). Bei erneutem Import behalten bekannte Schüler Pseudonym und Zuordnung. | Zufällig, damit das Pseudonym nichts über die alphabetische Position verrät. |
| Namensfelder | Die Schwärzungsbereiche sind zugleich die Namensfelder. Neue Bereiche gelten ab Werk für **alle** Seiten. Ausgeschnitten wird aus dem ungeschwärzten Original (200 dpi, 1 % Rand), nur im Speicher. Ohne Bereich wird der obere Seitenrand (12 %) gelesen, aber nicht geschwärzt (Hinweis in der App). | Felix: Viele schreiben den Namen auf jede Seite. |
| Was an die KI geht | Ein Aufruf je Klausur an das Abschreiben-Modell mit **nur den Ausschnitten**, durchnummeriert. Keine Klassenliste, kein Klausurinhalt. Denkaufwand „niedrig“, Temperatur 0. Kosten werden als „namen“ protokolliert. Abschaltbar je Projekt; dann Zuordnung per Auswahl mit Anzeige der Ausschnitte. | Die Klassenliste mitzuschicken hätte alle Namen der Klasse preisgegeben. |
| Abgleich | Lokal, unscharf (Levenshtein): ganzer Name in beiden Reihenfolgen bis 1,0; „M. Butzert“ 0,9; „Maria B.“ 0,85; Initialen „MB“ (auch bei Doppelvornamen) 0,8; nur Nachname 0,7; nur Vorname 0,6. Punkte aller Seiten werden addiert. **Sicher**, wenn der beste Einzeltreffer ≥ 0,75 ist und der Zweitbeste unter 60 % der Summe liegt; sonst **bitte prüfen** mit Vorschlägen. Gleiche Initialen in der Klasse ergeben so automatisch „bitte prüfen“, ein ausgeschriebener Name auf einer Seite entscheidet. | Felix: Kürzel wie „MB“ sollen erkannt werden. |
| Konflikte und Seiten | Wird ein Schüler zwei Klausuren zugeordnet, stehen beide auf „doppelt zugeordnet“ (die Zuordnung per Hand gewinnt). Steht auf einer Seite deutlich ein anderer Name, erscheint „Seite falsch einsortiert?“. | |
| Bezeichnung | Gilt eine Zuordnung (sicher oder per Hand), wird die Bezeichnung der Klausur auf das Pseudonym gesetzt. | Die Bezeichnung geht ohnehin nie an die KI. |
| Abschriften | Nach dem Abschreiben werden ganze Namen aller Schüler der Klassenliste und der eigene Vorname lokal durch „[Name]“ ersetzt, bevor die Abschrift gespeichert und bewertet wird. Einzelne Nachnamen und Kürzel bleiben stehen. Das Abschreiben-Modell wird zusätzlich gebeten, den eigenen Namen nicht abzuschreiben. | „Kaufmann“ oder „AG“ sind in WR Fachbegriffe; Namen aus Fallbeispielen müssen erhalten bleiben. |
| Export | Neue Option „Klarnamen statt Pseudonymen“ (ab Werk an, sichtbar sobald eine Klausur zugeordnet ist). Gilt für Notenliste, Korrekturbögen, Rückmeldungen, Statistik und Dateinamen; das Feld heißt dann „Name:“. „Korrekturbogen öffnen“ in der Prüfansicht nutzt immer den Klarnamen. | Felix: Ergebnis automatisch mit Klarnamen. |
| Stapel-PDF | Die erkannten Namen trennen den Stapel noch **nicht** automatisch. | Möglicher nächster Schritt. |

## Bewertungsstrenge je Anforderungsbereich

| Thema | Entscheidung | Begründung |
|---|---|---|
| Regler | Je AFB fünf Stufen von „deutlich großzügiger“ bis „deutlich strenger“, Standard „normal“. Gilt für alle Projekte (App-Einstellung), einstellbar unter „Einstellungen“ und auf der Seite „Verarbeitung“. | Der Maßstab ist eine Gewohnheit der Lehrkraft, nicht der einzelnen Klausur. |
| Wirkung | Die KI bekommt im Nutzertext der Bewertung (nicht in der bearbeitbaren Vorlage) eine Anweisung je betroffenem AFB und vergibt die BE neu. Nichts wird pauschal hochgerechnet. Auch großzügig gilt: BE nur für Inhalte, die in der Abschrift stehen. | Fairer als ein Faktor, und jede BE bleibt begründet. |
| AFB der Elemente | Eigener AFB des Elements, sonst der einzige AFB der Aufgabe. Bei gemischten Aufgaben ohne Element-AFB ordnet die KI anhand der Anweisungen selbst zu. | |
| Maßstab-Beispiele | Ist eine Strenge verstellt, übernimmt die KI aus den Beispielen nur die Auslegung, die Strenge kommt aus dem Regler. | Die Beispiele können vor dem Verstellen entstanden sein. |
| Neu bewerten | „Neu bewerten“ je AFB setzt alle Aufgaben dieses AFB zurück, die die Lehrkraft noch nicht angefasst hat (keine BE, Bestätigung oder Bemerkung), in nicht freigegebenen Klausuren. Danach Kostenschätzung und Lauf wie gewohnt. | Eigene Korrekturen gehen nie verloren. |
| Anzeige | Lösungsquote je Aufgabe zeigt den AFB („1a · AFB I“), in der Prüfansicht, der Statistik und den Exporten. | Wunsch Felix. |
