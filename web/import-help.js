"use strict";
// Hilfe zum Hochladen der eigenen Datei unter „Musikquellen“ und eine kleine Browser-Erweiterung
// als Merkzettel dazu. Sie entsteht hier im Browser, besteht nur aus Text und einem Link hierher,
// hat keine Berechtigungen und enthält kein Skript. Nach außen gibt es nur initImportHelp.
(() => {
  // `/anmelden` liefert immer das Dashboard. Ein Klick aus einer Erweiterung kommt ohne die
  // Sitzung an (SameSite=Strict), und `/` zeigt dann je nach Einstellung die öffentliche Seite.
  const TARGET = "/anmelden#music-cookies";
  const FILE = "musikquellen-hilfe.zip";

  // Nur HTTPS oder das eigene Gerät. Sonst gibt es keinen Download.
  function safeOrigin() {
    const { protocol, hostname, origin } = window.location;
    const local = ["localhost", "127.0.0.1", "[::1]"].includes(hostname);
    return protocol === "https:" || (protocol === "http:" && local) ? origin : null;
  }
  const escape = (text) => text.replace(/[&<>"']/g, (letter) => "&#" + letter.charCodeAt(0) + ";");

  function extensionFiles(origin) {
    const manifest = {
      manifest_version: 3,
      name: "Musikquellen-Hilfe",
      version: "1.0.0",
      description: "Kurze Anleitung und Link zu den Musikquellen im eigenen Dashboard. Liest und sendet keine Daten.",
      minimum_chrome_version: "88",
      action: { default_title: "Musikquellen-Hilfe", default_popup: "popup.html" },
      // Ohne diese Angabe stellt Firefox Links auf http://localhost womöglich auf HTTPS um.
      content_security_policy: { extension_pages: "script-src 'self'; object-src 'self'" },
    };
    const page = `<!doctype html>
<html lang="de">
  <head>
    <meta charset="utf-8" />
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'self'; base-uri 'none'; form-action 'none'" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>Musikquellen-Hilfe</title>
    <link rel="stylesheet" href="popup.css" />
  </head>
  <body>
    <h1>Musikquellen-Hilfe</h1>
    <ol>
      <li>Öffne die Musikquellen und melde dich an, falls das Dashboard danach fragt.</li>
      <li>Wähle den Bot und bei Bedarf den Discord-Server.</li>
      <li>Wähle deine Datei aus, prüfe das Ziel und bestätige den verschlüsselten Upload.</li>
      <li>Warte, bis das Dashboard sie als hinterlegt anzeigt.</li>
    </ol>
    <a href="${escape(origin + TARGET)}" target="_blank" rel="noopener noreferrer">Musikquellen öffnen</a>
    <p>Führt zu <strong>${escape(origin)}</strong></p>
    <p>Diese Erweiterung ist nur ein Merkzettel. Sie liest keine Daten aus dem Browser, öffnet keine Dateien und lädt nichts hoch.</p>
  </body>
</html>
`;
    const style = `:root {
  color-scheme: light dark;
}
body {
  box-sizing: border-box;
  width: 320px;
  margin: 0;
  padding: 18px;
  font: 14px/1.5 system-ui, sans-serif;
  color: #171f2c;
  background: #ffffff;
}
h1 {
  margin: 0 0 10px;
  font-size: 17px;
}
ol {
  margin: 0 0 16px;
  padding-left: 20px;
}
li {
  margin-bottom: 6px;
}
a {
  display: block;
  padding: 10px 14px;
  border-radius: 7px;
  text-align: center;
  text-decoration: none;
  font-weight: 600;
  color: #ffffff;
  background: #2469ce;
}
a:focus-visible {
  outline: 2px solid #3496fc;
  outline-offset: 2px;
}
p {
  margin: 12px 0 0;
  font-size: 12px;
  color: #586579;
  overflow-wrap: anywhere;
}
@media (prefers-color-scheme: dark) {
  body {
    color: #edf0f7;
    background: #161920;
  }
  p {
    color: #a2abbd;
  }
}
`;
    return { "manifest.json": JSON.stringify(manifest, null, 2) + "\n", "popup.html": page, "popup.css": style };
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
        data = text.encode(content);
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

  function saveExtension(origin) {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(zip(extensionFiles(origin)));
    link.download = FILE;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 10000);
  }

  function el(tag, kind, ...parts) {
    const item = document.createElement(tag);
    if (kind) item.className = kind;
    item.append(...parts);
    return item;
  }
  const code = (text) => el("code", "", text);
  const steps = (...items) => el("ol", "", ...items.map((parts) => el("li", "", ...[parts].flat())));
  function fold(title, ...parts) {
    const box = el("details", "foldable", el("summary", "", title), ...parts);
    for (const part of parts) part.style.marginTop = "10px";
    return box;
  }

  function initImportHelp(container) {
    if (!container || container.childElementCount) return;
    const origin = safeOrigin();

    const upload = fold(
      "So lädst du deine Datei hoch",
      steps(
        "Du brauchst eine Textdatei im Netscape-Format, die du schon hast. Sie endet meist auf .txt und darf höchstens 512 KiB groß sein.",
        "Nimm nur eine Datei von deinem eigenen Konto, am besten von einem, das du nur für den Bot nutzt.",
        "Wähle oben den Bot und bei Bedarf einen Discord-Server. Eine eigene Anmeldung für den Server hat Vorrang.",
        "Wähle deine Datei aus, prüfe das angezeigte Ziel und bestätige den verschlüsselten Upload.",
        "Warte, bis dort steht, seit wann sie hinterlegt ist. Sie gilt ab dem nächsten Abruf.",
      ),
      el(
        "p",
        "hint",
        "Behandle die Datei wie ein Passwort: Wer sie hat, kann damit womöglich dein Konto nutzen. Schick sie niemandem, und lösche sie von deinem Gerät, wenn du sie nicht mehr brauchst. ",
        "Passt das Format nicht, sagt dir das Dashboard, woran es liegt. Läuft die Anmeldung später ab, lädst du eine neue Datei hoch. Dass jede Seite damit funktioniert, ist nicht sicher.",
      ),
    );

    const button = el("button", "outline", "Erweiterung herunterladen");
    button.type = "button";
    button.disabled = !origin;
    button.style.justifySelf = "start";
    const state = el("p", "hint");
    state.setAttribute("role", "status");
    if (!origin) state.textContent = "Der Download geht nur, wenn du das Dashboard über HTTPS oder direkt auf dem Gerät öffnest, auf dem es läuft.";
    button.onclick = () => {
      try {
        saveExtension(origin);
        state.textContent = "Der Download wurde gestartet: " + FILE;
      } catch {
        state.textContent = "Die Datei ließ sich nicht erstellen. Lade die Seite neu und versuch es noch einmal.";
      }
    };

    const install = fold(
      "Erweiterung installieren",
      el("p", "hint", "Die Erweiterung steht in keinem Store und ist von Google, Microsoft und Mozilla nicht geprüft. Deshalb richtest du sie von Hand ein. Die Menüs können je nach Version etwas anders heißen."),
      el("h3", "", "Chrome und Edge am Computer"),
      steps(
        ["Entpacke ", code(FILE), " in einen Ordner, der dort bleiben kann. Verschiebst oder löschst du ihn, geht die Erweiterung nicht mehr."],
        ["Gib in der Adresszeile ", code("chrome://extensions"), " ein, in Edge ", code("edge://extensions"), "."],
        "Schalte den Entwicklermodus ein.",
        ["Klicke auf „Entpackte Erweiterung laden“ und wähle den Ordner, in dem ", code("manifest.json"), " liegt."],
      ),
      el("p", "hint", "Der Entwicklermodus muss an bleiben, sonst kann der Browser die Erweiterung abschalten. Lade dort nur Erweiterungen, denen du vertraust. Auf Geräten von Firma oder Schule ist das oft gesperrt."),
      el("h3", "", "Firefox am Computer"),
      steps(
        ["Gib in der Adresszeile ", code("about:debugging#/runtime/this-firefox"), " ein."],
        "Klicke auf „Temporäres Add-on laden“.",
        ["Wähle ", code(FILE), " aus, oder nach dem Entpacken die ", code("manifest.json"), "."],
      ),
      el("p", "hint", "In Firefox bleibt sie nur bis zum Beenden des Browsers. Dauerhaft nimmt das normale Firefox nur Erweiterungen an, die Mozilla signiert hat, und diese ist es nicht."),
      el("h3", "", "Andere Browser und Handys"),
      el("p", "hint", "Gedacht ist sie für aktuelle Versionen von Chrome, Edge und Firefox am Computer. Ob sie woanders läuft, ist offen. Mit Safari und auf dem Handy geht sie so nicht. Ein Lesezeichen auf dieses Dashboard hilft dir dort genauso."),
    );

    container.style.display = "grid";
    container.style.gap = "10px";
    container.append(
      upload,
      el("h3", "", "Merkzettel für den Browser"),
      el(
        "p",
        "hint",
        "Wenn du magst, zeigt dir eine kleine Erweiterung diese Schritte und einen Link hierher. Zum Hochladen brauchst du sie nicht. Sie hat keine Berechtigungen, liest nichts aus dem Browser und schickt nichts. ",
        origin ? "Der Link führt fest zu " + origin + ". Ändert sich die Adresse, lade sie neu herunter." : "",
      ),
      button,
      state,
      install,
    );
  }
  window.initImportHelp = initImportHelp;
})();
