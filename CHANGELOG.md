# Änderungen

Die neueste Version steht oben. Fertige Programme liegen unter [Releases](https://github.com/Der-Felix/Discord-Bot-Management-Interface/releases). Wie du aktualisierst und wieder zurückkommst, steht in der [README](README.md#aktualisieren-und-zurück).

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
