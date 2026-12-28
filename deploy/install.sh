#!/bin/sh
# Richtet das Discord Bot Management Interface auf einem Linux-Server als Dienst ein.
# Ein erneuter Aufruf aktualisiert das Programm, Bots und Einstellungen bleiben erhalten.
#
# Mit eigener Domain, direkt aus dem Internet erreichbar:
#     sudo ./install.sh --domain bots.example.org [--status status.example.org]
# Das richtet zusätzlich Caddy mit HTTPS ein. Die Domain muss schon auf den Server zeigen.
#
# Beides schaltet auch automatische Sicherheitsupdates und eine Firewall ein (harden.sh).
# Ohne: --ohne-updates, --ohne-firewall
set -eu

domain=
status=
harden=
while [ $# -gt 0 ]; do
    case $1 in
        --domain) domain=${2:?--domain braucht einen Namen}; shift 2 ;;
        --status) status=${2:?--status braucht einen Namen}; shift 2 ;;
        --ohne-firewall | --ohne-updates) harden="$harden $1"; shift ;;
        *) echo "Unbekannt: $1" >&2; exit 1 ;;
    esac
done
for name in $domain $status; do
    case $name in
        *[!a-zA-Z0-9.-]* | -* | .*) echo "Das ist keine Domain: $name" >&2; exit 1 ;;
    esac
done
[ -z "$status" ] || [ -n "$domain" ] || { echo "--status geht nur zusammen mit --domain." >&2; exit 1; }

here=$(cd "$(dirname "$0")" && pwd)
[ "$(id -u)" = 0 ] || { echo "Bitte mit sudo starten: sudo $0" >&2; exit 1; }
command -v systemctl >/dev/null || { echo "Dieses Skript braucht systemd. Nimm sonst Docker." >&2; exit 1; }

# Läuft hier schon ein anderer Webserver, käme Caddy nicht an seine Ports. Mit default_bind
# in /etc/caddy/Caddyfile lauscht Caddy nur auf bestimmten Adressen und stört niemanden.
if [ -n "$domain" ] && command -v ss >/dev/null &&
    ! grep -qsE '^[[:space:]]*default_bind[[:space:]]' /etc/caddy/Caddyfile; then
    taken=$(ss -Hltnp "( sport = :80 or sport = :443 )" | grep -v '"caddy"' || true)
    if [ -n "$taken" ]; then
        echo "Port 80 oder 443 ist schon belegt. Beende das andere Programm oder nutze es als Proxy (siehe README):" >&2
        echo "$taken" >&2
        exit 1
    fi
fi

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

# Setzt eine Zeile in /etc/discord-bmi.env, alle anderen bleiben.
setting() {
    touch /etc/discord-bmi.env
    chmod 600 /etc/discord-bmi.env
    sed -i "/^$1=/d" /etc/discord-bmi.env
    echo "$1=$2" >> /etc/discord-bmi.env
}
site() {
    cat <<TEXT
$1 {
	tls {
		protocols tls1.2 tls1.3
		ciphers TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384 TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256
		curves secp256r1 secp384r1
	}
	header -Server
	header -Via
	request_body {
		max_size 26MB
	}
	reverse_proxy 127.0.0.1:$2
}
TEXT
}
if [ -n "$domain" ]; then
    if ! command -v caddy >/dev/null; then
        command -v apt-get >/dev/null || { echo "Installiere zuerst Caddy: https://caddyserver.com/docs/install" >&2; exit 1; }
        DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends caddy ||
            { echo "Hier fehlt das Paket Caddy. Installiere es nach https://caddyserver.com/docs/install und starte noch einmal." >&2; exit 1; }
    fi
    setting DISCORD_BMI_URL "https://$domain"
    [ -z "$status" ] || setting DISCORD_BMI_STATUS_URL "https://$status"
    # Eigene Datei, damit andere Seiten im Caddyfile bleiben, wie sie sind.
    {
        echo "# Von install.sh geschrieben, Verschlüsselung nach BSI TR-02102-2."
        site "$domain" 9090
        [ -z "$status" ] || site "$status" 9091
    } > /etc/caddy/discord-bmi.caddy
    chmod 644 /etc/caddy/discord-bmi.caddy
    grep -qx 'import /etc/caddy/discord-bmi.caddy' /etc/caddy/Caddyfile ||
        printf '\nimport /etc/caddy/discord-bmi.caddy\n' >> /etc/caddy/Caddyfile
    caddy validate --adapter caddyfile --config /etc/caddy/Caddyfile
    systemctl enable caddy
    systemctl reload-or-restart caddy
fi
systemctl restart discord-bmi.service

[ -z "$domain" ] || harden="$harden --web"
# Der Dienst läuft auch ohne, deshalb bricht ein Fehler hier nichts ab.
# shellcheck disable=SC2086
sh "$here/harden.sh" $harden || echo "Hinweis: Das Absichern des Servers ist fehlgeschlagen, siehe oben." >&2

cat <<TEXT

Discord Bot Management Interface läuft und startet mit dem Server.
Das Dashboard ist nur auf dem Server selbst erreichbar. Öffne auf deinem PC einen Tunnel:

    ssh -N -L 9090:127.0.0.1:9090 ${SUDO_USER:-benutzer}@$(hostname)

und dann http://127.0.0.1:9090 im Browser. Beim ersten Mal legst du dort dein Konto an.

$([ -z "$domain" ] && echo "Mit eigener Domain geht es auch ohne Tunnel: sudo $0 --domain bots.example.org" ||
    echo "Danach geht es auch ohne Tunnel: https://$domain. Admins brauchen dort einen Passkey oder Zwei-Faktor.")

Protokoll: journalctl -u discord-bmi -f
TEXT
