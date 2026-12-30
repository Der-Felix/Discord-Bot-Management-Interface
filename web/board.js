// Eigene Dashboards: Kacheln zum Zusammenstellen, gespeichert je Konto unter /tastes/boards.
"use strict";

const MOST_BOARDS = 8,
  MOST_TILES = 40,
  MOST_STEPS = 30;
let boards = [],
  boardAt = 0,
  boardEdit = false,
  boardOn = false,
  boardTimer,
  boardSaving = 0,
  // Stände vor jedem Schritt, der letzte oben. Sie gelten, solange das Dashboard offen ist.
  boardPast = [],
  boardKnown,
  boardFull = false,
  boardWake,
  // Was gerade zu sehen ist: { item, every, next, update }.
  liveTiles = [];

Object.assign(icons, {
  undo: "M8 5 3 10l5 5 M3 10h11a6 6 0 0 1 0 12h-3",
  upload: "M12 15V3M7 8l5-5 5 5M4 20h16",
  goUp: "M12 20V4m-6 6 6-6 6 6",
  goDown: "M12 4v16m-6-6 6 6 6-6",
  goLeft: "M20 12H4m6-6-6 6 6 6",
});

const percentText = (value) => Math.round(value) + " %";
function sizeText(bytes) {
  const units = ["Byte", "KB", "MB", "GB", "TB"];
  let at = 0;
  while (bytes >= 1024 && at < units.length - 1) {
    bytes /= 1024;
    at++;
  }
  return bytes.toLocaleString("de-DE", { maximumFractionDigits: bytes < 10 && at > 2 ? 1 : 0 }) + " " + units[at];
}

// Eine kleine Tafel am Zeiger, für alle Diagramme dieselbe.
const tipBox = make("div", "tip");
tipBox.hidden = true;
document.body.append(tipBox);
function showTip(x, y, value, note) {
  tipBox.replaceChildren(make("strong", "", value), make("span", "", note));
  tipBox.hidden = false;
  const { width, height } = tipBox.getBoundingClientRect();
  tipBox.style.left = Math.max(8, Math.min(innerWidth - width - 8, x - width / 2)) + "px";
  tipBox.style.top = (y - height - 12 < 8 ? y + 16 : y - height - 12) + "px";
}
const hideTip = () => (tipBox.hidden = true);
addEventListener("scroll", hideTip, { passive: true, capture: true });

// Verlauf in Prozent, der neueste Wert rechts. `every`: Sekunden zwischen zwei Werten.
function trend(name) {
  const root = make("div", "trend"),
    svg = document.createElementNS("http://www.w3.org/2000/svg", "svg"),
    shapes = ["area", "line"].map((kind) => {
      const path = document.createElementNS(svg.namespaceURI, "path");
      path.setAttribute("class", kind);
      return path;
    }),
    cross = make("i", "cross"),
    dot = make("i", "dot"),
    from = make("span"),
    plot = make("div", "plot", svg, cross, dot);
  svg.setAttribute("viewBox", "0 0 100 100");
  svg.setAttribute("preserveAspectRatio", "none");
  svg.append(...shapes);
  plot.tabIndex = 0;
  plot.setAttribute("role", "img");
  cross.hidden = dot.hidden = true;
  root.append(plot, make("div", "times", from, make("span", "", "jetzt")));
  let values = [],
    every = 5,
    at = -1;
  // Ein halb gefüllter Verlauf beginnt rechts, die Breite steht immer für dieselbe Zeit.
  const most = 360,
    left = (n) => ((most - values.length + n) / (most - 1)) * 100;
  function point(n) {
    at = Math.max(0, Math.min(values.length - 1, n));
    if (!values.length) return leave();
    const box = plot.getBoundingClientRect();
    cross.hidden = dot.hidden = false;
    cross.style.left = dot.style.left = left(at) + "%";
    dot.style.top = 100 - values[at] + "%";
    const seconds = (values.length - 1 - at) * every,
      when = new Date(Date.now() - seconds * 1000).toLocaleTimeString("de-DE");
    showTip(box.left + (left(at) / 100) * box.width, box.top + ((100 - values[at]) / 100) * box.height, percentText(values[at]), when + " Uhr");
  }
  function leave() {
    at = -1;
    cross.hidden = dot.hidden = true;
    hideTip();
  }
  plot.onpointermove = (event) => {
    const box = plot.getBoundingClientRect(),
      share = (event.clientX - box.left) / box.width;
    point(Math.round(share * (most - 1)) - (most - values.length));
  };
  plot.onpointerleave = plot.onblur = leave;
  plot.onfocus = () => plot.matches(":focus-visible") && point(values.length - 1);
  plot.onkeydown = (event) => {
    const step = { ArrowLeft: -6, ArrowRight: 6 }[event.key];
    if (!step) return;
    event.preventDefault();
    point((at < 0 ? values.length - 1 : at) + step);
  };
  root.show = (all, seconds) => {
    values = all;
    every = seconds;
    const line = values.map((value, n) => `${left(n).toFixed(2)},${(100 - value).toFixed(1)}`).join("L");
    shapes[1].setAttribute("d", values.length > 1 ? "M" + line : "");
    shapes[0].setAttribute("d", values.length > 1 ? `M${left(0).toFixed(2)},100L${line}L100,100Z` : "");
    from.textContent = "vor " + Math.round((most * every) / 60) + " Min.";
    plot.setAttribute(
      "aria-label",
      values.length
        ? `${name}, letzte ${Math.max(1, Math.round((values.length * every) / 60))} Minuten: zwischen ${percentText(Math.min(...values))} und ${percentText(Math.max(...values))}, jetzt ${percentText(values.at(-1))}`
        : name + ": noch keine Werte",
    );
    if (at >= 0) point(at);
  };
  return root;
}
// Ein Balken von 0 bis 100. Wird es eng, sagt er es auch in Worten.
function meter() {
  const fill = make("i"),
    root = make("div", "meter", fill);
  root.show = (value) => {
    fill.style.width = Math.max(0, Math.min(100, value)) + "%";
    root.className = "meter" + (value >= 95 ? " full" : value >= 85 ? " tight" : "");
  };
  return root;
}
const strain = (value) => (value >= 95 ? "Am Anschlag" : value >= 85 ? "Hoch" : "");

// Woher die Kacheln ihre Daten haben. Mehrere Kacheln teilen sich eine Anfrage.
const sources = new Map();
function source(path, seconds) {
  const known = sources.get(path);
  if (known && Date.now() - known.at < seconds * 1000 - 500) return known.data;
  const data = request(path, "GET", undefined, "/api");
  sources.set(path, { at: Date.now(), data });
  return data;
}
const systemLoad = () => source("/system", 5);
const botOf = (id) => bots.find((bot) => bot.id === id);
const goneBot = () => make("p", "hint", connected ? "Diesen Bot siehst du nicht mehr. Entferne die Kachel oder wähle einen anderen." : "Wird geladen …");

function loadTile(box, name, pick, note) {
  const value = make("strong", "figure", "–"),
    small = make("span", "figureNote"),
    chart = trend(name);
  box.append(make("div", "figures", value, small), chart);
  return async () => {
    const load = await systemLoad(),
      now = pick(load);
    value.textContent = now == null ? "–" : percentText(now);
    small.textContent = [now != null && strain(now), note(load)].filter(Boolean).join(" · ");
    chart.show(load.history[name === "Prozessor" ? "cpu" : "memory"], load.history.every);
  };
}
const share = (space) => (space && space.total ? (space.used / space.total) * 100 : null);
const statusLine = (bot) => make("span", "status " + bot.status, bot.has_token ? labels[bot.status] : "Entwurf");

// Steht für „noch keine Adresse“. Der Server verlangt eine, und `.invalid` gibt es im Internet nie.
const NO_PAGE = "https://leer.invalid/";
// Kacheln aus einer Datei kommen ohne Inhalt an.
const blankTile = (box, text) => void box.append(make("p", "hint", text + " Du trägst es unter „Anpassen“ → „Bearbeiten“ ein."));

