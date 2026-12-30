# Tests für Upgrade, Wiederherstellung und Last

Alles läuft auf diesem Rechner mit eigenen Ordnern im Temp-Verzeichnis, erfundenen Tokens und
einem nachgemachten Discord. Keine Verbindung geht nach draußen, kein Port von 9090 oder 9091
wird benutzt.

```sh
cargo test --offline --locked --test upgrade --test recovery --test load
```

| Datei | Prüft |
| --- | --- |
| `upgrade.rs` | Datenbanken jeder früheren Fassung im echten alten Aufbau: Umbau ohne Verlust, Anmeldung und Rechte danach, Rückkehr mit `backups/discord-bmi-vor-update.db`, Abbruch mitten im Umbau, Update nach einem Absturz |
| `recovery.rs` | Neue Installation aus der verschlüsselten Sicherung mit dem echten Befehl `wiederherstellen`, falscher Schlüssel und kaputte Datei, Sicherung einer älteren Version, tägliche Kopie allein |
| `logins.rs` | YouTube-Anmeldungen im Konto: Hochladen, Zuweisen, Rechte, Löschen mit dem Konto |
| `load.rs` | Leute mit verschiedenen Rechten zugleich, Lastprobe, Dauertest |

## Last

```sh
BMI_TEST_BOTS=200 BMI_TEST_USERS=40 BMI_TEST_ROUNDS=20 \
  cargo test --offline --locked --release --test load many_people -- --nocapture
```

| Variable | Üblich | Bedeutung |
| --- | --- | --- |
| `BMI_TEST_BOTS` | 50 | simulierte Bots |
| `BMI_TEST_USERS` | 12 | Benutzer, die eine Hälfte darf nur lesen, die andere auch ändern |
| `BMI_TEST_ROUNDS` | 5 | Durchgänge je Benutzer mit je neun Anfragen |
| `BMI_TEST_SLOWEST_MS` | 10000 | so lange darf die langsamste Antwort dauern |

## Dauertest

Er läuft nur mit `--ignored`. Eine Kurzfassung von sechs Sekunden ist bei jedem Testlauf dabei,
sie prüft den Ablauf, aber nicht den Speicher.

```sh
BMI_TEST_SECONDS=28800 BMI_TEST_CSV=/tmp/dauertest.csv \
  cargo test --offline --locked --release --test load endurance -- --ignored --nocapture
```

In PowerShell stehen die Variablen davor: `$env:BMI_TEST_SECONDS = "28800"`.

| Variable | Üblich | Bedeutung |
| --- | --- | --- |
| `BMI_TEST_SECONDS` | 600 | Dauer, mindestens 60 |
| `BMI_TEST_BOTS` | 50 | Bots insgesamt |
| `BMI_TEST_REAL` | 3 | davon so viele über das echte Protokoll mit dem nachgemachten Discord |
| `BMI_TEST_USERS` | 12 | Benutzer mit Pausen wie im Alltag |
| `BMI_TEST_MEMORY_MB` | 64 | so viele MB darf der Speicher nach dem Warmlaufen wachsen |
| `BMI_TEST_CSV` | | Datei für alle Messwerte, sie wird überschrieben |

Verglichen werden die mittleren Werte aus dem zweiten und dem letzten Viertel. Protokolle,
Verlauf und Messwerte füllen sich erst bis zu ihrer Grenze, ein kurzer Lauf zeigt deshalb eher
Wachstum als ein langer. Gemessen wird das ganze Testprogramm, samt Benutzern und nachgemachtem
Discord. Für eine Aussage vor einer Veröffentlichung sollte er über Nacht laufen.

## Neue Fassung der Datenbank

Steigt `VERSION` in `src/state.rs`, kommt der neue Aufbau ans Ende von `common/schemas.sql`, eine
Zeile in `PARTS` und etwas Inhalt in `contents` in `common/old.rs`, und `LATEST` steigt mit.
Vorhandene Stücke bleiben, wie sie sind.

## Abnahme vor 1.0.0

- [ ] Auf einem Testserver mit Discord die Wiedergabe nach einem Verbindungsabbruch, das Ende der Warteschlange bei ausgeschaltetem Autoplay und die DJ-Rechte mit mehreren Konten prüfen.
- [ ] Die Bildkarten auf macOS mit FFmpeg und dem Filter `drawtext` testen.
- [ ] Die alte Version mit einer Kopie der Sicherung vor dem Update in einer getrennten Umgebung starten und die Einstellungen vergleichen.
- [ ] Den Lasttest über Nacht durchführen und Speicher sowie Antwortzeiten auswerten.
- [ ] Zwei Wochen Betrieb mit dokumentierten Ausfällen und Wiederanläufen auswerten.
- [ ] Den zweiten Faktor für das Betreiberkonto prüfen und die Ersatzcodes getrennt aufbewahren.
- [ ] Eine unabhängige Sicherheitsprüfung und eine sprachliche Prüfung durch Muttersprachler abschließen.
- [ ] Nach Freigabe den erfolgreichen Build auf `main` für genau den zu veröffentlichenden Commit prüfen.
