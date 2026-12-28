#!/bin/sh
# Sichert einen Server mit Debian oder Ubuntu ab: Sicherheitsupdates kommen jeden Tag von
# selbst, und die Firewall lässt nur SSH und, mit --web, die Webseiten durch.
#
#     sudo ./harden.sh [--web] [--ohne-firewall] [--ohne-updates]
#
# install.sh ruft es auf. Es lässt sich beliebig oft wiederholen und ändert nichts an einer
# Firewall, die es schon gibt.
set -eu

web=
firewall=1
updates=1
for option in "$@"; do
    case $option in
        --web) web=1 ;;
        --ohne-firewall) firewall= ;;
        --ohne-updates) updates= ;;
        *) echo "Unbekannt: $option" >&2; exit 1 ;;
    esac
done
[ "$(id -u)" = 0 ] || { echo "Bitte mit sudo starten: sudo $0" >&2; exit 1; }

hint() { echo "Hinweis: $*" >&2; }
fetch() { DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends "$@"; }

if ! command -v apt-get >/dev/null; then
    hint "Firewall und automatische Updates richtet das Skript nur unter Debian und Ubuntu ein. Mach das hier selbst."
    exit 0
fi

if [ -n "$updates" ]; then
    if fetch unattended-upgrades; then
        # Wer das schon eingestellt hat, behält es.
        own=/etc/apt/apt.conf.d/20auto-upgrades
        [ -f "$own" ] || printf '%s\n' \
            'APT::Periodic::Update-Package-Lists "1";' \
            'APT::Periodic::Unattended-Upgrade "1";' > "$own"
        echo "Sicherheitsupdates werden jeden Tag von selbst installiert."
    else
        hint "unattended-upgrades ließ sich nicht installieren. Updates kommen nicht von selbst."
    fi
fi

# Alle Ports, auf denen SSH erreichbar ist. Einer davon trägt diese Verbindung.
ssh_ports() {
    {
        sshd=$(command -v sshd || echo /usr/sbin/sshd)
        "$sshd" -T 2>/dev/null | awk '$1 == "port" { print $2 }'
        ss -Hltnp 2>/dev/null | awk '/"sshd"/ { sub(/.*:/, "", $4); print $4 }'
        # Neuere Ubuntu-Versionen starten SSH erst bei Bedarf, dann lauscht systemd.
        systemctl show ssh.socket -p Listen 2>/dev/null | sed -n 's/.*[:=]\([0-9][0-9]*\) (Stream).*/\1/p'
        echo "${SSH_CONNECTION:-}" | awk 'NF == 4 { print $4 }'
    } | sort -un
}

# Was sonst noch von außen erreichbar ist. DHCP, Uhrzeit und Namen im eigenen Netz stören nicht.
others() {
    ss -Hltunp 2>/dev/null | awk -v ports=" $1 " '
        {
            address = $5; port = $5
            sub(/:[^:]*$/, "", address); sub(/.*:/, "", port)
            if (address ~ /^127\./ || address == "[::1]" || address ~ /%lo$/ || address ~ /^\[::ffff:127\./) next
            if ($1 == "udp" && (port == 68 || port == 546 || port == 123 || port == 323 || port == 5353 || port == 5355)) next
            if (index(ports, " " port " ")) next
            print "    " $1 " " $5 " " $7
        }'
}

# Regeln, die jemand ohne ufw angelegt hat. Docker allein zählt nicht.
has_rules() {
    if command -v nft >/dev/null; then
        nft list ruleset 2>/dev/null | awk '
            /hook input/ { inside = 1; if (/policy drop/) found = 1; next }
            inside && /}/ { inside = 0 }
            inside && NF { found = 1 }
            END { exit !found }'
    elif command -v iptables >/dev/null; then
        iptables -S INPUT 2>/dev/null | grep -qvx -e '-P INPUT ACCEPT'
    else
        return 1
    fi
}

[ -n "$firewall" ] || exit 0
if command -v ufw >/dev/null && LC_ALL=C ufw status | grep -q '^Status: active'; then
    if [ -n "$web" ]; then
        ufw allow 80/tcp
        ufw allow 443
    fi
    echo "Die Firewall ist schon eingeschaltet."
    exit 0
fi
if has_rules || systemctl is-active --quiet firewalld nftables 2>/dev/null; then
    hint "Hier gibt es schon Firewall-Regeln, sie bleiben unverändert. Von außen nötig sind nur SSH${web:+ und die Ports 80 und 443}."
    exit 0
fi
command -v ss >/dev/null || { hint "Der Befehl ss fehlt, deshalb bleibt die Firewall aus."; exit 0; }
ports=$(ssh_ports | tr '\n' ' ')
ports=${ports% }
if [ -z "$ports" ]; then
    hint "Der Port für SSH ließ sich nicht finden. Damit du dich nicht aussperrst, bleibt die Firewall aus."
    exit 0
fi
left=$(others "$ports 80 443")
if [ -n "$left" ]; then
    hint "Auf diesem Server sind noch andere Programme von außen erreichbar. Damit sie weiterlaufen, bleibt die Firewall aus:"
    echo "$left" >&2
    echo "Brauchst du sie nicht von außen, schalte sie selbst ein:" >&2
    for port in $ports; do echo "    ufw allow $port/tcp" >&2; done
    [ -z "$web" ] || echo "    ufw allow 80/tcp && ufw allow 443" >&2
    echo "    ufw enable" >&2
    exit 0
fi
fetch ufw || { hint "ufw ließ sich nicht installieren, die Firewall bleibt aus."; exit 0; }
# Erst erlauben, dann einschalten. Bestehende Verbindungen bleiben.
for port in $ports; do ufw allow "$port/tcp"; done
if [ -n "$web" ]; then
    ufw allow 80/tcp
    # Auch UDP, darüber läuft HTTP/3.
    ufw allow 443
fi
ufw default deny incoming
ufw default allow outgoing
ufw --force enable
echo "Die Firewall ist an. Von außen erreichbar sind nur SSH (Port $ports)${web:+ und die Webseiten (80, 443)}."