// Alle Arten von Kacheln. `draw` füllt den Kasten und gibt zurück, was ihn aktuell hält. `blank` ist
// der leere Inhalt für Kacheln aus einer Datei.
const kinds = {
  cpu: {
    small: true,
    name: "Prozessor",
    symbol: "gauge",
    about: "Auslastung jetzt und in den letzten 30 Minuten",
    size: [3, 4],
    load: true,
    every: 5,
    draw: (box) => loadTile(box, "Prozessor", (l) => l.cpu, (l) => countOf(l.cores, "Kern", "Kerne")),
  },
  memory: {
    small: true,
    name: "Arbeitsspeicher",
    symbol: "sliders",
    about: "Belegter Speicher jetzt und in den letzten 30 Minuten",
    size: [3, 4],
    load: true,
    every: 5,
    draw: (box) =>
      loadTile(box, "Arbeitsspeicher", (l) => share(l.memory), (l) => l.memory && sizeText(l.memory.used) + " von " + sizeText(l.memory.total)),
  },
  disk: {
    small: true,
    name: "Festplatte",
    symbol: "server",
    about: "Wie voll das Laufwerk mit den Daten ist",
    size: [3, 4],
    load: true,
    every: 30,
    draw(box) {
      const value = make("strong", "figure", "–"),
        note = make("span", "figureNote"),
        bar = meter(),
        rest = make("p", "hint");
      box.append(make("div", "figures", value, note), bar, rest);
      return async () => {
        const { disk } = await source("/system", 5),
          used = share(disk);
        value.textContent = used == null ? "–" : percentText(used);
        note.textContent = used == null ? "Nicht messbar" : used >= 95 ? "Fast voll" : used >= 85 ? "Wird eng" : "belegt";
        bar.show(used || 0);
        rest.textContent = disk ? sizeText(disk.total - disk.used) + " frei von " + sizeText(disk.total) : "";
      };
    },
  },
  program: {
    name: "Dieses Programm",
    symbol: "box",
    about: "Was die Bots selbst brauchen und wie lange alles läuft",
    size: [3, 4],
    load: true,
    every: 5,
    draw(box) {
      const list = make("dl", "facts");
      box.append(list);
      return async () => {
        const { program, running, up } = await systemLoad(),
          since = (seconds) => lasting(Date.now() / 1000 - seconds);
        facts(list, [
          ["Prozessor", program.cpu == null ? "–" : program.cpu.toLocaleString("de-DE", { maximumFractionDigits: 1 }) + " %"],
          ["Arbeitsspeicher", program.memory == null ? "–" : sizeText(program.memory)],
          ["Läuft seit", since(running)],
          ["Gerät läuft seit", up == null ? "–" : since(up)],
        ]);
      };
    },
  },
  clock: {
    small: true,
    name: "Uhr",
    symbol: "events",
    about: "Uhrzeit und Datum auf deinem Gerät",
    size: [3, 2],
    every: 1,
    draw(box) {
      const time = make("strong", "figure"),
        day = make("span", "figureNote");
      box.append(make("div", "figures", time, day));
      return () => {
        const now = new Date();
        time.textContent = now.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
        day.textContent = now.toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long" });
      };
    },
  },
  bots: {
    name: "Meine Bots",
    symbol: "bot",
    about: "Alle Bots mit Status, ein Klick öffnet sie",
    size: [6, 8],
    every: 3,
    draw(box) {
      const list = make("div", "tileList");
      box.append(list);
      return () => {
        if (list.contains(document.activeElement) && list.children.length === bots.length) return;
        list.replaceChildren(
          ...bots.slice(0, 200).map((bot) => {
            const row = button("bot", "", () => selectBot(bot.id), "tileRow");
            row.append(make("strong", "", bot.name), statusLine(bot));
            return row;
          }),
        );
        if (!bots.length) list.append(make("p", "hint", connected ? "Noch kein Bot." : "Wird geladen …"));
      };
    },
  },
  trouble: {
    name: "Auffälligkeiten",
    symbol: "shield",
    about: "Warnungen und Fehler aller Bots, die du verwaltest",
    size: [6, 8],
    every: 15,
    draw(box) {
      const list = make("div", "tileList");
      box.append(list);
      return async () => drawTrouble(list, await source("/trouble", 10), 30);
    },
  },
  bot: {
    name: "Ein Bot",
    symbol: "bot",
    about: "Status, Laufzeit und Befehle eines Bots, mit Start und Stopp",
    size: [3, 6],
    every: 3,
    needs: "view",
    draw(box, { bot: id }) {
      return () => {
        const bot = botOf(id);
        if (!bot) return box.replaceChildren(goneBot());
        const online = bot.status === "online",
          running = !["error", "stopped"].includes(bot.status),
          list = make("dl", "facts"),
          { since, latency, commands, trouble } = bot.pulse || {};
        facts(list, [
          ["Server", online && bot.guilds != null ? bot.guilds.toLocaleString("de-DE") : "–"],
          ["Online seit", online && since ? lasting(since) : "–"],
          ["Laufzeit zu Discord", online && latency != null ? latency + " ms" : "–"],
          ["Befehle", (commands || 0).toLocaleString("de-DE")],
          ["Auffälligkeiten", (trouble || 0).toLocaleString("de-DE")],
        ]);
        const line = make("div", "tileLine", statusLine(bot)),
          focused = box.contains(document.activeElement);
        if (may(bot, "edit") && bot.has_token) {
          const power = button(running ? "stop" : "play", running ? "Stoppen" : "Starten", () => change(id, running ? "stop" : "start"));
          power.disabled = pending.has(id);
          line.append(power);
          box.replaceChildren(line, list);
          if (focused) power.focus();
          return;
        }
        box.replaceChildren(line, list);
      };
    },
  },
  uptime: {
    name: "Verfügbarkeit",
    symbol: "pulse",
    about: "Die letzten 90 Tage eines Bots",
    size: [6, 4],
    every: 60,
    needs: "view",
    draw(box, { bot: id }) {
      return async () => {
        const bot = botOf(id);
        if (!bot) return box.replaceChildren(goneBot());
        const { details } = await source("/bots/" + id + "/uptime", 60),
          days = make("div", "days");
        days.setAttribute("role", "img");
        const text = details.uptime === null ? "Noch keine Messwerte" : percent.format(details.uptime) + " % erreichbar";
        days.setAttribute("aria-label", text);
        for (const [n, value] of details.days.entries()) {
          const day = make("i", value === null ? "" : value >= 99.9 ? "good" : value >= 95 ? "some" : "bad"),
            date = new Date(Date.now() - (details.days.length - 1 - n) * 86400000).toLocaleDateString("de-DE");
          day.onpointerenter = () => {
            const at = day.getBoundingClientRect();
            showTip(at.left + at.width / 2, at.top, value === null ? "Keine Messwerte" : percent.format(value) + " %", date);
          };
          day.onpointerleave = hideTip;
          days.append(day);
        }
        const figure = make("strong", "figure", details.uptime === null ? "–" : percent.format(details.uptime) + " %");
        box.replaceChildren(make("div", "figures", figure, make("span", "figureNote", "in 90 Tagen erreichbar")), days);
      };
    },
  },
  log: {
    name: "Protokoll",
    symbol: "logs",
    about: "Die neuesten Einträge eines Bots",
    size: [6, 8],
    every: 10,
    needs: "edit",
    draw(box, { bot: id }) {
      const list = make("div", "tileList");
      return async () => {
        const bot = botOf(id);
        if (!bot || !may(bot, "edit")) return box.replaceChildren(goneBot());
        const { entries } = await source("/bots/" + id + "/log", 10);
        list.replaceChildren(...entries.slice(0, 40).map((entry) => logRow(entry, bot, true)));
        if (!entries.length) list.append(make("p", "hint", "Noch nichts aufgezeichnet."));
        if (!list.isConnected) box.replaceChildren(list);
      };
    },
  },
  counts: {
    name: "Zahlen",
    symbol: "stats",
    about: "Bots, Server, Befehle und Auffälligkeiten zusammen",
    size: [6, 2],
    // Schmaler als das stehen die vier Zahlen in zwei Reihen.
    wraps: 460,
    every: 3,
    draw(box) {
      return () => {
        const online = bots.filter((bot) => bot.status === "online"),
          sum = (key) => bots.reduce((all, bot) => all + (bot.pulse?.[key] || 0), 0).toLocaleString("de-DE"),
          list = make("dl", "counts");
        facts(list, [
          ["Bots online", online.length + " / " + bots.length],
          ["Server", online.reduce((all, bot) => all + (bot.guilds || 0), 0).toLocaleString("de-DE")],
          ["Befehle", sum("commands")],
          ["Auffälligkeiten", sum("trouble")],
        ]);
        box.replaceChildren(list);
      };
    },
  },
  actions: {
    name: "Aktionen",
    symbol: "play",
    about: "Nachrichten, Umfragen, Moderation und mehr auf Knopfdruck",
    size: [3, 6],
    needs: "edit",
    draw: (box, { bot }) => drawActionTile(box, bot),
  },
  player: {
    name: "Musik",
    symbol: "music",
    about: "Was läuft, mit Pause, Weiter und Warteschlange",
    size: [4, 4],
    every: 4,
    needs: "edit",
    draw: (box, { bot }) => drawPlayerTile(box, bot),
  },
  countdown: {
    name: "Countdown",
    symbol: "events",
    about: "Zählt die Zeit bis zu einem Termin",
    size: [3, 2],
    every: 1,
    small: true,
    blank: { until: 0 },
    draw(box, { until }) {
      if (!until) return blankTile(box, "Hier fehlt noch der Zeitpunkt.");
      const left = make("strong", "figure"),
        day = make("span", "figureNote", new Date(until).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" }));
      box.append(make("div", "figures", left, day));
      return () => {
        const seconds = Math.floor((until - Date.now()) / 1000);
        if (seconds <= 0) return void (left.textContent = "Jetzt");
        const days = Math.floor(seconds / 86400),
          rest = [Math.floor((seconds % 86400) / 3600), Math.floor((seconds % 3600) / 60), seconds % 60].map((n) => String(n).padStart(2, "0")).join(":");
        left.textContent = (days ? days + (days === 1 ? " Tag " : " Tage ") : "") + rest;
      };
    },
  },
  text: {
    name: "Notiz",
    symbol: "rules",
    about: "Eigener Text, zum Beispiel Aufgaben oder Absprachen",
    size: [3, 4],
    blank: { text: "" },
    draw: (box, { text }) => (text ? void box.append(make("p", "note", text)) : blankTile(box, "Hier steht noch nichts.")),
  },
  links: {
    name: "Links",
    symbol: "arrow",
    about: "Deine eigenen Lesezeichen",
    size: [3, 4],
    blank: { links: [] },
    draw(box, { links }) {
      if (!links.length) return blankTile(box, "Hier fehlen noch deine Links.");
      const list = make("div", "tileList");
      for (const { name, url } of links) {
        const link = make("a", "tileRow", make("strong", "", name || new URL(url).hostname));
        // Der Server lässt nur http und https zu.
        Object.assign(link, { href: url, target: "_blank", rel: "noopener noreferrer", title: url });
        list.append(link);
      }
      box.append(list);
    },
  },
  frame: {
    name: "Webseite einbetten",
    symbol: "grid",
    about: "Eine andere Seite, ein Video, eine Karte oder ein Kalender",
    size: [6, 10],
    blank: { url: NO_PAGE },
    draw(box, { url }) {
      if (url === NO_PAGE) return blankTile(box, "Hier fehlt noch die Adresse der Webseite.");
      const host = new URL(url).hostname;
      // Beim Bearbeiten bliebe sonst der Zeiger in der fremden Seite hängen.
      if (boardEdit) return void box.append(make("p", "hint", "Eingebettet: " + host));
      const frame = document.createElement("iframe");
      frame.title = "Eingebettet: " + host;
      // Die Seite darf das Dashboard weder lesen noch umleiten.
      frame.setAttribute("sandbox", "allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox");
      // YouTube spielt nichts ab, ohne zu wissen, auf welcher Seite das Video steht.
      frame.referrerPolicy = host === "www.youtube-nocookie.com" ? "strict-origin" : "no-referrer";
      frame.loading = "lazy";
      frame.src = url;
      box.classList.add("bare");
      box.append(frame);
    },
  },
  feed: {
    name: "Feed",
    symbol: "feeds",
    about: "Beiträge aus einem Feed dieses Dashboards",
    size: [6, 8],
    every: 60,
    blank: { feed: "" },
    draw: (box, { feed }) => (feed ? async () => box.replaceChildren(feedList((await source("/outside/feeds/" + feed, 60)).posts)) : blankTile(box, "Hier ist noch kein Feed ausgewählt.")),
  },
};
function facts(list, all) {
  list.replaceChildren(...all.map(([name, value]) => make("div", "", make("dt", "", name), make("dd", "", value))));
}
// Warnungen und Fehler mehrerer Bots, das Neueste oben.
function drawTrouble(list, entries, most) {
  list.replaceChildren(
    ...entries.slice(0, most).map((entry) => {
      const bot = botOf(entry.bot),
        row = logRow(entry, bot, true),
        name = button("", bot?.name || "Bot", () => {
          botTab = "log";
          selectBot(entry.bot);
        }, "text");
      row.querySelector(".logText").prepend(name, " ");
      return row;
    }),
  );
  if (!entries.length) list.append(make("p", "hint", "Keine Warnungen und keine Fehler in den letzten 7 Tagen."));
}

const allowed = (kind) => kinds[kind] && (!kinds[kind].load || me.load);
// Das Raster hat 12 Spalten. Auf schmaleren Schirmen rücken die Kacheln in 6 oder 2 Spalten zusammen.
const COLUMNS = 12,
  leastSize = (kind) => kinds[kind]?.least || [2, 2];
const newTile = (kind, more = {}, [w, h] = kinds[kind].size) => ({ title: "", x: 0, y: 1000, w, h, tone: 0, plain: false, anchor: "", fill: false, thing: { kind, ...more } });
const namedTile = (title, ...rest) => ({ ...newTile(...rest), title: [...title].slice(0, 40).join("").trim() });
const guards = ["moderation", "automod", "protection", "logs"];
// Der Anfang für alle, die noch nichts zusammengestellt haben. Gespeichert wird er erst mit der ersten Änderung.
const templates = {
  start: ["Übersicht", "Auslastung, Bots und was auffällt", () => [...(me.load ? ["cpu", "memory", "disk", "program"] : ["clock", "counts"]), "bots", "trouble", ...(me.load ? ["counts"] : [])].map((kind) => newTile(kind))],
  bots: ["Meine Bots", "Eine Kachel je Bot mit Start und Stopp", () => [newTile("counts"), ...bots.slice(0, 12).map((bot) => newTile("bot", { bot: bot.id })), newTile("trouble")]],
  moderation: [
    "Moderation",
    "Was auffällt, dazu Aktionen und Protokoll der Bots mit Moderation",
    () => [
      newTile("counts"),
      newTile("clock", {}, [6, 2]),
      newTile("trouble"),
      newTile("bots"),
      ...bots
        .filter((bot) => may(bot, "edit") && bot.modules.some((key) => guards.includes(key)))
        .slice(0, 4)
        .flatMap((bot) => [namedTile("Aktionen: " + bot.name, "actions", { bot: bot.id }, [6, 8]), namedTile("Protokoll: " + bot.name, "log", { bot: bot.id })]),
    ],
  ],
  music: [
    "Musik",
    "Steuerung für alle Bots mit Musik",
    () => {
      const players = bots.filter((bot) => mayAdjust(bot) && bot.modules.includes("music")).slice(0, 6);
      return [
        ...players.map((bot) => newTile("player", { bot: bot.id })),
        ...(players.length ? [] : [newTile("text", { text: "Schalte bei einem Bot das Modul Musik ein. Danach fügst du hier die Kachel „Musik“ hinzu." })]),
        newTile("clock"),
        ...players.map((bot) => namedTile("Status: " + bot.name, "bot", { bot: bot.id })),
      ];
    },
  ],
  admin: [
    "Administration",
    "Auslastung, Verfügbarkeit und alle Bots auf einen Blick",
    () => [...(me.load ? ["cpu", "memory", "disk", "program"] : []), "counts", "clock", "bots", "trouble"].map((kind) => newTile(kind)).concat(bots.slice(0, 6).map((bot) => namedTile("Verfügbarkeit: " + bot.name, "uptime", { bot: bot.id }))),
  ],
  empty: ["Leer", "Du suchst alles selbst aus", () => []],
};
// Der Anker ist die Ecke, die stehen bleibt. Andere Kacheln weichen einer verankerten aus.
const anchors = { tl: "oben links", tr: "oben rechts", bl: "unten links", br: "unten rechts" };
function boardFrom(key, name) {
  const items = templates[key][2]();
  spread(items);
  return { name, dense: false, items };
}
// Setzt Kacheln ohne Platz der Reihe nach dorthin, wo zuerst etwas frei ist.
function spread(items) {
  const at = flow(items, COLUMNS, (item) => item.w);
  for (const item of items) Object.assign(item, { x: at.get(item).x, y: at.get(item).y });
}
function flow(items, columns, wide) {
  const placed = [],
    at = new Map();
  for (const item of items) {
    const w = Math.min(columns, wide(item)),
      box = { x: 0, y: 0, w, h: item.h };
    search: for (box.y = 0; ; box.y++) for (box.x = 0; box.x + w <= columns; box.x++) if (!placed.some((other) => meets(box, other))) break search;
    placed.push(box);
    at.set(item, box);
  }
  return at;
}
// Volle Reihen: Was nebeneinander passt, teilt sich die Breite und wird gleich hoch.
function fullRows(items, columns, wide, tall = (item) => item.h) {
  const places = new Map();
  let y = 0;
  for (let at = 0; at < items.length; ) {
    const row = [];
    let sum = 0;
    while (at < items.length && sum + Math.min(columns, wide(items[at])) <= columns) {
      sum += Math.min(columns, wide(items[at]));
      row.push(items[at++]);
    }
    const h = Math.max(...row.map(tall));
    let x = 0;
    row.forEach((item, n) => {
      const w = n === row.length - 1 ? columns - x : Math.round((Math.min(columns, wide(item)) * columns) / sum);
      places.set(item, { x, y, w, h });
      x += w;
    });
    y += h;
  }
  return places;
}
function closeGaps(items) {
  items.sort((a, b) => a.y - b.y || a.x - b.x);
  for (const [item, place] of fullRows(items, COLUMNS, (item) => item.w)) Object.assign(item, place, { anchor: "", fill: false });
}
const meets = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
// Dashboards aus früheren Versionen hatten 4 breite Spalten und keine festen Plätze.
function renew(board) {
  board.dense ??= false;
  if (board.items.some((item) => item.x == null)) {
    for (const item of board.items) Object.assign(item, { w: item.w * 3, h: Math.min(30, item.h * 2), x: 0, y: 0 });
    spread(board.items);
  }
  for (const item of board.items) {
    item.tone ??= 0;
    item.plain ??= false;
    item.anchor ??= "";
    item.fill ??= false;
  }
  return board;
}
// `held`: Eine gehaltene Taste zählt als ein Schritt.
function saveBoards(held) {
  const text = JSON.stringify(boards);
  if (text !== boardKnown.text) {
    if (!held || !boardPast.length) boardPast.push(boardKnown);
    if (boardPast.length > MOST_STEPS) boardPast.shift();
    boardKnown = { text, at: boardAt };
    showUndo();
  }
  storeBoards();
}
function storeBoards() {
  clearTimeout(boardSaving);
  const timer = (boardSaving = setTimeout(async () => {
    try {
      await saveTaste("boards", boards);
    } catch (e) {
      message(e.message);
    }
    if (boardSaving === timer) boardSaving = 0;
  }, 500));
}
function showUndo() {
  const key = $("#boardPage .undoBoard");
  if (key) key.disabled = !boardPast.length;
}
function undoBoard() {
  if (!boardPast.length || document.body.classList.contains("dragging")) return;
  closeSheet();
  const at = scrollY;
  boardKnown = boardPast.pop();
  boards = JSON.parse(boardKnown.text);
  boardAt = boardKnown.at;
  storeBoards();
  drawBoard(boardPast.length ? ".undoBoard" : ".addTile");
  scrollTo(0, at);
  tellBoard("Letzter Schritt zurückgenommen.");
}
// Sagt Vorleseprogrammen, was sich bewegt hat.
const boardVoice = make("p", "boardVoice");
boardVoice.setAttribute("role", "status");
document.body.append(boardVoice);
const tellBoard = (text) => (boardVoice.textContent = text);

// Vollbild für einen Bildschirm, der nur anzeigt. Wo der Browser das nicht kann, etwa auf dem
// iPhone, verschwindet wenigstens alles rund um das Dashboard.
async function fullBoard(on) {
  if (on === boardFull) return;
  boardFull = on;
  document.body.classList.toggle("boardFull", on);
  const old = $("#boardPage .fullKey"),
    focused = old && old === document.activeElement,
    grid = $("#boardPage .grid");
  if (old) {
    const now = fullKey();
    old.replaceWith(now);
    if (focused) now.focus({ preventScroll: true });
  }
  if (grid) refit(grid);
  keepAwake();
  try {
    if (!on) return void (document.fullscreenElement && (await document.exitFullscreen()));
    scrollTo(0, 0);
    await document.documentElement.requestFullscreen?.({ navigationUI: "hide" });
    if (!boardFull) await document.exitFullscreen();
  } catch {
    // Dann bleibt es bei der Ansicht ohne Menü.
  }
}
const fullKey = () => button(boardFull ? "x" : "fit", boardFull ? "Vollbild beenden" : "Vollbild", () => fullBoard(!boardFull), "outline fullKey");
// Hält den Schirm an, solange das Vollbild offen ist.
async function keepAwake() {
  if (!boardFull) {
    boardWake?.release().catch(() => {});
    boardWake = null;
    return;
  }
  if (document.hidden || (boardWake && !boardWake.released)) return;
  try {
    boardWake = await navigator.wakeLock.request("screen");
    if (!boardFull) keepAwake();
  } catch {
    boardWake = null;
  }
}
document.addEventListener("visibilitychange", keepAwake);
document.addEventListener("fullscreenchange", () => document.fullscreenElement || fullBoard(false));
addEventListener("keydown", (event) => {
  if (!boardOn || event.defaultPrevented || $("dialog[open]")) return;
  if (event.key === "Escape" && boardFull && !document.fullscreenElement) return void fullBoard(false);
  if (!boardEdit || !(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey || event.key.toLowerCase() !== "z") return;
  // In einem Textfeld nimmt der Browser selbst zurück.
  if (event.target.closest?.("textarea, input:not([type=checkbox])")) return;
  event.preventDefault();
  undoBoard();
});

function showBoards(on) {
  if (on === boardOn) return;
  boardOn = on;
  clearInterval(boardTimer);
  hideTip();
  liveTiles = [];
  if (!on) {
    boardEdit = false;
    fullBoard(false);
    // Wer gleich zurückkommt, soll nicht den Stand vor dem Speichern sehen.
    if (boardSaving && me) me.tastes = { ...me.tastes, boards: structuredClone(boards) };
    // Auch eingebettete Seiten hören damit auf zu laufen.
    return $("#boardPage").replaceChildren();
  }
  const saved = me.tastes?.boards;
  boards = saved?.length ? structuredClone(saved).map(renew) : [boardFrom("start", "Mein Dashboard")];
  boardAt = Math.min(boardAt, boards.length - 1);
  boardPast = [];
  boardKnown = { text: JSON.stringify(boards), at: boardAt };
  drawBoard();
  boardTimer = setInterval(updateTiles, 1000);
}
async function updateTiles() {
  if (document.hidden) return;
  const now = Date.now();
  for (const live of liveTiles) {
    if (!live.update || live.busy || now < live.next) continue;
    live.busy = true;
    Promise.resolve()
      .then(live.update)
      .then(
        () => (live.failed = false),
        (e) => {
          // Ein kurzer Aussetzer lässt die alten Werte stehen, die Leiste oben sagt Bescheid.
          if (!live.failed && live.first) live.box.replaceChildren(make("p", "hint", e.message));
          live.failed = true;
        },
      )
      .finally(() => {
        live.busy = live.first = false;
        live.next = Date.now() + (live.every || 60) * 1000 - 200;
      });
  }
}
function drawBoard(focus) {
  const root = $("#boardPage"),
    board = boards[boardAt],
    tabs = make("div", "tabs");
  boardKnown.at = boardAt;
  if (boardEdit) fullBoard(false);
  tabs.setAttribute("role", "tablist");
  tabs.setAttribute("aria-label", "Dashboards");
  boards.forEach(({ name }, at) => {
    const tab = button("", name, () => ((boardAt = at), drawBoard("[aria-selected=true]")), "");
    tab.setAttribute("role", "tab");
    tab.setAttribute("aria-selected", at === boardAt);
    tab.tabIndex = at === boardAt ? 0 : -1;
    tab.onkeydown = (event) => {
      const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
      if (step) tabs.children[(at + step + boards.length) % boards.length].click();
    };
    tabs.append(tab);
  });
  const tools = make("div", "tools");
  if (boardEdit) {
    tools.append(button("plus", "Kachel hinzufügen", () => addTile(), "primary addTile"));
    const undo = button("undo", "", undoBoard, "outline undoBoard");
    undo.append(make("span", "", "Rückgängig"));
    undo.setAttribute("aria-keyshortcuts", "Control+Z Meta+Z");
    undo.disabled = !boardPast.length;
    tools.append(undo, button("check", "Fertig", () => ((boardEdit = false), drawBoard(".editBoard")), "outline"));
  } else tools.append(fullKey(), button("sliders", "Anpassen", () => ((boardEdit = true), drawBoard(".addTile")), "outline editBoard"));
  const head = make("div", "boardHead" + (boardEdit ? " changing" : ""), tabs, tools),
    grid = make("div", "grid still" + (boardEdit ? " editing" : ""));
  liveTiles = [];
  grid.tiles = new Map(board.items.map((item) => [item, drawTile(item, grid)]));
  grid.append(...grid.tiles.values());
  if (!board.items.length) {
    const empty = emptyBox("grid", "Noch leer", "Füge Kacheln hinzu, die du auf einen Blick sehen willst.");
    empty.append(button("plus", "Kachel hinzufügen", () => ((boardEdit = true), drawBoard(), addTile()), "primary"));
    grid.append(empty);
  }
  boardSize?.disconnect();
  root.replaceChildren(head, ...(boardEdit ? [boardTools(board)] : []), grid);
  // Beim ersten Mal und beim Ändern der Fenstergröße sollen die Kacheln nicht erst herbeifliegen.
  boardSize = new ResizeObserver(() => grid.wide === grid.clientWidth || refit(grid));
  arrangeTiles(grid);
  boardSize.observe(grid);
  requestAnimationFrame(() => requestAnimationFrame(() => grid.classList.remove("still")));
  updateTiles();
  if (focus) root.querySelector(focus)?.focus({ preventScroll: true });
}
let boardSize;
function refit(grid) {
  grid.classList.add("still");
  arrangeTiles(grid);
  requestAnimationFrame(() => requestAnimationFrame(() => grid.classList.remove("still")));
}
// Kacheln, die den freien Platz füllen, richten sich auch nach der Höhe des Fensters.
addEventListener("resize", () => {
  if (boardOn && boards[boardAt].items.some((item) => item.fill)) refit($("#boardPage .grid"));
});
const columnsOf = (width) => (width >= 900 ? 12 : width >= 560 ? 6 : 2);
// Wie breit eine Kachel wird, wenn es weniger Spalten gibt.
function narrow(item, columns) {
  if (columns === 6) return item.w <= 4 ? 3 : 6;
  return kinds[item.thing.kind]?.small && item.w <= 6 ? 1 : 2;
}
function measure(grid) {
  const { dense } = boards[boardAt],
    gap = dense ? 8 : 14,
    row = dense ? 34 : 40,
    columns = columnsOf(grid.clientWidth);
  return { gap, row: row + gap, columns, step: (grid.clientWidth + gap) / columns };
}
// Rechnet Plätze in Punkte um. `lead` hängt gerade am Zeiger und bleibt, wo er ist.
function arrangeTiles(grid, places = placeTiles(grid), lead) {
  const size = measure(grid),
    put = (el, { x, y, w, h }) => {
      el.style.transform = `translate(${x * size.step}px,${y * size.row}px)`;
      el.style.width = w * size.step - size.gap + "px";
      el.style.height = h * size.row - size.gap + "px";
    };
  grid.wide = grid.clientWidth;
  grid.classList.toggle("dense", boards[boardAt].dense);
  let bottom = 0;
  for (const [item, box] of filled(grid, places, lead)) {
    bottom = Math.max(bottom, box.y + box.h);
    if (item !== lead) put(grid.tiles.get(item), box);
    else if (grid.ghost) put(grid.ghost, box);
  }
  if (places.size) grid.style.height = bottom * size.row - size.gap + (boardEdit ? 120 : 0) + "px";
  return places;
}
function placeTiles(grid) {
  const { items } = boards[boardAt],
    columns = columnsOf(grid.clientWidth);
  if (columns === COLUMNS) return new Map(items.map((item) => [item, { x: item.x, y: item.y, w: item.w, h: item.h }]));
  // Kleine Kacheln, die auf dem Computer nur wegen ihrer Nachbarn hoch sind, brauchen den Platz hier nicht.
  const { step, gap } = measure(grid);
  const tall = (item) => {
    const { small, size, wraps } = kinds[item.thing.kind] || {};
    if (wraps && narrow(item, columns) * step - gap < wraps) return Math.max(item.h, size[1] + 1);
    return small ? Math.min(item.h, size[1] + 1) : item.h;
  };
  return fullRows(items, columns, (item) => narrow(item, columns), tall);
}
// Lässt Kacheln vom Anker aus wachsen, bis eine andere oder der Rand kommt. Das betrifft nur die
// Anzeige: Gespeichert bleibt die eigene Größe.
function filled(grid, places, lead) {
  if (columnsOf(grid.clientWidth) !== COLUMNS || ![...places.keys()].some((item) => item.fill)) return places;
  const shown = new Map([...places].map(([item, box]) => [item, { ...box }])),
    top = grid.getBoundingClientRect().top + scrollY,
    floor = Math.max(...[...places.values()].map((box) => box.y + box.h), Math.floor((innerHeight - top - 24) / measure(grid).row));
  for (const [item, box] of shown) {
    if (!item.fill || item === lead) continue;
    const free = (next) => next.x >= 0 && next.y >= 0 && next.x + next.w <= COLUMNS && next.y + next.h <= floor && ![...shown].some(([other, taken]) => other !== item && meets(next, taken));
    const right = item.anchor.endsWith("r"),
      low = item.anchor.startsWith("b");
    const grow = (change) => {
      for (let next = change(box); free(next); next = change(box)) Object.assign(box, next);
    };
    grow((now) => ({ ...now, w: now.w + 1, x: now.x - (right ? 1 : 0) }));
    grow((now) => ({ ...now, h: now.h + 1, y: now.y - (low ? 1 : 0) }));
  }
  return shown;
}
// Der neue Aufbau, wenn `lead` nach `to` kommt. Gerechnet wird immer vom Stand vor dem Ziehen aus,
// sonst schaukeln sich die anderen Kacheln auf.
function makeRoom(before, lead, to) {
  const from = before.get(lead),
    down = to.y > from.y,
    want = { ...from, ...to },
    first = (box) => box.y + box.h / 2 < (down ? want.y + want.h : want.y),
    others = [...before].filter(([item]) => item !== lead).map(([item, box]) => [item, { ...box }]),
    loose = others.filter(([item]) => !item.anchor);
  // Beim Ziehen zur Seite tauscht die andere Kachel den Platz, wenn sie in die Lücke passt.
  if (want.x !== from.x && Math.abs(want.y - from.y) < from.h)
    for (const [, box] of loose) {
      const swap = { ...box, x: want.x > from.x ? from.x : from.x + from.w - box.w, y: from.y };
      if (meets(box, want) && box.w <= from.w && box.h <= from.h + 2 && swap.x >= 0 && !meets(swap, want)) Object.assign(box, swap, { moved: true });
    }
  const order = [...others, [lead, want]].sort(([a, p], [b, q]) => {
    if (a === lead) return first(q) && !q.moved ? 1 : -1;
    if (b === lead) return first(p) && !p.moved ? -1 : 1;
    return p.y - q.y || p.x - q.x;
  });
  return settleTiles(order, lead);
}
// Alles rutscht so weit nach oben, wie Platz ist. Verankerte Kacheln stehen zuerst und bleiben, wo sie sind.
function settleTiles(order, lead) {
  const placed = [],
    fixed = order.filter(([item]) => item.anchor).sort(([a], [b]) => (b === lead) - (a === lead));
  for (const [item, box] of [...fixed, ...order.filter(([item]) => !item.anchor)]) {
    const hits = () => placed.some(([, other]) => meets(box, other));
    while (hits()) box.y++;
    if (item.anchor) {
      placed.push([item, box]);
      continue;
    }
    while (box.y > 0) {
      box.y--;
      if (!hits()) continue;
      box.y++;
      break;
    }
    placed.push([item, box]);
  }
  return new Map(placed);
}
function keepPlaces(places, held) {
  const { items } = boards[boardAt];
  for (const [item, { x, y, w, h }] of places) Object.assign(item, { x, y, w, h });
  // Auf dem Handy stehen die Kacheln in dieser Reihenfolge.
  items.sort((a, b) => a.y - b.y || a.x - b.x);
  saveBoards(held);
}
const inOrder = () => [...boards[boardAt].items].sort((a, b) => a.y - b.y || a.x - b.x).map((item) => [item, { x: item.x, y: item.y, w: item.w, h: item.h }]);

// Name, neues Dashboard und Löschen, nur beim Anpassen.
function boardTools(board) {
  const name = document.createElement("input"),
    label = make("label", "", "Name", name);
  Object.assign(name, { type: "text", value: board.name, maxLength: 40, autocomplete: "off", enterKeyHint: "done" });
  // Ohne neu zu zeichnen, sonst ginge der Klick verloren, mit dem man das Feld verlässt.
  name.onchange = () => {
    name.value = board.name = name.value.trim() || board.name;
    $("#boardPage [role=tab][aria-selected=true]").textContent = board.name;
    saveBoards();
  };
  name.onkeydown = (event) => event.key === "Enter" && name.blur();
  const fresh = button("plus", "Neues Dashboard", newBoard);
  fresh.disabled = boards.length >= MOST_BOARDS;
  const load = button("upload", "Importieren", importBoard);
  load.disabled = fresh.disabled;
  load.title = load.disabled ? "Mehr als " + MOST_BOARDS + " Dashboards gehen nicht" : "Öffnet ein Layout aus einer Datei als neues Dashboard";
  const save = button("download", "Exportieren", () => exportBoard(board));
  save.title = "Speichert nur die Anordnung, ohne Namen, Texte, Adressen und Bots";
  const drop = () =>
    ask("„" + board.name + "“ löschen?", "Alle Kacheln darauf verschwinden. Bots und Einstellungen bleiben. „Rückgängig“ holt es zurück, solange du auf dieser Seite bist.", "Löschen", () => {
      boards.splice(boardAt, 1);
      if (!boards.length) boards = [boardFrom("start", "Mein Dashboard")];
      boardAt = Math.max(0, boardAt - 1);
      saveBoards();
      drawBoard();
    });
  const dense = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch", checked: board.dense });
  dense.onchange = () => {
    board.dense = dense.checked;
    saveBoards();
    arrangeTiles($("#boardPage .grid"));
  };
  const tidy = button("grid", "Lücken schließen", () => {
    closeGaps(board.items);
    saveBoards();
    arrangeTiles($("#boardPage .grid"));
  });
  tidy.title = "Ordnet die Kacheln in vollen Reihen an";
  const hint = make("p", "hint byMouse", "Zieh Kacheln an der Kopfzeile an ihren Platz und an jedem Rand oder jeder Ecke auf ihre Größe. Mit dem Anker bleibt eine Kachel stehen, auch mit Lücken darum herum. Strg+Z nimmt den letzten Schritt zurück."),
    touch = make("p", "hint byTouch", "Zieh Kacheln am Griff links oben an ihren Platz oder tippe auf ihr Menü rechts oben. Dort änderst du auch Größe und Inhalt.");
  return make("div", "boardTools", label, make("label", "check", dense, "Dicht"), tidy, fresh, save, load, button("trash", "Löschen", drop), hint, touch);
}

// Layouts als Datei. Hinein kommt nur, wo welche Art von Kachel steht: keine Namen, Titel, Texte,
// Adressen oder Termine. Bots stehen als Nummer darin, damit Kacheln desselben Bots zusammenbleiben.
const LAYOUT = "discord-bmi-layout",
  LAYOUT_MOST = 64 * 1024,
  layoutKeys = ["kind", "x", "y", "w", "h", "tone", "plain", "anchor", "fill"];
function layoutOf({ dense, items }) {
  const known = [],
    number = (id) => (known.includes(id) ? known.indexOf(id) + 1 : known.push(id));
  return {
    format: LAYOUT,
    version: 1,
    dense: !!dense,
    items: items.map(({ x, y, w, h, tone, plain, anchor, fill, thing }) => ({
      kind: thing.kind,
      x,
      y,
      w,
      h: Math.min(30, h),
      tone,
      plain,
      anchor,
      fill,
      ...(kinds[thing.kind].needs && { bot: number(thing.bot) }),
    })),
  };
}
function exportBoard(board) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([JSON.stringify(layoutOf(board), null, 2)], { type: "application/json" }));
  link.download = "dashboard-layout.json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
  message("Layout gespeichert, ohne Namen, Texte, Adressen und Bots.");
}
// Nimmt nur an, was genau so aus `layoutOf` kommen kann. Alles andere ist ein Fehler, auch jedes
// unbekannte Feld. Liefert die Kacheln, bei Bots steht noch die Nummer.
function readLayout(text) {
  const only = (value, keys) => !!value && typeof value === "object" && !Array.isArray(value) && Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key)),
    whole = (value, low, high) => Number.isInteger(value) && value >= low && value <= high,
    flag = (value) => typeof value === "boolean";
  let all;
  try {
    all = JSON.parse(text);
  } catch {
    // Unten kommt dieselbe Meldung wie bei jeder fremden Datei.
  }
  if (!all || all.format !== LAYOUT) throw Error("Das ist kein Layout aus diesem Programm.");
  if (all.version !== 1) throw Error("Dieses Layout stammt aus einer anderen Version des Programms.");
  if (!only(all, ["format", "version", "dense", "items"]) || !flag(all.dense) || !Array.isArray(all.items)) throw Error("Das Layout ist beschädigt.");
  if (all.items.length > MOST_TILES) throw Error("Mehr als " + MOST_TILES + " Kacheln passen nicht auf ein Dashboard.");
  const numbers = new Set();
  const items = all.items.map((item, n) => {
    const type = typeof item?.kind === "string" && Object.hasOwn(kinds, item.kind) && kinds[item.kind],
      fine =
        type &&
        only(item, type.needs ? [...layoutKeys, "bot"] : layoutKeys) &&
        whole(item.w, 1, COLUMNS) &&
        whole(item.h, 1, 30) &&
        whole(item.x, 0, COLUMNS - item.w) &&
        whole(item.y, 0, 2000) &&
        whole(item.tone, 0, 6) &&
        flag(item.plain) &&
        flag(item.fill) &&
        (item.anchor === "" || (typeof item.anchor === "string" && Object.hasOwn(anchors, item.anchor))) &&
        (!item.fill || item.anchor !== "") &&
        (!type.needs || whole(item.bot, 1, MOST_TILES));
    if (!fine) throw Error("Kachel " + (n + 1) + " im Layout ist ungültig.");
    if (type.needs) numbers.add(item.bot);
    const { kind, x, y, w, h, tone, plain, anchor, fill } = item;
    return { title: "", x, y, w, h, tone, plain, anchor, fill, thing: { kind, ...structuredClone(type.blank), ...(type.needs && { bot: item.bot }) } };
  });
  // Die Nummern gehen ohne Lücke von 1 an.
  if (numbers.size && Math.max(...numbers) !== numbers.size) throw Error("Das Layout ist beschädigt.");
  if (items.some((item, n) => items.slice(n + 1).some((other) => meets(item, other)))) {
    const order = items.map((item) => [item, { x: item.x, y: item.y, w: item.w, h: item.h }]).sort(([, a], [, b]) => a.y - b.y || a.x - b.x);
    for (const [item, box] of settleTiles(order)) Object.assign(item, box);
  }
  return { dense: all.dense, items, bots: numbers.size };
}
function importBoard() {
  let found, reading;
  const file = Object.assign(document.createElement("input"), { type: "file", accept: ".json,application/json", required: true }),
    name = textInput("Importiertes Dashboard", 40, { required: true }),
    result = make("div", "layoutBots");
  result.setAttribute("aria-live", "polite");
  file.onchange = async () => {
    const picked = (reading = file.files[0]);
    found = null;
    tileError.textContent = "";
    result.replaceChildren();
    if (!picked) return;
    try {
      if (picked.size > LAYOUT_MOST) throw Error("Diese Datei ist zu groß für ein Layout.");
      const text = await picked.text().catch(() => {
        throw Error("Die Datei lässt sich nicht lesen.");
      });
      if (reading !== picked) return;
      found = readLayout(text);
      tileError.textContent = "";
    } catch (e) {
      if (reading === picked) tileError.textContent = e.message;
      return;
    }
    result.append(make("p", "hint", countOf(found.items.length, "Kachel", "Kacheln") + " gefunden. Texte, Links und andere Inhalte trägst du danach selbst ein."));
    for (let n = 1; n <= found.bots; n++) {
      const own = found.items.filter((item) => item.thing.bot === n).map((item) => kinds[item.thing.kind]),
        level = own.some((type) => type.needs === "edit") ? "edit" : "view",
        usable = bots.filter((bot) => may(bot, level));
      const select = choose("", [...usable.map((bot) => [bot.name, bot.id]), ["Später auswählen", ""]], usable[n - 1]?.id || "");
      result.append(...tileField("Bot " + n, select, "Für: " + [...new Set(own.map((type) => type.name))].join(", ")));
    }
  };
  $("#tileTitle").textContent = "Layout importieren";
  tileError.textContent = "";
  $("#tileParts").replaceChildren(...tileField("Datei", file, "Daraus wird ein neues Dashboard. Deine anderen bleiben, wie sie sind."), ...tileField("Name", name), result);
  tileForm.querySelector(".actions").hidden = false;
  tileForm.onsubmit = (event) => {
    event.preventDefault();
    if (!found) return void (tileError.textContent ||= "Wähle zuerst eine Datei mit einem Layout.");
    if (boards.length >= MOST_BOARDS) return void (tileError.textContent = "Mehr als " + MOST_BOARDS + " Dashboards gehen nicht.");
    const chosen = Array.from(result.querySelectorAll("select"), (select) => select.value);
    for (const { thing } of found.items) if (kinds[thing.kind].needs) thing.bot = chosen[thing.bot - 1];
    boards.push({ name: name.value.trim() || "Importiertes Dashboard", dense: found.dense, items: found.items });
    boardAt = boards.length - 1;
    saveBoards();
    tileDialog.close();
    drawBoard(".boardTools input");
  };
  if (!tileDialog.open) tileDialog.showModal();
}
function newBoard() {
  $("#tileTitle").textContent = "Neues Dashboard";
  tileError.textContent = "";
  const list = make("div", "kinds");
  for (const [key, [name, about]] of Object.entries(templates)) {
    const choice = button("", "", () => {
      boards.push(boardFrom(key, key === "empty" ? "Dashboard " + (boards.length + 1) : name));
      boardAt = boards.length - 1;
      saveBoards();
      tileDialog.close();
      drawBoard(".boardTools input");
    }, "kind");
    choice.innerHTML = icon({ start: "gauge", bots: "bot", moderation: "moderation", music: "music", admin: "server", empty: "plus" }[key], 20);
    choice.append(make("strong", "", name), make("small", "", about));
    list.append(choice);
  }
  $("#tileParts").replaceChildren(list);
  tileForm.querySelector(".actions").hidden = true;
  if (!tileDialog.open) tileDialog.showModal();
}
function tileName({ title, thing }) {
  const type = kinds[thing.kind],
    host = thing.kind === "frame" && thing.url !== NO_PAGE && new URL(thing.url).hostname.replace(/^www\./, "");
  return title || (type.needs && botOf(thing.bot)?.name) || host || type.name;
}
function drawTile(item, grid) {
  const { kind } = item.thing,
    type = kinds[kind],
    title = tileName(item),
    body = make("div", "tileBody"),
    root = make("article", "boardTile " + kind + (item.plain && !boardEdit ? " plain" : ""));
  if (item.tone) root.dataset.tone = item.tone;
  root.setAttribute("aria-label", title);
  const head = make("div", "tileHead", make("h3", "", title));
  root.append(head, body);
  if (!allowed(kind)) body.append(make("p", "hint", "Die Auslastung des Servers sehen hier nur Admins."));
  else {
    const update = type.draw(body, item.thing);
    if (update) liveTiles.push({ box: body, every: type.every, next: 0, first: true, update });
  }
  if (!boardEdit) return root;
  const grip = button("move", "", () => {}, "icon grip");
  grip.setAttribute("aria-label", title + " verschieben, mit den Pfeiltasten");
  const named = (symbol, text, action) => {
    const el = button(symbol, "", action, "icon");
    el.title = text;
    el.setAttribute("aria-label", text + ": " + title);
    return el;
  };
  const pin = named("anchor", "Anker", () => openAnchor(pin, grid, item)),
    menu = named("more", "Menü", () => openTileMenu(menu, grid, item));
  for (const el of [pin, menu]) el.setAttribute("aria-haspopup", "true");
  pin.classList.add("byMouse");
  menu.classList.add("byTouch");
  grid.pins ??= new Map();
  grid.pins.set(item, pin);
  showAnchor(pin, item);
  head.prepend(grip);
  const change = named("sliders", "Bearbeiten", () => editTile(kind, item)),
    drop = named("trash", "Entfernen", () => removeTile(grid, item));
  for (const el of [change, drop]) el.classList.add("byMouse");
  head.append(pin, change, drop, menu);
  // Mit dem Finger zieht nur der Griff, sonst ließe sich die Seite an einer Kopfzeile nicht rollen.
  head.onpointerdown = (event) => {
    if (event.target.closest("button:not(.grip)") || (event.pointerType !== "mouse" && !event.target.closest(".grip"))) return;
    dragTile(event, grip, root, grid, item);
  };
  grip.onkeydown = (event) => {
    if (event.key === "Delete") return event.repeat || removeTile(grid, item);
    const way = arrowWays[event.key];
    if (!way || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    nudgeTile(grid, item, ...way, event.repeat);
  };
  // Der Name nennt die Seiten, an denen gezogen wird: n oben, s unten, w links, e rechts.
  for (const side of ["n", "w", "e", "s", "nw", "ne", "sw", "se"]) {
    const handle = button("", "", () => {}, "handle " + [...side].map((one) => "at-" + one).join(" ") + (side[1] ? " corner" : ""));
    if (side === "se") handle.setAttribute("aria-label", title + " größer oder kleiner ziehen, mit den Pfeiltasten");
    else {
      handle.tabIndex = -1;
      handle.setAttribute("aria-hidden", "true");
    }
    handle.onpointerdown = (event) => sizeTile(event, handle, root, grid, item, side);
    handle.onkeydown = (event) => {
      const way = arrowWays[event.key];
      if (!way || event.ctrlKey || event.metaKey || event.altKey) return;
      event.preventDefault();
      growTile(grid, item, ...way, event.repeat);
    };
    root.append(handle);
  }
  return root;
}
const arrowWays = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
function removeTile(grid, item) {
  const { items } = boards[boardAt],
    root = grid.tiles.get(item);
  if (!items.includes(item)) return;
  closeSheet();
  items.splice(items.indexOf(item), 1);
  grid.tiles.delete(item);
  root.classList.add("leaving");
  // Wer schon weiter ist oder den Schritt zurückgenommen hat, sieht inzwischen ein neues Raster.
  setTimeout(() => (items.length ? root.remove() : grid.isConnected && drawBoard(".undoBoard")), 180);
  keepPlaces(settleTiles(inOrder()));
  arrangeTiles(grid);
  $("#boardPage .undoBoard").focus({ preventScroll: true });
  tellBoard(tileName(item) + " entfernt. „Rückgängig“ holt die Kachel zurück.");
}
// Einen Schritt weiter, mit den Pfeiltasten oder aus dem Menü der Kachel.
function nudgeTile(grid, item, dx, dy, held) {
  const full = columnsOf(grid.clientWidth) === COLUMNS;
  if (full ? !stepTile(grid, item, dx, dy, held) : !shiftTile(grid, item, dx + dy, held)) return tellBoard("Hier geht es nicht weiter.");
  revealTile(grid, item);
  const { items } = boards[boardAt];
  tellBoard(tileName(item) + (full ? ": Spalte " + (item.x + 1) + ", Zeile " + (item.y + 1) : ": Platz " + (items.indexOf(item) + 1) + " von " + items.length));
}
function stepTile(grid, item, dx, dy, held) {
  // Nach unten geht es immer an der nächsten Kachel vorbei, sonst rutschte sie gleich zurück.
  const before = placeTiles(grid),
    box = before.get(item);
  for (let far = 1; far <= 30; far++) {
    const to = { x: Math.max(0, Math.min(COLUMNS - box.w, box.x + dx * far)), y: Math.max(0, box.y + dy * far) },
      places = makeRoom(before, item, to),
      now = places.get(item);
    if (now.x === box.x && now.y === box.y) continue;
    keepPlaces(places, held);
    arrangeTiles(grid);
    return true;
  }
}
function growTile(grid, item, w, h, held) {
  const before = item.w + "/" + item.h,
    full = columnsOf(grid.clientWidth) === COLUMNS;
  sizeTo(grid, placeTiles(grid), item, item.w + w, item.h + h);
  if (before === item.w + "/" + item.h) return tellBoard("Hier geht es nicht weiter.");
  if (full) keepPlaces(placeTiles(grid), held);
  else keepHeight(item, held);
  revealTile(grid, item);
  tellBoard(tileName(item) + ": " + (full ? countOf(item.w, "Spalte", "Spalten") + " breit, " : "") + countOf(item.h, "Zeile", "Zeilen") + " hoch");
}
// Auf schmalen Schirmen ändert sich nur die Höhe. Auf breiten macht darunter alles Platz, die
// Reihenfolge hier bleibt.
function keepHeight(item, held) {
  for (const [other, box] of settleTiles(inOrder(), item)) Object.assign(other, box);
  saveBoards(held);
}
// Erst wenn die Kachel angekommen ist, steht fest, wohin die Seite rollen muss.
let tileShow;
function revealTile(grid, item) {
  clearTimeout(tileShow);
  tileShow = setTimeout(() => grid.isConnected && grid.tiles.get(item)?.scrollIntoView({ block: "nearest", behavior: calm.matches ? "auto" : "smooth" }), calm.matches ? 0 : 320);
}
// Alles, was eine Kachel kann, zum Antippen. Auf Handy und Tablet ersetzt es die kleinen Knöpfe und Ränder.
function openTileMenu(field, grid, item) {
  if (sheet?.field === field) return closeSheet(true);
  const full = columnsOf(grid.clientWidth) === COLUMNS,
    { kind } = item.thing,
    key = (symbol, text, action) => button(symbol, text, action),
    move = (dx, dy) => () => nudgeTile(grid, item, dx, dy),
    grow = (w, h) => () => growTile(grid, item, w, h),
    group = (name, ...keys) => {
      const box = make("div", "tileKeys", ...keys);
      box.setAttribute("role", "group");
      box.setAttribute("aria-label", name);
      return [make("p", "choiceGroup", name), box];
    };
  const moves = full
    ? [key("goLeft", "Links", move(-1, 0)), key("arrow", "Rechts", move(1, 0)), key("goUp", "Hoch", move(0, -1)), key("goDown", "Runter", move(0, 1))]
    : [key("goUp", "Nach vorn", move(0, -1)), key("goDown", "Nach hinten", move(0, 1))];
  // Kleine Kacheln haben auf schmalen Schirmen eine feste Höhe.
  const sizes = full || !kinds[kind].small ? [...(full ? [key("minus", "Schmaler", grow(-1, 0)), key("plus", "Breiter", grow(1, 0))] : []), key("minus", "Niedriger", grow(0, -1)), key("plus", "Höher", grow(0, 1))] : [];
  const box = openSheet(field, [
    make("strong", "", tileName(item)),
    ...group("Platz", ...moves),
    ...(sizes.length ? group("Größe", ...sizes) : []),
    ...group(
      "Kachel",
      key("sliders", "Bearbeiten", () => (closeSheet(true), editTile(kind, item))),
      ...(full ? [key("anchor", "Anker", () => (closeSheet(), openAnchor(grid.pins.get(item), grid, item, field)))] : []),
      key("trash", "Entfernen", () => removeTile(grid, item)),
    ),
  ], "tileMenu", moves[0]);
  box.setAttribute("role", "group");
  box.setAttribute("aria-label", "Menü: " + tileName(item));
}
// Schmale Schirme: Dort zählt nur die Reihenfolge.
function shiftTile(grid, item, step, held) {
  const { items } = boards[boardAt],
    from = items.indexOf(item),
    to = Math.max(0, Math.min(items.length - 1, from + step));
  if (from === to) return false;
  items.splice(to, 0, ...items.splice(from, 1));
  saveBoards(held);
  arrangeTiles(grid);
  return true;
}
// Der Knopf zeigt, in welcher Ecke der Anker sitzt.
function showAnchor(pin, item) {
  pin.classList.toggle("on", !!item.anchor);
  pin.dataset.corner = item.anchor;
  pin.title = item.anchor ? "Anker " + anchors[item.anchor] + (item.fill ? ", füllt den freien Platz" : "") : "Anker setzen";
}
function openAnchor(pin, grid, item, field = pin) {
  if (sheet?.field === field) return closeSheet(true);
  const corners = make("div", "corners"),
    fill = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch" }),
    draw = () => {
      for (const el of corners.children) el.setAttribute("aria-pressed", el.dataset.corner === item.anchor);
      fill.checked = item.fill;
      showAnchor(pin, item);
    },
    done = () => {
      if (!item.anchor) item.fill = false;
      keepPlaces(settleTiles(inOrder(), item));
      arrangeTiles(grid);
      draw();
    };
  for (const [corner, name] of Object.entries(anchors)) {
    // Ein zweiter Klick löst den Anker wieder.
    const el = button("", "", () => ((item.anchor = item.anchor === corner ? "" : corner), done()), "cornerKey");
    el.dataset.corner = corner;
    el.title = name[0].toUpperCase() + name.slice(1);
    el.setAttribute("aria-label", "Anker " + name);
    corners.append(el);
  }
  fill.onchange = () => {
    item.fill = fill.checked;
    if (item.fill) item.anchor ||= "tl";
    done();
  };
  draw();
  openSheet(field, [
    make("strong", "", "Anker"),
    make("p", "hint", "Diese Ecke bleibt stehen. Andere Kacheln schieben die Kachel dann nicht weg."),
    corners,
    make("label", "check", fill, "Freien Platz füllen"),
  ], "anchorBox", corners.querySelector("[aria-pressed=true]") || corners.firstChild);
}
// Links und oben ziehen: Nachbarn geben Platz ab, bis sie nicht mehr kleiner werden.
function pullTile(grid, before, item, edges) {
  const [leastW, leastH] = leastSize(item.thing.kind),
    places = new Map([...before].map(([key, value]) => [key, { ...value }])),
    box = places.get(item);
  const pull = (at, size, across, wide, want, least) => {
    const end = box[at] + box[size],
      near = [...places].filter(([other, o]) => other !== item && o[at] + o[size] <= box[at] && o[across] < box[across] + box[wide] && box[across] < o[across] + o[wide]),
      limit = Math.max(0, ...near.map(([other, o]) => o[at] + (other.anchor ? o[size] : Math.min(o[size], leastSize(other.thing.kind)[at === "x" ? 0 : 1]))));
    const to = Math.max(limit, Math.min(end - least, want), at === "y" ? end - 30 : 0);
    for (const [, o] of near) o[size] = Math.min(o[size], to - o[at]);
    box[size] = end - to;
    box[at] = to;
  };
  if (edges.top !== undefined) pull("y", "h", "x", "w", edges.top, leastH);
  if (edges.left !== undefined) pull("x", "w", "y", "h", edges.left, leastW);
  return places;
}
function sizeTo(grid, before, item, w, h) {
  const [leastW, leastH] = leastSize(item.thing.kind),
    full = columnsOf(grid.clientWidth) === COLUMNS,
    box = before.get(item);
  h = Math.max(leastH, Math.min(30, h));
  if (!full) {
    item.h = h;
    return arrangeTiles(grid);
  }
  w = Math.max(leastW, Math.min(COLUMNS - box.x, w));
  // An einer verankerten Kachel ist Schluss.
  for (const [other, o] of before) {
    if (other === item || !other.anchor || !meets({ ...box, w, h }, o) || meets(box, o)) continue;
    if (o.x >= box.x + box.w) w = o.x - box.x;
    else h = o.y - box.y;
  }
  const grown = new Map([...before].map(([key, value]) => [key, key === item ? { ...value, w, h } : { ...value }]));
  // Die Kachel bleibt stehen, alles darunter macht Platz.
  const order = [...grown].sort(([a, p], [b, q]) => p.y - q.y || (a === item ? -1 : b === item ? 1 : p.x - q.x));
  const places = settleTiles(order, item);
  for (const [key, value] of places) Object.assign(key, value);
  arrangeTiles(grid, places);
}
// Verfolgt den Zeiger, bis er loslässt.
function follow(event, handle, move, done) {
  if (event.button) return;
  const { pointerId } = event;
  event.preventDefault();
  handle.focus({ preventScroll: true });
  const moved = (now) => now.pointerId === pointerId && move(now);
  const end = (last) => {
    if (last.pointerId !== pointerId) return;
    removeEventListener("pointermove", moved);
    removeEventListener("pointerup", end);
    removeEventListener("pointercancel", end);
    done?.();
  };
  addEventListener("pointermove", moved);
  addEventListener("pointerup", end);
  addEventListener("pointercancel", end);
}
function dragTile(event, grip, root, grid, item) {
  const before = placeTiles(grid),
    { items } = boards[boardAt],
    order = [...items],
    room = grid.getBoundingClientRect(),
    start = root.getBoundingClientRect(),
    grab = [event.clientX - start.left, event.clientY - start.top],
    full = columnsOf(grid.clientWidth) === COLUMNS;
  let pointer = [event.clientX, event.clientY],
    places = before,
    last = "",
    begun = false,
    frame = 0;
  // Läuft mit dem Bild mit: Die Kachel hängt am Zeiger, am Rand rollt die Seite weiter.
  function step() {
    frame = requestAnimationFrame(step);
    const [x, y] = pointer,
      edge = y < 110 ? (y - 110) / 6 : y > innerHeight - 90 ? (y - innerHeight + 90) / 6 : 0;
    if (edge) scrollBy(0, edge);
    const top = grid.getBoundingClientRect().top,
      size = measure(grid),
      left = Math.max(-20, Math.min(room.width - start.width + 20, x - grab[0] - room.left)),
      down = Math.max(-20, y - grab[1] - top);
    root.style.transform = `translate(${left}px,${down}px) scale(1.015)`;
    const box = before.get(item),
      to = { x: Math.max(0, Math.min(size.columns - box.w, Math.round(left / size.step))), y: Math.max(0, Math.round(down / size.row)) },
      key = to.x + "/" + to.y;
    if (key === last) return;
    last = key;
    if (full) places = makeRoom(before, item, to);
    else {
      // Vor die erste Kachel, deren Mitte unter dem Zeiger liegt.
      const others = order.filter((other) => other !== item),
        middle = (other) => (before.get(other).y + before.get(other).h / 2) * size.row,
        at = others.findIndex((other) => middle(other) > y - top);
      others.splice(at < 0 ? others.length : at, 0, item);
      items.splice(0, items.length, ...others);
      places = placeTiles(grid);
    }
    arrangeTiles(grid, places, item);
  }
  follow(
    event,
    grip,
    (now) => {
      pointer = [now.clientX, now.clientY];
      if (begun || Math.hypot(now.clientX - event.clientX, now.clientY - event.clientY) < 4) return;
      begun = true;
      // Beim Ziehen hat eine füllende Kachel ihre eigene Größe, sonst verdeckte sie alles.
      if (item.fill) {
        const size = measure(grid),
          box = before.get(item);
        root.style.width = box.w * size.step - size.gap + "px";
        root.style.height = box.h * size.row - size.gap + "px";
        grab[0] = Math.min(grab[0], box.w * size.step - size.gap - 20);
      }
      grid.ghost = make("div", "ghostTile");
      grid.prepend(grid.ghost);
      root.classList.add("dragged");
      document.body.classList.add("dragging");
      arrangeTiles(grid, before, item);
      step();
    },
    () => {
      cancelAnimationFrame(frame);
      document.body.classList.remove("dragging");
      if (!begun) return;
      root.classList.remove("dragged");
      root.classList.add("landing");
      setTimeout(() => root.classList.remove("landing"), 320);
      grid.ghost.remove();
      grid.ghost = null;
      if (full) keepPlaces(places);
      else saveBoards();
      arrangeTiles(grid);
      grip.focus({ preventScroll: true });
    },
  );
}
function sizeTile(event, handle, root, grid, item, side) {
  if (event.button) return;
  const full = columnsOf(grid.clientWidth) === COLUMNS,
    size = measure(grid),
    had = item.anchor;
  // Von Hand gezogen gilt die Größe, die gerade zu sehen ist.
  if (item.fill && full) {
    Object.assign(item, filled(grid, placeTiles(grid)).get(item), { fill: false });
    showAnchor(grid.pins.get(item), item);
  }
  const before = placeTiles(grid);
  let last = "";
  root.classList.add("sizing");
  document.body.classList.add("dragging");
  follow(
    event,
    handle,
    ({ clientX, clientY }) => {
      const room = grid.getBoundingClientRect(),
        column = Math.round((clientX - room.left + size.gap / 2) / size.step),
        row = Math.round((clientY - room.top + size.gap / 2) / size.row),
        key = column + "/" + row;
      if (key === last) return;
      last = key;
      const edges = {};
      if (side.includes("n")) edges.top = row;
      if (side.includes("w")) edges.left = column;
      const start = full ? pullTile(grid, before, item, edges) : before,
        box = start.get(item);
      // Oben kleiner heißt: Darüber bleibt eine Lücke. Ohne Anker rutschte die Kachel gleich wieder hinein.
      item.anchor = had || (full && box.y > before.get(item).y ? "bl" : "");
      showAnchor(grid.pins.get(item), item);
      sizeTo(grid, start, item, side.includes("e") ? column - box.x : box.w, side.includes("s") ? row - box.y : box.h);
    },
    () => {
      root.classList.remove("sizing");
      document.body.classList.remove("dragging");
      if (full) keepPlaces(placeTiles(grid));
      else keepHeight(item);
    },
  );
}

// Eine Kachel aussuchen und einstellen
const tileDialog = $("#tile"),
  tileForm = $("#tileForm"),
  tileError = tileForm.querySelector(".err");
function addTile() {
  if (boards[boardAt].items.length >= MOST_TILES) return message("Mehr als " + MOST_TILES + " Kacheln passen nicht auf ein Dashboard.");
  $("#tileTitle").textContent = "Kachel hinzufügen";
  tileError.textContent = "";
  const list = make("div", "kinds");
  for (const [kind, { name, symbol, about, needs }] of Object.entries(kinds)) {
    if (!allowed(kind) || (needs && !bots.some((bot) => may(bot, needs)))) continue;
    const plain = !needs && !["text", "links", "frame", "feed", "countdown"].includes(kind),
      choice = button("", "", () => (plain ? putTile(newTile(kind)) : editTile(kind)), "kind");
    choice.innerHTML = icon(symbol, 20);
    choice.append(make("strong", "", name), make("small", "", about));
    list.append(choice);
  }
  $("#tileParts").replaceChildren(list);
  tileForm.querySelector(".actions").hidden = true;
  if (!tileDialog.open) tileDialog.showModal();
}
function putTile(item, old) {
  const { items } = boards[boardAt];
  if (old) items[items.indexOf(old)] = item;
  else {
    // Dorthin, wo zuerst eine passende Lücke ist.
    const taken = items.map(({ x, y, w, h }) => ({ x, y, w, h })),
      box = { x: 0, y: 0, w: item.w, h: item.h };
    search: for (; ; box.y++) for (box.x = 0; box.x + box.w <= COLUMNS; box.x++) if (!taken.some((other) => meets(box, other))) break search;
    items.push(Object.assign(item, { x: box.x, y: box.y }));
  }
  tileDialog.close();
  keepPlaces(settleTiles(inOrder()));
  drawBoard();
  if (!old) $("#boardPage .grid").tiles.get(item).scrollIntoView({ block: "nearest", behavior: calm.matches ? "auto" : "smooth" });
}
function tileField(caption, input, hint) {
  const label = make("label", "", caption, input);
  return hint ? [label, make("small", "", hint)] : [label];
}
function textInput(value, most, more = {}) {
  return Object.assign(document.createElement("input"), { type: "text", value, maxLength: most, autocomplete: "off", ...more });
}
// Aus einem Einbettungscode oder einem YouTube-Link wird die Adresse, die sich einbetten lässt.
function frameAddress(text) {
  const raw = (text.match(/<iframe[^>]*\ssrc=["']([^"']+)["']/i)?.[1] || text).trim().replace(/&amp;/g, "&");
  let url;
  try {
    url = new URL(raw.startsWith("//") ? "https:" + raw : /^[a-z]+:/i.test(raw) ? raw : "https://" + raw);
  } catch {
    throw Error("Das ist keine gültige Adresse.");
  }
  if (url.protocol !== "https:") throw Error("Einbetten lassen sich nur Adressen, die mit https:// beginnen.");
  if (url.host === location.host) throw Error("Dieses Dashboard lässt sich nicht in sich selbst einbetten.");
  const video =
    url.hostname === "youtu.be"
      ? url.pathname.slice(1)
      : /(^|\.)youtube(-nocookie)?\.com$/.test(url.hostname)
        ? url.searchParams.get("v") || url.pathname.match(/^\/(?:embed|shorts|live)\/([\w-]+)/)?.[1]
        : "";
  return video && /^[\w-]{6,20}$/.test(video) ? "https://www.youtube-nocookie.com/embed/" + video : url.href;
}
async function editTile(kind, old) {
  const type = kinds[kind],
    thing = old?.thing || {},
    title = textInput(old?.title || "", 40, { placeholder: type.name }),
    hide = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch", checked: !!old?.plain }),
    tones = make("div", "tones");
  let parts = [],
    read = () => ({}),
    tone = old?.tone || 0;
  ["Ohne", "Blau", "Grün", "Gelb", "Rot", "Violett", "Türkis"].forEach((name, n) => {
    const dot = button("", "", () => {
      tone = n;
      for (const other of tones.children) other.setAttribute("aria-pressed", other === dot);
    }, "tone");
    dot.dataset.tone = n;
    dot.title = name;
    dot.setAttribute("aria-label", name);
    dot.setAttribute("aria-pressed", n === tone);
    tones.append(dot);
  });
  tileError.textContent = "";
  if (type.needs) {
    const usable = bots.filter((bot) => may(bot, type.needs)),
      select = choose("", usable.map((bot) => [bot.name, bot.id]), thing.bot || usable[0]?.id);
    select.required = true;
    parts = tileField("Bot", select);
    read = () => ({ bot: select.value });
  } else if (kind === "text") {
    const area = Object.assign(document.createElement("textarea"), { rows: 7, maxLength: 4000, value: thing.text || "", required: true });
    parts = tileField("Text", area);
    read = () => ({ text: area.value });
  } else if (kind === "frame") {
    const input = textInput(thing.url === NO_PAGE ? "" : thing.url || "", 4000, { required: true, placeholder: "https://…", inputMode: "url", autocapitalize: "none", spellcheck: false });
    parts = tileField(
      "Adresse oder Einbettungscode",
      input,
      "Die Seite läuft abgeschottet und kommt nicht an dieses Dashboard. Ihr Betreiber sieht aber deine IP-Adresse. Manche Seiten verbieten das Einbetten, dann bleibt die Kachel leer.",
    );
    read = () => ({ url: frameAddress(input.value) });
  } else if (kind === "links") {
    const rows = make("div", "linkRows"),
      add = ({ name = "", url = "" } = {}) => {
        const caption = textInput(name, 40, { placeholder: "Name" }),
          address = textInput(url, 2000, { placeholder: "https://…", inputMode: "url", autocapitalize: "none", spellcheck: false }),
          row = make("div", "linkRow", caption, address);
        caption.setAttribute("aria-label", "Name des Links");
        address.setAttribute("aria-label", "Adresse des Links");
        const drop = button("trash", "", () => row.remove(), "icon");
        drop.setAttribute("aria-label", "Link entfernen");
        row.append(drop);
        rows.append(row);
      };
    (thing.links?.length ? thing.links : [{}]).forEach(add);
    parts = [rows, button("plus", "Weiterer Link", () => rows.children.length < 20 && add())];
    read = () => {
      const links = Array.from(rows.children, (row) => {
        const [name, address] = Array.from(row.querySelectorAll("input"), (input) => input.value.trim());
        return { name, url: address && !/^[a-z]+:/i.test(address) ? "https://" + address : address };
      }).filter((link) => link.url);
      if (!links.length) throw Error("Trag mindestens einen Link ein.");
      for (const { url } of links) if (!/^https?:\/\/[^/]/i.test(url)) throw Error("Ein Link muss mit https:// oder http:// beginnen.");
      return { links };
    };
  } else if (kind === "countdown") {
    const input = Object.assign(document.createElement("input"), { type: "datetime-local", required: true });
    if (thing.until) input.value = new Date(thing.until - new Date(thing.until).getTimezoneOffset() * 60000).toISOString().slice(0, 16);
    parts = tileField("Zeitpunkt", input);
    read = () => ({ until: new Date(input.value).getTime() });
  } else if (kind === "feed") {
    const { feeds: all } = await api("/outside").catch((e) => (message(e.message), { feeds: [] }));
    if (!all.length) return message(me.admin ? "Lege zuerst unter „Verwaltung“ → „Feeds“ einen an." : "Hier gibt es noch keinen öffentlichen Feed.");
    const select = choose("", all.map((feed) => [feed.title, feed.id]), thing.feed || all[0].id);
    parts = tileField("Feed", select);
    read = () => ({ feed: select.value });
  }
  $("#tileTitle").textContent = type.name;
  $("#tileParts").replaceChildren(
    ...parts,
    ...tileField("Titel (freiwillig)", title),
    make("label", "check", hide, "Titel ausblenden"),
    make("div", "fieldBox", make("strong", "", "Farbe"), tones),
  );
  tileForm.querySelector(".actions").hidden = false;
  tileForm.onsubmit = (event) => {
    event.preventDefault();
    try {
      const more = read();
      putTile({ ...newTile(kind, more), ...(old && { x: old.x, y: old.y, w: old.w, h: old.h, anchor: old.anchor, fill: old.fill }), title: title.value.trim(), tone, plain: hide.checked }, old);
    } catch (e) {
      tileError.textContent = e.message;
    }
  };
  if (!tileDialog.open) tileDialog.showModal();
  $("#tileParts").querySelector("input,select,textarea")?.focus();
}

// Musik eines Bots, klein gehalten. Alles Weitere öffnet das große Fenster.
function drawPlayerTile(box, id) {
  let place = "",
    known = "";
  const select = document.createElement("select"),
    track = make("strong", "playerTrack"),
    note = make("small"),
    bar = make("div", "meter", make("i")),
    path = () => "/" + id + "/servers/" + place + "/music";
  select.setAttribute("aria-label", "Server");
  const send = async (order) => {
    try {
      show(await request(path(), "POST", order, undefined, 60000));
    } catch (e) {
      message(e.message);
    }
  };
  const pause = button("", "Pause", () => send({ action: pause.dataset.next }), "primary"),
    skip = button("arrow", "Nächster", () => send({ action: "skip" })),
    more = button("sliders", "", () => openPlayer(botOf(id), place)),
    keys = make("div", "playerKeys", pause, skip, more);
  more.title = "Musik steuern";
  function show({ now, waiting, reconnecting }) {
    track.textContent = now ? bare(now.title) : "Gerade läuft nichts";
    note.textContent = now ? (waiting ? waiting + " in der Warteschlange" : "Danach kommt nichts mehr") : "Über das Symbol rechts suchst du etwas aus";
    if (reconnecting) note.textContent = "Der Bot verbindet sich gerade neu";
    bar.hidden = !now?.length;
    if (now?.length) bar.firstChild.style.width = Math.min(100, (100 * now.seconds) / now.length) + "%";
    pause.dataset.next = now?.paused ? "resume" : "pause";
    pause.textContent = now?.paused ? "Weiter" : "Pause";
    pause.disabled = skip.disabled = !now;
  }
  select.onchange = () => {
    place = select.value;
    request(path()).then(show, (e) => (track.textContent = e.message));
  };
  return async () => {
    const bot = botOf(id);
    if (!bot || !mayAdjust(bot)) return box.replaceChildren(goneBot());
    if (!bot.modules.includes("music") || bot.status !== "online" || !bot.servers.length)
      return box.replaceChildren(make("p", "hint", "Sobald der Bot online ist und das Modul Musik an ist, steuerst du ihn hier."));
    const text = JSON.stringify(bot.servers.map((server) => [server.name || server.id, server.id]));
    if (known !== text) {
      known = text;
      select.replaceChildren(...JSON.parse(text).map(([name, key]) => new Option(name, key)));
      if (!bot.servers.some((server) => server.id === place)) place = bot.servers[0].id;
      select.value = place;
    }
    const asked = place,
      state = await request(path());
    if (asked === place) show(state);
    if (!keys.isConnected) box.replaceChildren(select, track, note, bar, keys);
  };
}
