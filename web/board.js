// Eigene Dashboards: Kacheln zum Zusammenstellen, gespeichert je Konto unter /tastes/boards.
"use strict";

const MOST_BOARDS = 8,
  MOST_TILES = 40;
let boards = [],
  boardAt = 0,
  boardEdit = false,
  boardOn = false,
  boardTimer,
  boardSaving,
  // Was gerade zu sehen ist: { item, every, next, update }.
  liveTiles = [];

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

// Alle Arten von Kacheln. `draw` füllt den Kasten und gibt zurück, was ihn aktuell hält.
const kinds = {
  cpu: {
    name: "Prozessor",
    symbol: "gauge",
    about: "Auslastung jetzt und in den letzten 30 Minuten",
    size: [1, 2],
    load: true,
    every: 5,
    draw: (box) => loadTile(box, "Prozessor", (l) => l.cpu, (l) => countOf(l.cores, "Kern", "Kerne")),
  },
  memory: {
    name: "Arbeitsspeicher",
    symbol: "sliders",
    about: "Belegter Speicher jetzt und in den letzten 30 Minuten",
    size: [1, 2],
    load: true,
    every: 5,
    draw: (box) =>
      loadTile(box, "Arbeitsspeicher", (l) => share(l.memory), (l) => l.memory && sizeText(l.memory.used) + " von " + sizeText(l.memory.total)),
  },
  disk: {
    name: "Festplatte",
    symbol: "server",
    about: "Wie voll das Laufwerk mit den Daten ist",
    size: [1, 2],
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
    size: [1, 2],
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
    name: "Uhr",
    symbol: "events",
    about: "Uhrzeit und Datum auf deinem Gerät",
    size: [1, 1],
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
    size: [2, 4],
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
    size: [2, 4],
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
    size: [1, 3],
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
    size: [2, 2],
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
    size: [2, 4],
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
  text: {
    name: "Notiz",
    symbol: "rules",
    about: "Eigener Text, zum Beispiel Aufgaben oder Absprachen",
    size: [1, 2],
    draw: (box, { text }) => void box.append(make("p", "note", text)),
  },
  links: {
    name: "Links",
    symbol: "arrow",
    about: "Deine eigenen Lesezeichen",
    size: [1, 2],
    draw(box, { links }) {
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
    size: [2, 5],
    draw(box, { url }) {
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
    size: [2, 4],
    every: 60,
    draw: (box, { feed }) => async () => box.replaceChildren(feedList((await source("/outside/feeds/" + feed, 60)).posts)),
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
const newTile = (kind, more = {}, [w, h] = kinds[kind].size) => ({ title: "", w, h, thing: { kind, ...more } });
// Der Anfang für alle, die noch nichts zusammengestellt haben. Gespeichert wird er erst mit der ersten Änderung.
function firstBoard() {
  const all = me.load ? ["cpu", "memory", "disk", "program"] : ["clock"];
  return [{ name: "Mein Dashboard", items: [...all, "bots", "trouble"].map((kind) => newTile(kind)) }];
}
function saveBoards() {
  clearTimeout(boardSaving);
  boardSaving = setTimeout(async () => {
    try {
      await saveTaste("boards", boards);
    } catch (e) {
      message(e.message);
    }
  }, 500);
}

function showBoards(on) {
  if (on === boardOn) return;
  boardOn = on;
  clearInterval(boardTimer);
  hideTip();
  liveTiles = [];
  if (!on) {
    boardEdit = false;
    // Auch eingebettete Seiten hören damit auf zu laufen.
    return $("#boardPage").replaceChildren();
  }
  const saved = me.tastes?.boards;
  boards = structuredClone(saved?.length ? saved : firstBoard());
  boardAt = Math.min(boardAt, boards.length - 1);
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
    tools.append(button("check", "Fertig", () => ((boardEdit = false), drawBoard(".editBoard")), "outline"));
  } else tools.append(button("sliders", "Anpassen", () => ((boardEdit = true), drawBoard(".addTile")), "outline editBoard"));
  const head = make("div", "boardHead", tabs, tools),
    grid = make("div", "grid" + (boardEdit ? " editing" : ""));
  liveTiles = [];
  grid.append(...board.items.map((item) => drawTile(item, grid)));
  if (!board.items.length) {
    const empty = emptyBox("grid", "Noch leer", "Füge Kacheln hinzu, die du auf einen Blick sehen willst.");
    empty.append(button("plus", "Kachel hinzufügen", () => ((boardEdit = true), drawBoard(), addTile()), "primary"));
    grid.append(empty);
  }
  root.replaceChildren(head, ...(boardEdit ? [boardTools(board)] : []), grid);
  updateTiles();
  if (focus) root.querySelector(focus)?.focus({ preventScroll: true });
}
// Name, neues Dashboard und Löschen, nur beim Anpassen.
function boardTools(board) {
  const name = document.createElement("input"),
    label = make("label", "", "Name", name);
  Object.assign(name, { type: "text", value: board.name, maxLength: 40, autocomplete: "off" });
  name.onchange = () => {
    board.name = name.value.trim() || board.name;
    saveBoards();
    drawBoard();
  };
  const fresh = button("plus", "Neues Dashboard", () => {
    boards.push({ name: "Dashboard " + (boards.length + 1), items: [] });
    boardAt = boards.length - 1;
    saveBoards();
    drawBoard(".boardTools input");
  });
  fresh.disabled = boards.length >= MOST_BOARDS;
  const drop = () =>
    ask("„" + board.name + "“ löschen?", "Alle Kacheln darauf verschwinden. Bots und Einstellungen bleiben.", "Löschen", () => {
      boards.splice(boardAt, 1);
      if (!boards.length) boards = firstBoard();
      boardAt = Math.max(0, boardAt - 1);
      saveBoards();
      drawBoard();
    });
  const hint = make("p", "hint", "Zieh Kacheln am Griff an ihren Platz und an der Ecke größer. Mit der Tastatur gehen beide auch über die Pfeiltasten.");
  return make("div", "boardTools", label, fresh, button("trash", "Löschen", drop), hint);
}
function drawTile(item, grid) {
  const { kind } = item.thing,
    type = kinds[kind],
    host = kind === "frame" && new URL(item.thing.url).hostname.replace(/^www\./, ""),
    title = item.title || (type.needs && botOf(item.thing.bot)?.name) || host || type.name,
    body = make("div", "tileBody"),
    root = make("article", "boardTile " + kind);
  root.dataset.w = item.w;
  root.style.gridRow = "span " + item.h;
  const head = make("div", "tileHead", make("h3", "", title));
  root.append(head, body);
  if (!allowed(kind)) body.append(make("p", "hint", "Die Auslastung des Servers sehen hier nur Admins."));
  else {
    const update = type.draw(body, item.thing);
    if (update) liveTiles.push({ box: body, every: type.every, next: 0, first: true, update });
  }
  if (!boardEdit) return root;
  const items = boards[boardAt].items,
    place = () => items.indexOf(item);
  const grip = button("move", "", () => {}, "icon grip"),
    corner = button("", "", () => {}, "corner");
  grip.setAttribute("aria-label", title + " verschieben, mit den Pfeiltasten");
  corner.setAttribute("aria-label", title + " größer oder kleiner ziehen, mit den Pfeiltasten");
  const named = (symbol, text, action) => {
    const el = button(symbol, "", action, "icon");
    el.title = text;
    el.setAttribute("aria-label", text + ": " + title);
    return el;
  };
  head.prepend(grip);
  head.append(
    named("sliders", "Bearbeiten", () => editTile(kind, item)),
    named("trash", "Entfernen", () => {
      items.splice(place(), 1);
      saveBoards();
      drawBoard(".addTile");
    }),
  );
  root.append(corner);
  grip.onkeydown = (event) => {
    const step = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[event.key],
      from = place(),
      to = from + step;
    if (!step) return;
    event.preventDefault();
    if (to < 0 || to >= items.length) return;
    items.splice(to, 0, ...items.splice(from, 1));
    grid.children[to][step > 0 ? "after" : "before"](root);
    grip.focus();
    saveBoards();
  };
  grip.onpointerdown = (event) => dragTile(event, grip, root, grid, items, item);
  corner.onpointerdown = (event) => sizeTile(event, corner, root, grid, item);
  corner.onkeydown = (event) => {
    const [w, h] = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key] || [];
    if (w === undefined) return;
    event.preventDefault();
    resize(root, item, item.w + w, item.h + h);
  };
  return root;
}
function resize(root, item, w, h) {
  item.w = Math.max(1, Math.min(4, w));
  item.h = Math.max(1, Math.min(8, h));
  root.dataset.w = item.w;
  root.style.gridRow = "span " + item.h;
  saveBoards();
}
// Verfolgt den Zeiger, bis er loslässt. Er lässt sich nicht an den Griff binden: Beim Umstecken
// der Kachel ginge das verloren.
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
function dragTile(event, grip, root, grid, items, item) {
  let turned = 0;
  root.classList.add("dragged");
  follow(
    event,
    grip,
    ({ clientX, clientY }) => {
      // Am Rand rollt die Seite mit.
      if (clientY < 70) scrollBy(0, -14);
      else if (clientY > innerHeight - 70) scrollBy(0, 14);
      const over = document.elementFromPoint(clientX, clientY)?.closest(".boardTile");
      // Kurz warten, sonst springen verschieden große Kacheln hin und her.
      if (!over || over === root || over.parentNode !== grid || performance.now() - turned < 180) return;
      const all = Array.from(grid.children);
      over[all.indexOf(over) > all.indexOf(root) ? "after" : "before"](root);
      turned = performance.now();
    },
    () => {
      root.classList.remove("dragged");
      const to = Array.from(grid.children).indexOf(root),
        from = items.indexOf(item);
      if (to === from) return;
      items.splice(to, 0, ...items.splice(from, 1));
      grip.focus({ preventScroll: true });
      saveBoards();
    },
  );
}
function sizeTile(event, corner, root, grid, item) {
  const style = getComputedStyle(grid),
    columns = style.gridTemplateColumns.split(" "),
    gap = parseFloat(style.columnGap),
    wide = parseFloat(columns[0]) + gap,
    high = parseFloat(style.gridAutoRows) + gap;
  follow(event, corner, ({ clientX, clientY }) => {
    const box = root.getBoundingClientRect(),
      w = columns.length === 1 ? item.w : Math.min(columns.length, Math.max(1, Math.round((clientX - box.left + gap) / wide))),
      h = Math.max(1, Math.round((clientY - box.top + gap) / high));
    // Auf schmalen Schirmen ist eine breite Kachel schon so breit wie möglich.
    const same = w === Math.min(item.w, columns.length);
    if (!same || h !== item.h) resize(root, item, same ? item.w : w, h);
  });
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
    const plain = !needs && !["text", "links", "frame", "feed"].includes(kind),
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
  else items.push(item);
  tileDialog.close();
  saveBoards();
  drawBoard();
  if (!old) $("#boardPage .grid").lastElementChild.scrollIntoView({ block: "nearest", behavior: calm.matches ? "auto" : "smooth" });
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
    [w, h] = old ? [old.w, old.h] : type.size,
    wide = choose("", [1, 2, 3, 4].map((n) => [n === 4 ? "4 (ganze Breite)" : n, n]), w),
    high = choose("", [1, 2, 3, 4, 5, 6, 7, 8].map((n) => [n, n]), h);
  let parts = [],
    read = () => ({});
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
    const input = textInput(thing.url || "", 4000, { required: true, placeholder: "https://…" });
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
          address = textInput(url, 2000, { placeholder: "https://…" }),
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
    make("div", "pair", ...tileField("Breite", wide), ...tileField("Höhe", high)),
  );
  tileForm.querySelector(".actions").hidden = false;
  tileForm.onsubmit = (event) => {
    event.preventDefault();
    try {
      const more = read();
      putTile({ ...newTile(kind, more, [Number(wide.value), Number(high.value)]), title: title.value.trim() }, old);
    } catch (e) {
      tileError.textContent = e.message;
    }
  };
  if (!tileDialog.open) tileDialog.showModal();
  $("#tileParts").querySelector("input,select,textarea")?.focus();
}
