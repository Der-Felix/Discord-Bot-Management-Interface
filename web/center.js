// Systemcenter unter Verwaltung → System: Versionen, Datenbank, Speicher, Sicherungen, Bots und der
// Bericht zum Weitergeben. Nach außen gibt es nur loadCenter(), account.js ruft es auf.
"use strict";

const centerView = { turn: 0, last: null, report: "" };

async function loadCenter(again) {
  const root = $("#center"),
    turn = ++centerView.turn;
  if (!centerView.last) root.replaceChildren(make("p", "hint", "Der Server sieht nach. Beim ersten Mal dauert das ein paar Sekunden …"));
  if (!$("#centerReport").children.length) drawCenterReport();
  try {
    const next = await api("/center", again ? "POST" : "GET", undefined, 60000);
    // Inzwischen kann jemand abgemeldet oder ein neuerer Aufruf unterwegs sein.
    if (turn !== centerView.turn || !me?.admin) return;
    centerView.last = next;
    root.replaceChildren(...centerParts(next));
  } catch (e) {
    if (turn !== centerView.turn) return;
    const retry = button("pulse", "Noch einmal", () => loadCenter());
    root.replaceChildren(make("p", "err", "Der Zustand ließ sich nicht laden: " + e.message), retry);
  }
}

function centerParts(data) {
  const { program, tools, database, storage, backup, flaws } = data,
    count = data.bots,
    setups = { docker: "Docker", service: "Dienst unter Linux", windows: "Windows", linux: "Linux", macos: "macOS" },
    hoursAgo = (at) => (Date.now() / 1000 - at) / 3600,
    percent = share(storage.disk),
    second = backup.second;
  // Kacheln: [Symbol, Titel, Zustand, Hauptzeile, Einzelheiten]
  const tiles = [
    [
      "gauge",
      "Programm",
      program.processes && program.processes.ready < program.processes.all ? "note" : "good",
      "Version " + program.version,
      [
        (setups[program.setup] || program.setup) + ", " + program.arch,
        program.running != null && "Laufzeit: " + lasting(Date.now() / 1000 - program.running),
        program.processes && program.processes.ready + " von " + program.processes.all + " Prozessen laufen",
      ],
    ],
    [
      "music",
      "Werkzeuge für Musik",
      tools.ffmpeg == null || !tools.ytdlp || tools.age > 60 ? "note" : "good",
      "FFmpeg " + (tools.ffmpeg == null ? "fehlt" : tools.ffmpeg || "ist da"),
      [
        "yt-dlp " + (tools.ytdlp || "fehlt oder startet nicht"),
        tools.age != null && (tools.age ? "yt-dlp ist " + countOf(tools.age, "Tag", "Tage") + " alt" : "yt-dlp ist von heute"),
      ],
    ],
    [
      "shield",
      "Datenbank",
      database?.intact && !database.aside ? "good" : database?.intact === false ? "bad" : "note",
      !database ? "Keine Datei" : database.intact === false ? "Beschädigt" : database.intact ? "In Ordnung" : "Prüfung nicht fertig",
      database
        ? [
            sizeText(database.size) + (database.spare > 1048576 ? ", davon " + sizeText(database.spare) + " unbenutzt" : ""),
            "Format " + database.format,
            database.aside > 0 && countOf(database.aside, "beschädigte Datei liegt", "beschädigte Dateien liegen") + " daneben",
          ]
        : [],
    ],
    [
      "server",
      "Speicher",
      percent >= 95 ? "bad" : !storage.disk || percent >= 90 ? "note" : "good",
      storage.disk ? sizeText(storage.disk.total - storage.disk.used) + " frei" : "Nicht gemessen",
      [
        storage.disk && percentText(percent) + " von " + sizeText(storage.disk.total) + " belegt",
        "Musik und Sounds: " + (storage.music == null ? "zu viele Dateien zum Zählen" : sizeText(storage.music)),
        program.memory != null && "Arbeitsspeicher des Programms: " + sizeText(program.memory),
      ],
    ],
    [
      "download",
      "Letzte Sicherung",
      (backup.last && hoursAgo(backup.last) > 26) || (second?.on && second.failed) ? "bad" : backup.last && second?.on ? "good" : "note",
      backup.last ? ago(backup.last * 1000) : "Noch keine",
      [
        database?.backups > 0 && countOf(database.backups, "Kopie", "Kopien") + " auf dem Server, " + sizeText(database.backup_size),
        !second?.on
          ? "Kein zweiter Ort eingerichtet"
          : second.failed
            ? "Am zweiten Ort ging die letzte schief"
            : "Zweiter Ort: " + (second.done ? ago(second.done * 1000) : "noch keine"),
      ],
    ],
    [
      "bot",
      "Bots",
      count.error ? "bad" : count.reconnecting ? "note" : "good",
      count.online + " von " + (count.all - count.drafts) + " online",
      [
        "Zusammen auf " + countOf(count.servers, "Server", "Servern"),
        count.error > 0 && countOf(count.error, "Bot ist", "Bots sind") + " angehalten",
        count.starting + count.reconnecting > 0 && countOf(count.starting + count.reconnecting, "Bot verbindet", "Bots verbinden") + " sich gerade",
        count.stopped > 0 && count.stopped + " gestoppt",
        count.drafts > 0 && countOf(count.drafts, "Entwurf", "Entwürfe") + " ohne Token",
      ],
    ],
  ];
  const words = { good: "In Ordnung", note: "Hinweis", bad: "Problem" };
  const grid = make(
    "div",
    "centerTiles",
    ...tiles.map(([symbol, title, state, main, details]) => {
      const head = make("div", "centerHead"),
        mark = make("span", "centerMark " + state);
      head.innerHTML = icon(symbol, 17);
      mark.innerHTML = icon({ good: "check", note: "help", bad: "x" }[state], 15);
      // Farbe und Zeichen allein sagen einem Vorleseprogramm nichts.
      mark.setAttribute("role", "img");
      mark.setAttribute("aria-label", words[state]);
      mark.title = words[state];
      head.append(make("h4", "", title), mark);
      return make("article", "centerTile", head, make("strong", "", main), ...details.filter(Boolean).map((text) => make("p", "", text)));
    }),
  );
  const again = button("pulse", "Neu prüfen", async () => {
    again.disabled = true;
    await loadCenter(true);
  });
  const MOST = 50,
    list = make("div", "findings");
  for (const flaw of flaws.slice(0, MOST)) {
    const bot = bots.find((one) => one.id === flaw.bot),
      row = finding({ state: flaw.state, title: flaw.name, text: flaw.text, help: bot && flaw.help }, bot || {});
    if (bot && flaw.help === "modules") row.append(button("", "Module wählen", () => openWizard(null, bot)));
    list.append(row);
  }
  if (flaws.length > MOST) list.append(make("p", "hint", "Dazu kommen " + (flaws.length - MOST) + " weitere. Behebe zuerst diese."));
  if (!flaws.length) list.append(make("p", "result", count.all ? "Bei keinem Bot fällt etwas auf." : "Es gibt noch keinen Bot."));
  return [
    make("div", "centerLine", make("p", "", data.at ? "Stand: " + momentOf(data.at) : ""), again),
    grid,
    make("h3", "", "Einstellungen und Verbindung der Bots"),
    list,
  ];
}

