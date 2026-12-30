# Änderungen

Die neueste Version steht oben. Fertige Programme liegen unter [Releases](https://github.com/Der-Felix/Discord-Bot-Management-Interface/releases). Wie du aktualisierst und wieder zurückkommst, steht in der [README](README.md#aktualisieren-und-zurück).

## 1.1.0 (2026-12-30)

- Unter „Dein Konto → YouTube“ hinterlegst du deine YouTube-Anmeldungen einmal, gibst ihnen einen Namen und weist sie Bots oder einzelnen Discord-Servern zu. Admins können sie auch für alle Bots verwenden. Eine neue Datei gilt sofort überall, wo die Anmeldung zugewiesen ist.
- „Anmeldung testen“ fragt bei YouTube nach, ob die Anmeldung noch gilt. Nach jedem Hochladen passiert das von selbst.
- Nimmt YouTube eine Anmeldung nicht mehr an, steht das beim Bot, in den Benachrichtigungen und im Protokoll. Wer Mails über Ausfälle eingeschaltet hat, bekommt auch dazu eine.
- Beim Hochladen unter „YouTube-Anmeldung & Musikquellen“ landet die Datei jetzt in deinem Konto. Bisherige Anmeldungen gelten unverändert weiter.
- Mit einem Konto verschwinden auch seine YouTube-Anmeldungen.

## 1.0.3 (2026-12-30)

- Der Musik-Assistent exportiert deine YouTube-Anmeldung als `cookies.txt`. Danach lädst du die Datei wie bisher im Dashboard für deinen Bot oder einen einzelnen Discord-Server hoch.
- Die Erweiterung braucht dafür Zugriff auf Cookies und youtube.com. Sie liest sie nur nach einem Klick auf den Export, nur von youtube.com und aus dem Fenster, in dem du sie öffnest. Sie verschickt nichts.
- Entferne die bisherige Erweiterung und lade sie aus dem aktualisierten Dashboard neu.
- In der Bot-Übersicht stehen Status und Discord-Name wieder auf einer Linie.

## 1.0.2 (2026-12-30)

- Der Musik-Assistent öffnet ein Uploadfenster für eine vorhandene cookies.txt. Wähle einen Bot und bei Bedarf einen einzelnen Discord-Server.
- Das Dashboard prüft das Dateiformat lokal und zeigt vor dem verschlüsselten Upload das Ziel an. Die Erweiterung erhält keinen Zugriff auf die Datei oder die Browser-Cookies.
- Die Erweiterung übernimmt die Versionsnummer der App. Wer die bisherige Erweiterung 1.1.0 nutzt, kann sie entfernen und aus dem Dashboard neu installieren.

## 1.0.1 (2026-12-30)

- Die YouTube-Anmeldung ist direkt in der Bot-Übersicht unter „Mehr zum Bot“ und im Musikplayer erreichbar. Der Dialog zeigt, ob die Anmeldung für den Bot, einen Server oder alle Bots gilt.
- Der Musik-Assistent im Dashboard ersetzt die alte Browserhilfe. Er bringt ein Symbol, die Installationsanleitung für Brave, Chrome, Edge und Firefox und einen direkten Weg zurück zum Dashboard mit.
- Aus einem eingefügten YouTube-Link kopiert der Assistent auf Wunsch den einzelnen Videolink ohne Playlist und Startzeit. Er liest keine Cookies. Eine vorhandene Anmeldedatei lässt sich weiterhin verschlüsselt hochladen.

## 1.0.0 (2026-12-30)

- Vor dem Umstieg auf Datenbankformat 12 wird eine Sicherung erstellt und geprüft. Schlägt das fehl, bricht das Update ab. Bewahre die Kopie vor dem Update auf, falls du zur bisherigen Version zurückkehren möchtest.
- Musik bekommt persönliche Playlists und Favoriten, einen Verlauf pro Server, mehrere DJ-Rollen, getrennte Musikrechte und einen Standardklang. Bei Verbindungsabbrüchen versucht der Bot, den Sprachkanal wieder zu erreichen.
- Das Systemcenter unter Verwaltung fasst Versionen, Speicherplatz, Sicherungen und den Zustand der Bots zusammen. Für Support gibt es einen anonymisierten Bericht.
- Begrüßungs- und Rangkarten passen die Schriftgröße für lange Namen an den verfügbaren Platz an.
- Die geführte Einrichtung führt vom Discord Developer Portal bis zum Funktionstest und zur Sicherung.
- Bei einem Bot mit Begrüßungen oder Rängen prüft die Diagnose mit einer Testkarte, ob FFmpeg Schrift zeichnen kann.
- Die installierte Web-App bietet auf unterstützten Geräten Schnellzugriffe auf Dashboard, Bots und Aktivität.
- Ein automatisierter Browser-Test prüft die Oberfläche in drei Größen. Vorabversionen erhalten ein separates Docker-Tag.

## 0.16.0 (2026-12-29)

- Musik stoppt zuverlässiger. Nach einem Stopp oder dem Abschalten von Autoplay können bereits geladene Vorschläge nicht mehr nachträglich starten. Deine Wünsche bleiben vor automatischen Vorschlägen an der Reihe.
- Bot-Besitzer können unter „Musikquellen“ eigene Cookies für ihre Bots und einzelne Discord-Server hinterlegen. Die globale Einstellung bleibt Admins vorbehalten.
- Der Browser verschlüsselt die ausgewählte Datei vor dem Upload. Die API nimmt keinen Klartext mehr an. Im Dashboard gibt es eine Anleitung und eine optionale Browser-Erweiterung mit Schnellzugriff.

## 0.15.1 (2026-12-29)

- Beim schnellen Wechsel zwischen Nightcore, Slowed, 8D und normalem Tempo konnten im rechten Kanal Reste alter Tonpakete zu hören sein. Der Bot hält beide Kanäle synchron und behält beim Umschalten die genaue Stelle im Ton.
- Wenn du einen Effekt ausschaltest, läuft der Titel bis zum Ende im selben Decoder weiter. Ab dem nächsten Titel ist die direkte Opus-Wiedergabe wieder möglich.

## 0.15.0 (2026-12-29)

**Hinweis zum Update** Beim ersten Start legt das Programm eine Sicherung an und stellt die Datenbank auf Format 11 um. Hebe die Sicherung auf, falls du zu 0.14.1 zurückkehren möchtest. Der Verlauf der Messwerte beginnt mit dem ersten Start von 0.15.0.

- Mit Strg+K oder ⌘K findest du Bots, Server, Module und Aktionen. Der Stern heftet Treffer an. Über die Hilfe startest du eine kurze Einführung.
- Die Glocke sammelt Meldungen und führt zu passenden Einstellungen. Unter „Diagnose“ siehst du, was du prüfen kannst.
- „Messwerte“ zeigt bis zu 30 Tage Auslastung, Befehle und Laufzeiten. Du kannst Bots vergleichen und sehen, wann sie besonders viel zu tun haben.
- Dashboards bekommen Vorlagen, Rückgängig, Vollbild und einen Austausch von Layouts ohne persönliche Inhalte.
- Unter „Alle Bots“ kannst du frühere Einstellungen vergleichen und zurückholen, Module und Regeln kopieren oder mehrere Bots gemeinsam ändern. Die Vorschau zeigt dir vor dem Speichern die Auswirkungen.
- Die Kontenverwaltung zeigt die wirksamen Rechte. Eigene Abläufe kannst du im Browser ausprobieren. Wartungen lassen sich mit Beginn und Ende planen.
- Auf dem Handy gibt es eine Leiste unten. Unter „Darstellung“ wählst du Akzentfarbe, Abstände und die neuen Farben AMOLED und Nord. Beim Verlassen geänderter Formulare fragt das Dashboard nach.

## 0.14.1 (2026-12-29)

- Auf dem Mac nutzt der Bot jetzt auch `ffmpeg-full` von Homebrew. Mit dem normalen `ffmpeg` fehlen die Bildkarten für Ränge und Begrüßungen, darauf weist nun das Protokoll hin
- Nach dem Beenden steht alles in der Datenbank selbst. Bisher lagen die letzten Änderungen noch in der Datei daneben, eine Kopie der Datenbank allein war dann unvollständig
- Das Dashboard zeigt auf dem Mac, wie lange das Gerät schon läuft
- Auf dem Handy zeigt die Kachel „Zahlen“ alle vier Werte, und im Fenster „Musik“ haben die Knöpfe wieder Abstand

## 0.14.0 (2026-12-29)

- Der Link zur Statusseite stimmt jetzt auch ohne eigene Domain für sie: Zeigt die Startseite die öffentlichen Bots, steht überall die Adresse des Dashboards
- Verlangt YouTube eine Anmeldung, sagt der Bot das in einem verständlichen Satz. Der vollständige Fehler steht im Protokoll des Bots
- Admins laden Cookies für YouTube und andere Seiten im Dashboard hoch und löschen sie dort wieder. Sie liegen verschlüsselt auf dem Server
- Das Docker-Image enthält Deno, damit bei YouTube weniger Titel scheitern

## 0.13.0 (2026-12-29)

- Neue Seite „Version & Updates“, unten in der Seitenleiste: welche Version läuft, was sich in jeder Version geändert hat und ob es eine neue gibt
- Vor einem Update steht dort, was neu ist, und die passenden Befehle zum Kopieren für Docker oder den Dienst unter Linux
- Fertiges Docker-Image für Intel, AMD und ARM. Mit `:latest` läuft immer die neueste Version, eine feste Nummer geht auch
- Das Docker-Image wird jede Woche mit aktuellem yt-dlp und den Sicherheitsupdates von Debian neu gebaut

## 0.12.1 (2026-12-29)

- Enthält alles aus 0.8.0 bis 0.12.0. Diese Versionen sind nur als Quelltext erschienen, was neu ist, steht in der [Änderungsliste](https://github.com/Der-Felix/Discord-Bot-Management-Interface/blob/main/CHANGELOG.md)
- „Stummschalten“ bricht auf dem Knopf nicht mehr mitten im Wort um
- Fertige Programme erscheinen auch dann, wenn GitHub gerade keinen Mac zum Bauen frei hat. Die Dateien für macOS kommen in dem Fall später dazu

## 0.12.0 (2026-12-28)

- Der Bot spricht elf Sprachen: Deutsch, Englisch, Spanisch, Französisch, Portugiesisch, Russisch, Chinesisch, Hindi, Arabisch, Bengalisch und Indonesisch
- Eigenes Dashboard nutzt die ganze Breite, Kacheln lassen sich freier anordnen, Bewegungen sind flüssiger
- Kacheln an allen Seiten und Ecken größer oder kleiner ziehen, mit einem Anker festhalten und freien Platz füllen lassen
- Aktionen stehen direkt beim Server und nicht mehr hinter einem kleinen Symbol
- Module und ihre Bereiche in eine eigene Reihenfolge ziehen
- Statusseite als eigener Punkt im Menü, mit einem Schalter je Bot
- Startseite für Besucher wählbar: Anmeldung, nur der Name des Programms oder die öffentlichen Bots
- Aufgeräumte Navigation für Handy und Tablet
- Bot-Map klarer und flüssiger
- Aktionen direkt im Dashboard: verwarnen, kicken, Kanäle sperren, Nachrichten senden und mehr
- Neue Module: Abenteuer, Haustiere, Angeln, Kanal-Automatik, Rollen auf Zeit, Tagesfrage, anonyme Beiträge und Bump-Erinnerung
- Neue Spiele, darunter Schiffe versenken, Wortraten, Minenfeld und Rennen
- HTTPS mit eigenem Zertifikat direkt im Dashboard einrichten, auf Wunsch nur mit TLS 1.3
- Das Dashboard lässt sich auf Handy und Computer als App installieren
- Statusseite zeigt auf Wunsch mehr über jeden Bot
- Musikwünsche über einen Link im Browser, ohne Konto
- Hinweis auf neue Versionen und ein Sicherheitscheck unter Verwaltung → System
- Vor jedem Update der Datenbank legt das Programm selbst eine Kopie an
- Aktivitäten filtern, eigene Fehlerseiten, überarbeitetes Konto
- Sicherheit: Gäste können den Bot nicht mehr über Einstellungen strafen oder löschen lassen, wenn ihnen in Discord das Recht dazu fehlt
- Sicherheit: Kontonamen dürfen keine Schriften mischen, Passwörter aus Name und Zahlenreihe werden abgelehnt
- Sicherheit: engere Grenzen für Verbindungen aus einem IPv6-Netz und für Links zur Warteschlange

## 0.11.0 (2026-12-28)

- Jedes Konto baut sich eigene Dashboards aus Kacheln: Auslastung, Bots, Protokolle, Notizen, Links, Feeds und eingebettete Seiten
- Stärke und Dauer des Aufbau-Effekts je Konto einstellbar
- Geräte zeigen ihre IP-Adresse, sichtbar nur für das eigene Konto
- Mindestlänge der Passwörter als Regel für alle
- Eigene RSS-Feeds neben der Statusseite
- Öffentliche Seiten so ansehen, wie Besucher sie sehen
- Symbole der Bot-Map verschieben und zu mehreren auswählen
- Protokolle überstehen einen Neustart, mit Zeitstrahl, Details und einer Liste über alle Bots

## 0.10.0 (2026-12-28)

- Protokoll je Bot mit Filtern und einer Prüfung, die sagt, was hilft
- Baukasten für eigene Befehle, Antworten und Abläufe
- Datenschutz: Löschfristen, Auskunft und Löschung für Mitglieder, Impressum und Datenschutzerklärung
- Verschlüsselte Sicherung außer Haus, Härtung für Linux-Server

## 0.8.0 (2026-12-28)

- Formulare für fast alle Module, Kanäle und Rollen aus Listen
- Bewerbungen mit eigenen Fragen, Modmail und feste Nachrichten
- Musik im Browser steuern
- Sprache je Server: Deutsch oder Englisch
- Anmeldung mit Discord für Leute, die einen Server verwalten

## 0.7.0 (2026-12-28)

- Passkeys und Authenticator-App
- Gruppen, befristete Konten und Einladungen, Geräteübersicht und Verlauf
- Eigener Mailserver für Einladungen, neue Passwörter und Warnungen
- Schlüssel und Skripte für Checkmk
- Mehrere Prozesse für viele und große Bots

## 0.6.0 (2026-12-27)

- Öffentliche Statusseite und Warnung bei Ausfällen

## 0.5.0 (2026-12-27)

- Eigene Konten, Einladungen und Freigaben je Bot

## 0.4.0 (2026-12-27)

- Anmeldung am Dashboard und eigene Domain mit HTTPS
