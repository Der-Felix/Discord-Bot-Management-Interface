# Backend

Rust-Server (Axum, Tokio, serenity, songbird), der mehrere Discord-Bots verwaltet und die Oberfläche aus `web/` ausliefert. Er lauscht nur auf `127.0.0.1:9090`.

## Bauen und starten

Linux (Debian/Ubuntu; Rust über [rustup](https://rustup.rs)):

```sh
sudo apt install build-essential cmake pkg-config ffmpeg yt-dlp
cargo build --release --locked
./target/release/bot-manager
```

Windows (PowerShell; braucht die Visual Studio Build Tools mit C++). `cmake` muss im `PATH` sein, sonst bricht der Build bei `libopus_sys` ab. Die Build Tools bringen es mit:

```powershell
$env:PATH += ";C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
cargo build --release --locked
.\target\release\bot-manager.exe
```

Danach <http://127.0.0.1:9090> öffnen. `Strg+C` (unter Linux auch `SIGTERM`) trennt alle Bots und beendet den Server. Die Dateien aus `web/` sind einkompiliert: Nach Änderungen neu bauen.

Tests:

```sh
cargo test                        # ohne Netzwerk
cargo test -- --include-ignored   # fragt zusätzlich Discord (mit erfundenem Token) und example.com ab
cargo clippy --all-targets
```

### Browser-Test

Setze `BMI_BROWSER` auf die ausführbare Datei von Edge oder Chromium und starte `cargo test --locked --test browser -- --ignored --nocapture`. Der Test verwendet ein temporäres Browserprofil und ein eigenes Dashboard im Speicher auf einem freien lokalen Port. Er legt ein Testkonto und einen Bot ohne Token an. Er prüft die Navigation, Suche, App-Symbole, Abmeldung und erneute Anmeldung bei 390, 820 und 1440 Pixeln Breite. Die Screenshots liegen in `target/browser/`. Der Windows-Build führt diesen Test automatisch aus.

## Server und automatische Builds

`deploy/` enthält den systemd-Dienst, das Installationsskript und den täglichen Abruf von `yt-dlp` mit Prüfsumme. `Dockerfile` und `compose.yaml` bauen denselben Aufbau als Container. `install.sh` ruft `harden.sh` auf, das unter Debian und Ubuntu Sicherheitsupdates und eine Firewall einschaltet. `install.sh --domain` und das Compose-Profil `https` stellen Caddy davor, `deploy/checkmk` enthält die Skripte für Checkmk. `.github/workflows/build.yml` prüft jeden Stand auf Linux (x86-64, ARM), Windows und macOS (Apple-Chip, Intel), installiert den Dienst zur Probe, liest ihn mit einem echten Checkmk-Server aus und legt die Archive ab. Ein Tag wie `v1.2.3` veröffentlicht sie, sobald Linux, Windows und Docker fertig sind. Der Job `release-docker` stellt danach die geprüften Images für amd64 und arm64 als `1.2.3`, `1.2`, `1` und `latest` bereit. `.github/workflows/image.yml` baut das neueste Image jeden Montag neu und übernimmt das Programm darin unverändert, neu sind `yt-dlp`, FFmpeg und Debian. GitHub schaltet solche Zeitpläne ab, wenn im Repository 60 Tage nichts passiert. Die Archive für macOS trägt der Job `release-macos` nach. Bekommt GitHub keinen Mac, startest du den Lauf mit „Re-run failed jobs“ neu, das Release bleibt dabei stehen. `cargo deny check advisories bans sources` prüft die Pakete, Ausnahmen stehen mit Grund in `deny.toml`.

## API

### Kompatibilität in 1.x

Für die hier dokumentierten HTTP-Aufrufe bleiben innerhalb von 1.x die Pfade, Methoden, Bedeutungen und Datentypen der Pflichtfelder stabil. Neue optionale Felder können hinzukommen. Lies nur die Felder, die du brauchst, und ignoriere unbekannte Felder in Antworten. Werte den HTTP-Status aus, keine übersetzten Meldungstexte. Verwende die Bot-ID aus der Antwort auf `POST /api/bots` oder aus `GET /api/bots`, auch wenn der Bot umbenannt wird.

Eine strengere Rechteprüfung, Eingabeprüfung oder erneute Anmeldung kann auch in einem Fehlerkorrektur-Update nötig werden. Sicherheitsrelevante Änderungen stehen im Änderungsprotokoll. Die Version der laufenden Anwendung liefert `GET /api/version` im Feld `own` nach der Anmeldung. Das Datenbankschema, die HTML-Struktur und interne Funktionen der Weboberfläche gehören nicht zur öffentlichen API.

### Anmeldung und Rechte

Das Systemcenter ist auf Admins beschränkt. `GET /api/center` liefert unter anderem `program`, `tools`, `database`, `storage`, `backup`, `bots` und `flaws`. Die Prüfung der Datenbank und die Ermittlung der Werkzeugversionen dürfen bis zu zehn Minuten alt sein. `POST /api/center` verkürzt das Intervall auf 30 Sekunden. Bei `database.intact: null` ist die Prüfung ergebnislos geblieben. Eine fehlende Messung bedeutet keine Entwarnung.

`GET /api/center/report` erzeugt einen Bericht mit nummerierten Bots, Versionsnummern, aggregierten Fehlerkategorien und Messwerten. Er enthält keine Namen, IDs, Adressen oder freien Meldungstexte. Das Dashboard zeigt ihn vor dem Kopieren oder Speichern an. Der Bericht wird nicht automatisch verschickt.

Jede Anfrage prüft Sitzung und Recht. `401` heißt nicht angemeldet, `403` angemeldet, aber ohne das nötige Recht. Einen Bot ohne jede Freigabe meldet der Server als `404`. `428` heißt: Das Gerät muss sich erst über `/api/confirm` ausweisen, weil die letzte Bestätigung älter als zehn Minuten ist. Das gilt für alles unter `users`, `groups`, `invites`, `limits`, `mailer`, `watchers`, `passkeys`, `contact`, `name` und `discord` (ohne `start` und `enter`) sowie für Token, API-Schlüssel, Webhook, Freigaben und Löschen eines Bots. `429` heißt zu viele Anfragen, `400` auch eine Adresse mit `..` oder `\`. `GET` unter `/api/bots/{id}` braucht „Ansehen“, alles andere „Verwalten“. `token`, `ai-key`, `rights`, `guests`, `uptime/public`, `uptime/webhook` und das Löschen brauchen „Besitzer“. Gäste, also Leute mit Discord-Anmeldung, erreichen nur `GET /api/bots`, `POST /api/logout` und unter `/servers/{server}` die Wege `settings`, `filters`, `feeds` und `music`.

`GET /api/music/sources` liefert die globalen HTTPS-Ordner als JSON-Array. `PUT /api/music/sources` ersetzt die Liste mit bis zu 32 Ordnern. Mit `yt-dlp` ist die Liste für Downloads nicht nötig (siehe README). Der Server validiert die Einträge und ersetzt die Konfigurationsdatei im Musikordner atomar.

### Musikeinstellungen ab 1.0.0

`PUT /api/bots/{id}/servers/{server}/settings/music` erwartet den vollständigen Stand mit `djs` (bis zu zehn verschiedene Rollen-IDs als Zeichenketten), `rights` (pro Aktion `everyone`, `dj` oder `team`), `standard` (null oder ein Objekt mit `volume`, `bass`, `treble` und `effect`), `autoplay`, `home` und `link`. Lade nach dem Update offene Tabs neu. Eine leere Rollenliste gibt allen die DJ-Rechte.

### Musik-Anmeldung ab 0.16.0

Für `/api/music/cookies` brauchst du Adminrechte. Für `/api/bots/{id}/music/cookies` und `/api/bots/{id}/servers/{server}/music/cookies` brauchst du Besitzerrechte am Bot. Der Server muss diesem Bot bekannt sein. Gäste sind ausgeschlossen.

- `GET` liefert `saved` als Unix-Zeit in Sekunden oder `null`. Beim Bot und beim Server nennt `source` die gültige Ebene (`server`, `bot`, `global` oder `none`). Inhalte werden nie ausgegeben.
- `POST` mit `{}` gibt eine einmalige Aufgabe für diese Sitzung und diesen Pfad aus. Sie gilt zwei Minuten. `web/upload.js` verschlüsselt damit eine manuell gewählte Datei im Netscape-Format bis 512 KiB. `PUT` akzeptiert ausschließlich den verschlüsselten JSON-Umschlag. Der frühere Klartext-Upload entfällt. `DELETE` entfernt nur die gewählte Ebene. Für alle drei Methoden kann eine erneute Bestätigung mit Status 428 erforderlich sein.
- Ein Server verwendet seine eigenen Cookies, andernfalls die des Bots oder zuletzt die globalen. Die Anmeldung und der Zwischenspeicher liegen je nach Bereich im Musikordner, unter `.bots/{uuid}` oder unter `.bots/{uuid}/{server}`. Ein nicht entschlüsselbarer Eintrag wechselt nicht auf ein anderes Konto.

### YouTube-Anmeldungen im Konto ab 1.1.0

Jedes Konto verwaltet unter `/api/logins` seine eigenen Anmeldungen. Fremde beantwortet der Server mit 404, auch bei Admins. Änderungen verlangen eine frische Bestätigung (Status 428).

- `GET /api/logins` liefert `logins` mit `{id, name, created, saved, used, ok?, bad?}` und `places` mit `{bot, server, login?, foreign?, ok?, bad?}`. `places` nennt nur Bots mit Besitzerrechten, `bot: null` steht für alle Bots und erscheint nur bei Admins. `login` steht nur bei eigenen Anmeldungen, bei anderen `foreign: true`. Fehlt beides, liegt die Datei direkt dort. `ok` ist die letzte Bestätigung durch YouTube, `bad` ist `{since, why}` mit `why` aus `expired` und `refused`.
- `POST /api/logins` gibt eine Aufgabe für das Hochladen aus, `PUT /api/logins` mit `{name, file}` legt die Anmeldung an und antwortet mit `{id}`. `file` ist der Umschlag aus `web/upload.js`. Ein Konto kann höchstens 20 haben.
- `POST /api/logins/{login}` und `PUT /api/logins/{login}` mit `{name?, file?}` ändern Namen oder Datei. `DELETE /api/logins/{login}` löscht sie samt allen Zuweisungen.
- `PUT /api/logins/{login}/places` mit `{bot, server, on}` weist sie zu oder nimmt sie weg. Zuweisen braucht Besitzerrechte am Bot, ohne `bot` Adminrechte. Wegnehmen geht immer.
- `POST /api/logins/{login}/test` und `POST …/music/cookies/test` prüfen eine Anmeldung bei YouTube. `result` ist `good`, `expired`, `refused`, `missing` (keine YouTube-Anmeldung in der Datei), `tool` (`yt-dlp` fehlt) oder `unknown`. Es laufen höchstens zwei Prüfungen gleichzeitig.

`GET …/music/cookies` nennt zusätzlich `login`, `foreign`, `ok` und `bad` der gültigen Anmeldung, wenn es etwas zu sagen gibt. Die Dateien liegen verschlüsselt im Musikordner unter `.logins/{uuid}`. An der zugewiesenen Stelle steht nur ein Verweis in `cookies.login`.

Fehler haben immer die Form `{"error": "…"}` mit deutschem Text.

### Dashboard ab 0.15.0

Eine angemeldete Sitzung enthält auch `profile`. Die Kennung für lokale Einstellungen bleibt beim Umbenennen gleich und berechtigt zu keiner Anfrage. In `GET /api/users` ergänzt `shares` die direkten Freigaben als Zuordnung von Konto zu Bot und Stufe. Admins sehen alle, andere Verwalter die eigenen und die ihrer eigenen Bots. Die Vorschau im Dashboard berücksichtigt außerdem Gruppen und kennzeichnet unvollständige Angaben.

| Anfrage | Inhalt |
|---|---|
| `GET /api/metrics/{span}`, `GET /api/bots/{id}/metrics/{span}` | Zeiträume `1h`, `6h`, `24h`, `7d`, `30d`. Für sichtbare Bots gibt es Anzahl der Befehle und Laufzeiten, ab Verwalten auch Befehlsnamen. `server` ist ohne das Recht zur Auslastung leer (`null`). Die Wochentage zählen ab Montag in deutscher Zeit über 7 bzw. 28 Tage. |
| `GET /api/bots/{id}/configs` | Ab Verwalten. Bis zu 30 Fassungen von Name, Modulen und Regeln, neueste zuerst, mit Nummer, Zeitpunkt und Anlass. |
| `POST /api/configs/preview` | `{bots: [id], change}` für 1 bis 100 verschiedene Bots. `change` enthält Name (`name`), Regeln (`rules`) oder eine Modulauswahl. `modules` ersetzt alle, alternativ ändern `add` und `remove` nur einzelne Module. Die Antwort nennt für jedes Ziel den Stand vor und nach der Änderung, die bekannten Server, eine mögliche Neuverbindung und die Prüfzahl `tag`. |
| `POST /api/configs/apply` | `{bots: [{id, tag}], change, why}` mit `restore`, `copy` oder `shared`. Erfordert für jeden Bot Verwalten und eine passende Vorschau. Die Antwort `results` enthält den einzelnen Stand je Bot. Änderungen anderer Bots bleiben bei einem Fehler erhalten. |

Wartungen nehmen bei `POST /api/bots/{id}/uptime/incidents` zusätzlich `starts` und `ends` in Unix-Sekunden an. Ein angegebener Beginn braucht ein Ende. Ohne Beginn startet die Wartung sofort. Geplante Wartungen stehen in `planned`, laufende in `incidents` mit `ends`, abgeschlossene mit `ended`. Der Aufruf von `/end` vor Beginn sagt die Wartung ab. Die Messung läuft weiter.

### Weitere Anfragen

| Anfrage | Erfolg | Fehler |
|---|---|---|
| `GET /api/session` | `200`, angemeldet `{signed_in, name, admin, bots, users, history, must, short, length, load, tastes, passkeys}`, sonst `{signed_in, accounts, local, passkeys, mail, discord}`. Bei Gästen steht zusätzlich `guest: true`. `must`: Zuerst fehlt noch ein zweiter Faktor. `short`: Das Passwort ist kürzer als die Regel (`length`) und muss zuerst ersetzt werden. `load`: darf die Auslastung sehen. `tastes`: eigene Einstellungen | |
| `POST /api/setup` mit `{name, password}` | `204`, erstes Konto, setzt das Cookie | `400` Eingabe oder schon ein Konto vorhanden, `403` über die eigene Domain |
| `POST /api/login` mit `{name, password, code?}` | `204`, setzt das Cookie. `202` mit `{second: true}`: Passwort richtig, der Code fehlt noch | `401` falsch, `429` zu viele Versuche |
| `POST /api/join` mit `{token, name?, password}` | `204`, löst einen Link ein und setzt das Cookie. Ohne `name` bekommt ein vorhandenes Konto ein neues Passwort. Hat es einen zweiten Faktor, gibt es kein Cookie | `400` Eingabe, Name vergeben oder Link ungültig |
| `PUT /api/name` mit `{name}` | `204` | `400` |
| `PUT /api/password` mit `{old, new}` | `204`, neues Cookie, alle anderen Sitzungen des Kontos enden | `400` Länge oder altes Passwort falsch, `429` |
| `POST /api/logout`, `POST /api/logout-all` | `204`, löscht das Cookie | |
| `GET /api/second` | `200`, `{active, spares, required}` | |
| `POST /api/second` mit `{password}` | `200`, neuer Schlüssel `{secret, uri, qr}`, gilt erst nach der Bestätigung | `400`, `429` |
| `PUT /api/second` mit `{code}` | `200`, eingeschaltet, zehn Ersatzcodes | `400` Code falsch |
| `POST /api/second/off`, `POST /api/second/spares` mit `{password, code}` | ausgeschaltet oder neue Ersatzcodes | `400`, `429` |
| `DELETE /api/users/{konto}/second` (Admin) | `204`, entfernt den zweiten Faktor | `400` eigenes Konto, `404` |
| `POST /api/confirm` mit `{password, code?}`, `POST /api/confirm/passkey` | `204`, weist das Gerät für zehn Minuten aus | `400`, `429` |
| `POST /api/passkey/start`, `POST /api/passkey/enter` | Aufgabe für den Browser, dann `204` mit Cookie | `400` abgelehnt |
| `POST /api/discord/start` | `200`, Adresse der Anmeldung bei Discord, setzt ein Cookie für zehn Minuten | `404` nicht eingerichtet, `429` |
| `POST /api/discord/enter` mit `{code, state}` | `204`, meldet einen Gast an | `400` abgelaufen oder fremder Vorgang, `403` kein passender Server oder ohne Zwei-Faktor-Anmeldung, `502` Discord antwortet nicht |
| `GET`, `PUT`, `DELETE /api/discord` (Admin), `PUT` mit `{client, secret?, second}` | Anwendung für die Anmeldung mit Discord. `GET` nennt auch die Adresse für „Redirects“, nie das Secret | `400` von Discord abgelehnt, `502` |
| `GET /api/passkeys`, `GET /api/passkeys/new`, `POST /api/passkeys`, `DELETE /api/passkeys/{id}` | eigene Passkeys | `400`, `404` |
| `GET /api/seats`, `DELETE /api/seats/{id}` | angemeldete Geräte des Kontos mit IP-Adresse | `404` |
| `PUT /api/tastes/{look, boards, map}` | `204`, eigene Einstellungen: Effekt und Startseite, Dashboards, Plätze auf der Bot-Map. Zusammen höchstens 128 KiB | `400`, `404` |
| `GET /api/system` | `200`, Auslastung von Prozessor, Arbeitsspeicher und Festplatte, dazu der Verlauf von 30 Minuten. Für Admins, für andere nur mit der Regel `load` | `403` |
| `GET /api/trouble` | `200`, die neuesten 100 Warnungen und Fehler der Bots, die das Konto verwalten darf, je mit `bot` | |
| `GET /api/activity` | `200`, die neuesten Einträge aller Bots, die das Konto verwalten darf, je mit `bot` | |
| `GET /api/version` | Laufende Version `own` und die Änderungen je Version. Für Admins dazu `release` mit der neuesten Version, ihren Neuerungen `news` und der Art der Installation `setup` | |
| `GET /api/safety` (Admin) | Laufende und neueste Version und die Liste des Sicherheitschecks je mit `state` (`good`, `note`, `bad`), `title`, `text`, `help?` | |
| `POST /api/safety` (Admin) | Sieht sofort bei GitHub nach einer neuen Version, höchstens einmal in der Minute | `502` GitHub antwortet nicht |
| `PUT /api/safety` (Admin) `{on}` | Tägliche Suche nach neuen Versionen an oder aus | |
| `GET`, `PUT`, `DELETE /api/door` (Admin), `PUT` mit `{mode, address, status, port, redirect, strict, chain?, key?}` | Zugang von außen: `off`, `proxy` oder `own` mit eigenem Zertifikat (PEM). `GET` nennt Ablauf, Namen und Prüfsumme, nie den Schlüssel. `DELETE` löscht das Zertifikat | `400` passt nicht zusammen, abgelaufen oder Port belegt, `403` |
| `GET /api/outside`, `GET /api/outside/feeds/{id}` | was ohne Anmeldung zu sehen ist: Adresse der Statusseite, öffentliche Bots, Feeds und Rechtstexte; die Beiträge eines Feeds | `404` |
| `GET`, `PUT /api/front` `{front}` (Admin) | was Besucher ohne Anmeldung unter `/` sehen: `login`, `about` oder `bots`. Nur bei `bots` antworten auch `/status.json`, `/bot/{id}` und `/bild/{id}` am Dashboard | `400`, `403` |
| `GET /api/feeds`, `POST /api/feeds`, `PUT` und `DELETE /api/feeds/{id}`, dazu `/posts` und `/posts/{id}` (Admin) | eigene RSS-Feeds und ihre Beiträge. Öffentlich stehen sie auf dem Port der Statusseite unter `/feed/{slug}.xml` | `400`, `403`, `404` |
| `GET`, `PUT`, `DELETE /api/contact`, `POST /api/contact/confirm`, `PUT /api/contact/alerts` | eigene Mailadresse und Warnungen | `400` |
| `POST /api/forgot` mit `{name}` | `202`, immer gleich, auch ohne passendes Konto | `429` |
| `PUT /api/limits` (Admin) mit `{second, idle, inactive, leaked, length, load}` | `204`, Regeln für alle: zweiter Faktor, Stunden ohne Benutzung, Tage ohne Anmeldung, Abgleich mit Datenlecks, Mindestlänge der Passwörter (12 bis 64), Auslastung für alle | `400` |
| `GET`, `POST /api/groups`, `PUT`, `DELETE /api/groups/{id}` | Gruppen `{name, note, bots, users, history, rights}`; ändern nur Admins | `400`, `404` |
| `GET`, `PUT`, `DELETE /api/mailer` (Admin) | Mailserver; `PUT` verschickt erst eine Testmail an `to` | `400` |
| `GET`, `POST /api/watchers`, `DELETE /api/watchers/{id}` (Admin) | Schlüssel für die Überwachung | `400`, `404` |
| `GET /api/monitoring/checkmk` mit `Authorization: Bearer bmi_…` | `200`, Text für Checkmk | `401` |
| `GET /api/users` (Verwalter) | `200`, `{me, users, invites, groups, limits, mail, most_bots, second}` | |
| `PUT /api/users/{konto}` (Verwalter) mit `{admin, bots, groups, disabled, expires}` | `204` | `400` letzter Admin, `403` mehr als eigene Rechte, `404` |
| `DELETE /api/users/{konto}` (Admin) | `204` | `400` eigenes Konto, `404` |
| `POST /api/users/{konto}/password` (Admin) | `200`, `{link, local}`, das alte Passwort gilt nicht mehr | `400` eigenes Konto, `404` |
| `POST /api/invites` (Verwalter) mit `{admin, bots, groups?, hours?, uses?, days?, mail?}` | `200`, `{link, local}`, mit `mail` stattdessen `{mailed}` | `400`, `403` |
| `DELETE /api/invites/{id}` (Verwalter) | `204` | `404` |
| `GET /api/history` (Recht „Verlauf“) | `200`, die letzten 200 Änderungen `{at, who, bot, what, source}` | |
| `GET /api/bots/{id}/uptime` | `200`, `{details, link, all, local}`; `details` enthält `state`, `uptime`, `days` (90 Tage), `outages`, `incidents`, `shown`, `hook` und `hook_error` | `404` |
| `PUT /api/bots/{id}/uptime/public` (Besitzer) mit `{shown, extras?, about?}`; `extras` enthält `picture`, `servers`, `members`, `since`, `latency`, `commands`, `modules`, `invite` oder `song`. Was fehlt, bleibt | `200`, wie `GET`, dort stehen auch `extras` und `about` | `400`, `404`, `422` |
| `PUT /api/bots/{id}/uptime/webhook` (Besitzer) mit `{url}`, leer schaltet ab | `200`, wie `GET`, nach einer Testnachricht | `400` keine Webhook-Adresse oder von Discord abgelehnt, `404` |
| `POST /api/bots/{id}/uptime/incidents` mit `{kind, title, text?}`, `kind` ist `issue` oder `maintenance` | `200`, wie `GET` | `400`, `404` |
| `POST /api/bots/{id}/uptime/incidents/{nummer}/end`, `DELETE` ohne `/end` | `200`, wie `GET` | `404` |
| `GET /api/bots/{id}/rights` | `200`, `[{name, level}]` | `404` |
| `PUT /api/bots/{id}/rights` mit `{name, level}`, `null` beendet die Freigabe | `200`, wie `GET` | `400` Name unbekannt oder Besitz ohne Admin geändert, `404` |
| `GET`, `PUT /api/bots/{id}/guests` (Besitzer), `PUT` mit `{open}` | `200`, `{open, possible}`, Freigabe für Serververwalter | `404` |
| `GET /api/bots` | `200`, Array der sichtbaren Bots, je mit `level` (`view`, `edit`, `owner`, bei Gästen `guest`). `304` ohne Inhalt, wenn `If-None-Match` das letzte `ETag` nennt | |
| `POST /api/bots` mit `{name, token?, modules?, rules?}` | `201`, Bot (gestoppt) | `400` Eingabe oder kein eigener Bot mehr erlaubt, `409` Token schon vergeben oder 1000 Bots je Prozess erreicht, `413` über 64 KiB, `415` kein JSON-Content-Type, `422` falsche Feldtypen |
| `PUT /api/bots/{id}` mit `{name, modules, rules}` | `200`, Bot | `400`, `404`, `413`, `415` wie oben, `422` falsche, fehlende oder unbekannte Felder (auch `token`) |
| `PUT /api/bots/{id}/token` mit `{token}` | `200`, Bot (gestoppt) | `400` Format, `404`, `409` Bot läuft noch oder Token schon vergeben, `413`, `415`, `422` wie oben |
| `PUT /api/bots/{id}/ai-key` mit `{key}`, leer entfernt ihn | `200`, Bot | `400` Format, `404`, `413`, `415`, `422` wie oben |
| `PUT /api/bots/{id}/presence` mit `{status, lines, every, song}` | `200`, Bot | `400` Text, Link oder Sekunden ungültig, `404`, `413`, `415`, `422` wie oben |
| `GET /api/bots/{id}/log` (ab Verwalten) | `200`, `{entries, detailed}`; ein Eintrag hat `id`, `at` (ms), `level` (`debug`, `info`, `warn`, `error`), `area`, `text`, `times` und wahlweise `server` und `took` (ms). `detailed` ist das Ende der ausführlichen Aufzeichnung in Sekunden oder `null` | `404` |
| `PUT /api/bots/{id}/log` mit `{minutes}`, 0 bis 60 | `200`, wie `GET`; 0 schaltet die ausführliche Aufzeichnung aus | `400`, `404`, `422` |
| `DELETE /api/bots/{id}/log` | `204` | `404` |
| `POST /api/bots/{id}/check` (ab Verwalten) | `200`, Liste aus `{state, title, text, help?}`, `state` ist `good`, `note` oder `bad` | `404`, `409` kein Token, `429` drei Prüfungen laufen schon, `502` |
| `GET /api/log` (Admin) | `200`, Meldungen des Programms ohne Bot | `403` |
| `GET /api/bots/{id}/profile` | `200`, `{username, avatar, banner, about}` | `404`, `409` kein Token, `502` Discord lehnt ab oder antwortet nicht |
| `PUT /api/bots/{id}/profile` mit `{username?, about?, avatar?, banner?}` | `200`, Bot | `400` Name, Text oder Bild ungültig, `404`, `409`, `413` über 24 MiB, `422`, `502` |
| `GET /api/bots/{id}/servers/{server}/profile` | `200`, `{nick, avatar, banner}` | `404` Bot oder Server unbekannt, `409`, `502` |
| `PUT /api/bots/{id}/servers/{server}/profile` mit `{nick?, avatar?, banner?}` | `200`, wie `GET` | `400`, `404`, `409`, `413`, `422`, `502` |
| `POST /api/bots/{id}/start` | `200`, Bot | `404`, `409` kein Token hinterlegt |
| `POST /api/bots/{id}/stop` | `200`, Bot | `404` |
| `DELETE /api/bots/{id}` | `204`, leer | `404` |
| `GET /api/bots/{id}/servers/{server}/settings` | `200`, `{places, settings}` | `404` Bot oder Server unbekannt, `409` kein Token, `502` Discord lehnt ab oder antwortet nicht |
| `PUT /api/bots/{id}/servers/{server}/settings/{module}` für alle Module aus `FORMS` in `src/discord/settings.rs` | `200`, alle Einstellungen | `400` Kanal, Rolle oder Text ungültig, `404`, `409`, `502` |
| `GET /api/bots/{id}/servers/{server}/filters` | `200`, aktive AutoMod-Filter, direkt von Discord | `404`, `409`, `502` |
| `GET /api/bots/{id}/servers/{server}/music` | `200`, laufender Titel mit `source.site` und `source.login` (server, bot, global, none oder null), Warteschlange, Klang, Sprachkanäle, `reconnecting`, `recent` und `playlists` des Servers | `404`, `409` nicht verbunden |
| `POST /api/bots/{id}/servers/{server}/music` mit `{action, …}` | `200`, wie `GET`. Aktionen `pause`, `resume`, `skip`, `stop`, `shuffle`, `autoplay`, `loop`, `seek`, `remove`, `sound`, `play`, `recent` (number, title, channel?), `forget` (Verlauf leeren), `list` (name, channel?), `keep` (name), `drop` (name) | `400`, `404`, `409`, `422` |
| `GET /api/bots/{id}/servers/{server}/queue` (Besitzer) | `200`, `{links, start, shown, local}`, je Link `{id, name, level, listed, ends}` | |
| `POST /api/bots/{id}/servers/{server}/queue` (Besitzer) mit `{name, level, days, listed?}`, `level` ist `look`, `wish` oder `steer` | `200`, wie `GET`, dazu einmalig `key` | `400`, `404`, `422` |
| `DELETE /api/bots/{id}/servers/{server}/queue/{link}` (Besitzer) | `200`, wie `GET` | `404` |
| `GET /queue.json` auf dem Port der Statusseite, Schlüssel in `x-bmi-queue` | `200`, `{bot, name, level, ends, connected, now, queue, waiting}` | `404` Link ungültig, `409` nicht verbunden, `429` |
| `POST /queue.json` ebenda mit `{action, …}`: `play` ab `wish`, dazu `pause`, `resume`, `skip`, `shuffle`, `remove` mit `steer` | `200`, wie `GET` | `400`, `403`, `404`, `409`, `413`, `422`, `429` |
| `POST /api/bots/{id}/servers/{server}/feeds` mit `{kind, source, channel, role}` | `200`, alle Einstellungen | `400` Quelle, Kanal oder Rolle ungültig, `404`, `409`, `422`, `502` |
| `DELETE /api/bots/{id}/servers/{server}/feeds/{nummer}` | `200`, alle Einstellungen | `404` |
| `GET /api/bots/{id}/servers/{server}/sounds` | `200`, Array der Soundnamen | `404` Bot oder Server unbekannt |
| `PUT /api/bots/{id}/servers/{server}/sounds/{name}` mit der Datei als Inhalt | `200`, Array der Soundnamen | `400` Name oder Datei ungültig, `404`, `413` über 25 MiB |
| `DELETE /api/bots/{id}/servers/{server}/sounds/{name}` | `200`, Array der Soundnamen | `404` |
| `GET /api/bots/{id}/servers/{server}/actions` | `200`, `{actions, places, online}`: was sich hier auslösen lässt, je mit den Feldern des Formulars. Braucht das Recht „Verwalten“ | `403`, `404`, `409` kein Token, `502` |
| `POST /api/bots/{id}/servers/{server}/actions/{key}` mit `{feld: wert}`, Liste in `ACTIONS` in `src/discord/actions.rs` | `200`, `{text}` | `400` Eingabe ungültig oder von Discord abgelehnt, `403` in Discord fehlt das Recht, `404` Bot, Server oder Aktion unbekannt, `409` Modul aus oder Bot gestoppt, `502` |
| `GET /api/bots/{id}/servers/{server}/members/{user}` | `200`, `{about: […]}`, was über das Mitglied gespeichert ist, als lesbare Zeilen. Braucht das Recht „Verwalten“ | `400` keine Nutzer-ID, `404` |
| `DELETE /api/bots/{id}/servers/{server}/members/{user}` | `204`, löscht alles davon, auch Verwarnungen | `400`, `404` |
| `GET /api/me` | `200`, alles, was über das eigene Konto gespeichert ist | |
| `DELETE /api/me` | `204`, löscht das eigene Konto | `400` letzter Admin |
| `GET /impressum`, `GET /datenschutz` | `200`, ohne Anmeldung, auch an der Statusseite | |
| `GET /api/legal` | `200`, `{imprint, privacy}` (nur Admins, wie alle folgenden) | |
| `PUT /api/legal` mit `{imprint, privacy}` | `204`, leere Texte werden nirgends verlinkt | `400` zu lang |
| `POST /api/legal/draft` mit `{name, address, mail, phone?, host?}` | `200`, `{imprint, privacy}` als Entwurf, gespeichert wird nichts | `400` |
| `GET /api/offsite` | `200`, `{on, url, user, password, folder, done, error}`. `password` und `folder` sagen nur, ob es sie gibt | `503` ohne Datenbankdatei |
| `PUT /api/offsite` mit `{url, user, password?}` | `200`, `{key}` nach einer Sicherung zur Probe. `key` steht nur beim ersten Einrichten darin | `400` |
| `POST /api/offsite/run` | `200`, sichert sofort und liefert dasselbe wie `GET` | `400` |
| `DELETE /api/offsite` | `204` | |

Bot: `{id, name, modules, rules, has_token, has_ai_key, servers, status, presence, error?, username?, avatar?, guilds?, application_id?, pulse?}`. `pulse` ist `{since, latency, commands, trouble}`: Beginn der Verbindung als Unix-Zeit, Laufzeit zu Discord in Millisekunden, genutzte Befehle und Auffälligkeiten seit dem Programmstart. Optionale Felder fehlen, wenn es keinen Wert gibt. Token und API-Schlüssel kommen in keiner Antwort vor.

`presence`: `status` ist `online`, `idle`, `dnd` oder `invisible`. `lines` enthält bis zu 10 Einträge `{kind, text, url?}` mit `kind` aus `playing`, `listening`, `watching`, `competing`, `custom`, `streaming`; `url` gehört nur zu `streaming` und führt zu Twitch oder YouTube. `every` sind die Sekunden bis zur nächsten Zeile (15 bis 3600), `song` zeigt stattdessen den laufenden Titel. Der Bot sendet höchstens alle fünf Sekunden eine Änderung, Discord erlaubt fünf in 20 Sekunden.

Profil: Ein fehlendes Feld bleibt unverändert. Bilder sind Data-URLs (PNG, JPEG, GIF, je bis 8 MiB), `null` entfernt sie, ein leerer `nick` ebenfalls. Der Server speichert davon nichts, Discord ist die einzige Quelle. `about` ist die Beschreibung der Anwendung.

Einstellungen: `PUT` ersetzt alle Felder des Moduls, fehlende gelten als leer. Kanäle und Rollen fragt der Server vor jeder Änderung bei Discord ab, dafür muss der Bot nicht laufen. `panel` bei `tickets` sendet einmalig die Schaltfläche in diesen Kanal und wird nicht gespeichert.

- **Entwurf:** Zum Anlegen reicht `{name}`. Token und Module lassen sich danach einzeln setzen. Ohne Token bleibt der Bot `stopped`, `start` antwortet mit `409`. Nur ein fehlendes Feld `token` bedeutet „kein Token“: Ein leeres ergibt `400`, `null` ergibt `422`.
- **`servers`:** Immer ein Array aus `{id, name, available}`, sortiert nach ID; die ID ist ein Text. Die Daten stammen aus den Ereignissen von Discord.
  - `available` ist nur `true`, wenn der Bot `online` ist und Discord den Server bereitstellt. Nach dem Trennen bleibt die letzte bekannte Liste mit `available: false` stehen.
  - Direkt nach dem Verbinden kennt Discord erst die IDs. Solange kein Name bekannt ist, fehlt der Server in `servers`, zählt aber in `guilds` mit. `guilds` gibt es nur bei bestehender Verbindung.
- **`application_id`** (Text) ist ab der ersten erfolgreichen Verbindung da und bleibt nach dem Stoppen erhalten. Einladungslink: `https://discord.com/oauth2/authorize?client_id={application_id}&scope=bot+applications.commands`, bei Bedarf mit `&permissions=…`.
- **`PUT …/token`** geht nur bei gestopptem Bot oder im Status `error`; danach ist er `stopped` ohne Fehler. Er wird nicht automatisch gestartet.
  - Gehört das neue Token zum selben Discord-Bot (z. B. nach „Reset Token“), bleibt alles erhalten.
  - Gehört es zu einem anderen, werden Serverliste, `username`, `application_id`, Gewinnspiele, Reaktionsrollen, Begrüßungen und Musikeinstellungen endgültig verworfen, auch wenn man danach zurückwechselt. Name, Module und Regeln bleiben. Erkannt wird das am ID-Teil des Tokens und beim Verbinden an der von Discord bestätigten Nutzer-ID.
- `start` kehrt sofort zurück, das Ergebnis zeigt der Status. Läuft der Bot schon, passiert nichts.
- `stop` und `DELETE` warten, bis die Verbindung getrennt ist (höchstens etwa 15 s).
- `PUT` ersetzt die komplette Konfiguration, alle drei Felder sind Pflicht. ID, Token, Gewinnspiele und Reaktionsrollen bleiben erhalten.
  - Ändern sich die Module eines laufenden Bots, wird er getrennt und mit den neuen Modulen verbunden. Die Antwort wartet nur auf das Trennen (höchstens etwa 15 s) und meldet dann meist `starting`. Laufende Musik endet dabei.
  - Name und Regeln wirken sofort ohne Neuverbindung. Die Reihenfolge der Module spielt keine Rolle.
  - Gestoppte Bots und Bots im Status `error` werden nicht gestartet.
  - Gleichzeitige Anfragen an denselben Bot laufen nacheinander; bei mehreren `PUT` gilt das zuletzt ausgeführte vollständig.
- Grenzen: Name 1–64 Zeichen, Regeln bis 4000 Zeichen. Module: `ping`, `music`, `giveaway`, `reaction`, `rules`, `moderation`, `poll`, `welcome`, `automod`, `logs`, `protection`, `tickets`, `custom`, `backup`, `levels`, `community`, `stats`, `events`, `voice`, `economy`, `games`, `cards`, `feeds`, `translate`, `ai`, `applications`, `modmail`, `adventure`, `pets`, `fishing`, beliebig kombinierbar.

| Status | Bedeutung |
|---|---|
| `starting` | Token wird geprüft, erste Verbindung läuft |
| `online` | verbunden; ein `error` ist hier eine Warnung, z. B. wenn Slash-Befehle nicht registriert werden konnten |
| `reconnecting` | Verbindung verloren, neuer Versuch läuft automatisch |
| `error` | Eingriff nötig, z. B. ungültiges Token; kein automatischer Neuversuch |
| `stopped` | gestoppt |

## Discord einrichten

1. Im [Developer Portal](https://discord.com/developers/applications) eine Anwendung anlegen und unter „Bot“ das Token kopieren. Unter „Bot“ bei Bedarf die privilegierten Intents einschalten: „Server Members Intent“ für `welcome`, `protection`, `logs`, `stats` und „Message Content Intent“ für `custom`, `modmail`, `logs`, `voice`, `games`, `ai`. Ohne Freigabe verbindet sich der Bot trotzdem und meldet das in `error`.
2. Bot mit den Scopes `bot` und `applications.commands` einladen.
3. Rechte je nach Modul: Kanäle ansehen, Nachrichten senden, Links einbetten (alle), Reaktionen hinzufügen, Nachrichtenverlauf lesen und Rollen verwalten (`reaction`), Verbinden und Sprechen (`music`), Mitglieder im Timeout verwalten, Nachrichten verwalten und Nachrichtenverlauf lesen (`moderation`), Umfragen erstellen (`poll`), Rollen verwalten (`welcome`, für die automatische Rolle). Die neueren Module stehen im Dashboard unter „Verwalten → Benötigte Discord-Rechte“; der Einladungslink der Bot-Map fragt genau die Rechte der aktiven Module an. Kommen später Module dazu, fehlende Rechte in der Bot-Rolle ergänzen.

**Achtung:** Beim Verbinden ersetzt der Manager alle globalen Slash-Befehle dieser Discord-Anwendung.

## Befehle

`/menu`, `/help` und `/setup` gibt es immer. `/setup` nutzt dieselben Formulare wie das Dashboard, seine Rechtetabelle entspricht `rights` in `web/app.js`. `/menu` und `/help` sind nach den Bereichen in `AREAS` (`src/discord/menu.rs`) geordnet, das Dashboard nutzt dieselbe Einteilung. Auch `/privacy` gibt es immer. Alle anderen Befehle gibt es nur mit dem passenden Modul. Discord blendet nur ganze Befehle aus, deshalb sammelt `/manage` (`src/discord/manage.rs`) die Unterbefehle, die nur das Team nutzt, und reicht sie an ihr Modul weiter. Befehle gelten nur auf Servern, nicht in Direktnachrichten.

| Modul | Befehle |
|---|---|
| `ping` | `/ping`, `/serverinfo`, `/userinfo [mitglied]`, `/roll [seiten]` |
| `rules` | `/rules` zeigt die hinterlegten Regeln |
| `giveaway` | `/giveaway start preis minuten [gewinner]`, `end`, `reroll` (jeweils `nachricht_id`), `list`; Standardrecht „Server verwalten“ |
| `reaction` | `/reactionrole add nachricht_id emoji rolle`, `remove nachricht_id emoji`, `list`, `/rolepanel`; Standardrecht „Rollen verwalten“ |
| `music` | `/play url`, `/pause`, `/resume`, `/skip`, `/stop`, `/queue`, `/nowplaying`, `/loop modus`, `/shuffle`, `/seek stelle`, `/remove nummer`, `/volume [prozent] [bass] [hoehen] [effekt]` (ohne Angabe mit Schaltflächen), `/playlist save\|play\|show\|delete name`, `/playlist list`, `/playlist like`, `/playlist favorites`, `/playlist recent`, `/dj [rolle] [rolle2] [rolle3]` (Standardrecht „Server verwalten“), `/sound play name`, `/sound list`, `/sound intro [name] [mitglied]`; `/manage sound add name [datei] [link] [start] [dauer]` und `/manage sound remove name` (Recht „Server verwalten“ oder „Ausdrücke verwalten“). Jeder Sound ist zusätzlich ein eigener Befehl auf seinem Server. |
| `moderation` | `/timeout mitglied minuten [grund]`, `/untimeout mitglied [grund]` (Recht „Mitglieder im Timeout verwalten“); `/clear anzahl [mitglied]` (Recht „Nachrichten verwalten“) |
| `poll` | `/poll frage antwort1 antwort2 [antwort3 … antwort10] [stunden] [mehrfach]` (Recht „Umfragen erstellen“) |
| `welcome` | `/welcome message kanal [text]`, `role [rolle]`, `test`, `show`, `off`; Standardrecht „Server verwalten“ |
| `automod` | `/automod words\|invites\|links\|mentions\|spam\|insults\|show\|off` |
| `logs` | `/logs channel\|events\|show\|off` |
| `protection` | `/antiraid on\|age\|show\|off`, `/verify setup\|off` |
| `tickets` | `/ticket close\|claim\|add\|remove`, `/manage ticket setup` |
| `modmail` | `/modmail reply\|close\|block\|unblock` |
| `applications` | `/apply` |
| `custom` | `/command`, `/autoreply`, `/schedule` (je `add\|remove\|list`), `/embed`, `/sticky on\|off` |
| `backup` | `/backup create\|list\|restore\|export\|import\|delete` |
| `levels` | `/rank`, `/leaderboard`, `/level reward\|ignore\|rate\|set\|show` |
| `community` | `/starboard on\|off`, `/birthday set\|remove\|list`, `/suggestion new`, `/remind me\|list\|delete`, `/afk`, `/manage birthday channel`, `/manage suggestion channel` |
| `stats` | `/invites`, `/activity`, `/counter add\|remove` |
| `events` | `/events`, `/event create\|cancel` (Standardrecht „Events verwalten“) |
| `voice` | `/room name\|limit\|lock\|unlock\|allow\|kick`, `/tts say`, `/record start\|stop`, `/manage room setup\|off`, `/manage tts channel\|language` |
| `economy` | `/money balance\|daily\|work\|pay\|top`, `/shop list\|buy`, `/casino slots\|coinflip\|roulette\|blackjack`, `/manage money set\|unit`, `/manage shop add\|remove` |
| `games` | `/game tictactoe\|connect4\|rps\|hangman\|number\|quiz\|quiztop\|dice\|8ball\|memory\|minesweeper\|2048\|wordle\|battleship\|reaction\|math\|emoji\|truth\|rather\|stats`, `/counting`, `/meme` |
| `cards` | `/cards pull\|album\|show\|trade\|sell\|top` |
| `adventure` | `/adventure start\|hero\|explore\|shop\|boss\|duel\|top` |
| `pets` | `/pet adopt\|show\|feed\|play\|sleep\|train\|visit\|compete\|top\|rename\|release` |
| `fishing` | `/fishing cast\|collection\|sell\|shop\|top` |
| `feeds` | `/feed add\|list\|remove` |
| `translate` | `/translate text [sprache]` und der Kontextmenü-Eintrag „Übersetzen“ |
| `ai` | `/ai ask\|forget`, `/manage ai channel\|persona\|model\|limit` |

- **Sprache:** Deutsch steht im Quelltext, Englisch in `src/discord/english.rs` oder direkt daneben (`say!`), alle anderen Sprachen in `src/discord/words/`. Jede Zeile dort ist deutscher Text, Tabulator, Übersetzung. `say!` ist ein eigenes Makro (`crates/say`) und setzt sie beim Bauen ein, ein falscher Platzhalter fällt also schon dem Compiler auf. Tests prüfen, dass jeder Text und jeder Befehl in jeder Sprache übersetzt ist und die Befehle in die Grenzen von Discord passen.
- **Gewinnspiele:** Teilnahme per Button. Läuft eines ab, während der Bot gestoppt ist, wird es beim nächsten Start ausgelost. Dasselbe gilt, wenn das Modul zwischendurch abgeschaltet war.
- **Reaktionsrollen:** `add` im Kanal der Nachricht ausführen. Die Rolle muss unter der höchsten Rolle des Bots und des Aufrufenden stehen.
- **Timeout:** 1 Minute bis 28 Tage. Die höchste Rolle des Aufrufenden und des Bots muss über der des Mitglieds stehen; Inhaber und Administratoren sind ausgenommen. Wer es war und der Grund stehen im Audit-Log.
- **Clear:** 1 bis 100 Nachrichten, die vor dem Befehl geschrieben wurden. Es zählen nur die letzten 100 im Kanal; angepinnte und über 14 Tage alte bleiben stehen.
- **Umfragen:** Native Discord-Umfragen, Laufzeit 1 bis 768 Stunden (Standard 24). Stimmen und Ergebnis verwaltet Discord, sie überstehen also auch einen Neustart des Servers.
- **Musik** streamt Radio und Livestreams und lädt alle anderen öffentlichen Links mit `yt-dlp` (siehe README). Spotify-Links verweisen auf lokale Audiodateien. Pro Server sind 50 Titel gleichzeitig in der Warteschlange möglich. Playlists rücken laufend nach und zählen nur mit den bereits geladenen Titeln. Der Bot bleibt nach dem letzten Titel im Kanal, bis `/stop` kommt oder eine Minute lang niemand zuhört.

## Sicherheit und Grenzen

- **Gespeicherter Stand:** Die SQLite-Datenbank `discord-bmi.db` im Startordner (oder `DISCORD_BMI_STATE`) enthält Bots, Module und ihre Daten. Die Bots arbeiten im Arbeitsspeicher. Eine schreibende Anfrage antwortet erst, wenn die Änderung auf der Platte liegt, sonst mit `500`. Änderungen aus Discord schreibt der Server alle zwei Sekunden und beim Beenden, jeweils nur die geänderten Zeilen in einem Schritt (WAL, `synchronous=FULL`). Alles, was mit den Mitgliedern wächst, hat je Eintrag eine eigene Zeile in `data`.
- **Sicherungen:** `backups/` neben der Datenbank enthält je Tag eine geprüfte Kopie, die letzten 14 bleiben. Beim Start prüft der Server die Datenbank. Eine beschädigte legt er beiseite und nimmt die neueste brauchbare Kopie. Eine Datenbank aus einer neueren Version lässt er unberührt und beendet sich. `DISCORD_BMI_STATE` darf noch auf eine JSON-Datei einer älteren Version zeigen, dann liegt die Datenbank daneben.
- **Zweiter Ort:** `src/offsite.rs` schickt einmal am Tag eine Kopie per WebDAV oder in den Ordner `DISCORD_BMI_BACKUP_DIR`. Eine Datei besteht aus Salz und Stücken von 64 KiB, jedes mit ChaCha20-Poly1305 verschlüsselt. Nummer und Endezeichen stehen im Nonce, fehlende, vertauschte oder veränderte Stücke fallen also auf. Der Schlüssel (160 Bit) liegt verschlüsselt in der Datenbank und erscheint im Dashboard nur einmal. Die Dateien heißen `discord-bmi-TT.bmi` nach dem Tag im Monat, nach spätestens 31 Tagen ist jede überschrieben. Unter Linux und macOS steckt die Schlüsseldatei mit darin. `wiederherstellen DATEI` liest den Schlüssel von der Standardeingabe und überschreibt nichts.
- **Datenschutz:** Jedes Modul, das etwas zu Mitgliedern speichert, setzt `Personal` um (`src/discord/privacy.rs`): Auskunft, Löschen und die Liste der Betroffenen. Danach richten sich `/privacy`, das Dashboard und die Fristen. Ein neues Modul mit solchen Daten muss dort eingetragen sein. Wer beim Prüfen nicht mehr auf dem Server ist, wird vorgemerkt und nach der Frist gelöscht.
- **Verschlüsselung:** Unter Windows sind Tokens mit DPAPI an das Konto gebunden: Andere Konten können sie nicht lesen, Programme desselben Kontos schon. Unter Linux und macOS verschlüsselt sie XChaCha20-Poly1305 mit einem zufälligen Schlüssel in `discord-bmi.key` (oder `DISCORD_BMI_KEY_FILE`, Rechte `0600`). Das schützt eine einzeln kopierte Datenbank, nicht vor Root oder demselben Konto. Ist die Schlüsseldatei beschädigt, bleibt sie liegen und das Programm speichert keine Tokens, bis sie ersetzt ist. Bots, die liefen, starten mit dem Server wieder.
- Der API-Schlüssel für den KI-Chat ist genauso verschlüsselt und geht nur an `api.anthropic.com`, ohne Weiterleitungen.
- Tokens stehen weder in Antworten noch im Log. Der Log-Filter ist fest, `RUST_LOG` wirkt nicht.
- **Anmeldung:** Alles außer der Anmeldeseite braucht eine Sitzung, sonst kommt `401`. Passwörter (12 bis 200 Zeichen) liegen nur als Argon2id-Hash (64 MiB, 3 Durchgänge) in der Datenbank, von den Sitzungen nur die SHA-256-Prüfsumme. Das Cookie ist `HttpOnly` und `SameSite=Strict`, gilt sieben Tage, ohne Benutzung zwölf Stunden, und ist über die Domain zusätzlich `Secure` mit dem Präfix `__Host-`. Ein zweites Cookie (`bmi_device`) erkennt den Browser 180 Tage lang wieder. Es meldet nicht an, sondern verhindert nur, dass Fremde ihn mit falschen Versuchen aussperren. Je Konto gibt es höchstens 50 Sitzungen, die älteste weicht.
- **Rechte:** `require` in `src/web/login.rs` prüft sie zentral anhand der Route. Eine neue Route außerhalb von `/api/bots/{id}` ist nur für Admins offen, bis sie in `OWN`, `USERS` oder `PUBLIC` steht. `DELICATE` nennt alles, was eine frische Bestätigung verlangt. Änderungen an Rechten und Konten gelten ab der nächsten Anfrage. Mindestens ein Admin bleibt immer.
- **Gäste:** Die Anmeldung mit Discord nutzt OAuth2 mit PKCE (S256). `state` hängt an einem `HttpOnly`-Cookie, das Zugangstoken nimmt der Server sofort nach dem Lesen zurück und speichert es nie. Ein Gast ist im Code kein Konto (`Guest` statt `Who`). `ROUTES` in `src/web/guests.rs` nennt, was er erreicht. `src/discord/rank.rs` fragt vor jeder Anfrage außer der Botliste bei Discord, ob er den Server verwaltet (höchstens 30 Sekunden alt), und begrenzt, welche Rollen er wählen kann. Ein Gast löst höchstens 30 solche Anfragen je Minute aus, alle Gäste eines Bots zusammen 300, damit Discord die Bots nicht sperrt. Bei Aktionen prüft `src/discord/actions.rs` jedes Mal frisch, ob er genau das in Discord auch dürfte, samt Kanal und Reihenfolge der Rollen. Lässt eine Einstellung den Bot von selbst strafen oder löschen, braucht der Gast dafür das passende Recht auf dem Server (`Places::may`). Dieselbe Regel gilt für die Befehle in Discord. Änderungen stehen mit seinem Namen im Verlauf.
- **Links:** Einladungen gelten 1 Stunde bis 30 Tage, Links für ein neues Passwort einen Tag vom Admin oder 30 Minuten per Mail. Beim Einlösen prüft der Server, ob der Ersteller all das noch vergeben darf. Der Schlüssel steht hinter dem `#`, damit er in keinem Protokoll landet. Gespeichert ist nur seine SHA-256-Prüfsumme.
- **Verlauf:** Die letzten 10.000 Änderungen an Bots und 50.000 an Konten bleiben, höchstens ein Jahr und ohne Inhalte. Die Adresse steht 90 Tage dabei, der Name eines gelöschten Kontos ebenso lange. Jeder Eintrag geht auch als Zeile mit dem Ziel `bot_manager::verlauf` ins Protokoll des Programms, unter systemd also ins Journal. Befehle aus Discord stehen nicht darin.
- **Ausprobieren:** Je Adresse (bei IPv6 je /64-Netz) sind fünf Fehlversuche möglich, dann ist 15 Minuten Pause. Aus einem ganzen /48-Netz sind es fünfzig. Je Name wächst die Pause nach fünf Fehlversuchen von 30 Sekunden bis zu einer Stunde, außer für bekannte Geräte und das Gerät selbst. Sind zu viele Adressen gemerkt, fällt die mit den wenigsten Versuchen heraus. Es zählt der letzte Eintrag in `X-Forwarded-For`. Eine richtige Anmeldung löscht frühere Fehlversuche nicht, sonst könnte jemand mit eigenem Konto die Bremse umgehen. Ein unbekannter Name dauert so lange wie ein falsches Passwort. Je nach Prozessor werden zwei bis acht Passwörter gleichzeitig geprüft. Ein Neustart setzt die Zähler zurück.
- **Statusseite:** Sie läuft getrennt auf `127.0.0.1:9091`, ohne Anmeldung und Cookies. `/status.json` ist nach jeder Messung fertig vorbereitet, Besucher lösen also keine Abfrage der Datenbank aus. Profilbilder holt der Server selbst, nur von `cdn.discordapp.com`, höchstens 512 KiB und nur, wenn der Inhalt wirklich ein Bild ist. Ist der Port belegt, fehlt nur die Seite.
- **Warteschlange für Gäste:** `/musik` ist die einzige Stelle der Statusseite, an der sich etwas ändern lässt. Der Schlüssel hat 256 Bit und steht hinter `#`, damit er in keinem Protokoll landet. Gespeichert ist nur seine Prüfsumme. Gültige Links liegen im Speicher, falsche erreichen die Datenbank nie. Ein Stand gilt zwei Sekunden für alle mit demselben Link. Je Minute gehen von einer Adresse 6 Wünsche und 30 andere Aufträge, über einen Link zusammen 20 und 90. Gäste sehen weder Kanäle noch Zuhörer oder Fehlertexte.
- **Webhook:** Angenommen werden nur Adressen von Discord. Sie sind wie die Tokens verschlüsselt, stehen in keiner Antwort und werden ohne Weiterleitungen aufgerufen. Eine nicht zugestellte Warnung versucht der Server einen Tag lang erneut.
- **Verfügbarkeit:** Eine Lücke von mehr als 90 Sekunden zwischen zwei Messungen zählt als Ausfall. Aussetzer unter zwei Minuten zählen in den Prozenten, stehen aber nicht als Ausfall in der Liste.
- **Host:** Erlaubt sind `127.0.0.1:9090`, `localhost:9090` und die Domain aus `DISCORD_BMI_URL` (nur `https://`). Lokale Anfragen mit Proxy-Headern werden abgelehnt. Ein Proxy, der den Host auf `127.0.0.1:9090` ändert und keine solchen Header setzt, sieht für den Server aus wie dein eigener Rechner und darf nicht verwendet werden.
- **HTTPS ohne Proxy:** `src/door.rs` öffnet auf Wunsch selbst einen Port, `src/tls.rs` prüft und hält das Zertifikat. Nur TLS 1.2 und 1.3 mit ECDHE, AES-GCM, `secp256r1` und `secp384r1`, mit `strict` nur TLS 1.3. Der Schalter gilt ab der nächsten Verbindung. Unbekannte Namen (SNI) bekommen keine Verbindung. Der Aufbau darf 10 Sekunden dauern, der Kopf einer Anfrage 15. Proxy-Header von außen verwirft der Server und setzt `X-Forwarded-For` selbst. Port 80 leitet nur bekannte Namen weiter. Der private Schlüssel ist gespeichert wie die Tokens.
- **Fehlerseiten:** `src/web/pages.rs` antwortet einem Browser mit einer Seite (`web/error.html`), Programmen und allem unter `/api/` mit JSON. Ein Absturz in einer Anfrage wird zu `500`, ohne Einzelheiten.
- Schreibende Anfragen mit fremdem `Origin` oder `Sec-Fetch-Site` werden mit `403` abgelehnt; ohne diese Header (z. B. `curl`) sind sie erlaubt.
- `passwort-zuruecksetzen [Name]` als Argument löscht Passwort und Sitzungen eines Kontos und zeigt einen Link für ein neues, auch während der Server läuft. Wer die Datenbank schreiben darf, kann das ohnehin.
- Die CSP erlaubt nur Skripte, Schriften und Verbindungen vom eigenen Server; Bilder zusätzlich von `cdn.discordapp.com` für Profilbilder und Banner; Inline-Styles sind erlaubt, Inline-Skripte nicht. Rahmen dürfen `https://`-Seiten zeigen und die Statusseite. Jeder Rahmen hat `sandbox`, ohne das Recht, das Dashboard selbst umzuleiten. Die eigene Adresse lehnt das Dashboard ab, und einbetten lässt es sich ohnehin nirgends.
- **Feeds:** Text und Links der Beiträge maskiert der Server für XML und HTML, Links nur mit `http` und `https`. Die Ausgabe trägt `nosniff` und eine CSP ohne Skripte.
- **Auslastung:** `src/system.rs` misst alle paar Sekunden im Hintergrund und liest dabei nur Werte des Betriebssystems, ohne andere Programme zu starten. Namen von Prozessen, Rechnern oder Pfaden stehen nicht in der Antwort.
- `/play` und `/feed` rufen keine internen Adressen ab (localhost, private Netze), auch nicht über DNS oder Weiterleitungen.
- **Zweiter Faktor:** Codes nach RFC 6238 (SHA-1, 30 Sekunden, sechs Ziffern, ein Schritt Abweichung). Jeder Code und jeder Ersatzcode gilt einmal. Der Schlüssel ist wie die Tokens verschlüsselt, von den Ersatzcodes liegt nur die SHA-256-Prüfsumme in der Datenbank. Falsche Codes bremst der Server je Adresse und je Konto. Beim Einschalten enden alle anderen Sitzungen des Kontos.
- **Passkeys:** WebAuthn mit Prüfung des Nutzers, ES256, EdDSA oder RS256 ab 2048 Bit. Jede Aufgabe gilt fünf Minuten, einmal und nur für ihren Zweck.
- **Wege:** Adressen mit `\`, `..` oder deren Prozentschreibweise lehnt der Server ab, sonst läse ein Arbeiter womöglich einen anderen Weg als der Hauptprozess.
- **Große Dateien:** Höchstens zwei zugleich liest und verarbeitet ein Prozess. Der Inhalt einer Anfrage muss in 60 Sekunden da sein.
- **Mails:** Nur mit TLS ab 1.2 und geprüftem Zertifikat, unverschlüsselt nur zum selben Gerät. Je Konto höchstens drei Links für ein neues Passwort und 30 Einladungen in der Stunde.
- **Grenzen:** 1000 Bots je Prozess, 10.000 Konten, 1000 offene Einladungen. Threads und offene Dateien wachsen mit den Bots, `deploy/discord-bmi.service` und `compose.yaml` heben die üblichen Grenzen dafür an. Wer das Programm anders startet, prüft `ulimit -n`.
- **Große Bots:** Die Zahl der Verbindungen (Shards) kommt beim Start von Discord. Ein Bot gilt erst als online, wenn alle stehen.

## Mehrere Prozesse

Mit `DISCORD_BMI_WORKERS=2` bis `32` startet sich das Programm mehrfach selbst. Ohne die Variable oder mit `1` läuft alles in einem Prozess.

- Der Hauptprozess behält Dashboard, Konten, Verfügbarkeit, Übernahme alter Datenbanken und Sicherungen. Jeder Arbeiter betreibt einen Teil der Bots und liest und schreibt in derselben Datenbank nur seine eigenen. Ein neuer Bot kommt zu dem Arbeiter mit den wenigsten.
- Anfragen an `/api/bots/{id}` prüft der Hauptprozess und reicht sie über `127.0.0.1` weiter. Port und Schlüssel sind bei jedem Start zufällig, der Schlüssel kommt über die Standardeingabe.
- Endet ein Arbeiter oder antwortet er eine Minute lang nicht, startet ihn der Hauptprozess neu. So lange zeigen seine Bots `reconnecting`, und Änderungen an ihnen enden mit `503`.
- Endet der Hauptprozess, trennen die Arbeiter ihre Bots, speichern und enden. Bis dahin halten sie `discord-bmi.db.lock`, ein neuer Start wartet darauf.
- Alle Prozesse laufen auf demselben Rechner. Die Datenbank darf nicht auf einem Netzlaufwerk liegen.

## Aufbau

| Datei | Inhalt |
|---|---|
| `src/web.rs` | Routen, Herkunftsprüfung, Sicherheits-Header |
| `src/metrics.rs`, `src/web/metrics.rs` | Messwerte, Zeiträume und Rechte beim Vergleich |
| `src/configs.rs`, `src/web/configs.rs` | Konfigurationsverlauf, Vorschau und Änderungen an mehreren Bots |
| `src/web/login.rs` | Anmeldung, Prüfung der Rechte, Cookies, erlaubte Hosts |
| `src/web/logins.rs`, `src/discord/music/logins.rs` | YouTube-Anmeldungen im Konto, Zuweisung und Warnung |
| `src/uptime.rs` | Messung der Verfügbarkeit, Meldungen und Warnungen |
| `src/web/uptime.rs` | Statusseite und ihre Einstellungen |
| `src/web/front.rs` | Startseite für Besucher ohne Anmeldung |
| `src/uptime/extras.rs` | Was ein Bot auf der Statusseite zusätzlich zeigt, samt Profilbild |
| `src/uptime/queues.rs`, `src/web/queue.rs` | Links zur Warteschlange und die Seite für Gäste |
| `src/uptime/feeds.rs`, `src/web/feeds.rs` | Eigene RSS-Feeds und der Blick von außen |
| `src/system.rs` | Auslastung des Rechners |
| `src/auth/tastes.rs` | Einstellungen je Konto: Effekt, Dashboards, Bot-Map, Reihenfolge der Module |
| `src/journal.rs`, `src/web/journal.rs` | Protokoll je Bot, gespeichert in der Datenbank |
| `src/web/users.rs` | Benutzerverwaltung und Freigaben |
| `src/auth.rs` | Konten, Sitzungen und Bremse gegen Ausprobieren |
| `src/auth/accounts.rs` | Einladungen, Rechte je Bot und Verlauf |
| `src/auth/groups.rs` | Gruppen |
| `src/auth/password.rs` | Regeln für Passwörter und Argon2id |
| `src/auth/sessions.rs` | Sitzungen, Geräte und Regeln für alle |
| `src/auth/second.rs` | Zwei-Faktor-Anmeldung und Ersatzcodes |
| `src/auth/passkey.rs` | Passkeys |
| `src/auth/mails.rs`, `src/mail.rs` | Mailserver, Adressen und Versand |
| `src/auth/personal.rs`, `src/discord/privacy.rs` | Auskunft, Löschen und Fristen für Konten und Mitglieder |
| `src/legal.rs`, `src/web/legal.rs` | Impressum, Datenschutzerklärung und ihr Entwurf |
| `src/offsite.rs` | Verschlüsselte Sicherung an einem zweiten Ort und Zurückholen |
| `src/release.rs` | Suche nach neuen Versionen. Aus der Antwort gelten nur Nummer und Datum. Die Änderungen neuerer Versionen kommen aus deren `CHANGELOG.md`, als reiner Text mit festen Grenzen |
| `src/web/safety.rs` | Sicherheitscheck unter **Verwaltung → System** |
| `src/auth/watchers.rs`, `src/web/monitoring.rs` | Schlüssel und Ausgabe für Checkmk |
| `src/web/own.rs` | Passkeys, Geräte und Adresse des eigenen Kontos |
| `src/auth/guests.rs`, `src/web/guests.rs` | Anmeldung mit Discord und was Gäste erreichen |
| `src/discord/rank.rs` | Rechte eines Mitglieds, live von Discord |
| `src/web/limit.rs` | Grenze für Anfragen je Adresse |
| `src/qr.rs` | QR-Code für die Einrichtung |
| `src/fleet.rs` | Bots auf mehrere Prozesse verteilen |
| `src/manager.rs` | Bots anlegen, ändern, starten, stoppen; Status und Neuverbindung |
| `src/state.rs` | Datenbank, Sicherungen und Übernahme alter JSON-Dateien |
| `src/secret.rs` | Token-Typ mit geschwärzter Ausgabe und Verschlüsselung |
| `src/discord/presence.rs` | Status und Aktivitäten |
| `src/discord/profile.rs` | Name, Bilder und Beschreibung bei Discord |
| `src/discord/settings.rs` | Kanäle, Rollen und Formulare für die Weboberfläche |
| `src/discord/actions.rs`, `src/web/actions.rs` | Aktionen aus dem Dashboard: Liste, Prüfung, Ausführung |
| `src/discord/language.rs`, `src/discord/english.rs` | Sprache je Server und englische Texte |
| `src/discord/words/`, `crates/say/` | Neun weitere Sprachen und das Makro, das sie einsetzt |
| `src/discord/music/remote.rs` | Musik aus dem Dashboard steuern |
| `src/discord/` | Verbindung und je ein Modul pro Funktion |
| `tests/api.rs` | HTTP- und Lebenszyklus-Tests mit simulierter Discord-Verbindung |
| `tests/guests.rs` | Anmeldung mit Discord und Grenzen für Gäste gegen ein nachgemachtes Discord |
| `tests/security.rs` | 105 nummerierte Angriffe auf Anmeldung, Rechte, Eingaben, HTTPS und Bau. Einzeln: `cargo test --test security -- --nocapture` |
| `tests/mail.rs` | Mailversand gegen einen nachgemachten Server mit echten und falschen Zertifikaten |
| `vendor/` | tungstenite und tokio-tungstenite 0.21 mit aktuellem rustls. Eine beendete Verbindung meldet bei jedem Lesen einen Fehler, sonst hängt serenity nach einem Netzausfall |
| `tests/gateway.rs`, `tests/fake/` | Mehrere Verbindungen und Prozesse gegen ein nachgemachtes Discord |
