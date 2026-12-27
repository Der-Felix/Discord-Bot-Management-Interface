#!/bin/sh
# Richtet das Discord Bot Management Interface auf einem Linux-Server als Dienst ein.
# Ein erneuter Aufruf aktualisiert das Programm, Bots und Einstellungen bleiben erhalten.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
[ "$(id -u)" = 0 ] || { echo "Bitte mit sudo starten: sudo $0" >&2; exit 1; }
command -v systemctl >/dev/null || { echo "Dieses Skript braucht systemd. Nimm sonst Docker." >&2; exit 1; }

program=
for file in "$here/discord-bmi" "$here/../target/release/bot-manager"; do
    if [ -f "$file" ]; then program=$file; break; fi
done
[ -n "$program" ] || { echo "Programm nicht gefunden. Baue es mit: cargo build --release --locked" >&2; exit 1; }

if command -v apt-get >/dev/null; then
    apt-get update -q
    DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends \
        ca-certificates curl ffmpeg espeak-ng fonts-dejavu-core
else
    for tool in curl ffmpeg espeak-ng; do
        command -v "$tool" >/dev/null || echo "Hinweis: Installiere $tool über deine Paketverwaltung." >&2
    done
    command -v curl >/dev/null || exit 1
fi

if ! id discord-bmi >/dev/null 2>&1; then
    useradd --system --user-group --home-dir /var/lib/discord-bmi --shell /usr/sbin/nologin discord-bmi
fi

install -d -m 755 /opt/discord-bmi
install -m 755 "$here/update-yt-dlp.sh" /opt/discord-bmi/
/opt/discord-bmi/update-yt-dlp.sh /opt/discord-bmi || echo "Hinweis: yt-dlp fehlt noch. Der Dienst versucht es täglich." >&2
# Erst daneben, dann umbenennen: Das laufende Programm lässt sich nicht überschreiben.
install -m 755 "$program" /opt/discord-bmi/discord-bmi.neu
mv -f /opt/discord-bmi/discord-bmi.neu /opt/discord-bmi/discord-bmi

for unit in discord-bmi.service discord-bmi-yt-dlp.service discord-bmi-yt-dlp.timer; do
    install -m 644 "$here/$unit" /etc/systemd/system/
done
systemctl daemon-reload
systemctl enable --now discord-bmi-yt-dlp.timer
systemctl enable discord-bmi.service
systemctl restart discord-bmi.service

cat <<TEXT

Discord Bot Management Interface läuft und startet mit dem Server.
Das Dashboard ist nur auf dem Server selbst erreichbar. Öffne auf deinem PC einen Tunnel:

    ssh -N -L 9090:127.0.0.1:9090 ${SUDO_USER:-benutzer}@$(hostname)

und dann http://127.0.0.1:9090 im Browser. Beim ersten Mal legst du dort ein Passwort fest.

Mit eigener Domain und HTTPS geht es auch ohne Tunnel, siehe README.

Protokoll: journalctl -u discord-bmi -f
TEXT
