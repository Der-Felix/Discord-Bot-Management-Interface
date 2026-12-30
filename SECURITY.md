# Sicherheit

## Lücke melden

Melde Sicherheitslücken nicht als öffentliches Issue, sondern über [Security → Report a vulnerability](https://github.com/Der-Felix/Discord-Bot-Management-Interface/security/advisories/new). Schreibe keine Tokens, Passwörter oder Datenbanken in die Meldung. Korrekturen gibt es für die neueste Version.

## Anmeldungen für Musikquellen

Das Dashboard verschlüsselt jede ausgewählte Datei vor dem Hochladen mit WebCrypto (ECDH P-256, HKDF-SHA-256 und AES-256-GCM). Der Server akzeptiert den Einmalschlüssel nur für die angemeldete Sitzung und das gewählte Ziel. Er verfällt nach zwei Minuten. Das schützt auch den Inhalt von Anfragen, die ein vorgeschalteter Proxy protokolliert. HTTPS bleibt erforderlich, weil ein Angreifer sonst das ausgelieferte Skript oder den Schlüssel austauschen könnte. Direkt am Rechner funktioniert der Upload auch über die lokale Adresse.

Anmeldungen unter „Dein Konto → YouTube“ sieht nur das eigene Konto. Admins und andere Besitzer eines Bots erfahren lediglich, dass dort eine Anmeldung aus einem anderen Konto gilt. Der selbst gewählte Name steht weder im Verlauf noch im Protokoll. Mit dem Konto werden seine Anmeldungen und alle Zuweisungen gelöscht.

Der Server muss die Datei für die Wiedergabe entschlüsseln können. Alle Mitglieder mit Wiedergaberechten nutzen damit das hinterlegte Konto für ihre Abrufe. Lade nur eine eigene Datei für ein separates Musikkonto hoch. Behandle die Datei wie ein Passwort und gib sie niemals an den Support weiter. Der optionale Musik-Assistent verarbeitet eingefügte Videolinks lokal. Seine Berechtigung für Cookies gilt nur für youtube.com. Er liest sie erst nach einem Klick auf den Export, speichert sie als `cookies.txt` in deinen Downloads und verschickt nichts. Die Datei liegt dort unverschlüsselt, lösche sie nach dem Upload. Das ZIP enthält die Dashboard-Adresse. Behalte es für dich, wenn die Adresse privat ist.

## Direkt im Internet betreiben

Das Dashboard ist dafür gebaut, über eine eigene Domain erreichbar zu sein. Diese Punkte gehören dazu:

1. Lege das erste Konto über den SSH-Tunnel an, erst danach richtest du die Domain ein.
2. Nimm `install.sh --domain …` oder das Compose-Profil `https`. Beide stellen Caddy mit der Verschlüsselung aus der TR-02102-2 davor. Mit eigenem Zertifikat unter **Verwaltung → HTTPS** nimmt das Programm HTTPS selbst an, mit denselben Verfahren. Unter Debian und Ubuntu schaltet `install.sh` auch eine Firewall und automatische Sicherheitsupdates ein. Port 9090 und 9091 bleiben geschlossen.
3. Richte für dich einen Passkey oder die Authenticator-App ein. Über die Domain kommen Konten mit besonderen Rechten ohne zweiten Faktor nicht weiter.
4. Hinterlege einen Mailserver und deine Adresse, damit du von neuen Geräten und Rateversuchen erfährst.
5. Schaltest du die Anmeldung mit Discord ein, lass „Nur Discord-Konten mit Zwei-Faktor-Anmeldung“ an und gib nur die Bots frei, bei denen du das willst.
6. Richte unter **Verwaltung → Sicherung** einen zweiten Ort ein und bewahre den Wiederherstellungsschlüssel getrennt vom Server auf. Hol zur Probe einmal eine Sicherung zurück.
7. Hinterlege unter **Verwaltung → Rechtliches** Impressum und Datenschutzerklärung und schließe mit dem Anbieter des Servers einen Vertrag zur Auftragsverarbeitung ab.
8. Halte das Programm aktuell. Updates des Servers kommen von selbst, neue Versionen des Programms nicht. Im Dashboard steht dann „Neu“ neben **Verwaltung**, und Checkmk meldet es.
9. Sieh unter **Verwaltung → System** nach. Der Sicherheitscheck zeigt, was davon noch offen ist.

Kein Programm ist unangreifbar. Wer Root-Rechte auf dem Server oder den Rechner eines Admins übernimmt, kommt an die Bots.

## Abgleich mit dem BSI

Grundlage sind die Bausteine APP.3.1 Webanwendungen und Webservices und ORP.4 Identitäts- und Berechtigungsmanagement (IT-Grundschutz-Kompendium), dazu Teile von CON.3 Datensicherungskonzept, OPS.1.1.3 Patch- und Änderungsmanagement und OPS.1.1.5 Protokollierung sowie die Technischen Richtlinien TR-02102-1 und TR-02102-2. Der Abgleich ist eine Selbsteinschätzung. Ein Zertifikat vergibt nur eine zugelassene Stelle, und es gilt immer für einen ganzen Betrieb, nie für ein Programm allein.

| Anforderung | Umsetzung |
|---|---|
| APP.3.1.A1 Authentisierung | Alles außer der Anmeldeseite braucht eine Sitzung. Rechte prüft eine zentrale Stelle bei jeder Anfrage neu, unbekannte Wege sind nur für Admins offen. Heikle Änderungen verlangen eine Bestätigung, die höchstens zehn Minuten alt ist. |
| APP.3.1.A4 Einbinden von Dateien | Sounds bis 25 MiB, Bilder bis 8 MiB, mit geprüften Namen und Formaten. FFmpeg nimmt nur übliche Audio- und Videoformate und öffnet keine Internetadressen. Es laufen höchstens zwei Umwandlungen zugleich. |
| APP.3.1.A7 Automatisierte Nutzung | 600 Anfragen je Minute und Adresse, 30 zum Anmelden. Fünf Fehlversuche je Adresse, dann 15 Minuten Pause, dazu eine wachsende Pause je Name bis zu einer Stunde. Bei IPv6 zählt auch das ganze /48-Netz. Bekannte Geräte sperrt das nicht aus. Links zur Warteschlange nehmen je Adresse 6 Wünsche und 30 Aufträge in der Minute an. |
| APP.3.1.A1 Zugang ohne Konto | Nur über Links zur Warteschlange, die der Besitzer eines Bots anlegt: 256 Bit Zufall, gespeichert nur als Prüfsumme, mit Ablauf und jederzeit widerrufbar. Sie erlauben ausschließlich Musik auf einem Server, nehmen keine fremden Adressen an und gelten nicht am Dashboard. |
| APP.3.1.A1 Startseite ohne Konto | Ab Werk zeigt die Adresse des Dashboards nur die Anmeldung. Stellt ein Admin auf die öffentlichen Bots um, sind dort dieselben freigegebenen Angaben zu sehen wie auf der Statusseite, sonst nichts. Die Umstellung verlangt eine frische Bestätigung und steht im Verlauf. |
| APP.3.1.A8 Systemarchitektur | Dashboard und Statusseite lauschen nur auf `127.0.0.1`, davor steht Caddy. Nur mit eigenem Zertifikat öffnet das Programm selbst einen Port nach außen, ausschließlich mit TLS. Dort gelten Grenzen für Verbindungen (2000, je Adresse 64) und Zeit. Der Dienst darf Ports unter 1024 öffnen und hat sonst keine besonderen Rechte, mit gesperrten Systemaufrufen und nur einem beschreibbaren Ordner. |
| APP.3.1.A9 Beschaffung | Jeder Stand wird auf bekannte Schwachstellen in Paketen geprüft (`deny.toml`). Aktionen im Build sind auf feste Stände gesetzt, zu jedem Release gibt es Prüfsummen und einen Herkunftsnachweis. |
| APP.3.1.A11 Hintergrundsysteme | Zum Mailserver nur mit TLS und geprüftem Zertifikat. Musik, Abos und Webhooks erreichen keine internen Adressen. |
| APP.3.1.A12 Sichere Konfiguration | Fehlermeldungen nennen keine Interna, Schreibzugriffe von fremden Seiten lehnt der Server ab, mehrdeutige Adressen ebenso. |
| APP.3.1.A14 Vertrauliche Daten | Passwörter mit Argon2id (64 MiB, 3 Durchgänge), Sitzungen und Links nur als SHA-256 von 256 Zufallsbits. Tokens, Schlüssel der Authenticator-App und Mailpasswort sind verschlüsselt gespeichert. |
| APP.3.1.A21 HTTP-Konfiguration | Content-Security-Policy ohne fremde Skripte, HSTS, `nosniff`, kein Referrer. Das Dashboard lässt sich nirgends einbetten, die Statusseite nur im Dashboard selbst. Seiten, die jemand auf seinem Dashboard einbettet, laufen in einem abgeschotteten Rahmen (`sandbox`) und nur über HTTPS. Dazu Cookies mit `__Host-`, `HttpOnly`, `Secure` und `SameSite=Strict`. |
| APP.3.1.A22 Penetrationstest | Jeder Build stellt 105 nummerierte Angriffe nach, von gefälschten Sitzungen über eingeschleuste Befehle bis zu alten TLS-Fassungen (`tests/security.rs`). Einen Test durch Menschen von außen gab es noch nicht. |
| ORP.4.A1 bis A3 Konten und Rechte | Gruppen mit Rechten je Bot, befristete Konten und Einladungen, Sperren statt Löschen, Verlauf der Änderungen. Unbenutzte Konten werden nach 90 Tagen gesperrt, außer Admins. |
| ORP.4.A4 Funktionstrennung | Benutzer verwalten, Verlauf lesen und Bots verwalten sind getrennte Rechte. Wer Benutzer verwaltet, vergibt nie mehr, als er selbst hat. |
| ORP.4.A5 Minimale Rechte für Gäste | Wer sich mit Discord anmeldet, bekommt kein Konto. Eine feste Liste nennt die wenigen Wege, die ihm offenstehen, und nur für Server, die er verwaltet. Ob er das Recht noch hat, fragt der Server bei Discord nach, höchstens 30 Sekunden alt. Eine Rolle vergibt er nur, wenn er es in Discord auch dürfte. Dasselbe gilt für Aktionen wie Kicken oder Kanäle sperren und für Einstellungen, nach denen der Bot von selbst straft oder löscht. |
| ORP.4.A8 und A22 Passwörter | Mindestens zwölf Zeichen, als Regel für alle bis zu 64. Wer ein kürzeres hat, kommt nach der Anmeldung erst weiter, wenn er ein neues festgelegt hat. Dazu keine leicht zu erratenden, Abgleich mit bekannten Datenlecks. Kontonamen dürfen keine Schriften mischen, damit sich niemand als ein anderes Konto ausgibt. Ein regelmäßiger Wechsel wird nicht verlangt. |
| ORP.4.A10 und A21 Zweiter Faktor | Passkeys oder Authenticator-App. Über die Domain Pflicht für Admins, Benutzerverwalter und alle, die den Verlauf sehen, auf Wunsch für alle. |
| ORP.4.A11 Zurücksetzen | Link per Mail (30 Minuten) oder vom Admin (24 Stunden), einmal gültig. Der zweite Faktor bleibt nötig. |
| ORP.4.A23 Passwortverarbeitung | Übertragung nur mit HTTPS oder auf dem Gerät selbst. Passwörter stehen in keinem Protokoll. |
| CON.3 Datensicherung | Täglich eine geprüfte Kopie auf dem Server, dazu auf Wunsch eine verschlüsselte an einem zweiten Ort (ChaCha20-Poly1305, Schlüssel mit 160 Bit Zufall). Verschlüsselt wird vor dem Versand, der Anbieter kann nichts lesen, und eine veränderte oder abgeschnittene Datei fällt beim Zurückholen auf. Klappt es zwei Tage lang nicht, bekommen die Admins eine Mail, wenn ein Mailserver eingerichtet ist, und Checkmk schlägt an. |
| OPS.1.1.3 Updates | `install.sh` schaltet unter Debian und Ubuntu tägliche Sicherheitsupdates ein. |
| OPS.1.1.5 Protokollierung | Jeder Eintrag im Verlauf geht zusätzlich ins Systemprotokoll. Der Dienst selbst kann dort nichts ändern oder löschen. |
| TR-02102-2 TLS | TLS 1.3, dazu TLS 1.2 nur mit ECDHE und AES-GCM. Die Kurven sind `secp256r1` und `secp384r1`. Mit „Nur TLS 1.3 erlauben“ entfällt TLS 1.2 ganz. |

### Was nicht oder nur teilweise erfüllt ist

- **Web Application Firewall (APP.3.1.A20) und Vier-Augen-Prinzip (ORP.4.A24):** Beides gilt für erhöhten Schutzbedarf und ist nicht eingebaut.
- **RSA-2048 bei Passkeys:** Windows Hello erzeugt auf manchen Geräten nur RSA-Schlüssel mit 2048 Bit. Die TR-02102-1 empfiehlt 3000. Das Dashboard nimmt sie an, sonst ginge dort kein Passkey. Wo möglich, bietet es zuerst elliptische Kurven an.
- **SHA-1 bei der Authenticator-App:** Das Verfahren (RFC 6238) verwendet HMAC-SHA-1, weil viele Apps nichts anderes können. Passkeys sind die bessere Wahl.
- **Verbindungen des Programms nach außen:** Zu Discord, Mailserver und Musikquellen handelt die Bibliothek rustls die Verschlüsselung aus. Sie bietet auch X25519 und ChaCha20 an, die in der TR-02102-2 nicht stehen.
- **Anmeldung mit Discord:** Sie ist so sicher wie das Discord-Konto dahinter. Übernimmt jemand ein solches Konto, kann er die Bots auf dessen Servern einstellen, aber nichts darüber hinaus. Von Haus aus ist sie abgeschaltet.
- **ChaCha20-Poly1305 für Sicherungen und Tokens:** Das Verfahren ist weltweit üblich, steht aber nicht in der TR-02102-1, die AES empfiehlt.
- **Verlauf:** Die Kopie im Systemprotokoll schützt vor Änderungen durch das Programm und sein Konto. Wer Root-Rechte auf dem Server hat, kann beides ändern. Dagegen hilft nur ein zweites Gerät, das die Protokolle laufend abholt.
- **Kein zweites Gerät ohne dich:** Den Ort für die Sicherung und den Schlüssel dazu musst du selbst einrichten. Bis dahin liegt alles nur auf dem Server.
- **Regeln für deinen Betrieb:** Zuständigkeiten, Notfallplan, Updates des Servers und Schulung kann ein Programm nicht erfüllen.

## Personenbezogene Daten

| Daten | Wie lange |
|---|---|
| Daten der Mitglieder auf einem Server, etwa Level, Geburtstag, Spielgeld | bis das Mitglied sie mit `/privacy` löscht, sonst 30 Tage nach dem Austritt oder nachdem der Bot entfernt wurde (einstellbar, 1 bis 365) |
| Verwarnungen | ein Jahr (einstellbar, bis fünf Jahre), nach dem Austritt wie oben |
| Fragen an den KI-Chat | höchstens einen Tag im Arbeitsspeicher |
| Protokoll eines Bots: genutzte Befehle und Fehler, ohne Namen, Nutzer-IDs und Nachrichten | höchstens 7 Tage, auch über einen Neustart |
| Konten im Dashboard mit eigenen Dashboards, Notizen und Darstellung | bis zum Löschen, das jeder selbst kann |
| Angemeldete Geräte mit IP-Adresse, sichtbar nur für das Konto selbst | bis zum Abmelden, spätestens sieben Tage |
| Favoriten, Lesestand, Einführung und Darstellung | im jeweiligen Browser, bis die Websitedaten gelöscht werden. Die lokale Kennung bleibt bei einer Umbenennung gleich. |
| Name, Module und Regeln eines Bots | die letzten 30 Fassungen, bis der Bot gelöscht wird. Keine Zugangsdaten in Regeln schreiben. |
| Messwerte der Programme und Bots | Minutenwerte für 90 Minuten, Fünf-Minuten-Werte für 26 Stunden und Stundenwerte für 31 Tage, danach entfernt sie die nächste Bereinigung. Keine Mitgliedsnamen, Eingaben oder Namen eigener Befehle. |
| Anmeldungen für Musikquellen | Manuell hochgeladene Cookies liegen verschlüsselt im Musikordner außerhalb der Sicherungen. Für einen Abruf braucht `yt-dlp` eine temporäre lesbare Kopie. Löschen im Dashboard entfernt die Anmeldung im jeweiligen Bereich, im Konto überall. |
| Eigene Feeds | bis ein Admin sie löscht. Sie sind öffentlich |
| Verlauf | ein Jahr, Adressen und Namen gelöschter Konten 90 Tage |
| Verlauf im Systemprotokoll | so lange, wie der Server es aufhebt, siehe unten |
| Sicherungen, auch die Kopie vor einem Update | 14 Tage auf dem Server, bis 31 Tage am zweiten Ort. So lange stecken gelöschte Daten noch darin |

Das Systemprotokoll verwaltet der Server. Damit Namen und Adressen auch dort nach 90 Tagen verschwinden, schreibst du `MaxRetentionSec=90day` unter `[Journal]` in `/etc/systemd/journald.conf` und rufst `sudo systemctl restart systemd-journald` auf.

## Was das Programm nach außen sendet

| Wohin | Was | Abschalten |
|---|---|---|
| `api.pwnedpasswords.com` | die ersten fünf Zeichen der SHA-1-Prüfsumme eines neuen Passworts, nie das Passwort selbst | Verwaltung → Sicherheit |
| `api.github.com` | einmal am Tag die Frage nach der neuesten Version, ohne Angaben über deinen Server. GitHub sieht seine IP-Adresse | Verwaltung → System |
| dein Mailserver | Einladungen, Links, Warnungen | Verwaltung → E-Mail |
| dein zweiter Ort für Sicherungen | jeden Tag eine verschlüsselte Kopie der Datenbank | Verwaltung → Sicherung |
| Discord, bei der Anmeldung mit Discord | Client-ID, Client-Secret und der Einmalcode des Gastes. Zurück kommen Nummer, Name und Serverliste. Gespeichert werden Nummer, Name und die passenden Server, höchstens zwölf Stunden gültig | Verwaltung → Discord |
| Seiten, die jemand auf seinem Dashboard einbettet | der Browser dieser Person ruft sie direkt auf, ihr Betreiber sieht also deren IP-Adresse | Kachel löschen |
| Discord, Musikquellen, Übersetzung, KI-Chat | siehe [README](README.md#dienste-im-internet) | Modul ausschalten |

## Download prüfen

```sh
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify discord-bmi-linux-x86_64.tar.gz --repo Der-Felix/Discord-Bot-Management-Interface
```
