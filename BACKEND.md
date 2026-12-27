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

## Server und automatische Builds

`deploy/` enthält den systemd-Dienst, das Installationsskript und den täglichen Abruf von `yt-dlp` mit Prüfsumme. `Dockerfile` und `compose.yaml` bauen denselben Aufbau als Container. `.github/workflows/build.yml` prüft jeden Stand auf Linux (x86-64, ARM), Windows und macOS (Apple-Chip, Intel), installiert den Dienst zur Probe und legt die Archive ab. Ein Tag wie `v0.2.0` veröffentlicht sie als Release.

## API

Jede Anfrage prüft Sitzung und Recht. `401` heißt nicht angemeldet, `403` angemeldet, aber ohne das nötige Recht. Einen Bot ohne jede Freigabe meldet der Server als `404`. `GET` unter `/api/bots/{id}` braucht „Ansehen“, alles andere „Verwalten“. `token`, `ai-key`, `rights`, `uptime/public`, `uptime/webhook` und das Löschen brauchen „Besitzer“.

`GET /api/music/sources` liefert die globalen HTTPS-Ordner als JSON-Array. `PUT /api/music/sources` ersetzt die Liste mit bis zu 32 Ordnern. Mit `yt-dlp` ist die Liste für Downloads nicht nötig (siehe README). Der Server validiert die Einträge und ersetzt die Konfigurationsdatei im Musikordner atomar.

Fehler haben immer die Form `{"error": "…"}` mit deutschem Text.

