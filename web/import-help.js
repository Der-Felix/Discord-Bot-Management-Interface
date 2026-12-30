"use strict";
// Erstellt das Add-on lokal für die eigene Dashboard-Adresse.
(() => {
  const TARGET = "/anmelden#music-cookies";
  const FILE = "musik-assistent.zip";

  // Nur HTTPS oder das eigene Gerät. Sonst gibt es keinen Download.
  function safeOrigin() {
    const { protocol, hostname, origin } = window.location;
    const local = ["localhost", "127.0.0.1", "[::1]"].includes(hostname);
    return protocol === "https:" || (protocol === "http:" && local) ? origin : null;
  }
  const escape = (text) => text.replace(/[&<>"']/g, (letter) => "&#" + letter.charCodeAt(0) + ";");

  const guide = (browser) => [
    "Entpacke musik-assistent.zip in einen eigenen Ordner auf deinem Computer.",
    ...(browser === "firefox" ? [
      "Öffne about:debugging#/runtime/this-firefox in der Adresszeile.",
      "Wähle „Temporäres Add-on laden“ und öffne manifest.json im entpackten Ordner. Wiederhole das nach jedem Firefox-Neustart.",
    ] : [
      "Öffne " + browser + "://extensions in der Adresszeile. Aktiviere den Entwicklermodus.",
      "Klicke auf „Entpackte Erweiterung laden“ und wähle den Ordner, in dem manifest.json liegt.",
    ]),
    "Öffne das Erweiterungsmenü am Puzzleteil und hefte den Musik-Assistenten an die Symbolleiste.",
    "Klicke auf den blauen Würfel. Unter „Anleitung“ findest du die ersten Schritte.",
  ];
  const fresh = [
    "Erlaube die Erweiterung in der Erweiterungsverwaltung unter „Details“ für private Fenster (Inkognito oder InPrivate).",
    "Öffne ein privates Fenster und melde dich dort auf YouTube mit deinem Musikkonto an.",
    "Öffne im selben Tab youtube.com/robots.txt und exportiere von dort.",
    "Schließe das private Fenster, ohne dich abzumelden. Sonst wird die Anmeldung ungültig.",
  ];

  // Läuft im Popup der Erweiterung. Cookies liest es nur nach einem Klick auf den Export, Netzaufrufe gibt es keine.
  function popup() {
    const api = typeof browser === "undefined" ? chrome : browser;
    const save = document.querySelector("#export");
    const saved = document.querySelector("#exported");
    save.onclick = async () => {
      save.disabled = true;
      saved.textContent = "";
      try {
        // Firefox und eingeschränkte Seitenrechte brauchen hier eine Zustimmung, sonst gilt sie schon.
        if (!(await api.permissions.request({ origins: ["*://*.youtube.com/*"] }))) {
          saved.textContent = "Ohne Zugriff auf youtube.com ist kein Export möglich.";
          return;
        }
        // Private Fenster und Firefox-Container haben eigene Cookies. Es zählt das Fenster vor dir.
        const [tab] = await api.tabs.query({ active: true, currentWindow: true });
        const store = (await api.cookies.getAllCookieStores()).find((item) => item.tabIds.includes(tab.id));
        const all = await api.cookies.getAll({ domain: "youtube.com", storeId: store.id });
        const has = (name) => all.some((cookie) => cookie.name === name);
        if (!has("LOGIN_INFO") || !["SAPISID", "__Secure-1PAPISID", "__Secure-3PAPISID"].some(has)) {
          saved.textContent = "Du bist in diesem Fenster nicht auf YouTube angemeldet. Öffne youtube.com, melde dich an und exportiere erneut.";
          return;
        }
        const flag = (value) => (value ? "TRUE" : "FALSE");
        const lines = all
          .filter((cookie) => cookie.name && !/\p{Cc}/u.test(cookie.name + cookie.value + cookie.path))
          .map((cookie) => [
            (cookie.httpOnly ? "#HttpOnly_" : "") + cookie.domain, flag(!cookie.hostOnly), cookie.path, flag(cookie.secure),
            Math.floor(cookie.expirationDate || 0), cookie.name, cookie.value,
          ].join("\t"));
        const link = document.createElement("a");
        link.href = URL.createObjectURL(new Blob(["# Netscape HTTP Cookie File\n" + lines.join("\n") + "\n"], { type: "text/plain" }));
        link.download = "cookies.txt";
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 10000);
        saved.textContent = "cookies.txt exportiert. Lade sie jetzt im Dashboard hoch und lösche sie danach aus deinen Downloads.";
      } catch {
        saved.textContent = "Der Export hat nicht geklappt. Öffne youtube.com im aktuellen Tab und versuche es erneut.";
      } finally {
        save.disabled = false;
      }
    };
    const upload = document.querySelector("#upload");
    upload.onclick = (event) => {
      event.preventDefault();
      window.open(upload.href, "_blank", "popup,noopener,noreferrer,width=560,height=760");
    };
    const input = document.querySelector("input");
    const result = document.querySelector("output");
    const copy = document.querySelector("#copy");
    const status = document.querySelector("#copied");
    input.oninput = () => {
      copy.disabled = true;
      result.textContent = "";
      status.textContent = "";
      if (!input.value.trim()) return;
      try {
        const url = new URL(input.value.trim());
        const host = url.hostname;
        let id;
        if (url.protocol === "https:" && !url.username && !url.password && !url.port) {
          if (host === "youtu.be") id = url.pathname.slice(1);
          if (["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com"].includes(host)) {
            if (url.pathname === "/watch") id = url.searchParams.get("v");
            else id = url.pathname.match(/^\/(?:shorts|live|embed)\/([^/]+)\/?$/)?.[1];
          }
        }
        if (!id || !/^[\w-]{11}$/.test(id)) throw Error();
        result.textContent = "https://youtu.be/" + id;
        copy.disabled = false;
      } catch {
        status.textContent = "Öffne ein einzelnes Video und wähle auf YouTube „Teilen“ und „Kopieren“.";
      }
    };
    copy.onclick = async () => {
      const link = result.textContent;
      try {
        await navigator.clipboard.writeText(link);
        if (link === result.textContent) status.textContent = "Kopiert! Füge den Link in Discord bei /play ein.";
      } catch {
        status.textContent = "Markiere den angezeigten Link und kopiere ihn von Hand.";
      }
    };
  }

  async function extensionFiles(origin) {
    const logo = new Image();
    logo.src = "/app-192.png";
    await logo.decode();
    const icons = {}, files = {};
    for (const size of [16, 24, 32, 48, 128]) {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = size;
      const ctx = canvas.getContext("2d");
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(logo, 0, 0, size, size);
      const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
      icons[size] = "icon-" + size + ".png";
      files[icons[size]] = new Uint8Array(await blob.arrayBuffer());
    }
    const manifest = {
      manifest_version: 3,
      name: "Discord BMI · Musik-Assistent",
      version: "1.0.3",
      description: "YouTube-Anmeldung als cookies.txt für den eigenen Bot exportieren und einzelne Links für /play kopieren.",
      icons,
      // Ohne „*“ vor der Adresse fehlen die Cookies, die YouTube nicht auf HTTPS beschränkt, etwa SID.
      permissions: ["cookies"],
      host_permissions: ["*://*.youtube.com/*"],
      action: { default_title: "Musik-Assistent", default_popup: "popup.html", default_icon: icons },
      content_security_policy: { extension_pages: "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; object-src 'none'" },
    };
    files["manifest.json"] = JSON.stringify(manifest, null, 2);
    files["popup.js"] = "(" + popup.toString() + ")();";
    files["popup.html"] = `<!doctype html>
<html lang="de"><head><meta charset="utf-8"><title>Musik-Assistent</title>
<link rel="stylesheet" href="popup.css"><script defer src="popup.js"></script></head>
<body>
<header><img src="icon-48.png" width="38" height="38" alt=""><div><small>DISCORD BMI</small><h1>Musik-Assistent</h1></div></header>
<main><section>
<h2>YouTube-Anmeldung für den Bot</h2>
<p>Exportiert die Cookies von youtube.com aus diesem Fenster. Nimm ein eigenes Musikkonto und behandle die Datei wie ein Passwort.</p>
<button id="export">1. cookies.txt exportieren</button>
<p id="exported" role="status"></p>
<a id="upload" href="${escape(origin + "/anmelden#music-upload")}" target="_blank" rel="noopener noreferrer">2. Im Dashboard hochladen ↗</a>
<p>Das Fenster öffnet sich auf <b>${escape(origin)}</b>. Dort wählst du Bot und Server.</p>
</section>
<section>
<label for="video">Einzelnes Video für /play</label>
<p>Füge einen YouTube-Link ein. Playlist, Startzeit und Tracking-Zusätze fallen weg.</p>
<input id="video" type="url" autocomplete="off" spellcheck="false" placeholder="https://youtu.be/…">
<output for="video"></output>
<button id="copy" disabled>Einzellink kopieren</button>
<p id="copied" role="status"></p>
</section></main>
<details><summary>Anleitung</summary>
<ol><li>Öffne ein Video auf YouTube. Klicke auf „Teilen“ und dann auf „Kopieren“.</li>
<li>Füge den Link oben ein und kopiere den Einzellink.</li>
<li>Gehe in einen Sprachkanal und füge ihn bei <b>/play</b> ein. Für nur einen Titel schalte auch die automatische Wiedergabe und Wiederholung aus.</li></ol></details>
<details><summary>YouTube verlangt eine Anmeldung?</summary>
<p>Melde dich auf YouTube an, exportiere oben die cookies.txt und lade sie im Dashboard hoch. Wähle deinen Bot und „Alle Server dieses Bots“ oder einen einzelnen Server. Prüfe das Ziel vor dem Bestätigen.</p>
<p>Die Erweiterung liest Cookies nur beim Klick auf den Export und nur von youtube.com. Sie verschickt nichts.</p></details>
<details><summary>Die Anmeldung läuft schnell ab?</summary>
<p>YouTube erneuert die Cookies, solange du im selben Fenster weitersurfst. Die exportierten gelten dann bald nicht mehr. So bleiben sie länger gültig:</p>
<ol>${fresh.map((text) => "<li>" + escape(text) + "</li>").join("")}</ol></details>
<footer><a href="${escape(origin + TARGET)}" target="_blank" rel="noopener noreferrer">Musikquellen öffnen ↗</a>
<small>${escape(origin)}</small></footer>
</body></html>`;
    files["popup.css"] = `*{box-sizing:border-box}body{width:356px;margin:0;padding:16px;color:#192339;background:#f4f7fc;font:14px/1.45 system-ui,sans-serif;--line:#cbd5e1;--panel:white;--sub:#485873}
header{display:flex;align-items:center;gap:11px;margin-bottom:15px}header small{letter-spacing:1.6px;font-weight:700;font-size:10px}h1{font-size:19px;line-height:1.2;margin:0}h2{font-size:15px;line-height:1.3;margin:0}
section{background:var(--panel);border:1px solid var(--line);border-radius:14px;padding:14px;margin-bottom:10px}section p:last-child{margin-bottom:0}
p,small{color:var(--sub);overflow-wrap:anywhere}p{margin:6px 0 10px;font-size:13px}p:empty,output:empty{display:none}
input,button,a{display:block;width:100%;border-radius:8px;font:inherit;padding:10px;border:1px solid var(--line);background:var(--panel);color:inherit}
button,a,summary,label{font-weight:600}button,a{text-align:center;cursor:pointer;margin-top:10px}button{background:#145ed2;border:0;color:white}button:disabled{background:#576881;cursor:default}
output{display:block;font-size:13px;user-select:all;margin-top:8px}summary{cursor:pointer;padding:11px 0}details{border-bottom:1px solid var(--line)}ol{padding-left:22px;margin-top:0}li+li{margin-top:7px}
a{text-decoration:none}footer small{display:block;text-align:center;margin-top:6px}a:hover,button:enabled:hover{box-shadow:0 0 0 2px #4ba9ff}:focus-visible{outline:3px solid #489aff;outline-offset:2px}
@media(prefers-color-scheme:dark){body{background:#101622;color:#eff4ff;--panel:#1b2537;--line:#394960;--sub:#bbcae0}}`;
    files["Anleitung.txt"] = ["Discord BMI · Musik-Assistent", origin + TARGET,
      ...["brave", "chrome", "edge", "firefox"].map((browser) => browser.toUpperCase() + "\n" +
        guide(browser).map((text, i) => (i + 1) + ". " + text).join("\n")),
      "YouTube → Teilen → Kopieren. Im Add-on einfügen, Einzellink kopieren und in Discord bei /play einsetzen.",
      "YouTube-Anmeldung für den Bot: Auf YouTube anmelden, im Add-on cookies.txt exportieren und im Dashboard hochladen. Prüfe die Dashboard-Adresse, wähle Bot und Server und bestätige erst nach der Dateiprüfung. Lösche die Datei danach aus deinen Downloads.",
      "Damit die Anmeldung länger gültig bleibt:\n" + fresh.map((text, i) => (i + 1) + ". " + text).join("\n"),
      "Das Add-on liest Cookies nur beim Export und nur von youtube.com. Es verschickt nichts. Behandle cookies.txt wie ein Passwort. Das ZIP enthält die Adresse deines Dashboards. Behalte es für dich.",
    ].join("\n\n");
    return files;
  }
  function checksum(bytes) {
    let sum = 0xffffffff;
    for (const byte of bytes) {
      sum ^= byte;
      for (let bit = 0; bit < 8; bit++) sum = (sum >>> 1) ^ (sum & 1 ? 0xedb88320 : 0);
    }
    return ~sum >>> 0;
  }
  // ZIP ohne Kompression: je Datei ein Kopf mit Inhalt, danach das Verzeichnis und sein Ende.
  function zip(files) {
    // Zahlen stehen in ZIP mit dem kleinsten Byte zuerst: [Breite in Bytes, Wert].
    const pack = (...fields) =>
      Uint8Array.from(fields.flatMap(([size, value]) => Array.from({ length: size }, (_, at) => (value >>> (8 * at)) & 255)));
    const now = new Date();
    const time = (now.getHours() << 11) | (now.getMinutes() << 5) | (now.getSeconds() >> 1);
    const day = ((now.getFullYear() - 1980) << 9) | ((now.getMonth() + 1) << 5) | now.getDate();
    const text = new TextEncoder();
    const body = [],
      index = [];
    let offset = 0,
      indexSize = 0;
    for (const [path, content] of Object.entries(files)) {
      const name = text.encode(path),
        data = content instanceof Uint8Array ? content : text.encode(content);
      // Version, Namen in UTF-8, unkomprimiert, Zeit, Tag, Prüfsumme, zweimal Größe, Namenslänge, kein Zusatz.
      const shared = [[2, 20], [2, 0x800], [2, 0], [2, time], [2, day], [4, checksum(data)], [4, data.length], [4, data.length], [2, name.length], [2, 0]];
      const head = pack([4, 0x04034b50], ...shared);
      const entry = pack([4, 0x02014b50], [2, 20], ...shared, [2, 0], [2, 0], [2, 0], [4, 0], [4, offset]);
      body.push(head, name, data);
      index.push(entry, name);
      offset += head.length + name.length + data.length;
      indexSize += entry.length + name.length;
    }
    const count = Object.keys(files).length;
    const end = pack([4, 0x06054b50], [2, 0], [2, 0], [2, count], [2, count], [4, indexSize], [4, offset], [2, 0]);
    return new Blob([...body, ...index, end], { type: "application/zip" });
  }

  const browser = document.querySelector("#addonBrowser");
  const button = document.querySelector("#addonDownload");
  const status = document.querySelector("#addonStatus");
  const origin = safeOrigin();
  if (/Firefox\//.test(navigator.userAgent)) browser.value = "firefox";
  else if (/Edg\//.test(navigator.userAgent)) browser.value = "edge";
  else if (!navigator.brave) browser.value = "chrome";
  browser.onchange = () => {
    document.querySelector("#addonSteps").replaceChildren(...guide(browser.value).map((text) => {
      const row = document.createElement("li");
      row.textContent = text;
      return row;
    }));
  };
  browser.onchange();
  button.disabled = !origin;
  status.textContent = origin ? "Das ZIP enthält deine Dashboard-Adresse. Behalte es für dich." : "Öffne das Dashboard über HTTPS oder lokal auf diesem Gerät.";
  button.onclick = async () => {
    button.disabled = true;
    try {
      const link = document.createElement("a");
      link.href = URL.createObjectURL(zip(await extensionFiles(origin)));
      link.download = FILE;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 10000);
      status.textContent = "Download gestartet. Entpacke " + FILE + " und folge den Schritten unten.";
    } catch {
      status.textContent = "Das ZIP ließ sich nicht erstellen. Lade das Dashboard neu und versuche es erneut.";
    } finally {
      button.disabled = false;
    }
  };
})();