// Der Bericht ist vor dem Weitergeben zu sehen. Er bleibt nur in diesem Tab.
function drawCenterReport() {
  const root = $("#centerReport"),
    out = make("div", "centerReport");
  const create = button("logs", "Bericht erstellen", async () => {
    create.disabled = true;
    try {
      const report = await api("/center/report", "GET", undefined, 60000);
      if (!me?.admin) return;
      const text = JSON.stringify(report, null, 2),
        shown = make("pre", "", text);
      shown.tabIndex = 0;
      shown.setAttribute("aria-label", "Diagnosebericht");
      out.replaceChildren(
        make(
          "div",
          "centerTools",
          button("download", "Speichern", () => save("diagnose-" + report.day + ".json", text), "primary"),
          button("", "Kopieren", () => copyText(text)),
        ),
        shown,
      );
    } catch (e) {
      out.replaceChildren(make("p", "err", e.message));
    } finally {
      create.disabled = false;
    }
  });
  root.replaceChildren(
    make("h3", "", "Diagnosebericht"),
    make(
      "p",
      "",
      "Hilft bei der Fehlersuche, wenn du jemanden um Rat fragst. Bots stehen darin nur als Nummer. Namen, IDs, Adressen, Texte und Schlüssel fehlen. Verschickt wird nichts, du speicherst ihn selbst.",
    ),
    create,
    out,
  );
}