| Anfrage | Erfolg | Fehler |
|---|---|---|
| `GET /api/session` | `200`, angemeldet `{signed_in, name, admin, bots}`, sonst `{signed_in, accounts, local}` | |
| `POST /api/setup` mit `{name, password}` | `204`, erstes Konto, setzt das Cookie | `400` Eingabe oder schon ein Konto vorhanden, `403` über die eigene Domain |
| `POST /api/login` mit `{name, password}` | `204`, setzt das Cookie | `401` falsch, `429` zu viele Versuche |
| `POST /api/join` mit `{token, name?, password}` | `204`, löst einen Link ein und setzt das Cookie. Ohne `name` bekommt ein vorhandenes Konto ein neues Passwort | `400` Eingabe, Name vergeben oder Link ungültig |
| `PUT /api/name` mit `{name}` | `204` | `400` |
| `PUT /api/password` mit `{old, new}` | `204`, neues Cookie, alle anderen Sitzungen des Kontos enden | `400` Länge oder altes Passwort falsch, `429` |
| `POST /api/logout`, `POST /api/logout-all` | `204`, löscht das Cookie | |
| `GET /api/users` (Admin) | `200`, `{me, users, invites, most_bots}` | |
| `PUT /api/users/{konto}` (Admin) mit `{admin, bots}` | `204` | `400` letzter Admin, `404` |
| `DELETE /api/users/{konto}` (Admin) | `204` | `400` eigenes Konto, `404` |
| `POST /api/users/{konto}/password` (Admin) | `200`, `{link, local}`, das alte Passwort gilt nicht mehr | `400` eigenes Konto, `404` |
| `POST /api/invites` (Admin) mit `{admin, bots}` | `200`, `{link, local}` | `400` |
| `DELETE /api/invites/{id}` (Admin) | `204` | `404` |
| `GET /api/history` (Admin) | `200`, die letzten 200 Änderungen `{at, who, bot, what}` | |
| `GET /api/bots/{id}/uptime` | `200`, `{details, link, all, local}`; `details` enthält `state`, `uptime`, `days` (90 Tage), `outages`, `incidents`, `shown`, `hook` und `hook_error` | `404` |
| `PUT /api/bots/{id}/uptime/public` (Besitzer) mit `{shown}` | `200`, wie `GET` | `404` |
| `PUT /api/bots/{id}/uptime/webhook` (Besitzer) mit `{url}`, leer schaltet ab | `200`, wie `GET`, nach einer Testnachricht | `400` keine Webhook-Adresse oder von Discord abgelehnt, `404` |
| `POST /api/bots/{id}/uptime/incidents` mit `{kind, title, text?}`, `kind` ist `issue` oder `maintenance` | `200`, wie `GET` | `400`, `404` |
| `POST /api/bots/{id}/uptime/incidents/{nummer}/end`, `DELETE` ohne `/end` | `200`, wie `GET` | `404` |
| `GET /api/bots/{id}/rights` | `200`, `[{name, level}]` | `404` |
| `PUT /api/bots/{id}/rights` mit `{name, level}`, `null` beendet die Freigabe | `200`, wie `GET` | `400` Name unbekannt oder Besitz ohne Admin geändert, `404` |
| `GET /api/bots` | `200`, Array der sichtbaren Bots, je mit `level` (`view`, `edit`, `owner`) | |
| `POST /api/bots` mit `{name, token?, modules?, rules?}` | `201`, Bot (gestoppt) | `400` Eingabe oder kein eigener Bot mehr erlaubt, `409` Token schon vergeben oder 100 Bots erreicht, `413` über 64 KiB, `415` kein JSON-Content-Type, `422` falsche Feldtypen |
| `PUT /api/bots/{id}` mit `{name, modules, rules}` | `200`, Bot | `400`, `404`, `413`, `415` wie oben, `422` falsche, fehlende oder unbekannte Felder (auch `token`) |
| `PUT /api/bots/{id}/token` mit `{token}` | `200`, Bot (gestoppt) | `400` Format, `404`, `409` Bot läuft noch oder Token schon vergeben, `413`, `415`, `422` wie oben |
| `PUT /api/bots/{id}/ai-key` mit `{key}`, leer entfernt ihn | `200`, Bot | `400` Format, `404`, `413`, `415`, `422` wie oben |
| `PUT /api/bots/{id}/presence` mit `{status, lines, every, song}` | `200`, Bot | `400` Text, Link oder Sekunden ungültig, `404`, `413`, `415`, `422` wie oben |
| `GET /api/bots/{id}/profile` | `200`, `{username, avatar, banner, about}` | `404`, `409` kein Token, `502` Discord lehnt ab oder antwortet nicht |
| `PUT /api/bots/{id}/profile` mit `{username?, about?, avatar?, banner?}` | `200`, Bot | `400` Name, Text oder Bild ungültig, `404`, `409`, `413` über 24 MiB, `422`, `502` |
| `GET /api/bots/{id}/servers/{server}/profile` | `200`, `{nick, avatar, banner}` | `404` Bot oder Server unbekannt, `409`, `502` |
| `PUT /api/bots/{id}/servers/{server}/profile` mit `{nick?, avatar?, banner?}` | `200`, wie `GET` | `400`, `404`, `409`, `413`, `422`, `502` |
| `POST /api/bots/{id}/start` | `200`, Bot | `404`, `409` kein Token hinterlegt |
| `POST /api/bots/{id}/stop` | `200`, Bot | `404` |
| `DELETE /api/bots/{id}` | `204`, leer | `404` |
| `GET /api/bots/{id}/servers/{server}/settings` | `200`, `{places, settings}` | `404` Bot oder Server unbekannt, `409` kein Token, `502` Discord lehnt ab oder antwortet nicht |
| `PUT /api/bots/{id}/servers/{server}/settings/{module}` für `welcome`, `logs`, `tickets`, `levels` | `200`, alle Einstellungen | `400` Kanal, Rolle oder Text ungültig, `404`, `409`, `502` |
| `POST /api/bots/{id}/servers/{server}/feeds` mit `{kind, source, channel, role}` | `200`, alle Einstellungen | `400` Quelle, Kanal oder Rolle ungültig, `404`, `409`, `422`, `502` |
| `DELETE /api/bots/{id}/servers/{server}/feeds/{nummer}` | `200`, alle Einstellungen | `404` |
| `GET /api/bots/{id}/servers/{server}/sounds` | `200`, Array der Soundnamen | `404` Bot oder Server unbekannt |
| `PUT /api/bots/{id}/servers/{server}/sounds/{name}` mit der Datei als Inhalt | `200`, Array der Soundnamen | `400` Name oder Datei ungültig, `404`, `413` über 25 MiB |
| `DELETE /api/bots/{id}/servers/{server}/sounds/{name}` | `200`, Array der Soundnamen | `404` |

