# Discord Bot Management Interface

**[Anleitung mit Bildern](https://der-felix.github.io/Discord-Bot-Management-Interface/)** · [Herunterladen](https://github.com/Der-Felix/Discord-Bot-Management-Interface/releases) · [Technik und API](BACKEND.md)

![Video: Die Übersicht eines Bots baut sich aus Linien auf](docs/img/aufbau-film.webp)

Dieses Programm verwaltet mehrere Discord-Bots auf einem Rechner. In Befehlen und Dateinamen heißt es kurz `discord-bmi`. Der Rust-Prozess enthält den Webserver, die Gateway-Verbindungen, die Sprachwiedergabe und die gesamte Oberfläche. JavaScript zeichnet den Wireframe-Aufbau der Seite und verbindet die Bedienelemente mit der lokalen API. Für den Betrieb brauchst du weder Node.js noch einen separaten Webserver.

## Neu in 1.1.0

Deine YouTube-Anmeldungen liegen jetzt [in deinem Konto](#youtube-anmeldungen-im-konto). Du weist sie Bots oder einzelnen Discord-Servern zu, prüfst sie mit einem Klick und erfährst, wenn YouTube sie nicht mehr annimmt.

## Neu in 1.0.3

Der Musik-Assistent [exportiert deine YouTube-Anmeldung](#youtube-anmeldung-exportieren) als `cookies.txt` für den Bot. Installiere dafür die Erweiterung aus dem aktualisierten Dashboard neu.

## Neu in 1.0.2

Der Musik-Assistent öffnet den [Upload einer vorhandenen cookies.txt](#upload-aus-dem-musik-assistenten) direkt im Dashboard. App und Erweiterung tragen jetzt dieselbe Versionsnummer.

## Neu in 1.0.1

Öffne bei deinem Bot **Übersicht → Mehr zum Bot → YouTube-Anmeldung**. Dort siehst du, welche Anmeldung für den Bot oder Server gilt. Unter **Musik-Assistent für den Browser** findest du die Erweiterung und die Installationsanleitung. Der Assistent öffnet die Musikquellen und macht aus einem YouTube-Link einen Einzellink für `/play`. Er liest keine Cookies.

## Neu in 1.0.0

**Vor dem Update** sichert das Programm die bisherige Datenbank als `backups/discord-bmi-vor-update.db`. Die Umstellung auf Format 12 beginnt nur, wenn die Sicherung gelungen ist. Hebe die Kopie für die [Rückkehr zur bisherigen Version](#aktualisieren-und-zurück) auf. Eine einzelne DJ-Rolle bleibt erhalten. Lade nach dem Update offene Dashboard-Tabs neu.

- **Musik** unterstützt persönliche Playlists und Favoriten, den gemeinsamen Verlauf eines Servers sowie getrennte Rechte für die Steuerung. Nach einer unterbrochenen Sprachverbindung versucht der Bot, im bisherigen Kanal weiterzuspielen.
- **Einrichtung** begleitet dich vom ersten Bot bis zur Sicherung. Bei einem Bot mit Begrüßungen oder Rängen zeichnet die Diagnose eine Testkarte und meldet, wenn FFmpeg keine Schrift zeichnen kann.
- **Verwaltung → System** zeigt Versionen, Datenbank, freien Speicher, Sicherungen und den Zustand der Bots. Für Support kannst du einen anonymisierten Bericht erstellen.
- **Als App installieren** findest du unter „Mein Konto → Darstellung“. Unterstützte Geräte bieten am App-Symbol Schnellzugriffe auf Dashboard, Bots und Aktivität. Für den Zugriff brauchst du eine Verbindung zum Server.

Vorabversionen erhalten ein eigenes Docker-Tag. `latest` verweist auf die letzte stabile Veröffentlichung.

## Neu in 0.16.0

- **Musikquellen** findest du mit `Strg+K` oder `⌘K`. Als Besitzer kannst du für jeden Bot und seine Discord-Server unterschiedliche Anmeldungen hinterlegen. Der Browser verschlüsselt die von dir ausgewählte Datei vor dem Hochladen.
- **Musik** unterscheidet deine Wünsche von Vorschlägen. Ein ausgeschaltetes Autoplay legt keine weiteren Titel nach. Nach einem Stopp wartet auch das Radio im verbundenen Kanal auf einen neuen Wunsch oder eine neue Radioeinstellung.

## Neu in 0.15.1

Der Hotfix behebt Störgeräusche beim häufigen Wechsel zwischen Nightcore, Slowed, 8D und normaler Wiedergabe.

## Neu in 0.15.0

- **Suchen und anheften** geht mit `Strg+K` oder `⌘K`. Gib etwa „Nova Musik“ ein. Der Stern merkt sich den Treffer. Mit `?` findest du die Tastenkürzel und die Einführung.
- **Glocke und Diagnose** führen von einer Warnung zur passenden Einstellung. Unter „Messwerte“ vergleichst du Bots über eine Stunde bis zu 30 Tage. Der Verlauf beginnt mit dem ersten Start dieser Version.
- **Dashboard** bietet Vorlagen für Moderation, Musik und Administration. „Rückgängig“ oder `Strg+Z` nimmt beim Bearbeiten bis zu 30 Schritte zurück. Beim Export bleiben Namen, Texte, Adressen und konkrete Bots draußen. Beim Import ordnest du die Bots neu zu.
- **Alle Bots → Verlauf & Kopieren** zeigt die letzten 30 Fassungen von Name, Modulen und Regeln. Prüfe die Vorschau, bevor du Änderungen für mehrere Bots übernimmst. Bots mit geänderter Modulliste verbinden sich neu. Für jeden Bot siehst du einzeln, ob das Speichern geklappt hat.
- **Wirksame Rechte** zeigt bei den Konten, welche Freigaben zusammenkommen. Im Baukasten kannst du Abläufe mit Beispielen durchspielen, ohne etwas an Discord zu senden. Unter „Verfügbarkeit“ planst du Wartungen. Sie erscheinen auf der Statusseite. Die Messung läuft weiter.
- **Darstellung** bietet AMOLED und Nord, eine eigene Akzentfarbe und kompakte Abstände. Favoriten, Lesestand und persönliche Darstellung bleiben in diesem Browser.

Beim ersten Start ab 0.15.0 stellt das Programm ältere Datenbanken auf Format 11 um. Vorher legt es eine Kopie an. Für die Rückkehr zu 0.14.1 brauchst du den Stand vor der Umstellung.

## Bilder und Videos

Alle Bilder und Videos zeigen Beispiel-Bots. Größer und zum Anhalten findest du sie in der [Anleitung](https://der-felix.github.io/Discord-Bot-Management-Interface/#dashboard).

**Eigenes Dashboard:** Kacheln verschieben, an jeder Seite größer ziehen und mit einem Anker festhalten.

![Video: Kacheln im Dashboard verschieben, größer ziehen und festhalten](docs/img/kacheln-film.webp)

**Bot-Map:** Symbole verschieben, einen Bot öffnen und hineinzoomen.

![Video: Symbole auf der Bot-Map verschieben und zoomen](docs/img/karte-film.webp)

**Aktionen:** Eine Umfrage im Browser schreiben und starten.

![Video: Eine Umfrage im Dashboard starten](docs/img/aktionen-film.webp)

**Module:** Module und ganze Bereiche in die eigene Reihenfolge ziehen.

![Video: Module und Bereiche anordnen](docs/img/module-film.webp)

**Musik:** Titel hinzufügen, überspringen und lauter stellen.

![Video: Musik im Browser steuern](docs/img/musik-film.webp)

**Startseite:** Bots freigeben und festlegen, was Besucher ohne Anmeldung sehen.

![Video: Einen Bot freigeben und die Startseite wählen](docs/img/startseite-film.webp)

### Am Handy

<p align="center">
  <img src="docs/img/handy-film.webp" width="24%" alt="Video: Bedienung auf dem Handy" />
  <img src="docs/img/handy-menue.webp" width="24%" alt="Aufgeklapptes Menü auf dem Handy" />
  <img src="docs/img/handy-map.webp" width="24%" alt="Bot-Map auf dem Handy" />
  <img src="docs/img/handy-level.webp" width="24%" alt="Level-Einstellungen auf dem Handy" />
</p>

### Dashboard

| Bot-Map | Eigenes Dashboard |
|---|---|
| ![Bot-Map mit Modulbereichen, Bot und verbundenen Servern](docs/img/map.webp) | ![Eigenes Dashboard mit Auslastung, Bots, Auffälligkeiten, Notiz, Feed und Links](docs/img/dashboard.webp) |

| Alle Bots | Module |
|---|---|
| ![Liste mit vier Bots und ihrem Status](docs/img/bots.webp) | ![Seite Module mit fertigen Paketen und Modulen nach Bereichen](docs/img/module.webp) |

| Baukasten für Befehle und Abläufe | Elf Sprachen |
|---|---|
| ![Baukasten mit einem Ablauf für Vorschläge](docs/img/baukasten.webp) | ![Auswahl der elf Sprachen des Bots](docs/img/sprachen.webp) |

| Protokoll und „Bot prüfen“ | Aktivität aller Bots |
|---|---|
| ![Protokoll eines Bots mit dem Ergebnis von Bot prüfen](docs/img/protokoll.webp) | ![Seite Aktivität mit Filtern, Zeitleiste und Einträgen](docs/img/aktivitaet.webp) |

| Statusseite | Warteschlange für Gäste |
|---|---|
| ![Statusseite mit drei Bots und einer gemeldeten Störung](docs/img/statusseite.webp) | ![Warteschlange im Browser mit laufendem Titel und Wunschfeld](docs/img/warteschlange.webp) |

| Benutzer und Gruppen | Eigenes Zertifikat |
|---|---|
| ![Verwaltung mit Konten, Gruppen und zweitem Faktor](docs/img/benutzer.webp) | ![Verwaltung mit dem Reiter HTTPS](docs/img/https.webp) |

| Fertige Pakete | Willkommen | Level |
|---|---|---|
| ![Dialog mit den vier Paketen](docs/img/pakete.webp) | ![Formular für die Begrüßung](docs/img/willkommen.webp) | ![Formular für Level und Belohnungen](docs/img/level.webp) |

| Status und Aktivität | Profil in Discord |
|---|---|
| ![Dialog mit Vorschau, Status und Aktivitäten](docs/img/status.webp) | ![Dialog mit Name, Beschreibung und Bildern](docs/img/profil.webp) |

| Rangkarte in Discord | Begrüßungskarte in Discord |
|---|---|
| ![Rangkarte mit Level, Platz und Fortschritt](docs/img/rang.webp) | ![Begrüßungskarte mit Profilbild und Namen](docs/img/begruessung.webp) |

## Start

Das Programm läuft unter Linux, Windows und macOS. Fertige Archive liegen unter [Releases](https://github.com/Der-Felix/Discord-Bot-Management-Interface/releases), du kannst es aber auch [selbst bauen](#selbst-bauen).

Öffne nach dem Start [http://127.0.0.1:9090](http://127.0.0.1:9090). Beim ersten Mal legst du dein Konto mit Name und Passwort an, es bekommt alle Rechte als Admin. [Weitere Leute](#benutzer-und-rechte) lädst du danach ein. Das Dashboard lauscht nur auf dem Rechner selbst. Für den Zugriff von außen nimmst du einen SSH-Tunnel oder eine [eigene Domain mit HTTPS](#eigene-domain-mit-https).

### Linux-Server mit systemd

```sh
tar -xzf discord-bmi-linux-x86_64.tar.gz
sudo ./discord-bmi/install.sh
```

Für ARM-Server nimmst du `discord-bmi-linux-arm64.tar.gz`. Das Skript legt den Benutzer `discord-bmi` an, installiert das Programm nach `/opt/discord-bmi` und startet es als Dienst, auch nach jedem Neustart des Servers. Unter Debian und Ubuntu installiert es FFmpeg, espeak-ng und eine Schriftart mit, auf anderen Systemen nennt es fehlende Programme. `yt-dlp` lädt es von GitHub und aktualisiert es täglich. Bots und Musik liegen in `/var/lib/discord-bmi`.

Unter Debian und Ubuntu sichert das Skript auch den Server ab: Sicherheitsupdates kommen jeden Tag von selbst, und eine Firewall (`ufw`) lässt von außen nur SSH und mit eigener Domain die Webseiten durch. Gibt es schon eine Firewall oder sind andere Programme von außen erreichbar, ändert es daran nichts und sagt dir, was zu tun ist. Willst du das nicht, hängst du `--ohne-firewall` oder `--ohne-updates` an. Viele Anbieter haben zusätzlich eine eigene Firewall im Kundenbereich, die stellst du dort ein.

Das Dashboard öffnest du von deinem PC aus über einen SSH-Tunnel. Lass das Fenster offen und rufe dann `http://127.0.0.1:9090` auf. Läuft das Programm auch auf deinem PC, beende es vorher, sonst ist der Port belegt.

```sh
ssh -N -L 9090:127.0.0.1:9090 benutzer@server
```

| Aufgabe | Befehl |
|---|---|
| Protokoll ansehen | `journalctl -u discord-bmi -f` |
| Neu starten | `sudo systemctl restart discord-bmi` |
| Aktualisieren | neues Archiv entpacken und `install.sh` erneut ausführen, siehe [Aktualisieren und zurück](#aktualisieren-und-zurück) |
| Sichern | siehe [Sicherung an einem zweiten Ort](#sicherung-an-einem-zweiten-ort) |
| Verlauf der Änderungen im Systemprotokoll | `journalctl -u discord-bmi --grep verlauf` |

YouTube lehnt Anfragen aus Rechenzentren öfter ab als vom Anschluss zu Hause. Dann helfen eigene Cookies, siehe [Eigene Optionen und Anmeldung](#eigene-optionen-und-anmeldung).

### Eigene Domain mit HTTPS

Mit einer Domain öffnest du das Dashboard ohne Tunnel, auch am Handy. [Caddy](https://caddyserver.com) kümmert sich um die Verschlüsselung und erneuert das Zertifikat von selbst.

1. Lege das erste Konto über den SSH-Tunnel an. Über die Domain geht das nicht, damit dir kein Fremder zuvorkommt.
2. Leite die Domain beim Anbieter auf die Adresse deines Servers. Hat der Anbieter eine eigene Firewall, gib dort die Ports 80 und 443 frei. Port 9090 bleibt geschlossen.
3. Rufe das Installationsskript mit der Domain auf. Die zweite für die [Statusseite](#verfügbarkeit-und-statusseite) kannst du weglassen.

   ```sh
   sudo ./discord-bmi/install.sh --domain bots.example.org --status status.example.org
   ```

Unter Docker schreibst du stattdessen diese Zeilen in die Datei `.env` neben `compose.yaml` und rufst `docker compose up --detach` auf:

```sh
COMPOSE_PROFILES=https
DISCORD_BMI_DOMAIN=bots.example.org
DISCORD_BMI_STATUS_DOMAIN=status.example.org
```

Über die Domain brauchen Admins und alle, die Benutzer verwalten oder den Verlauf sehen, einen Passkey oder die Authenticator-App. Beim ersten Mal führt dich das Dashboard durch die Einrichtung. Was sonst zum Betrieb im Internet gehört und wie das Programm zu den Vorgaben des BSI steht, liest du in [SECURITY.md](SECURITY.md).

#### Eigenes Zertifikat hochladen

Ohne Caddy geht es auch: Unter **Verwaltung → HTTPS** trägt ein Admin die Domain ein und lädt Zertifikat und privaten Schlüssel als PEM-Dateien hoch. Das Programm nimmt HTTPS dann selbst an, ohne Neustart. Ein Zertifikat, das nicht zum Schlüssel oder zur Domain passt oder abgelaufen ist, lehnt es ab. Den Schlüssel speichert es verschlüsselt und zeigt ihn nie wieder an.

- **Erneuern:** Lade vor dem Ablauf das neue Zertifikat an derselben Stelle hoch. 14 Tage vorher erscheint jeden Tag eine Warnung unter **Aktivität**.
- **Dateien statt Hochladen:** Erneuert ein anderes Programm das Zertifikat, zum Beispiel Certbot, setzt du `DISCORD_BMI_TLS_CERT` und `DISCORD_BMI_TLS_KEY` auf die beiden PEM-Dateien, dazu `DISCORD_BMI_URL`. Der Dienst muss sie lesen dürfen. Geänderte Dateien liest er stündlich neu ein.
- **Port 443:** Der Dienst aus `install.sh` darf ihn öffnen. Unter Docker nimmst du einen Port ab 1024, zum Beispiel `bots.example.org:8443`, oder erlaubst auf dem Server `sysctl net.ipv4.ip_unprivileged_port_start=80`. Unter Windows fragt die Firewall beim ersten Mal nach.
- **Nur TLS 1.3:** Aktuelle Browser bekommen immer TLS 1.3. TLS 1.2 bleibt für ältere Geräte an, nur mit starken Verfahren. Mit dem Haken **Nur TLS 1.3 erlauben** schaltest du es ab.
- **Firewall:** Gib den Port und, für die Weiterleitung, Port 80 frei, unter Ubuntu mit `sudo ufw allow 443/tcp` und `sudo ufw allow 80/tcp`.

#### Als App installieren

Das Dashboard läuft auch als App, mit eigenem Symbol und eigenem Fenster. Den Knopf findest du unter **Personen-Symbol → Darstellung → Als App**. Auf iPhone und iPad tippst du in Safari auf **Teilen** und dann auf **Zum Home-Bildschirm**. Die App braucht HTTPS oder das Gerät, auf dem das Programm läuft, und immer eine Verbindung zum Server. Sie aktualisiert sich mit dem Programm.

#### Eigener Proxy

Hast du schon einen eigenen Proxy, trägst du die Adresse unter **Verwaltung → HTTPS → Webserver davor** ein oder setzt `DISCORD_BMI_URL=https://bots.example.org` in `/etc/discord-bmi.env`. Was dort steht, hat Vorrang vor dem Dashboard. Der Proxy muss den Host unverändert weitergeben und die Adresse des Besuchers an `X-Forwarded-For` anhängen.

### Benutzer und Rechte

Jeder hat ein eigenes Konto und sieht nur seine eigenen Bots und die, die ihm jemand freigibt. Admins sehen und verwalten alles. Offen registrieren kann sich niemand.

- **Einladen:** Unter **Verwaltung → Einladungen** legst du fest, wie lange der Link gilt (1 Stunde bis 30 Tage), für wie viele Personen und welche Gruppen sie bekommen. Du gibst ihn weiter oder lässt ihn per Mail schicken. Name und Passwort wählt jede Person selbst.
- **Mit Discord anmelden:** Wer auf Discord einen Server verwaltet, stellt die Bots dort ohne eigenes Konto ein, siehe [unten](#anmeldung-mit-discord).
- **Auf Zeit:** Ein Konto kann nach einer Zahl von Tagen von selbst ablaufen. Sperren kannst du jedes Konto jederzeit, seine Bots laufen weiter.
- **Gruppen:** Eine Gruppe gibt ihren Mitgliedern Zugriff auf bestimmte oder alle Bots, eine Zahl eigener Bots, die Benutzerverwaltung oder den Verlauf. Vorlagen gibt es für Zuschauer, Betreuer, Bot-Bauer und Benutzerverwaltung.
- **Benutzer verwalten ohne Admin:** Wer das über eine Gruppe darf, vergibt nur Gruppen, in denen er selbst ist, und keine Rechte, die er nicht hat.
- **Freigeben:** Über **Freigeben** beim Bot gibst du einem einzelnen Konto Zugriff.
- **Regeln für alle:** Unter **Verwaltung → Sicherheit** verlangst du den zweiten Faktor von allen, bestimmst die Mindestlänge der Passwörter und legst fest, wann sich unbenutzte Geräte abmelden und unbenutzte Konten gesperrt werden.

| Recht am Bot | Erlaubt |
|---|---|
| Ansehen | Status, Server und Module sehen |
| Verwalten | dazu starten, stoppen und alles einstellen |
| Besitzer | dazu Token, API-Schlüssel, Freigaben und Löschen |

Löschst du ein Konto, laufen seine Bots weiter und gehören dann nur noch den Admins. Die Liste der Musikquellen gilt für alle Bots, deshalb ändern sie nur Admins. Ohne [eigene Domain](#eigene-domain-mit-https) öffnen sich Links nur auf dem Gerät, auf dem das Programm läuft, oder über einen SSH-Tunnel.

### Anmeldung mit Discord

Wer auf Discord „Server verwalten“ darf, kann sich mit seinem Discord-Konto anmelden und die Bots auf seinem eigenen Server einstellen. Andere Server, Bots, Tokens, Konten und den Verlauf sieht er nicht. Das Dashboard muss er dafür erreichen können, sinnvoll ist es also mit [eigener Domain](#eigene-domain-mit-https).

1. Öffne unter **Verwaltung → Discord** die Einrichtung. Dort steht die Adresse, die du brauchst.
2. Trag sie im [Developer Portal](https://discord.com/developers/applications) bei einer deiner Anwendungen unter **OAuth2 → Redirects** ein und speichere.
3. Kopiere von derselben Seite Client-ID und Client-Secret ins Dashboard. Es prüft beides bei Discord und speichert das Secret verschlüsselt.
4. Setze bei jedem Bot, für den das gelten soll, unter **Freigeben** den Haken für Serververwalter.

Voreingestellt kommen nur Discord-Konten mit Zwei-Faktor-Anmeldung herein. Bei jeder Änderung fragt der Bot Discord, ob das Recht noch besteht, und merkt sich die Antwort höchstens 30 Sekunden. Rollen vergibt ein Serververwalter über das Dashboard nur, wenn er es in Discord auch dürfte. Nach zwölf Stunden meldet er sich neu an.

Auf seinem Server stellt er alles ein, was dort auch die Befehle für „Server verwalten“ erlauben. Dazu gehören beim KI-Chat das Modell und die Zahl der Fragen, die über deinen API-Schlüssel laufen.

### Datenschutz

Betreibst du Bots für andere, bist du für ihre Daten verantwortlich. Das Programm nimmt dir dabei ab, was es kann. Eine Rechtsberatung ersetzt es nicht.

- **Auskunft und Löschen:** Mit `/privacy` sieht jedes Mitglied, was der Bot auf diesem Server gespeichert hat, lädt es herunter oder löscht es. Verwarnungen und offene Vorgänge löscht nur das Team, beim Bot unter **Datenschutz**.
- **Fristen:** Verlässt jemand den Server oder wird der Bot entfernt, verschwinden die Daten nach 30 Tagen, Verwarnungen nach einem Jahr. Beides stellst du je Server unter **Datenschutz** ein.
- **Zustimmung:** Vor der ersten Frage an den KI-Chat und der ersten Übersetzung zeigt der Bot, wohin der Text geht. Ohne Zustimmung schickt er nichts ab.
- **Eigenes Konto:** Unter **Personen-Symbol → Konto** lädt jeder seine Daten herunter oder löscht sein Konto. Der Name verschwindet nach 90 Tagen auch aus dem Verlauf.
- **Impressum und Datenschutzerklärung:** Unter **Verwaltung → Rechtliches** hinterlegst du beide. Sie stehen dann auf der Anmeldeseite, der Statusseite und bei `/privacy`. Auf Wunsch entsteht ein Entwurf, der zu den eingeschalteten Modulen passt. Lies ihn durch und lass ihn im Zweifel prüfen.

Mit dem Anbieter deines Servers schließt du einen Vertrag zur Auftragsverarbeitung ab, meist geht das in dessen Kundenbereich.

### Sicherung an einem zweiten Ort

Jeden Tag legt das Programm eine Kopie der Datenbank in den Ordner `backups`, die letzten 14 bleiben. Geht der Server kaputt, sind sie mit weg. Deshalb kann es zusätzlich jeden Tag eine verschlüsselte Kopie an einen anderen Ort schicken, zum Beispiel in deine Nextcloud. Dort bleibt für jeden Tag im Monat eine.

1. Lege in der Nextcloud einen Ordner und ein eigenes App-Passwort an. Andere Anbieter gehen auch, wenn sie WebDAV können.
2. Trag beides unter **Verwaltung → Sicherung** ein. Das Dashboard sichert sofort zur Probe.
3. Es zeigt dir einmal den Wiederherstellungsschlüssel. Bewahre ihn getrennt vom Server auf, zum Beispiel im Passwortmanager. **Ohne ihn ist die Sicherung wertlos.**

Statt oder zusätzlich zur Nextcloud geht auch ein Ordner auf einem anderen Laufwerk. Den legst du auf dem Server mit `DISCORD_BMI_BACKUP_DIR` fest und schaltest die Sicherung dann ebenfalls im Dashboard ein. Unter Linux gibst du dem Dienst den Ordner frei:

```sh
sudo install -d -o discord-bmi -m 700 /mnt/sicherung/discord-bmi
echo 'DISCORD_BMI_BACKUP_DIR=/mnt/sicherung/discord-bmi' | sudo tee -a /etc/discord-bmi.env
sudo mkdir -p /etc/systemd/system/discord-bmi.service.d
printf '[Service]\nReadWritePaths=/mnt/sicherung/discord-bmi\n' | sudo tee /etc/systemd/system/discord-bmi.service.d/sicherung.conf
sudo systemctl daemon-reload && sudo systemctl restart discord-bmi
```

**Zurückholen:** Installiere das Programm auf dem neuen Gerät, beende es und verschiebe dort eine schon vorhandene Datenbank samt Schlüsseldatei. Lade die Sicherung herunter und rufe den Befehl auf. Er fragt nach dem Schlüssel und überschreibt nie etwas.

| Installation | Befehl |
|---|---|
| Linux-Dienst | `sudo -u discord-bmi env DISCORD_BMI_STATE=/var/lib/discord-bmi/discord-bmi.db /opt/discord-bmi/discord-bmi wiederherstellen /tmp/DATEI` |
| Docker | `docker compose run --rm -v /pfad/DATEI:/sicherung:ro discord-bmi /opt/discord-bmi/discord-bmi wiederherstellen /sicherung` |
| Windows | im Ordner des Programms `.\discord-bmi.exe wiederherstellen DATEI` |
| macOS | im Ordner des Programms `./discord-bmi wiederherstellen DATEI` |

Stammt die Sicherung von einem Windows-PC oder holst du sie auf einem zurück, trägst du die Tokens und Schlüssel danach neu ein. Windows bindet sie an das Benutzerkonto. Musik, Sounds und Cookies sind in keiner Sicherung.

### Mails verschicken

Unter **Verwaltung → E-Mail** trägst du den Mailserver deines Anbieters ein. Beim Speichern schickt das Dashboard eine Testmail. Danach verschickt es Einladungen, Links für vergessene Passwörter und Warnungen, zum Beispiel bei einem neuen Gerät. Jeder hinterlegt seine Adresse selbst unter **Personen-Symbol → E-Mail** und bestätigt sie per Link. Auf Wunsch kommt auch eine Mail, wenn ein Bot ausfällt. Empfangen kann das Dashboard nichts.

### Sicherheitscheck

![Sicherheitscheck mit laufender Version und den offenen Punkten](docs/img/system.webp)

Unter **Verwaltung → System** sehen Admins, was noch offen ist: Admins ohne zweiten Faktor, fehlende oder alte Sicherungen, ein ablaufendes Zertifikat, wenig Speicherplatz, fehlende Rechtstexte oder ein altes `yt-dlp`. Eine Schaltfläche führt jeweils zur passenden Seite. Ist das Dashboard aus dem Internet erreichbar, urteilt der Check strenger.

### Aktualisieren und zurück

![Seite „Version & Updates“ mit den Neuerungen und den Befehlen zum Aktualisieren](docs/img/version.webp)

Unten in der Seitenleiste steht, welche Version läuft. Ein Klick darauf zeigt jedem Konto, was sich in jeder Version geändert hat.

Einmal am Tag fragt der Server bei GitHub nach der neuesten Version. Gibt es eine, sehen Admins dort „Update“, die Neuerungen und die passenden Befehle zum Kopieren. Auf derselben Seite schaltest du die tägliche Suche ab. Installiert wird nichts von selbst. Alle Änderungen stehen auch in der [Änderungsliste](CHANGELOG.md).

**Aktualisieren:** Beende das Programm, ersetze es durch das neue und starte wieder. Braucht die neue Version einen anderen Aufbau der Datenbank, legt sie vorher eine Kopie an: `backups/discord-bmi-vor-update.db`. Sie bleibt 14 Tage.

**Zurück:** Eine ältere Version öffnet eine umgebaute Datenbank nicht und ändert nichts daran. Beende das Programm, verschiebe `discord-bmi.db`, `discord-bmi.db-wal` und `discord-bmi.db-shm`, kopiere `backups/discord-bmi-vor-update.db` als `discord-bmi.db` an ihre Stelle und starte die alte Version. Was seit dem Update dazukam, fehlt dann.

### Überwachung mit Checkmk

Checkmk zeigt jeden Bot als eigenen Dienst, dazu die Zahl der Bots online, das Alter der letzten Sicherung, auch am zweiten Ort, falsche Anmeldungen und ob es eine neue Version gibt. Unter **Verwaltung → Überwachung** erstellst du zuerst einen Schlüssel. Er kann nur diesen Zustand lesen. Die Skripte liegen im Archiv und in [`deploy/checkmk`](deploy/checkmk).

**Mit dem Agent unter Linux:**

```sh
sudo install -m 755 discord-bmi/discord_bmi /usr/lib/check_mk_agent/plugins/
printf 'URL=http://127.0.0.1:9090\nKEY=%s\n' 'bmi_…' | sudo install -m 600 /dev/stdin /etc/check_mk/discord_bmi.cfg
```

**Mit dem Agent unter Windows** kopierst du `discord_bmi.ps1` nach `C:\ProgramData\checkmk\agent\plugins` und legst die Datei `C:\ProgramData\checkmk\agent\config\discord_bmi.cfg` mit denselben zwei Zeilen an.

**Ohne Agent** ruft der Checkmk-Server das Dashboard selbst ab. Lege Skript und Einstellungen auf ihm ab, mit `https://` und deiner Domain als `URL`, und trage unter „Individual program call instead of agent access“ ein: `~/local/bin/discord_bmi ~/etc/discord_bmi.cfg`.

Danach findet die Diensterkennung von Checkmk die neuen Dienste.

### Viele Bots und große Bots

Ein einzelner Prozess schafft bis zu 1000 Bots. Bei einigen Hundert lohnt es sich, sie zu verteilen: Dann läuft das Dashboard für sich, und stürzt ein Prozess ab, laufen die Bots der anderen weiter. Das Programm startet ihn selbst neu.

```sh
echo 'DISCORD_BMI_WORKERS=4' | sudo tee -a /etc/discord-bmi.env
sudo systemctl restart discord-bmi
```

Unter Docker gehört die Zeile in die Datei `.env`. Möglich sind 2 bis 32 Prozesse mit je bis zu 1000 Bots, alle auf demselben Rechner. Nimm höchstens so viele, wie er Prozessorkerne hat. Bots und Einstellungen bleiben gleich, du kannst jederzeit zurückwechseln.

Im Test mit nachgemachten Bots auf je zehn kleinen Servern brauchten 1000 Bots etwa 600 MB Arbeitsspeicher und 3000 Bots in vier Prozessen etwa 2 GB. Echte Bots auf großen Servern brauchen mehr.

Ist ein Bot auf mehr als 2500 Servern, verlangt Discord mehrere Verbindungen. Das Programm fragt beim Start, wie viele es sein sollen, und baut sie nacheinander auf, etwa alle fünf Sekunden eine.

### Verfügbarkeit und Statusseite

Das Programm misst alle 15 Sekunden, ob deine Bots online sind. Beim Bot öffnest du unter **Verfügbarkeit** die letzten 90 Tage. Stoppst du einen Bot selbst, zählt das nicht als Ausfall. Stand das Programm oder der Rechner still, schon.

- **Statusseite:** Unter [http://127.0.0.1:9091](http://127.0.0.1:9091) steht eine Seite ohne Anmeldung. Sie zeigt nur Bots, für die der Besitzer **Diesen Bot auf der Seite zeigen** einschaltet, mit Name, Verfügbarkeit, Ausfällen und Meldungen. Jeder Bot hat auch einen eigenen Link.
- **Bots freigeben:** Der Punkt **Statusseite** im Menü zeigt die Adresse und alle deine Bots mit je einem Schalter.
- **Startseite:** Dort legt ein Admin auch fest, was Besucher ohne Anmeldung an der Adresse des Dashboards sehen: die Anmeldung, nur den Namen des Programms oder die freigegebenen Bots. Anmelden geht immer unter `/anmelden`, und wer angemeldet ist, landet direkt im Dashboard.
- **Mehr zeigen:** Unter **Was Besucher sehen** wählst du einzeln, was die Seite noch verrät: Profilbild, Zahl der Server und Mitglieder, seit wann der Bot verbunden ist, Antwortzeit, benutzte Befehle, was der Bot kann, ein Knopf zum Einladen, der laufende Titel und eine kurze Beschreibung. Ohne deine Wahl steht nichts davon dort. Namen von Servern und Mitgliedern oder Tokens zeigt die Seite nie. Profilbilder liefert dein Server selbst aus, Discord erfährt also nichts von den Besuchern.
- **Meldungen:** Störungen und Wartungen trägst du selbst ein und beendest sie wieder.
- **Warnung in Discord:** Mit einem Webhook schreibt das Programm in einen Kanal, wenn ein Bot länger als zwei Minuten weg ist, und danach eine Entwarnung. Fällt der ganze Rechner aus, kann es sich erst melden, wenn er wieder läuft. Dafür brauchst du einen Dienst von außen, der die Statusseite regelmäßig aufruft.

- **Eigene Feeds:** Unter **Verwaltung → Feeds** baust du RSS-Feeds und schreibst Beiträge dafür. Auf Wunsch kommen Störungen, Wartungen und Ausfälle der öffentlichen Bots von selbst hinein. Jeder kann sie ohne Konto abonnieren, sie liegen neben der Statusseite unter `/feed/name.xml`.
- **Von außen ansehen:** Unter **Personen-Symbol → Von außen** siehst du die Statusseite, die Seiten der Bots, die Feeds und die Rechtstexte so, wie Besucher sie sehen, für Computer und Handy.

Damit andere die Seite sehen, gibst du ihr eine zweite Domain, siehe [Eigene Domain mit HTTPS](#eigene-domain-mit-https). Mit einem eigenen Proxy leitest du sie auf `127.0.0.1:9091` und setzt `DISCORD_BMI_STATUS_URL=https://status.example.org` in `/etc/discord-bmi.env`. Das Dashboard selbst brauchst du dafür nicht öffentlich zu machen.

### Anmeldung und Passwort

Am einfachsten und sichersten meldest du dich mit einem **Passkey** an, also mit Fingerabdruck, Gesicht oder PIN deines Geräts. Unter **Personen-Symbol → Anmeldung** legst du ihn an. Passkeys gehen über deine eigene Domain und auf dem Gerät selbst unter `http://localhost:9090`, nicht unter `127.0.0.1`. Ein Passkey gilt nur für die Adresse, unter der er angelegt ist.

**Authenticator-App:** Ebenfalls unter **Anmeldung** scannst du einen QR-Code. Danach fragt das Dashboard nach dem Passwort auch nach dem Code aus der App.

Mit dem ersten zweiten Faktor bekommst du zehn Ersatzcodes, jeder gilt einmal. Bewahre sie getrennt vom Handy auf.

- Ein Passwort braucht mindestens zwölf Zeichen. Unter **Verwaltung → Sicherheit** verlangst du bis zu 64. Wer ein kürzeres hat, legt nach der nächsten Anmeldung zuerst ein neues fest. Das Dashboard lehnt leicht zu erratende ab und solche, die in bekannten Datenlecks stehen. Dafür fragt es bei `api.pwnedpasswords.com` nach und sendet nur die ersten fünf Zeichen einer Prüfsumme. Ein Admin kann das abschalten.
- Nach 12 Stunden ohne Benutzung und spätestens nach sieben Tagen meldest du dich neu an.
- Bevor du Konten, Rechte, Tokens oder Passkeys änderst, fragt das Dashboard noch einmal nach Passkey oder Passwort, wenn die letzte Anmeldung länger als zehn Minuten her ist.
- Nach fünf falschen Versuchen muss die Adresse 15 Minuten warten. Bereits angemeldete Geräte arbeiten weiter.
- Unter **Personen-Symbol → Geräte** siehst du alle angemeldeten Geräte mit ihrer IP-Adresse und meldest einzelne oder alle ab. Die Adressen siehst nur du, mit dem Abmelden sind sie gelöscht.

Hast du dein Passwort vergessen, schickt dir die Anmeldeseite einen Link, wenn ein Mailserver eingerichtet und deine Adresse bestätigt ist. Sonst erstellt ihn ein Admin unter **Verwaltung → Konten**. Dabei verliert das Konto auch seine Passkeys. Bist du selbst der einzige Admin, rufst du auf dem Rechner, auf dem das Programm läuft, diesen Befehl auf. Er zeigt dir so einen Link und schaltet den zweiten Faktor dieses Kontos ab. Bei mehreren Konten hängst du den Namen an. Bots und Einstellungen bleiben erhalten.

| Installation | Befehl |
|---|---|
| Linux-Dienst | `sudo -u discord-bmi env DISCORD_BMI_STATE=/var/lib/discord-bmi/discord-bmi.db /opt/discord-bmi/discord-bmi passwort-zuruecksetzen` |
| Docker | `docker compose exec discord-bmi /opt/discord-bmi/discord-bmi passwort-zuruecksetzen` |
| Windows | im Ordner des Programms `.\discord-bmi.exe passwort-zuruecksetzen` |
| macOS | im Ordner des Programms `./discord-bmi passwort-zuruecksetzen` |

Kommst du von Version 0.4, heißt dein Konto zuerst `admin`, das Passwort bleibt.

### Docker auf einem Linux-Server

```sh
git clone https://github.com/Der-Felix/Discord-Bot-Management-Interface.git discord-bmi
cd discord-bmi
docker compose pull
docker compose up --detach
```

Der Container nutzt das Netz des Servers, damit das Dashboard nur dort erreichbar bleibt. Öffne es über denselben SSH-Tunnel. Bots und Musik liegen im Volume `discord-bmi`.

Das fertige Image für Intel, AMD und ARM heißt `ghcr.io/der-felix/discord-bot-management-interface`:

| Tag | Was du bekommst |
|---|---|
| `latest` | immer die neueste Version, das ist die Voreinstellung |
| `1.0` oder `1` | die neueste aus dieser Reihe |
| `1.0.2` | genau diese Version |

**Aktualisieren:** `docker compose pull` und danach `docker compose up --detach`. Das Image wird jede Woche neu gebaut, damit `yt-dlp` und Debian aktuell bleiben. Es lohnt sich also auch ohne neue Version. Von selbst geht es zum Beispiel jeden Montag mit dieser Zeile in `crontab -e`, der Ordner ist deiner:

```
30 6 * * 1 cd /opt/discord-bmi-docker && docker compose pull --quiet && docker compose up --detach
```

**Feste Version:** Schreib `DISCORD_BMI_VERSION=1.0.2` in die Datei `.env` neben `compose.yaml`.

**Selbst bauen:** `docker compose up --build --detach` baut das Image aus dem Quelltext.

### Windows

Entpacke `discord-bmi-windows-x86_64.zip`, öffne `discord-bmi.exe` und lasse das Fenster offen. Lege `ffmpeg.exe` und `yt-dlp.exe` für Musik daneben oder in den PATH.

### macOS

Nimm `discord-bmi-macos-arm64.tar.gz` für Macs mit Apple-Chip, sonst `discord-bmi-macos-x86_64.tar.gz`. Fehlt die Datei bei einer ganz neuen Version, wird sie noch gebaut und kommt später dazu. Das Programm ist nicht bei Apple signiert, deshalb hebst du nach dem Entpacken die Sperre für Downloads auf.

```sh
tar -xzf discord-bmi-macos-arm64.tar.gz
cd discord-bmi
xattr -d com.apple.quarantine discord-bmi
./discord-bmi
```

FFmpeg und `yt-dlp` installierst du mit `brew install ffmpeg-full yt-dlp`. Das normale `ffmpeg` von Homebrew spielt auch Musik, kann aber keine Schrift zeichnen. Dann fehlen die Bildkarten für Ränge und Begrüßungen.

### Selbst bauen

Du brauchst aktuelles stabiles Rust, einen C/C++-Compiler und CMake. Unter Debian und Ubuntu installierst du die Werkzeuge mit `sudo apt install build-essential cmake ca-certificates`, unter macOS mit `xcode-select --install` und `brew install cmake`, unter Windows mit den Visual Studio C++ Build Tools.

```sh
cargo build --locked --release
./target/release/bot-manager
```

Bricht der Build bei `libopus_sys` ab, weil CMake zu neu ist, setze vorher die Umgebungsvariable `CMAKE_POLICY_VERSION_MINIMUM` auf `3.5`. Auf einem Linux-Server richtet danach `sudo ./deploy/install.sh` den Dienst ein. Mit Strg+C oder SIGTERM beendest du den Server und trennst die Bots.

## Mit einem Namen anfangen

Am einfachsten geht es über **Einrichtung starten** auf der Übersicht oder **Hilfe → Geführte Einrichtung**. Wähle einen Bot aus oder erstelle einen Entwurf. Nach dem Verbinden wählst du die Module. Daraus ergeben sich die benötigten Rechte und der Einladungslink. Du kannst jederzeit unterbrechen und über die Hilfe weitermachen.

Öffne **Funktionstest**, starte die Prüfung und probiere in Discord `/menu` aus. Das Dashboard erkennt, ob seit dem Öffnen ein Befehl für den Bot eingegangen ist. Prüfe die Antwort direkt im Textkanal. Im letzten Schritt siehst du als Admin den Stand der Sicherungen. Nach dem Neuladen der Seite kannst du die Prüfung erneut starten.

Wenn du lieber über die Bot-Map arbeitest, geh so vor.

1. Wähle **Bot erstellen**, gib deinem Bot einen lokalen Namen und klicke auf **Bot anlegen**. Die [Bot-Map](http://127.0.0.1:9090/#map) zeigt den Entwurf. Du kannst Module schon vor dem Verbinden ausprobieren und konfigurieren.
2. Klicke auf **Token einrichten**. Erstelle im [Discord Developer Portal](https://discord.com/developers/applications) eine eigene Anwendung für den Bot. Kopiere unter „Bot“ den Token und trage ihn ausschließlich im lokalen Formular ein. Beim Start ersetzt der Bot die globalen Slash-Befehle dieser Anwendung. Das Löschen einer Instanz entfernt die Anwendung und ihre registrierten Befehle bei Discord nicht.
3. Klicke in der Map auf **Server-Werkzeuge** und dann auf **Basics**. Die Anleitung erklärt die ersten Befehle. Wähle **Modul einrichten** und **Speichern**. Jedes weitere Modul hat eine eigene Anleitung.
4. Klicke auf **Starten**. Sobald der Bot online ist, öffnet **Bot einladen** die Installation bei Discord. Erlaube das Anzeigen von Kanälen, das Senden von Nachrichten und das Einbetten von Links. Prüfe unter **Verwalten → Benötigte Discord-Rechte** die weiteren Berechtigungen. Rufe im Textkanal `/menu` oder bei aktivierten Basics `/ping` auf. Die Registrierung globaler Befehle kann etwas dauern.

## Die Bot-Map lesen

Die Map zeigt für jeden Bot die sechs Bereiche und die Discord-Server. Durchgezogene blaue Linien markieren Bereiche mit aktivierten Modulen und erreichbare Server. Getrennte Bots zeigen ihre zuletzt bekannten Server.

- **Verschieben:** Zieh die Symbole dorthin, wo du sie haben willst. Die Plätze merkt sich dein Konto.
- **Auswählen:** Ein Klick wählt ein Symbol aus. Mit Strg oder einem aufgezogenen Rahmen wählst du mehrere und verschiebst sie zusammen, auch mit den Pfeiltasten.
- **Öffnen:** Die Leiste zur Auswahl führt zu den Modulen des Bereichs oder zeigt alle Bots eines Servers. Ein Doppelklick geht genauso.

Am Handy bleiben die Symbole an ihrem Platz, ein Tipp öffnet sie. Wähle **Alle Server**, um den Filter zurückzusetzen.

Zum Ändern des Tokens musst du einen laufenden Bot stoppen. Wechselst du damit zu einem anderen Discord-Bot, löscht das Programm die bisherigen Serverdaten, Playlists, Musikeinstellungen, Begrüßungen, Reaktionsrollen-Zuordnungen und Gewinnspiele. Name, Module und Regeln bleiben erhalten.

## Einen vorhandenen Bot anpassen

Wähle den Bot in der Seitenleiste und öffne **Verwalten**. Hier kannst du den lokalen Namen ändern, Module ein- oder ausschalten und den Regeltext bearbeiten. Der Token bleibt erhalten. Du kannst auch direkt unter **Module** eine Funktion auswählen und die gewünschte Instanz auswählen. Bereits aktivierte Module bleiben dabei ausgewählt.

Die Konfiguration gilt auf allen Discord-Servern der Instanz. Wenn du die Modulauswahl bei einem laufenden Bot änderst, verbindet er sich neu. Dabei wird laufende Musik unterbrochen. Ein gestoppter Bot bleibt gestoppt. Überprüfe vor dem Aktivieren der Moderation die Rollen und Berechtigungen für „Mitglieder moderieren“ und „Nachrichten verwalten“.

**Alles bleibt gespeichert.** Das Programm sichert Bots, Status, Module, Regeln, Gewinnspiele, Reaktionsrollen, Begrüßungen, Playlists und Klangeinstellungen in der SQLite-Datenbank `discord-bmi.db` im Startordner. Einen eigenen Datenbankserver brauchst du nicht. Was du im Dashboard änderst, liegt auf der Platte, sobald „gespeichert“ erscheint. Punkte und Ähnliches aus Discord folgen alle zwei Sekunden. Den Pfad ändert die Umgebungsvariable `DISCORD_BMI_STATE`. Bots, die beim Beenden oder bei einem Absturz liefen, verbinden sich beim nächsten Programmstart von selbst. Die laufende Warteschlange wird nicht gespeichert. Eine `discord-bmi.json` oder `botdeck.json` aus einer älteren Version übernimmt das Programm beim ersten Start. Die alte Datei bleibt unverändert liegen.

- Tokens und API-Schlüssel stehen nie im Klartext in der Datei. Unter Windows hängen sie an deinem Benutzerkonto, auf einem anderen PC oder Konto gibst du sie neu ein. Unter Linux und macOS liegt der Schlüssel dazu in `discord-bmi.key` neben der Datei, nur für das eigene Konto lesbar. Den Pfad ändert `DISCORD_BMI_KEY_FILE`. Zum Umziehen auf einen anderen Server brauchst du beide Dateien. Wer beide hat, kann die Tokens lesen, also bewahre Sicherungen entsprechend auf.
- **Tägliche Sicherung:** Im Ordner `backups` neben der Datenbank liegt für jeden der letzten 14 Tage, an denen das Programm lief, eine geprüfte Kopie. Kopiere den Ordner ab und zu auf ein anderes Gerät, sonst hilft er bei einem Plattenschaden nicht.
- **Zurückholen:** Beende das Programm, lösche `discord-bmi.db`, `discord-bmi.db-wal` und `discord-bmi.db-shm`, kopiere eine Sicherung als `discord-bmi.db` dorthin und starte neu.
- Ist die Datenbank beschädigt, legt das Programm sie als `discord-bmi.db.defekt-…` beiseite und nimmt selbst die neueste brauchbare Sicherung.
- Die Seite „Aktivität“ sammelt, was bei allen deinen Bots passiert ist. Du filterst sie nach Bot, Art und Zeit und durchsuchst sie. Admins sehen dort auch Meldungen des Programms, etwa zu Sicherungen und E-Mail.

## Dein eigenes Dashboard

Unter **Dashboard** baut sich jedes Konto seine Ansicht selbst zusammen. **Anpassen** schaltet das Bearbeiten ein: Kacheln am Griff ziehen, an jeder Seite und Ecke größer oder kleiner machen, einstellen oder löschen. Mit der Tastatur geht beides über die Pfeiltasten. Der **Anker** hält eine Ecke der Kachel fest, dann schieben andere sie nicht mehr weg. Mit **Freien Platz füllen** wächst sie von dort aus, bis sie an eine andere stößt. Du kannst mehrere Dashboards anlegen.

- **Server:** Prozessor, Arbeitsspeicher, Festplatte und was das Programm selbst braucht, mit Verlauf der letzten 30 Minuten. Das sehen zuerst nur Admins. Für alle anderen gibst du es unter **Verwaltung → Sicherheit** frei.
- **Bots:** Liste, einzelner Bot mit Start und Stopp, Verfügbarkeit, Protokoll und Auffälligkeiten aller Bots.
- **Eigenes:** Uhr, Notiz, Links, ein Feed oder eine eingebettete Webseite.

Zum Einbetten fügst du eine `https://`-Adresse, einen YouTube-Link oder einen fertigen `<iframe>`-Code ein. Die fremde Seite läuft abgeschottet und kommt nicht an das Dashboard, ihr Betreiber sieht aber deine IP-Adresse. Viele Seiten verbieten das Einbetten, dann bleibt die Kachel leer.

Unter **Personen-Symbol → Darstellung** stellst du ein, wie kräftig und wie lange sich die Seite beim Laden aufbaut, und ob du nach dem Anmelden auf der Übersicht oder auf deinem Dashboard landest. Alles gilt nur für dein Konto, auf allen Geräten.

## Aktionen im Browser

Auf der Übersicht eines Bots stehen die häufigsten Aktionen direkt beim Server, alle weiteren unter **Alle Aktionen**. Damit erledigst du im Dashboard, wofür du sonst einen Befehl in Discord eingibst: kicken, bannen, Kanäle sperren, Nachrichten senden, Umfragen und Gewinnspiele starten und mehr. Es erscheint nur, was zu den eingeschalteten Modulen passt. Was sich nicht zurücknehmen lässt, fragt vorher nach. Häufige Aktionen legst du als Kachel auf dein Dashboard, und jede steht im Verlauf.

## Fehler finden

Jeder Bot hat unter **Protokoll** seine eigene Aufzeichnung: welche Befehle liefen und wie lange, was Discord abgelehnt hat und was dagegen hilft. Du kannst sie nach Wichtigkeit, Modul und Server filtern, durchsuchen, kopieren und herunterladen. Eine Zahl am Reiter zeigt neue Warnungen und Fehler.

- **Bot prüfen** fragt Discord nach Token, Verbindung, Intents, angemeldeten Befehlen und den Rechten auf bis zu 20 Servern. Dazu prüft es die Musikwerkzeuge und deine eigenen Befehle und Abläufe. Neben jedem Fund steht, was hilft.
- **Ausführlich aufzeichnen** hält 30 Minuten lang auch fest, welche Abläufe liefen oder Pause machten und welche Anfrage Discord abgelehnt hat.
- **Zeitstrahl:** Die Balken zeigen, wann wie viel passiert ist. Ein Klick darauf zeigt nur diese Zeit, ein Klick auf einen Eintrag alles, was dazu bekannt ist.
- **Alle Bots zusammen:** Unter **Aktivität** stehen die Warnungen und Fehler aller Bots, die du verwalten darfst.
- Die Einträge bleiben höchstens 7 Tage und überstehen einen Neustart. Namen, Nutzer-IDs und Nachrichten von Mitgliedern stehen nicht darin. Sehen kann sie, wer den Bot verwalten darf.
- Für die Ausgabe des Programms selbst setzt du `DISCORD_BMI_LOG` auf `debug`, `info` (Standard) oder `warn`.

## Profil und Status ändern

Öffne den Bot in der Übersicht und wähle **Profil & Status**. Eine Vorschau zeigt, wie er in Discord aussieht.

- **Status:** Online, abwesend, bitte nicht stören oder unsichtbar. Dazu kommen bis zu zehn Aktivitäten, die sich abwechseln: Spielt, Hört, Schaut, Tritt an in, Streamt oder ein eigener Text. `{server}` und `{mitglieder}` ersetzt der Bot durch aktuelle Zahlen. Auf Wunsch zeigt er stattdessen den laufenden Titel. Bei mehreren Servern sehen dann alle denselben Titel. Änderungen gelten nach wenigen Sekunden, der Bot verbindet sich dafür nicht neu.
- **Profil:** Name, „Über mich“, Profilbild und Banner. Diese Angaben speichert Discord. Es erlaubt nur wenige Namenswechsel pro Stunde.
- **Je Server:** eigener Name, eigenes Profilbild und eigenes Banner auf einem einzelnen Server.

Ob der Bot öffentlich ist und welche Intents er nutzt, lässt Discord nur im Developer Portal ändern.

## Module auf einem Server einstellen

Der Reiter **Module** ordnet alle Module in sechs Bereiche: Musik & Sprache, Moderation & Schutz, Community, Spiele, Server-Werkzeuge, Internet & KI. Klappe einen Bereich auf und wähle ein Modul mit **Einstellen**. Kanäle und Rollen wählst du dort aus Listen, statt Befehle einzugeben. Ein Formular hat jedes Modul, bei dem es etwas dauerhaft einzustellen gibt. Die Einstellungen gelten nur für den gewählten Server und sofort, ohne Neustart. Sie gehen auch, während der Bot gestoppt ist. Rollen über der höchsten Rolle des Bots kann er nicht vergeben, sie sind in der Liste gesperrt. Mit **Anordnen** ziehst du Module und Bereiche in deine eigene Reihenfolge. Sie gilt nur für dein Konto, auch auf der Bot-Map.

**In Discord hilft `/setup`.** Wer „Server verwalten“ darf, sieht damit, welche Rechte dem Bot fehlen, welche Rollen er nicht vergeben kann und was noch nicht eingerichtet ist. Danach führt der Befehl durch Begrüßung, Protokoll, Tickets und Level. Eine Auswahl gilt sofort. **Rechte ergänzen** öffnet Discord und lädt den Bot mit den fehlenden Rechten erneut ein.

Die Befehle wie `/welcome` und `/level` ändern dieselben Einstellungen und bleiben verfügbar.

### Eigene Befehle, Antworten und Abläufe

Der **Baukasten** in der Übersicht eines Bots öffnet alles, was du dir selbst ausdenkst. Für das meiste gibt es Vorlagen, und eine Vorschau zeigt ungefähr, wie die Nachricht aussieht.

- **Befehle:** bis zu 100 je Server, zusammen mit den Sounds. Ein Befehl antwortet mit Text oder mit einer Karte aus Überschrift, Farbe, Bild und Fußzeile, dazu bis zu fünf Schaltflächen mit Link. Er kann nach einem Text oder Mitglied fragen, eine Rolle geben, nehmen oder umschalten und seine Antwort in einen anderen Kanal senden. Du legst fest, welche Rollen ihn in welchen Kanälen nutzen dürfen und wie lange ein Mitglied danach warten muss.
- **Antworten:** Der Bot antwortet oder reagiert mit Emojis, wenn ein Wort fällt, auf Wunsch nur in bestimmten Kanälen.
- **Abläufe:** Auslöser sind eine Nachricht, ein Beitritt, ein Austritt, eine bekommene oder verlorene Rolle und das Betreten eines Sprachkanals. Dann sendet der Bot eine Nachricht, gibt oder nimmt Rollen, reagiert, öffnet einen Thread oder löscht die Nachricht. Bis zu 25 je Server.

| Platzhalter | Wird zu |
|---|---|
| `{user}`, `{name}` | Erwähnung oder Name des Mitglieds |
| `{server}`, `{mitglieder}`, `{kanal}` | Name des Servers, Zahl der Mitglieder, Kanal |
| `{text}` | eingegebener Text oder die Nachricht |
| `{mitglied}`, `{anzahl}` | nur bei Befehlen: ausgesuchtes Mitglied, bisherige Aufrufe |
| `{datum}`, `{uhrzeit}` | heute und jetzt |
| `{zahl:1-6}`, `{zufall:a\|b\|c}` | zufällige Zahl, zufällige Auswahl |

Ein Ablauf löst sich nicht selbst aus: Rollen, die ein Ablauf vergibt, starten 30 Sekunden lang keinen anderen. Antworten erwähnen nur das betroffene Mitglied, nie `@everyone` oder Rollen.

### Sprache

Der Bot antwortet auf jedem Server in einer von elf Sprachen: Deutsch, Englisch, Spanisch, Französisch, Portugiesisch (Brasilien), Russisch, Chinesisch (vereinfacht), Hindi, Arabisch, Bengalisch oder Indonesisch. Du stellst das im Dashboard bei **Basics → Einstellen** um oder in Discord mit der Auswahl unter `/setup`. Die Beschreibungen der Befehle zeigt Discord jedem Mitglied in seiner eigenen Sprache. Arabisch und Bengalisch kennt Discord selbst nicht, dort bleiben nur die Befehle in einer anderen Sprache. Quizfragen, Rätsel und die Wörter zum Raten gibt es auf Deutsch und Englisch, alle anderen Sprachen bekommen die englischen. Texte, die du selbst geschrieben hast, bleiben, wie sie sind. Das Dashboard gibt es nur auf Deutsch.

### Bewerbungen

Unter **Bewerbungen → Einstellen** legst du bis zu zehn Formulare mit je fünf Fragen an. Mitglieder bewerben sich mit `/apply` oder über eine Schaltfläche, die du in einen Kanal sendest. Dein Team nimmt in seinem Kanal an oder lehnt ab. Das Mitglied bekommt eine Nachricht und bei einer Zusage die gewählte Rolle. Nach einer Absage kann es sich nach sieben Tagen erneut bewerben.

### Modmail

Schreibt jemand dem Bot eine Direktnachricht, entsteht im gewählten Kanal ein Thread. Was dein Team hineinschreibt, geht an das Mitglied. Nachrichten, die mit `//` beginnen, bleiben im Team. Ist das Mitglied auf mehreren Servern mit diesem Bot, fragt er zuerst, welchen es meint. `/modmail close` beendet das Gespräch, `/modmail block` sperrt jemanden.

## Fertige Pakete

Unter **Module** und beim Verwalten eines Bots gibt es vier Pakete: **Musik-Bot**, **Community**, **Gaming** und **Alles**. Ein Klick wählt genau die passenden Module aus, danach kannst du die Auswahl noch ändern. Es gilt erst, wenn du speicherst. Was dabei abgeschaltet wird, steht über der Liste, seine Einstellungen bleiben erhalten.

## Befehle

Befehle für das Team blendet Discord bei allen aus, denen das passende Recht fehlt. Einstellungen zu Befehlen, die auch Mitglieder nutzen, stehen unter `/manage`, zum Beispiel `/manage shop add`. Dafür brauchst du „Server verwalten“. Wer weniger Rechte hat, aber zum Beispiel Räume oder Sounds verwalten soll, bekommt `/manage` von dir in Discord unter **Servereinstellungen → Integrationen** freigegeben. Der Bot prüft trotzdem bei jeder Aktion das nötige Recht.

| Modul | Verwendung |
| --- | --- |
| Basics | `/ping`, `/serverinfo`, `/userinfo`, `/roll` |
| Musik | `/play` akzeptiert Suchtext und Links zu allen Seiten, die `yt-dlp` unterstützt, dazu Audiodateien und Radiostreams. Spotify-Links spielen Titel der lokalen Musikbibliothek. `/queue`, `/pause`, `/resume`, `/skip`, `/stop`, `/loop`, `/shuffle`, `/seek`, `/remove` und `/nowplaying` steuern die Warteschlange. `/volume` ändert Lautstärke, Bass, Höhen und Effekte, `/playlist` speichert eigene Listen, `/sound` verwaltet das Soundboard, `/dj` legt fest, wer steuern darf. |
| Gewinnspiel | `/giveaway start` mit Preis, Minuten und optionaler Gewinnerzahl. Als Bedingung gehen Rolle, Level und Zeit auf dem Server, dazu eine Rolle mit mehr Losen. Teilnehmer klicken auf den Button. Weitere Unterbefehle sind `list`, `end` und `reroll`. |
| React | `/reactionrole add` mit Nachrichten-ID, Emoji und Rolle im betreffenden Kanal. Verknüpfungen mit `list` und `remove` verwalten. `/rolepanel` sendet Rollen zum Anklicken. |
| Regeln | `/rules` zeigt den hinterlegten Text an. |
| Moderation | `/timeout`, `/untimeout`, `/kick`, `/ban` (auch auf Zeit), `/unban`, `/warn` mit Verlauf und automatischen Strafen, `/clear`, `/slowmode`, `/lock`, `/unlock`, `/nick`. |
| Umfragen | `/poll` startet eine Abstimmung. |
| Willkommen | `/welcome message` begrüßt neue Mitglieder in einem Kanal, `/welcome role` gibt ihnen eine Rolle. `picture` ergänzt eine Bildkarte, `private` eine Direktnachricht, `goodbye` einen Abschied. `test`, `show` und `off` zeigen eine Vorschau, die Einstellungen und schalten ab. |
| AutoMod | `/automod` richtet Discords eigene Filter ein: Wörter, Einladungen, Links, Erwähnungen, Spam und Beleidigungen. |
| Protokoll | `/logs channel` hält Nachrichten, Beitritte, Rollen und Banns in einem Kanal fest. |
| Schutz | `/antiraid` stoppt massenhafte Beitritte und neue Konten, `/verify` verlangt eine Bestätigung. |
| Tickets | `/manage ticket setup` sendet die Schaltfläche für Support-Tickets. `claim`, `add`, `remove` und `close` verwalten sie. |
| Modmail | `/modmail reply`, `close`, `block` und `unblock` für das Team. Mitglieder schreiben dem Bot einfach privat. |
| Bewerbungen | `/apply` öffnet ein Formular mit deinen Fragen. |
| Eigene Befehle | `/command`, `/autoreply`, `/embed` und `/schedule`. `/sticky on` hält einen Text immer unten im Kanal. Abläufe und alle Feinheiten baust du im [Baukasten](#eigene-befehle-antworten-und-abläufe). |
| Backup | `/backup` sichert Rollen, Kanäle und Rechte und legt Fehlendes wieder an, auch auf einem anderen Server. |
| Level | `/rank`, `/leaderboard`, `/level` mit XP fürs Schreiben und Sprechen und Rollen als Belohnung. |
| Community | `/starboard`, `/birthday`, `/suggestion`, `/remind`, `/afk`. |
| Statistik | `/invites`, `/activity`, `/counter` (Kanäle, die Zahlen im Namen zeigen). |
| Termine | `/events` zeigt die nächsten Termine. `/event` legt sie an, mit Zu- und Absagen und Erinnerung. |
| Sprachkanäle | `/room` öffnet eigene Räume auf Zeit, `/tts` liest vor, `/record` nimmt bis zu 45 Minuten auf. |
| Spielgeld | `/money`, `/shop`, `/casino`. Die Währung hat keinen echten Wert. |
| Spiele | `/game` mit 18 Spielen (Vier gewinnt, Schiffe versenken, Memory, Minesweeper, 2048, Wortraten, Quiz und mehr) und Siegen je Mitglied unter `/game stats`, `/counting`, `/meme`. |
| Sammelkarten | `/cards` mit eigenen Figuren zum Ziehen, Sammeln und Tauschen. |
| Abenteuer | `/adventure`: eigene Figur, Kämpfe mit Schaltflächen, Ausrüstung, Duelle und ein Gegner des Tages für den ganzen Server. |
| Haustiere | `/pet`: Tiere füttern, mit ihnen spielen, sie trainieren, besuchen und gegeneinander antreten lassen. |
| Angeln | `/fishing`: Fische sammeln und verkaufen, mit besseren Angeln und Ködern Selteneres fangen. |
| Meldungen | `/feed` meldet neue Videos, Livestreams, Reddit-Beiträge und RSS-Einträge. |
| Übersetzer | `/translate` oder Rechtsklick auf eine Nachricht → Apps → Übersetzen. |
| KI-Chat | `/ai ask` oder den Bot erwähnen. Braucht einen eigenen API-Schlüssel für Claude. |
| Kanal-Automatik | `/autochannel set` legt je Kanal fest: Thread unter jeder Nachricht, feste Reaktionen, nur Bilder und Dateien, Ankündigungen veröffentlichen, Nachrichten nach einer Zeit löschen. Angepinntes bleibt immer. |
| Rollen auf Zeit | `/temprole add` gibt eine Rolle für eine Weile, `/temprole join` allen neuen Mitgliedern für einige Tage. Läuft auch über einen Neustart. |
| Frage des Tages | `/question setup` stellt jeden Tag eine Frage, eigene zuerst, danach aus einer Liste mit 130. |
| Anonyme Beiträge | `/confess` oder eine Schaltfläche. Auf Wunsch gibt dein Team jeden Beitrag frei. Der Bot merkt sich sieben Tage lang eine Prüfsumme zum Sperren, keinen Namen. |
| Bump-Erinnerung | Erkennt `/bump` bei DISBOARD und erinnert nach zwei Stunden. `/bumps` zeigt die Fleißigsten. |

### Zwei Schalter im Developer Portal

Manche Funktionen brauchen eine Freigabe unter **Bot → Privileged Gateway Intents**. Fehlt sie, bleibt der Bot online und zeigt im Dashboard einen Hinweis. Starte ihn nach dem Einschalten neu.

- **Server Members Intent:** Willkommen, Schutz, Protokoll, Statistik, Rollen auf Zeit für neue Mitglieder und Abläufe zu Beitritten und Rollen.
- **Message Content Intent:** automatische Antworten, Abläufe zu Nachrichten, Modmail, Protokoll gelöschter Texte, Zählkanal, das Vorlesen eines Kanals, Kanäle nur mit Bildern, die Bump-Erinnerung und der KI-Chat in einem festen Kanal.

### Dienste im Internet

- **KI-Chat:** Klicke im Dashboard auf **KI-Chat → API-Schlüssel eintragen**. Den Schlüssel legst du in der [Claude Console](https://platform.claude.com/) an. Jede Antwort kostet dort Geld, setze am besten ein Ausgabenlimit. Standard ist Claude Opus 5.6, `/manage ai model` wählt ein günstigeres Modell, `/manage ai limit` begrenzt die Fragen je Mitglied und Tag (Standard: 30). Fragen, Namen und die letzten 20 Nachrichten des Gesprächs gehen an Anthropic und werden dort bis zu 30 Tage aufbewahrt. Lehnt das Modell eine Frage ab, darf ein anderes Claude-Modell antworten.
- **Übersetzer:** Texte gehen an MyMemory. Der Dienst ist kostenlos und begrenzt die Menge pro Tag.
- **Meldungen:** Der Bot prüft jede Quelle alle fünf Minuten, bei Fehlern seltener. Twitch braucht `yt-dlp`. Reddit sperrt Abrufe ohne Konto zeitweise. Dann holt der Bot nur Bildbeiträge über meme-api.com.
- **Songtexte** kommen von lrclib.net, **Memes** von meme-api.com.

### Aufnahmen

`/record start` zeigt im Kanal einen Hinweis. Aufgenommen wird nur, wer per Schaltfläche zustimmt. Kläre trotzdem vorher, ob alle einverstanden sind.

## Musikbibliothek

### Links mit yt-dlp laden

Liegt `yt-dlp` neben der Programmdatei oder im PATH, lädt `/play` jeden öffentlichen Link, den `yt-dlp` unterstützt. Dafür musst du nichts freigeben. Anbieter, Dateityp, Dateigröße, Downloaddauer und Titellänge sind nicht begrenzt. FFmpeg konvertiert die Tonspur für Discord. Radiostreams spielt der Bot ohne Download.

- YouTube verlangt eine JavaScript-Laufzeit. Im Docker-Image ist [Deno](https://deno.com) dabei, sonst installierst du es im PATH. Ohne laden einzelne Videos nicht. Halte `yt-dlp` aktuell.
- Meldet der Bot „YouTube verlangt gerade eine Anmeldung“, hält YouTube deinen Server für einen Automaten. Das gibt sich oft nach einer Weile, sonst helfen [eigene Cookies](#eigene-optionen-und-anmeldung). Der Bot spielt mit dem nächsten Titel weiter, den vollständigen Fehler zeigt sein Protokoll. Nach zehn Fehlern in Folge leert er die Warteschlange.
- **Playlists, Kanäle und Alben:** Der erste Titel startet sofort. Die übrigen lädt der Bot nach und nach, bis die Liste zu Ende ist oder jemand `/stop` nutzt. Ein YouTube-Link mit Video und Playlist spielt nur das Video.
- **Livestreams** laufen direkt, bis sie enden oder jemand `/skip` nutzt.
- **Suche:** Ein Suchtext bei `/play` zeigt neben der Bibliothek fünf YouTube-Treffer zum Abspielen. Die Suchbefehle von `yt-dlp` gehen auch direkt, z. B. `ytsearch:titel` oder `scsearch:titel` für SoundCloud.
- Spotify schützt seine Titel per DRM, `yt-dlp` kann sie nicht laden. Ordne solchen Links eine eigene Datei zu.
- Adressen im lokalen Netz bleiben gesperrt. Sonst könnte jedes Servermitglied über den Bot interne Geräte und das Dashboard erreichen.

#### Steuerung

Sobald Musik läuft, zeigt der Bot im Textkanal „Jetzt läuft“ mit Fortschritt und Schaltflächen. `/nowplaying` holt die Anzeige wieder nach unten.

- `/loop` wiederholt den Titel oder die ganze Warteschlange, `/shuffle` mischt sie, `/remove` entfernt einen Titel mit der Nummer aus `/queue`.
- `/seek stelle:1:30` springt zu einer Stelle, `+30` und `-15` spulen. In Livestreams geht das nicht.
- `/playlist save name:party` speichert die Warteschlange mit bis zu 500 Titeln, `/playlist play` hängt sie wieder an. Je Server sind 50 Playlists möglich. Überschreiben und löschen dürfen sie nur wer sie angelegt hat und die Serververwaltung.
- **Eigene Listen** speicherst du mit `/playlist save` und der Option `privat`. Pro Server sind 20 eigene Listen mit je 200 Titeln möglich. In der Auswahl tragen sie ein Schloss. Andere Mitglieder sehen beim Abspielen die Titel in der gemeinsamen Warteschlange.
- **Favoriten** speicherst du mit `/playlist like`. Bis zu 200 Titel kannst du pro Server merken. `/playlist favorites` spielt sie ab. Mit der Option `nummer` wählst du einen Titel, mit `entfernen` löschst du ihn aus deinen Favoriten.
- Im Dashboard speicherst du mit dem Stern im Player bis zu 200 YouTube- und Spotify-Titel für dein Webkonto. Diese Favoriten sind unabhängig von denen in Discord.
- **Zuletzt gespielt** zeigt mit `/playlist recent` den gemeinsamen Verlauf des Servers. Die Option `nummer` spielt einen Titel erneut. Der Verlauf behält bis zu 50 unterschiedliche Titel, die neueste Wiedergabe steht ganz oben.
- **DJ-Rollen** wählst du mit `/dj` für bis zu drei Rollen oder im Dashboard für bis zu zehn. Ohne zugewiesene Rolle gelten alle als DJ. Für jede Aufgabe kannst du zwischen allen Mitgliedern, DJs und der Serververwaltung wählen. Bei der DJ-Einstellung darf auch jemand, der allein zuhört, die Wiedergabe steuern. Die Einstellung „Serververwaltung“ gilt auch dann. Prüfe deshalb die Rechte, bevor du mit `/dj` ohne Rolle alle DJ-Rollen entfernst.
- `/autoplay` spielt ähnliche Titel weiter, wenn die Warteschlange leer ist. `/lyrics` zeigt den Songtext.
- Mit `/stay` bleibt der Bot dauerhaft in deinem Sprachkanal und kommt nach einem Neustart zurück.
- Hört sonst eine Minute lang niemand zu, verlässt der Bot den Kanal und leert die Warteschlange.

#### Musik im Browser

**Musik steuern** im Dashboard zeigt den laufenden Titel und die Warteschlange. Du pausierst, überspringst, springst an eine Stelle, stellst Klang und Wiederholung ein und nimmst Titel heraus. Neue Titel suchst du dort ebenfalls, ist der Bot noch in keinem Kanal, wählst du einen aus. Das geht nur, während der Bot läuft.

**Mit anderen teilen:** Im selben Fenster legt der Besitzer des Bots Links an, mit denen Gäste ohne Konto die Warteschlange im Browser öffnen, auch auf dem Handy. Du wählst je Link:

- Was Gäste dürfen: nur zuschauen, Titel wünschen oder auch pausieren, überspringen, mischen und entfernen. Klang, Kanal und Stopp bleiben im Dashboard.
- Wie lange er gilt: von einem Tag bis zu einem Jahr. Löschst du ihn, ist er sofort ungültig.
- Ob ihn jeder Besucher auf der Statusseite findet. Dann geht nur zuschauen und wünschen, damit Fremde niemandem die Musik abstellen.

Gäste wünschen mit einem Titel als Text, einem YouTube-Video oder einem Spotify-Titel. Andere Adressen und Playlists nimmt der Link nicht an, und nur wenn der Bot schon in einem Sprachkanal ist. Der Link steht nur direkt nach dem Anlegen im Dashboard, der Server merkt sich davon nur eine Prüfsumme. Damit er bei anderen funktioniert, braucht die [Statusseite](#verfügbarkeit-und-statusseite) eine eigene Domain.

#### Klang

YouTube liefert den Ton meist schon in Opus, dem Format von Discord. Der Bot reicht ihn dann unverändert weiter, besser geht es nicht. Andere Formate kodiert der Bot einmal mit 256 kbit/s.

- `/volume` öffnet eine Seite mit Schaltflächen für Lautstärke, Bass, Höhen und Effekte. Dieselbe Seite öffnet **Klang** unter „Jetzt läuft“. Alles wirkt sofort, gilt für den ganzen Server und bleibt gespeichert.
- Schneller geht es mit Angaben: `/volume prozent:80 bass:mittel`. Die Lautstärke reicht von 0 bis 200 %, Bass und `hoehen` gibt es in den Stufen aus, leicht, mittel und stark.
- `effekt` schaltet Nightcore (schneller und höher), Slowed (langsamer und tiefer) oder 8D (der Klang wandert um den Kopf) ein. Nightcore und Slowed wirken nicht bei Livestreams.
- Bei 100 % ohne Bass, Höhen und Effekt kann der Bot Opus direkt weiterreichen. Änderst du den Klang, kodiert er den laufenden Titel bis zum Ende mit 256 kbit/s, auch wenn du die Effekte wieder ausschaltest. So bleiben die Übergänge sauber.

#### Soundboard mit eigenen Befehlen

`/manage sound add name:airhorn` mit einer `datei` oder einem `link` speichert einen Sound von bis zu 60 Sekunden und legt auf diesem Server den Befehl `/airhorn` an. Mit `start` und `dauer` wählst du einen Ausschnitt in Sekunden.

- Sounds laufen über die Musik, ohne sie zu unterbrechen. Abspielen kann sie jedes Mitglied per eigenem Befehl, mit `/sound play` oder über die Schaltflächen von `/sound list`.
- `/sound intro name:airhorn` spielt den Sound, sobald du einen Sprachkanal betrittst, höchstens alle 30 Sekunden. Ist der Bot frei, kommt er kurz dazu. Ohne Namen schaltest du es ab. Für andere Mitglieder brauchst du dasselbe Recht wie zum Anlegen.
- Im Dashboard verwaltest du die Sounds unter **Musik → Soundboard verwalten** und lädst dort Dateien bis 25 MiB hoch.
- Anlegen und Löschen (`/manage sound remove`) erfordert das Recht „Server verwalten“ oder „Ausdrücke verwalten“.
- Discord erlaubt 100 eigene Befehle je Server. Die Sounds liegen unter `music/.sounds-BOTID-SERVERID` und bleiben nach einem Neustart erhalten.

#### Eigene Optionen und Anmeldung

Beides ist optional und wirkt ab dem nächsten Download.

- `music/yt-dlp.conf` enthält Optionen wie in der [yt-dlp-Dokumentation](https://github.com/yt-dlp/yt-dlp#configuration), eine je Zeile, z. B. `--sponsorblock-remove sponsor`. Format, Ausgabedatei und Proxy legt das Programm fest.
- **Cookies** verwaltest du unter **Übersicht → Mehr zum Bot → YouTube-Anmeldung**. Wähle als Besitzer zuerst den Bot und dann bei Bedarf einen seiner bekannten Discord-Server. Nur Admins können „Global · alle Bots“ wählen und gemeinsame Musikordner verwalten. Die Einstellung gehört zum Bot im Dashboard, auch wenn du sein Token wechselst.
- Die Anmeldung eines Servers hat Vorrang. Fehlt sie, gilt die des Bots, danach die globale. Beim Löschen entfernst du nur den ausgewählten Eintrag. Der Dialog zeigt, was danach gilt. Bei einem Wechsel des Bereichs musst du zwischengespeicherte Titel in alten Playlists gegebenenfalls neu suchen.
- Öffne das Dashboard über HTTPS oder lokal auf dem Rechner. Wähle eine eigene `cookies.txt` im Netscape-Format (UTF-8, höchstens 512 KiB) und bestätige das angezeigte Ziel. Die Datei wird vor dem Upload verschlüsselt. Alle, die dort Musik anfordern dürfen, nutzen dafür dein Konto. Verwende ein eigenes Musikkonto. Behandle die Datei wie ein Passwort.
- **Anmeldung testen** fragt bei YouTube nach, ob die gewählte Anmeldung noch gilt. Dafür braucht der Server `yt-dlp`.
- **Ohne Datei** kannst du öffentliche Links mit `/play` ausprobieren oder eigene Audiodateien mit `/upload` verwenden. Eine `cookies.txt` ist eine private Sitzungsdatei. Der optionale **Musik-Assistent für den Browser** [exportiert sie aus deiner YouTube-Anmeldung](#youtube-anmeldung-exportieren), öffnet die Musikquellen und kopiert einzelne YouTube-Links ohne Playlist, Startzeit und Tracking-Zusätze. Lade das ZIP im Dialog herunter und folge der Anleitung für Brave, Chrome, Edge oder Firefox. Bei Firefox gilt die Installation nur bis zum nächsten Neustart. Entferne die alte Musikquellen-Hilfe, falls sie noch installiert ist.
- Eine von Hand abgelegte `music/cookies.txt` gilt als globale Einstellung, bis du die globalen Cookies im Dashboard hochlädst oder löschst. Nur diese beiden Aktionen entfernen die Datei.

Servermitglieder können keine Optionen übergeben, weil `yt-dlp` damit Programme auf deinem Rechner starten könnte.

Du bist dafür verantwortlich, dass du die geladenen Inhalte nutzen darfst.

### YouTube-Anmeldungen im Konto

Öffne oben rechts dein Konto und dann **YouTube**. Dort lädst du eine `cookies.txt` hoch und gibst ihr einen Namen, zum Beispiel die E-Mail-Adresse des Musikkontos. In der Datei selbst steht keine Adresse. Den Namen und die Datei sieht niemand außer dir, auch kein Admin.

- **Zuweisen:** Wähle Bots, die dir gehören, oder einzelne ihrer Server. Nur Admins können eine Anmeldung für alle Bots verwenden. Du kannst sie jederzeit wieder wegnehmen, auch wenn dir der Bot nicht mehr gehört.
- **Testen:** Der Server fragt bei YouTube nach, ob die Anmeldung noch gilt. Das dauert bis zu einer Minute.
- **Datei ersetzen:** Die neue Datei gilt sofort überall, wo du die Anmeldung zugewiesen hast.
- **Löschen:** Die Anmeldung gilt dann nirgends mehr. Was einzelne Bots oder Server damit geladen haben, verschwindet auch.

Lehnt YouTube eine Anmeldung ab, siehst du das beim Bot unter **Mehr zum Bot** und in den Benachrichtigungen. Der Bot bemerkt es beim nächsten Titel von YouTube. Mit einer E-Mail-Adresse im Konto und eingeschalteten Warnungen bekommst du dazu auch eine Mail, höchstens eine am Tag je Anmeldung.

Wer einen Bot mit dir zusammen besitzt, sieht nur, dass dort eine Anmeldung aus einem anderen Konto gilt, und kann sie dort entfernen.

### YouTube-Anmeldung exportieren

1. Melde dich im Browser auf YouTube an, am besten mit einem eigenen Musikkonto.
2. Öffne im selben Fenster den Musik-Assistenten und wähle **cookies.txt exportieren**. Firefox fragt beim ersten Mal nach dem Zugriff auf youtube.com. Schließt sich dabei das Add-on, öffne es noch einmal und wiederhole den Export.
3. Wähle **Im Dashboard hochladen** und folge dem nächsten Abschnitt. Lösche die Datei danach aus deinen Downloads.

Die Datei enthält nur Cookies von youtube.com, keine von anderen Google-Diensten. Bist du in diesem Fenster nicht angemeldet, entsteht keine Datei.

YouTube erneuert die Cookies, solange du im selben Fenster weitersurfst. Die exportierten gelten dann bald nicht mehr. Damit sie länger halten, erlaubst du die Erweiterung in der Erweiterungsverwaltung für private Fenster. Melde dich in einem privaten Fenster auf YouTube an, öffne im selben Tab `youtube.com/robots.txt`, exportiere dort und schließe das Fenster, ohne dich abzumelden.

### Upload aus dem Musik-Assistenten

Mit **Im Dashboard hochladen** öffnest du ein eigenes Fenster deines Dashboards. Melde dich dort bei Bedarf an. Wähle den Bot und entweder alle seine Server oder einen bestimmten Server. Die globale Einstellung bleibt hier ausgeblendet.

Wähle die Datei erst im Dashboard aus. Nach der lokalen Formatprüfung zeigt die Bestätigung das Ziel. Erst mit **Verschlüsselt hochladen** wird die Datei übertragen. Sie liegt dann in deinem Konto, gilt für das gewählte Ziel und wird gleich bei YouTube geprüft. Gilt dort schon eine Anmeldung aus deinem Konto, ersetzt du damit ihre Datei. Das Add-on überträgt selbst nichts.

Hast du schon eine ältere Erweiterung installiert, entferne sie in der Erweiterungsverwaltung und installiere die aus dem aktualisierten Dashboard neu. Das gilt auch für die Erweiterung 1.1.0 aus dem Dashboard 1.0.1.

### Eigene HTTPS-Ordner

Die Ordnerliste ist mit `yt-dlp` optional. Dateien aus eingetragenen Ordnern importiert der Bot immer in die Bibliothek, statt sie nur zu streamen. Ohne `yt-dlp` lädt der Bot ausschließlich einzelne Dateien aus diesen Ordnern.

Öffne im Dashboard deinen Bot, dann **Übersicht → Mehr zum Bot → YouTube-Anmeldung**. Trage pro Zeile einen öffentlichen HTTPS-Ordner ein, aus dem du Dateien importieren darfst. Verwende Ordner ohne Zugangsdaten, Parameter oder Anker. Wähle möglichst einen eigenen Unterordner, der nur freigegebene Medien enthält. Diese Einstellung gilt für alle Bot-Instanzen.

Für den Beispielordner `https://media.example.org/aufnahmen/` gibst du in Discord etwa `/play url:https://media.example.org/aufnahmen/probe.mp4` ein. Die Beispieladresse ist ein Platzhalter. Du kannst dieselbe direkte Dateiadresse auch im Hauptmenü eingeben. Die Ordnerliste bleibt im Musikverzeichnis in `sources.json` gespeichert. Entferne eine Zeile, um die Titel dieses Ordners aus der Suche zu nehmen.

Das Programm speichert die konvertierten Titel in `music/.library/`. Alle Bots und Server des Hosts können diese Titel suchen. Entfernte Quellen verschwinden aus der Suche. Ihre Dateien bleiben bis zur automatischen Bereinigung im Cache. Ändert sich eine Datei unter derselben Adresse, lösche ihre lokale Kopie, um sie erneut zu laden.

Übersteigt der Cache etwa 1,6 GiB oder 1.000 Dateien, löscht der Bot vor dem nächsten Download die ältesten Titel, die seit sechs Stunden ungenutzt sind. Reicht das nicht, nimmt er vorerst keine neuen an. Ohne `yt-dlp` gelten 100 MiB je Datei und jeweils zwei Minuten für Download und Konvertierung. Für Radiostreams ohne Dateiendung nutze eine Adresse außerhalb der eingetragenen Ordner.

### Suche und Wiedergabe

Mit `/menu` öffnest du ein privates Hauptmenü mit denselben Bereichen wie im Dashboard. `/help` zeigt die Befehle eines Bereichs. Wähle unter „Musik & Sprache“ „Titel suchen oder Link öffnen“ oder gib bei `/play url:` einen Suchtext ein. Alle eingegebenen Wörter müssen im Dateinamen vorkommen. Bis zu fünf Treffer aus dem Musikordner und seinen Unterordnern `youtube` und `spotify` sind per Nummer abspielbar. Pause, Weiter, Überspringen und Stopp erfordern denselben Sprachkanal wie der Bot.

Mit `yt-dlp` sind auch YouTube-Treffer per Nummer abspielbar. Der Suchtext geht dafür an YouTube. Ohne `yt-dlp` öffnet sich die YouTube-Suche per Link. Optional zeigt der Bot bis zu drei Video-Links direkt in Discord an, wenn beim Start die Umgebungsvariable `YOUTUBE_API_KEY` mit einem Schlüssel für die YouTube Data API v3 gesetzt ist. In diesem Fall gehen Suchtexte an Google. Bei fehlendem Schlüssel oder Ausfall bleibt die Suche per Link verfügbar.

Eigene MP4-, WebM-, MKV-, MOV-, WMA-, Opus- und AIFF-Dateien konvertiert FFmpeg bei der ersten Wiedergabe in Ogg Opus. Lege FFmpeg neben die Programmdatei oder installiere es im PATH (Linux z. B. `sudo apt install ffmpeg`). Der Ordner `.converted` neben der Quelldatei speichert die Ergebnisse. Der Bot verarbeitet jeweils eine Konvertierung mit maximal zwei Minuten Laufzeit und 256 MiB Ausgabe.

Bei einzelnen YouTube-Videos und Spotify-Tracks fragt der Bot über oEmbed den Titel ab. Eine zugeordnete eigene Datei hat Vorrang. Fehlt sie, lädt `yt-dlp` das YouTube-Video. Wenn die Titelabfrage fehlschlägt, funktioniert die Zuordnung über die ID weiterhin.

1. Tritt einem Sprachkanal bei und wähle in Discord `/upload`. Wähle eine eigene Datei (bis zu 25 MiB, abhängig vom Discord-Limit). Im optionalen Feld `link` kannst du einen YouTube- oder Spotify-Link zuordnen.
2. Alternativ kannst du bei einem fehlenden Titel „Datei zuordnen“ wählen. Der Bot merkt sich den Link für deinen nächsten Upload im selben Textkanal für fünf Minuten. Ein explizit angegebener Link hat Vorrang.
3. FFmpeg konvertiert die Datei in Ogg Opus. Der Bot speichert sie für alle Mitglieder dieses Servers und reiht sie im Sprachkanal ein. Ohne Sprachkanal kannst du sie später über die Suche oder den zugeordneten Link abspielen.

Uploads bleiben auf dem Host unter `music/.uploads-BOTID-SERVERID` erhalten. Dort kann der Betreiber sie löschen. Ab 768 MiB belegtem Speicher nimmt der Bot für diesen Server keine weiteren Uploads an. Die Dateien in `music`, `music/youtube` und `music/spotify` sind dagegen für alle Instanzen zugänglich. Der Basisordner lässt sich mit `DISCORD_BMI_MUSIC_DIR` ändern.

YouTube-Kurzlinks, Shorts, YouTube Music und Spotify-Tracklinks mit Sprachpräfix sind möglich. Verwende bei Spotify die vollständige Adresse von `open.spotify.com/track/…`. Spotify-Alben und -Playlists werden nicht importiert.

## Entwicklung

Mit `cargo test --locked` laufen die lokalen Tests. Die Webdateien werden beim Kompilieren eingebettet. Nach Änderungen ist ein neuer Build und ein Neustart erforderlich. Die Schriften Inter und Space Grotesk liegen mit ihren OFL-Lizenzen unter `web/`.

Die Anleitung liegt unter `docs/` und erscheint über GitHub Pages. Ein Test prüft, dass sie jedes Modul mit seinen Befehlen und nur vorhandene Bilder nennt.