Bot: `{id, name, modules, rules, has_token, has_ai_key, servers, status, presence, error?, username?, avatar?, guilds?, application_id?}`. Optionale Felder fehlen, wenn es keinen Wert gibt. Token und API-Schlüssel kommen in keiner Antwort vor.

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
- Grenzen: Name 1–64 Zeichen, Regeln bis 4000 Zeichen. Module: `ping`, `music`, `giveaway`, `reaction`, `rules`, `moderation`, `poll`, `welcome`, `automod`, `logs`, `protection`, `tickets`, `custom`, `backup`, `levels`, `community`, `stats`, `events`, `voice`, `economy`, `games`, `cards`, `feeds`, `translate`, `ai`, beliebig kombinierbar.

| Status | Bedeutung |
|---|---|
| `starting` | Token wird geprüft, erste Verbindung läuft |
| `online` | verbunden; ein `error` ist hier eine Warnung, z. B. wenn Slash-Befehle nicht registriert werden konnten |
| `reconnecting` | Verbindung verloren, neuer Versuch läuft automatisch |
| `error` | Eingriff nötig, z. B. ungültiges Token; kein automatischer Neuversuch |
| `stopped` | gestoppt |

## Discord einrichten

1. Im [Developer Portal](https://discord.com/developers/applications) eine Anwendung anlegen und unter „Bot“ das Token kopieren. Unter „Bot“ bei Bedarf die privilegierten Intents einschalten: „Server Members Intent“ für `welcome`, `protection`, `logs`, `stats` und „Message Content Intent“ für `custom`, `logs`, `voice`, `games`, `ai`. Ohne Freigabe verbindet sich der Bot trotzdem und meldet das in `error`.
2. Bot mit den Scopes `bot` und `applications.commands` einladen.
3. Rechte je nach Modul: Kanäle ansehen, Nachrichten senden, Links einbetten (alle), Reaktionen hinzufügen, Nachrichtenverlauf lesen und Rollen verwalten (`reaction`), Verbinden und Sprechen (`music`), Mitglieder im Timeout verwalten, Nachrichten verwalten und Nachrichtenverlauf lesen (`moderation`), Umfragen erstellen (`poll`), Rollen verwalten (`welcome`, für die automatische Rolle). Die neueren Module stehen im Dashboard unter „Verwalten → Benötigte Discord-Rechte“; der Einladungslink der Bot-Map fragt genau die Rechte der aktiven Module an. Kommen später Module dazu, fehlende Rechte in der Bot-Rolle ergänzen.

**Achtung:** Beim Verbinden ersetzt der Manager alle globalen Slash-Befehle dieser Discord-Anwendung.

## Befehle

`/menu`, `/help` und `/setup` gibt es immer. `/setup` nutzt dieselben Formulare wie das Dashboard, seine Rechtetabelle entspricht `rights` in `web/app.js`. `/menu` und `/help` sind nach den Bereichen in `AREAS` (`src/discord/menu.rs`) geordnet, das Dashboard nutzt dieselbe Einteilung. Alle anderen Befehle gibt es nur mit dem passenden Modul. Discord blendet nur ganze Befehle aus, deshalb sammelt `/manage` (`src/discord/manage.rs`) die Unterbefehle, die nur das Team nutzt, und reicht sie an ihr Modul weiter. Befehle gelten nur auf Servern, nicht in Direktnachrichten.

| Modul | Befehle |
|---|---|
| `ping` | `/ping`, `/serverinfo`, `/userinfo [mitglied]`, `/roll [seiten]` |
| `rules` | `/rules` zeigt die hinterlegten Regeln |
| `giveaway` | `/giveaway start preis minuten [gewinner]`, `end`, `reroll` (jeweils `nachricht_id`), `list`; Standardrecht „Server verwalten“ |
| `reaction` | `/reactionrole add nachricht_id emoji rolle`, `remove nachricht_id emoji`, `list`, `/rolepanel`; Standardrecht „Rollen verwalten“ |
| `music` | `/play url`, `/pause`, `/resume`, `/skip`, `/stop`, `/queue`, `/nowplaying`, `/loop modus`, `/shuffle`, `/seek stelle`, `/remove nummer`, `/volume [prozent] [bass] [hoehen] [effekt]` (ohne Angabe mit Schaltflächen), `/playlist save\|play\|show\|delete name`, `/playlist list`, `/dj [rolle]` (Standardrecht „Server verwalten“), `/sound play name`, `/sound list`, `/sound intro [name] [mitglied]`; `/manage sound add name [datei] [link] [start] [dauer]` und `/manage sound remove name` (Recht „Server verwalten“ oder „Ausdrücke verwalten“). Jeder Sound ist zusätzlich ein eigener Befehl auf seinem Server. |
| `moderation` | `/timeout mitglied minuten [grund]`, `/untimeout mitglied [grund]` (Recht „Mitglieder im Timeout verwalten“); `/clear anzahl [mitglied]` (Recht „Nachrichten verwalten“) |
| `poll` | `/poll frage antwort1 antwort2 [antwort3 … antwort10] [stunden] [mehrfach]` (Recht „Umfragen erstellen“) |
| `welcome` | `/welcome message kanal [text]`, `role [rolle]`, `test`, `show`, `off`; Standardrecht „Server verwalten“ |
| `automod` | `/automod words\|invites\|links\|mentions\|spam\|insults\|show\|off` |
| `logs` | `/logs channel\|events\|show\|off` |
| `protection` | `/antiraid on\|age\|show\|off`, `/verify setup\|off` |
| `tickets` | `/ticket close\|claim\|add\|remove`, `/manage ticket setup` |
| `custom` | `/command`, `/autoreply`, `/schedule` (je `add\|remove\|list`), `/embed` |
| `backup` | `/backup create\|list\|restore\|export\|import\|delete` |
| `levels` | `/rank`, `/leaderboard`, `/level reward\|ignore\|rate\|set\|show` |
| `community` | `/starboard on\|off`, `/birthday set\|remove\|list`, `/suggestion new`, `/remind me\|list\|delete`, `/afk`, `/manage birthday channel`, `/manage suggestion channel` |
| `stats` | `/invites`, `/activity`, `/counter add\|remove` |
| `events` | `/events`, `/event create\|cancel` (Standardrecht „Events verwalten“) |
| `voice` | `/room name\|limit\|lock\|unlock\|allow\|kick`, `/tts say`, `/record start\|stop`, `/manage room setup\|off`, `/manage tts channel\|language` |
| `economy` | `/money balance\|daily\|work\|pay\|top`, `/shop list\|buy`, `/casino slots\|coinflip\|roulette\|blackjack`, `/manage money set\|unit`, `/manage shop add\|remove` |
| `games` | `/game tictactoe\|connect4\|rps\|hangman\|number\|quiz\|quiztop\|dice\|8ball`, `/counting`, `/meme` |
| `cards` | `/cards pull\|album\|show\|trade\|sell\|top` |
| `feeds` | `/feed add\|list\|remove` |
| `translate` | `/translate text [sprache]` und der Kontextmenü-Eintrag „Übersetzen“ |
| `ai` | `/ai ask\|forget`, `/manage ai channel\|persona\|model\|limit` |

- **Gewinnspiele:** Teilnahme per Button. Läuft eines ab, während der Bot gestoppt ist, wird es beim nächsten Start ausgelost. Dasselbe gilt, wenn das Modul zwischendurch abgeschaltet war.
- **Reaktionsrollen:** `add` im Kanal der Nachricht ausführen. Die Rolle muss unter der höchsten Rolle des Bots und des Aufrufenden stehen.
- **Timeout:** 1 Minute bis 28 Tage. Die höchste Rolle des Aufrufenden und des Bots muss über der des Mitglieds stehen; Inhaber und Administratoren sind ausgenommen. Wer es war und der Grund stehen im Audit-Log.
- **Clear:** 1 bis 100 Nachrichten, die vor dem Befehl geschrieben wurden. Es zählen nur die letzten 100 im Kanal; angepinnte und über 14 Tage alte bleiben stehen.
- **Umfragen:** Native Discord-Umfragen, Laufzeit 1 bis 768 Stunden (Standard 24). Stimmen und Ergebnis verwaltet Discord, sie überstehen also auch einen Neustart des Servers.
- **Musik** streamt Radio und Livestreams und lädt alle anderen öffentlichen Links mit `yt-dlp` (siehe README). Spotify-Links verweisen auf lokale Audiodateien. Pro Server sind 50 Titel gleichzeitig in der Warteschlange möglich. Playlists rücken laufend nach und zählen nur mit den bereits geladenen Titeln. Der Bot bleibt nach dem letzten Titel im Kanal, bis `/stop` kommt oder eine Minute lang niemand zuhört.

## Sicherheit und Grenzen

- **Gespeicherter Stand:** Die SQLite-Datenbank `discord-bmi.db` im Startordner (oder `DISCORD_BMI_STATE`) enthält Bots, Module und ihre Daten. Die Bots arbeiten im Arbeitsspeicher. Eine schreibende Anfrage antwortet erst, wenn die Änderung auf der Platte liegt, sonst mit `500`. Änderungen aus Discord schreibt der Server alle zwei Sekunden und beim Beenden, jeweils nur die geänderten Zeilen in einem Schritt (WAL, `synchronous=FULL`). Alles, was mit den Mitgliedern wächst, hat je Eintrag eine eigene Zeile in `data`.
- **Sicherungen:** `backups/` neben der Datenbank enthält je Tag eine geprüfte Kopie, die letzten 14 bleiben. Beim Start prüft der Server die Datenbank. Eine beschädigte legt er beiseite und nimmt die neueste brauchbare Kopie. Eine Datenbank aus einer neueren Version lässt er unberührt und beendet sich. `DISCORD_BMI_STATE` darf noch auf eine JSON-Datei einer älteren Version zeigen, dann liegt die Datenbank daneben.
- **Verschlüsselung:** Unter Windows sind Tokens mit DPAPI an das Konto gebunden: Andere Konten können sie nicht lesen, Programme desselben Kontos schon. Unter Linux und macOS verschlüsselt sie XChaCha20-Poly1305 mit einem zufälligen Schlüssel in `discord-bmi.key` (oder `DISCORD_BMI_KEY_FILE`, Rechte `0600`). Das schützt eine einzeln kopierte Datenbank, nicht vor Root oder demselben Konto. Ist die Schlüsseldatei beschädigt, bleibt sie liegen und das Programm speichert keine Tokens, bis sie ersetzt ist. Bots, die liefen, starten mit dem Server wieder.
- Der API-Schlüssel für den KI-Chat ist genauso verschlüsselt und geht nur an `api.anthropic.com`, ohne Weiterleitungen.
- Tokens stehen weder in Antworten noch im Log. Der Log-Filter ist fest, `RUST_LOG` wirkt nicht.
- **Anmeldung:** Alles außer der Anmeldeseite braucht eine Sitzung, sonst kommt `401`. Passwörter (10 bis 200 Zeichen) liegen nur als Argon2id-Hash in der Datenbank, von den Sitzungen nur die SHA-256-Prüfsumme. Das Cookie ist `HttpOnly` und `SameSite=Strict`, gilt 30 Tage und ist über die Domain zusätzlich `Secure` mit dem Präfix `__Host-`. Je Konto gibt es höchstens 50 Sitzungen, die älteste weicht.
- **Rechte:** `require` in `src/web/login.rs` prüft sie zentral anhand der Route. Eine neue Route außerhalb von `/api/bots/{id}` ist nur für Admins offen, bis sie in `OWN` oder `PUBLIC` steht. Änderungen an Rechten und Konten gelten ab der nächsten Anfrage. Mindestens ein Admin bleibt immer.
- **Links:** Einladungen gelten sieben Tage, Links für ein neues Passwort einen Tag, beide einmal. Der Schlüssel steht hinter dem `#`, damit er in keinem Protokoll landet. Gespeichert ist nur seine SHA-256-Prüfsumme.
- **Verlauf:** Die letzten 1000 Änderungen aus dem Dashboard bleiben, ohne Inhalte. Befehle aus Discord stehen nicht darin.
- **Ausprobieren:** Je Adresse (bei IPv6 je /64-Netz) sind fünf Fehlversuche möglich, dann ist 15 Minuten Pause. Es zählt der letzte Eintrag in `X-Forwarded-For`. Eine richtige Anmeldung löscht frühere Fehlversuche nicht, sonst könnte jemand mit eigenem Konto die Bremse umgehen. Ein unbekannter Name dauert so lange wie ein falsches Passwort. Höchstens zwei Passwörter werden gleichzeitig geprüft. Ein Neustart setzt die Zähler zurück.
- **Statusseite:** Sie läuft getrennt auf `127.0.0.1:9091`, ohne Anmeldung, Cookies und Schreibzugriff. `/status.json` ist nach jeder Messung fertig vorbereitet, Besucher lösen also keine Abfrage der Datenbank aus. Ist der Port belegt, fehlt nur die Seite.
- **Webhook:** Angenommen werden nur Adressen von Discord. Sie sind wie die Tokens verschlüsselt, stehen in keiner Antwort und werden ohne Weiterleitungen aufgerufen. Eine nicht zugestellte Warnung versucht der Server einen Tag lang erneut.
- **Verfügbarkeit:** Eine Lücke von mehr als 90 Sekunden zwischen zwei Messungen zählt als Ausfall. Aussetzer unter zwei Minuten zählen in den Prozenten, stehen aber nicht als Ausfall in der Liste.
- **Host:** Erlaubt sind `127.0.0.1:9090`, `localhost:9090` und die Domain aus `DISCORD_BMI_URL` (nur `https://`). Lokale Anfragen mit Proxy-Headern werden abgelehnt. Ein Proxy, der den Host auf `127.0.0.1:9090` ändert und keine solchen Header setzt, sieht für den Server aus wie dein eigener Rechner und darf nicht verwendet werden.
- Schreibende Anfragen mit fremdem `Origin` oder `Sec-Fetch-Site` werden mit `403` abgelehnt; ohne diese Header (z. B. `curl`) sind sie erlaubt.
- `passwort-zuruecksetzen [Name]` als Argument löscht Passwort und Sitzungen eines Kontos und zeigt einen Link für ein neues, auch während der Server läuft. Wer die Datenbank schreiben darf, kann das ohnehin.
- Die CSP erlaubt nur Skripte, Schriften und Verbindungen vom eigenen Server; Bilder zusätzlich von `cdn.discordapp.com` für Profilbilder und Banner; Inline-Styles sind erlaubt, Inline-Skripte nicht.
- `/play` und `/feed` rufen keine internen Adressen ab (localhost, private Netze), auch nicht über DNS oder Weiterleitungen.
- Ein Shard je Bot, also höchstens 2500 Server.

## Aufbau

| Datei | Inhalt |
|---|---|
| `src/web.rs` | Routen, Herkunftsprüfung, Sicherheits-Header |
| `src/web/login.rs` | Anmeldung, Prüfung der Rechte, Cookies, erlaubte Hosts |
| `src/uptime.rs` | Messung der Verfügbarkeit, Meldungen und Warnungen |
| `src/web/uptime.rs` | Statusseite und ihre Einstellungen |
| `src/web/users.rs` | Benutzerverwaltung und Freigaben |
| `src/auth.rs` | Konten, Sitzungen und Bremse gegen Ausprobieren |
| `src/auth/accounts.rs` | Einladungen, Rechte je Bot und Verlauf |
| `src/manager.rs` | Bots anlegen, ändern, starten, stoppen; Status und Neuverbindung |
| `src/state.rs` | Datenbank, Sicherungen und Übernahme alter JSON-Dateien |
| `src/secret.rs` | Token-Typ mit geschwärzter Ausgabe und Verschlüsselung |
| `src/discord/presence.rs` | Status und Aktivitäten |
| `src/discord/profile.rs` | Name, Bilder und Beschreibung bei Discord |
| `src/discord/settings.rs` | Kanäle, Rollen und Formulare für die Weboberfläche |
| `src/discord/` | Verbindung und je ein Modul pro Funktion |
| `tests/api.rs` | HTTP- und Lebenszyklus-Tests mit simulierter Discord-Verbindung |
