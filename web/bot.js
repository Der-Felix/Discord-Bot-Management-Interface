// Seite eines Bots: Übersicht, Module, Protokoll und der Baukasten für eigene Befehle.
"use strict";

let botTab = "start",
  moduleQuery = "",
  // Die Module lassen sich gerade verschieben.
  arranging = false;
const recent = new Map();

function button(symbol, text, action, kind = "outline") {
  const el = document.createElement("button");
  el.type = "button";
  el.className = kind;
  el.innerHTML = symbol ? icon(symbol, 16) : "";
  el.append(text);
  el.onclick = action;
  return el;
}
function make(tag, kind = "", ...parts) {
  const el = document.createElement(tag);
  if (kind) el.className = kind;
  el.append(...parts);
  return el;
}
// „vor 3 Min.“ für Zeiten in Millisekunden.
function ago(at) {
  const seconds = Math.max(0, Math.round((Date.now() - at) / 1000));
  if (seconds < 60) return "gerade eben";
  if (seconds < 3600) return "vor " + Math.floor(seconds / 60) + " Min.";
  if (seconds < 86400) return "vor " + Math.floor(seconds / 3600) + " Std.";
  const days = Math.floor(seconds / 86400);
  return "vor " + days + (days === 1 ? " Tag" : " Tagen");
}
function lasting(since) {
  const seconds = Math.max(0, Math.floor(Date.now() / 1000 - since));
  if (seconds < 3600) return Math.max(1, Math.floor(seconds / 60)) + " Min.";
  if (seconds < 86400) return Math.floor(seconds / 3600) + " Std.";
  const days = Math.floor(seconds / 86400);
  return days + (days === 1 ? " Tag" : " Tage");
}

function renderBot(target, bot) {
  const running = !["error", "stopped"].includes(bot.status),
    draft = !bot.has_token,
    edits = may(bot, "edit"),
    owns = may(bot, "owner");
  const tabs = [["start", "Übersicht"], ["modules", "Module"], ...(edits ? [["log", "Protokoll"]] : [])];
  if (!tabs.some(([key]) => key === botTab)) botTab = "start";
  // Beim Neuzeichnen im Hintergrund bleibt der Fokus, wo er war.
  const place = bot.id + "/" + botTab,
    same = target.dataset.place === place && !!target.querySelector(".botBody"),
    focusable = "button,a,input,select,summary",
    at = same ? Array.from(target.querySelectorAll(focusable)).indexOf(document.activeElement) : -1,
    old = same ? target.querySelector(".botBody") : null;
  target.dataset.place = place;

  const head = make("div", "workspaceHeader");
  head.innerHTML = `<div class="identity"><div class="avatar">${icon("bot", 29)}</div><div><h1></h1><div class="botMeta"><span class="status ${bot.status}">${draft ? "Entwurf" : labels[bot.status]}</span><span class="botTag"></span></div></div></div><div class="tools"></div>`;
  head.querySelector("h1").textContent = bot.name;
  head.querySelector(".botTag").textContent = bot.username || "";
  showPicture(head.querySelector(".avatar"), bot.avatar, 29);
  const tools = head.querySelector(".tools");
  if (!draft && mayAdjust(bot) && bot.servers.length)
    tools.append(button("bolt", "Aktionen", () => openActions(bot), running ? "primary" : "outline"));
  if (edits) tools.append(button("sliders", "Verwalten", () => openWizard(null, bot)));
  if (draft ? owns : edits)
    tools.append(
      button(
        draft ? "plus" : running ? "stop" : "play",
        draft ? "Token hinzufügen" : running ? "Stoppen" : "Starten",
        () => (draft ? editToken(bot) : change(bot.id, running ? "stop" : "start")),
        running ? "outline" : "primary",
      ),
    );
  const error = make("p", "err", bot.error || "");
  // Frische Messwerte bauen die Seite neu. Derselbe Fehler wird dabei nicht noch einmal vorgelesen.
  if (target.dataset.error !== bot.id + (bot.error || "")) error.setAttribute("role", "alert");
  target.dataset.error = bot.id + (bot.error || "");
  const strip = make("div", "tabs");
  strip.setAttribute("role", "tablist");
  strip.setAttribute("aria-label", "Bereich des Bots");
  for (const [key, name] of tabs) {
    const tab = button("", name, () => showTab(key), "");
    tab.setAttribute("role", "tab");
    tab.dataset.tab = key;
    const trouble = key === "log" && bot.pulse?.trouble;
    if (trouble) {
      const badge = make("span", "badge", trouble > 99 ? "99+" : String(trouble));
      badge.title = trouble + (trouble === 1 ? " Warnung oder Fehler" : " Warnungen und Fehler");
      tab.append(badge);
    }
    strip.append(tab);
  }
  // Das Protokoll frischt sich selbst auf und behält Filter und Stelle.
  const keep = botTab === "log" && old;
  const body = keep || make("div", "botBody");
  target.replaceChildren(head, error, strip, body);
  tabsOf(strip, () => {});
  for (const tab of strip.children) {
    const on = tab.dataset.tab === botTab;
    tab.setAttribute("aria-selected", on);
    tab.tabIndex = on ? 0 : -1;
    tab.onclick = () => showTab(tab.dataset.tab);
  }
  if (!keep) ({ start: startPage, modules: modulePage, log: logPage })[botTab](body, bot);
  if (at >= 0) {
    const next = target.querySelectorAll(focusable)[at];
    next?.focus({ preventScroll: true });
    if (next?.type === "search") next.setSelectionRange(next.value.length, next.value.length);
  }
  if (pending.has(bot.id)) target.querySelectorAll("button:not([role=tab])").forEach((el) => (el.disabled = true));
}
function showTab(key) {
  botTab = key;
  renderWorkspace();
  $("#home [aria-selected=true]")?.focus({ preventScroll: true });
}
// Auch vom Benachrichtigungscenter aus immer das aktuelle Recht und den aktuellen Bot prüfen.
function openBmiWarnings(botId) {
  const bot = bots.find((entry) => entry.id === botId);
  if (!bot || !may(bot, "edit")) return message("Für dieses Protokoll fehlt dir die Freigabe.");
  botTab = "log";
  selectBot(botId);
  $("#home .logBar")?.dispatchEvent(new Event("show-warnings"));
}

// Übersicht
function panel(title, action, ...parts) {
  const line = make("div", "sectionLine", make("h3", "", title));
  if (action) line.append(action);
  return make("section", "workspacePanel", line, ...parts);
}
function startPage(body, bot) {
  const online = bot.status === "online",
    edits = may(bot, "edit");
  if (edits) {
    const setup = onboarding(bot);
    if (setup) body.append(setup);
  }
  if (bot.has_token && bot.pulse) body.append(tiles(bot));
  const main = make("div", "sidePanels"),
    side = make("div", "sidePanels"),
    servers = serverPanel(bot, online),
    // Wo es etwas zu tun gibt, steht es ganz oben.
    first = online && mayAdjust(bot) && bot.servers.some((server) => server.available);
  if (first) main.append(servers);
  if (mayAdjust(bot)) main.append(builder(bot));
  if (edits && bot.has_token) {
    const list = make("div", "recent");
    main.append(panel("Zuletzt passiert", button("", "Zum Protokoll", () => showTab("log"), "mapLink"), list));
    drawRecent(list, bot);
    loadRecent(bot, list);
  }
  if (!first) (main.children.length ? side : main).append(servers);
  side.append(shortcutsPanel(bot));
  body.append(make("div", "workspaceGrid", main, side));
}
function tiles(bot) {
  const { since, latency, commands, trouble } = bot.pulse,
    online = bot.status === "online",
    number = (n) => n.toLocaleString("de-DE");
  const all = [
    ["Server", online && bot.guilds != null ? number(bot.guilds) : "–"],
    ["Online seit", online && since ? lasting(since) : "–"],
    ["Laufzeit zu Discord", online && latency != null ? latency + " ms" : "–"],
    ["Befehle genutzt", number(commands)],
    ["Auffälligkeiten", number(trouble)],
  ];
  const row = make("dl", "pulse");
  for (const [name, value] of all) {
    const cell = make("div", name === "Auffälligkeiten" && trouble ? "loud" : "", make("dt", "", name), make("dd", "", value));
    if (name === "Befehle genutzt" || name === "Auffälligkeiten") cell.title = "Seit dem letzten Start des Programms";
    if (name === "Auffälligkeiten" && trouble && may(bot, "edit")) {
      const link = button("", value, () => openBmiWarnings(bot.id), "warningLink");
      link.setAttribute("aria-label", value + " Auffälligkeiten seit Programmstart. Warnungen und Fehler anzeigen");
      cell.querySelector("dd").replaceChildren(link);
    }
    row.append(cell);
  }
  return row;
}
function onboarding(bot) {
  const running = !["error", "stopped"].includes(bot.status),
    online = bot.status === "online",
    draft = !bot.has_token,
    linked = online && bot.servers.some((s) => s.available);
  const tasks = [
    ["Token hinterlegen", !draft && bot.status !== "error", () => editToken(bot), running || !may(bot, "owner")],
    ["Module auswählen", !!bot.modules.length, () => openWizard(null, bot)],
    ["Bot starten", online, () => change(bot.id, "start"), draft || running],
    ["Server verbinden", linked, () => showMap(bot.id), !online],
  ];
  // Wer den Bot nur gestoppt hat, muss nichts mehr einrichten.
  if (tasks.every((t) => t[1]) || (bot.status === "stopped" && !draft && bot.servers.length && bot.modules.length)) return null;
  if (["starting", "reconnecting"].includes(bot.status) && bot.servers.length) return null;
  const current = tasks.findIndex((t) => !t[1]),
    list = make("div", "tasks");
  for (const [i, [name, done, action, disabled]] of tasks.entries()) {
    const item = button("", "", action, "task" + (done ? " complete" : current === i ? " nextTask" : ""));
    item.innerHTML = `<span>${done ? icon("check", 13) : i + 1}</span>${name}${current === i && !disabled ? icon("arrow", 16) : ""}`;
    item.disabled = !!disabled;
    list.append(item);
  }
  const box = panel("Einrichtung", make("span", "", tasks.filter((t) => t[1]).length + " von " + tasks.length + " erledigt"), list);
  box.querySelector(".sectionLine").append(button("check", "Schritt für Schritt", () => openBmiSetup(bot)));
  box.classList.add("onboarding");
  return box;
}
function builder(bot) {
  const on = bot.modules.includes("custom"),
    grid = make("div", "blocks");
  for (const [part, symbol, title, text] of [
    ["commands", "custom", "Eigene Befehle", "/regeln, /info oder /meldung mit deinem Text"],
    ["replies", "mail", "Antworten", "Der Bot reagiert auf Wörter im Chat"],
    ["flows", "arrow", "Abläufe", "Wenn etwas passiert, tut der Bot etwas"],
    ["planned", "events", "Geplant", "Nachrichten zur festen Zeit"],
  ]) {
    const tile = button("", "", () => (on ? openBuilder(bot, part) : lesson(bot, "custom")), "block");
    tile.innerHTML = icon(symbol, 20);
    tile.append(make("strong", "", title), make("small", "", text));
    grid.append(tile);
  }
  const box = panel("Baukasten", null, grid);
  if (!on) {
    const line = make("p", "blockNote", "Dafür muss das Modul „Eigene Befehle“ an sein.");
    if (may(bot, "edit")) line.append(" ", button("", "Einschalten", () => openWizard("custom", bot), "text"));
    box.append(line);
  }
  return box;
}
function openBuilder(bot, part) {
  customPart = part;
  openSettings(bot, "custom");
}
function serverPanel(bot, online) {
  const rows = make("div", "serverRows");
  if (!bot.servers.length) {
    rows.innerHTML = icon("server", 19);
    rows.append(
      make(
        "p",
        "",
        online
          ? "Noch kein Server verbunden. Lade den Bot über die Bot-Map ein."
          : "Nach dem Start siehst du hier die verbundenen Server.",
      ),
    );
  } else rows.classList.add("populated");
  // Bei wenigen Servern stehen die Aktionen gleich dabei, sonst je Zeile zwei Knöpfe.
  const roomy = bot.servers.length <= 3;
  rows.classList.toggle("roomy", roomy);
  for (const server of bot.servers) {
    const live = online && server.available,
      name = server.name || server.id,
      entry = button("", name, () => showMap("", server.id), "status " + (live ? "online" : "stopped"));
    entry.title = live ? "Verbunden" : "Zuletzt bekannt";
    entry.disabled = !!me.guest;
    const row = make("div", "serverRow", entry);
    rows.append(row);
    if (!live || !mayAdjust(bot)) continue;
    const act = button("bolt", "Aktionen", () => openActions(bot, server.id));
    act.setAttribute("aria-label", "Aktionen auf " + name);
    const music = bot.modules.includes("music") && button("music", "Musik steuern", () => openPlayer(bot, server.id));
    if (music) music.setAttribute("aria-label", "Musik auf " + name + " steuern");
    if (!roomy) {
      row.append(...[music, act].filter(Boolean));
      continue;
    }
    if (music) row.append(music);
    rows.append(make("div", "quickKeys", ...actionKeys(bot, server.id)));
  }
  const link = button("network", "Bot-Map", () => showMap(bot.id), "mapLink");
  return panel("Discord-Server", me.guest ? null : link, rows);
}
function shortcutsPanel(bot) {
  const list = make("div", "quick"),
    edits = may(bot, "edit"),
    trouble = botTrouble(bot);
  for (const [allowed, symbol, name, text, action, kind = ""] of [
    [mayAdjust(bot), "bolt", "Aktionen", "Nachrichten, Umfragen, Spiele und Moderation auf Knopfdruck", () => openActions(bot)],
    [edits, "user", "Profil & Status", "Name, Bild und was der Bot gerade tut", () => openPersona(bot)],
    [may(bot, "owner"), "youtube", "YouTube-Anmeldung", trouble ? "YouTube nimmt sie nicht mehr an. Lade neue Cookies hoch." : "Musikquellen für diesen Bot oder einzelne Server verwalten", () => openMusicSources(bot.id), trouble ? " trouble" : ""],
    [may(bot, "owner"), "welcome", "Freigeben", "Wer den Bot mit verwalten darf", () => openShare(bot)],
    [!me.guest, "pulse", "Verfügbarkeit", "Ausfälle, Statusseite und Warnungen", () => openUptime(bot)],
    [mayAdjust(bot), "shield", "Datenschutz", "Löschfristen und Daten eines Mitglieds", () => openSettings(bot, "privacy")],
  ]) {
    if (!allowed) continue;
    const row = button("", "", action, "quickRow" + kind);
    row.innerHTML = icon(symbol, 18) + "<span><strong></strong><small></small></span>" + icon("chevron", 14);
    row.querySelector("strong").textContent = name;
    row.querySelector("small").textContent = text;
    list.append(row);
  }
  return panel("Mehr zum Bot", null, list);
}

// Module
function modulePage(body, bot) {
  const edits = may(bot, "edit"),
    bar = make("div", "moduleBar"),
    search = document.createElement("input"),
    find = make("label", "search");
  Object.assign(search, { type: "search", value: moduleQuery, placeholder: "Modul oder Funktion suchen …" });
  search.setAttribute("aria-label", "Module durchsuchen");
  find.innerHTML = icon("search", 18);
  find.append(search);
  const count = make("span", "", bot.modules.length + " von " + moduleKeys.length + " an");
  bar.append(find, count);
  if (arranging) return arrangeModules(body);
  if (!me.guest) bar.append(button("move", "Anordnen", () => arrange(true)));
  if (edits) bar.append(button("sliders", "Module auswählen", () => openWizard(null, bot)));
  const list = make("div", "moduleRows workspacePanel"),
    none = make("p", "hint", "Dazu gibt es kein Modul.");
  body.append(bar, list, none);
  const draw = () => {
    moduleQuery = search.value;
    const wanted = moduleQuery.trim().toLowerCase(),
      hit = (key) => [...presets[key], commands[key] || ""].join(" ").toLowerCase().includes(wanted);
    list.replaceChildren();
    for (const area of myAreas()) {
      const shown = area.modules.filter((key) => !wanted || hit(key));
      if (!shown.length) continue;
      const box = areaBox(area),
        active = area.modules.filter((key) => bot.modules.includes(key)).length;
      box.open = !!wanted || openAreas.has(area.key);
      box.ontoggle = () => {
        if (!moduleQuery.trim()) box.open ? openAreas.add(area.key) : openAreas.delete(area.key);
      };
      box.querySelector(".areaCount").textContent = active + " von " + area.modules.length + " an";
      box.append(...shown.map((key) => moduleRow(bot, key, edits)));
      list.append(box);
    }
    list.hidden = !list.children.length;
    none.hidden = !list.hidden;
  };
  search.oninput = draw;
  draw();
}
function arrange(on) {
  arranging = on;
  renderWorkspace();
  $("#home .moduleBar button")?.focus({ preventScroll: true });
}
// Bereiche und Module an eine eigene Stelle ziehen. Das gilt nur für dieses Konto.
function arrangeModules(body) {
  const list = make("div", "moduleRows arranging"),
    reset = button("", "Zurücksetzen", async () => {
      await keep(null);
      renderWorkspace();
    });
  const keep = async (value) => {
    try {
      const saved = await saveTaste("modules", value);
      if (!saved) delete me.tastes.modules;
      reset.disabled = !saved;
    } catch (e) {
      message(e.message);
    }
  };
  reset.disabled = !me.tastes?.modules;
  const grip = (name) => {
    const el = button("move", "", () => {}, "icon sortGrip");
    el.setAttribute("aria-label", name + " verschieben, mit den Pfeiltasten");
    return el;
  };
  for (const area of myAreas()) {
    const head = make("div", "sortHead", grip(area.name)),
      rows = make("div", "sortList");
    head.insertAdjacentHTML("beforeend", icon(area.symbol, 20));
    head.append(make("strong", "", area.name));
    for (const key of area.modules) {
      const row = make("div", "sortRow sortGrip");
      row.dataset.key = key;
      row.tabIndex = 0;
      row.setAttribute("role", "button");
      row.setAttribute("aria-label", presets[key][0] + " verschieben, mit den Pfeiltasten");
      row.innerHTML = icon("move", 16) + icon(key, 18);
      row.append(make("strong", "", presets[key][0]));
      rows.append(row);
    }
    const box = make("section", "sortArea", head, rows);
    box.dataset.area = area.key;
    list.append(box);
  }
  const done = () => keep([...list.querySelectorAll(".sortArea")].map((box) => ({ area: box.dataset.area, modules: [...box.querySelectorAll(".sortRow")].map((row) => row.dataset.key) })));
  sortable(list, ".sortList", ".sortRow", ".sortRow", done);
  sortable(list, ".moduleRows", ".sortArea", ".sortHead", done);
  body.append(
    make("div", "moduleBar", make("p", "hint", "Zieh Module und ganze Bereiche dorthin, wo du sie haben willst. Das gilt nur für dich, auch auf der Bot-Map."), reset, button("check", "Fertig", () => arrange(false), "primary")),
    list,
  );
}
function moduleRow(bot, key, edits) {
  const on = bot.modules.includes(key),
    form = mayAdjust(bot) && on && adjustable.includes(key),
    row = button("", "", () => (form ? openSettings(bot, key) : lesson(bot, key)), "moduleRow");
  row.innerHTML = `${icon(key, 18)}<span class="moduleName"><strong></strong><small></small></span><span class="rowAction">${form ? "Einstellen" : on || !edits ? "Anleitung" : "Einrichten"}</span><span class="moduleState ${on ? "enabled" : ""}">${on ? "Aktiv" : "Aus"}</span>${icon("chevron", 14)}`;
  row.querySelector("strong").textContent = presets[key][0];
  row.querySelector("small").textContent = presets[key][1];
  return row;
}

// Protokoll
const logLevels = { debug: "Detail", info: "Info", warn: "Warnung", error: "Fehler" },
  logOrder = Object.keys(logLevels);
const areaNames = (key) => presets[key]?.[0] || "Bot";
async function loadRecent(bot, list) {
  try {
    const { entries } = await request("/" + bot.id + "/log");
    recent.set(bot.id, entries);
  } catch {
    if (list.isConnected && !recent.has(bot.id)) list.replaceChildren(make("p", "hint", "Die letzten Einträge ließen sich nicht laden. Öffne das Protokoll, um es noch einmal zu versuchen."));
    return;
  }
  if (list.isConnected) drawRecent(list, bot);
}
function drawRecent(list, bot) {
  const entries = (recent.get(bot.id) || []).filter((e) => e.level !== "debug").slice(0, 6);
  list.replaceChildren(...entries.map((entry) => logRow(entry, bot, true)));
  if (!entries.length)
    list.append(recent.has(bot.id) ? make("p", "hint", "In den letzten 7 Tagen ist nichts passiert.") : skeleton("Einträge werden geladen …"));
}
function serverName(bot, id) {
  return bot.servers.find((s) => s.id === id)?.name || "Server " + id;
}
function logRow(entry, bot, short) {
  const time = make("time", "", short ? ago(entry.at) : new Date(entry.at).toLocaleTimeString("de-DE")),
    level = make("span", "level", logLevels[entry.level]),
    text = make("span", "logText", entry.text);
  time.title = new Date(entry.at).toLocaleString("de-DE");
  time.dateTime = new Date(entry.at).toISOString();
  const notes = [
    entry.area ? areaNames(entry.area) : "",
    entry.server && bot ? serverName(bot, entry.server) : "",
    entry.times > 1 ? entry.times + "-mal" : "",
    entry.took != null ? entry.took + " ms" : "",
  ].filter(Boolean);
  const row = make("div", "logRow " + entry.level, time, level, text);
  if (notes.length) row.append(make("small", "", notes.join(" · ")));
  return row;
}
function logLine(entry, bot) {
  return [
    new Date(entry.at).toISOString(),
    entry.level.toUpperCase().padEnd(5),
    entry.area || "bot",
    entry.server && bot ? "[" + serverName(bot, entry.server) + "]" : "",
    entry.text,
    entry.times > 1 ? "(" + entry.times + "x)" : "",
    entry.took != null ? "(" + entry.took + " ms)" : "",
  ]
    .filter(Boolean)
    .join(" ");
}
function save(name, text) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}
async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    message("Kopiert.");
  } catch {
    message("Der Browser erlaubt das Kopieren nicht. Markiere den Text und kopiere ihn selbst.");
  }
}
// Zeilen je Tag, das Neueste oben. `open` merkt sich aufgeklappte Einträge.
function logList(target, entries, bot, empty, open) {
  const rows = [];
  let day = "";
  for (const entry of entries) {
    const at = new Date(entry.at).toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long" });
    if (at !== day) rows.push(make("h4", "", (day = at)));
    rows.push(open ? openRow(entry, open.row ? bots.find((other) => other.id === entry.bot) : bot, open) : logRow(entry, bot));
  }
  target.replaceChildren(...(rows.length ? rows : [make("p", "hint", empty)]));
}
// Ein Klick auf die Zeile zeigt alles, was zu dem Eintrag bekannt ist.
function openRow(entry, bot, { ids, only, row = logRow }) {
  const box = document.createElement("details"),
    line = make("summary", "", row(entry, bot));
  box.className = "logEntry";
  box.append(line);
  const fill = () => {
    if (!box.open || box.children.length > 1) return;
    const facts = [
      ["Zeitpunkt", new Date(entry.at).toLocaleString("de-DE", { dateStyle: "full", timeStyle: "medium" })],
      ["Modul", areaNames(entry.area)],
      entry.server && bot && ["Server", serverName(bot, entry.server) + " (" + entry.server + ")"],
      entry.times > 1 && ["Wiederholt", entry.times + "-mal, zuletzt zu dieser Zeit"],
      entry.took != null && ["Dauer", entry.took + " ms"],
    ].filter(Boolean);
    const list = make("dl", "", ...facts.map(([name, value]) => make("div", "", make("dt", "", name), make("dd", "", value)))),
      tools = make("div", "logTools", button("rules", "Kopieren", () => copyText(logLine(entry, bot))));
    if (entry.area) tools.append(button("search", "Nur " + areaNames(entry.area), () => only(entry)));
    if (row !== logRow && bot)
      tools.append(
        button("bot", "Protokoll von " + bot.name, () => {
          botTab = "log";
          selectBot(bot.id);
        }),
      );
    box.append(make("div", "logMore", list, tools));
  };
  box.open = ids.has(entry.id);
  fill();
  box.ontoggle = () => {
    if (box.open) ids.add(entry.id);
    else ids.delete(entry.id);
    fill();
  };
  return box;
}
// Wie viel wann passiert ist. Ein Klick auf einen Balken zeigt nur diese Zeit.
function logChart(pick) {
  const plot = make("div", "bars"),
    from = make("span"),
    legend = make("div", "legend");
  for (const [kind, name] of [["error", "Fehler"], ["warn", "Warnungen"], ["calm", "Übrige"]]) legend.append(make("span", kind, name));
  const root = make("div", "logChart", legend, plot, make("div", "times", from, make("span", "", "jetzt")));
  root.show = (entries, start, end, slot) => {
    const count = Math.max(1, Math.round((end - start) / slot)),
      slots = Array.from({ length: count }, () => ({ error: 0, warn: 0, calm: 0 }));
    for (const entry of entries) {
      const at = Math.floor((entry.at - start) / slot);
      if (slots[at]) slots[at][["error", "warn"].includes(entry.level) ? entry.level : "calm"] += 1;
    }
    const most = Math.max(1, ...slots.map((s) => s.error + s.warn + s.calm)),
      format = slot < 3600000 * 2 ? { hour: "2-digit", minute: "2-digit" } : { weekday: "short", day: "numeric", month: "numeric", hour: "2-digit", minute: "2-digit" };
    from.textContent = new Date(start).toLocaleString("de-DE", format);
    const focused = Array.from(plot.children).indexOf(document.activeElement);
    plot.replaceChildren(
      ...slots.map((found, at) => {
        const total = found.error + found.warn + found.calm,
          since = start + at * slot,
          time = [since, since + slot].map((t) => new Date(t).toLocaleString("de-DE", format)).join(" bis "),
          text = [
            found.error && found.error + " Fehler",
            found.warn && found.warn + (found.warn === 1 ? " Warnung" : " Warnungen"),
            found.calm && found.calm + " übrige",
          ].filter(Boolean).join(", ") || "Nichts",
          bar = button("", "", () => pick([since, since + slot]), "slot");
        bar.setAttribute("aria-label", time + ": " + text);
        bar.disabled = !total;
        for (const kind of ["calm", "warn", "error"]) {
          if (!found[kind]) continue;
          const part = make("i", kind);
          part.style.height = (found[kind] / most) * 100 + "%";
          bar.prepend(part);
        }
        const tip = () => {
          const box = bar.getBoundingClientRect();
          showTip(box.left + box.width / 2, box.top, text, time);
        };
        bar.onpointerenter = bar.onfocus = tip;
        bar.onpointerleave = bar.onblur = hideTip;
        return bar;
      }),
    );
    if (focused >= 0) plot.children[focused]?.focus({ preventScroll: true });
  };
  return root;
}
function logPage(body, bot) {
  const path = "/" + bot.id + "/log";
  let entries = [],
    detailed = null,
    timer;
  const now = () => bots.find((b) => b.id === bot.id) || bot;

  // Bot prüfen
  const findings = make("div", "findings"),
    start = button("shield", "Bot prüfen", check, "primary");
  findings.setAttribute("role", "status");
  async function check() {
    start.disabled = true;
    findings.replaceChildren(make("p", "hint", "Der Bot fragt Discord ab. Das dauert ein paar Sekunden …"));
    try {
      const all = await request("/" + bot.id + "/check", "POST", undefined, "/api/bots", 60000);
      const order = ["bad", "note", "good"];
      all.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
      const bad = all.filter((f) => f.state !== "good").length;
      findings.replaceChildren(
        make("p", "result", !bad ? "Alles in Ordnung." : bad === 1 ? "Eine Sache fällt auf." : bad + " Dinge fallen auf."),
        ...all.map((f) => finding(f, now())),
      );
    } catch (e) {
      findings.replaceChildren(make("p", "err", e.message));
    } finally {
      start.disabled = false;
    }
  }
  const intro = make("p", "hint", "Prüft Token, Verbindung, Berechtigungen, Befehle und deine Bausteine auf jedem Server und sagt, was hilft.");
  body.append(panel("Funktioniert etwas nicht?", start, intro, findings));

  // Aufzeichnung
  const level = choose("", [["Alles", "debug"], ["Ohne Details", "info"], ["Warnungen und Fehler", "warn"], ["Nur Fehler", "error"]], "debug"),
    area = document.createElement("select"),
    server = document.createElement("select"),
    search = document.createElement("input"),
    find = make("label", "search"),
    list = make("div", "logList"),
    record = button("pulse", "", toggle),
    state = make("p", "hint"),
    span = choose("", [["Letzte 7 Tage", 168], ["Letzte 24 Stunden", 24], ["Letzte Stunde", 1]], 168),
    reset = button("x", "", () => ((slot = null), draw()), "text"),
    opened = {
      ids: new Set(),
      only: (entry) => {
        area.value = entry.area;
        draw();
      },
    };
  let slot = null;
  const chart = logChart((range) => {
    slot = slot && slot[0] === range[0] ? null : range;
    draw();
  });
  named(span, "Zeitraum");
  Object.assign(search, { type: "search", placeholder: "Suchen …" });
  search.setAttribute("aria-label", "Protokoll durchsuchen");
  find.innerHTML = icon("search", 18);
  find.append(search);
  named(level, "Wichtigkeit");
  named(area, "Modul");
  named(server, "Server");
  // Volle Stunden, damit die Balken nicht bei jedem Neuzeichnen wandern.
  const width = () => ({ 168: 4 * 3600000, 24: 3600000, 1: 300000 })[span.value],
    end = () => Math.ceil(Date.now() / width()) * width(),
    begin = () => end() - span.value * 3600000;
  const shown = (all) => {
    const wanted = search.value.trim().toLowerCase(),
      [from, to] = (!all && slot) || [begin(), Infinity];
    return entries.filter(
      (e) =>
        e.at >= from &&
        e.at < to &&
        logOrder.indexOf(e.level) >= logOrder.indexOf(level.value) &&
        (!area.value || (e.area || "-") === area.value) &&
        (!server.value || e.server === server.value) &&
        (!wanted || (e.text + " " + areaNames(e.area)).toLowerCase().includes(wanted)),
    );
  };
  // Nur was vorkommt, steht zur Auswahl. Die aktuelle Wahl bleibt.
  const options = (select, all, none, name) => {
    const value = select.value,
      keys = [...new Set([...all, ...(value ? [value] : [])])];
    const known = Array.from(select.options, (o) => o.value).join();
    if (known === ["", ...keys].join()) return;
    select.replaceChildren(new Option(none, ""), ...keys.map((key) => new Option(name(key), key)));
    select.value = value;
  };
  const draw = () => {
    options(area, entries.map((e) => e.area || "-"), "Alle Module", (key) => areaNames(key));
    options(server, entries.map((e) => e.server).filter(Boolean), "Alle Server", (key) => serverName(now(), key));
    server.hidden = server.options.length < 2;
    const all = shown(true);
    chart.hidden = !entries.length;
    chart.show(all, begin(), end(), width());
    reset.hidden = !slot;
    if (slot) {
      const time = (at) => new Date(at).toLocaleString("de-DE", { weekday: "short", hour: "2-digit", minute: "2-digit" });
      reset.lastChild.textContent = time(slot[0]) + " bis " + time(slot[1]);
      reset.setAttribute("aria-label", "Auswahl aufheben: " + reset.lastChild.textContent);
    }
    if (recent.has(bot.id)) logList(list, shown(), now(), entries.length ? "Dazu gibt es keine Einträge. Ändere die Filter oder den Zeitraum." : "Noch nichts aufgezeichnet.", opened);
    else if (!list.children.length) list.append(skeleton("Einträge werden geladen …", 4));
    const on = detailed && detailed * 1000 > Date.now();
    record.lastChild.textContent = on ? "Aufzeichnung beenden" : "Ausführlich aufzeichnen";
    record.classList.toggle("active", !!on);
    state.textContent = on
      ? "Bis " + new Date(detailed * 1000).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" }) + " Uhr steht hier auch, welche Abläufe liefen, wie lange etwas dauerte und was Discord genau geantwortet hat."
      : "Bleibt bis zu 7 Tage, auch über einen Neustart hinweg. Nachrichten und Namen von Mitgliedern stehen nicht darin.";
  };
  const take = (view) => {
    ({ entries, detailed } = view);
    recent.set(bot.id, entries);
    draw();
  };

  async function toggle() {
    const on = detailed && detailed * 1000 > Date.now();
    try {
      take(await request(path, "PUT", { minutes: on ? 0 : 30 }));
    } catch (e) {
      message(e.message);
    }
  }
  async function load() {
    clearTimeout(timer);
    if (!body.isConnected) return;
    if (!document.hidden && !$("#home").hidden && !document.querySelector("dialog[open]")) {
      try {
        const view = await request(path);
        // Wer gerade Text markiert, verliert die Auswahl nicht.
        if (!getSelection().toString()) take(view);
      } catch {
        // Ob der Server fehlt, sagt schon die Leiste oben.
      }
    }
    timer = setTimeout(load, 4000);
  }
  level.onchange = area.onchange = server.onchange = search.oninput = draw;
  span.onchange = () => {
    slot = null;
    draw();
  };
  const text = () => shown().map((e) => logLine(e, now())).join("\n") + "\n";
  const box = panel(
    "Protokoll",
    record,
    make("div", "logBar", find, span, level, area, server),
    state,
    chart,
    reset,
    list,
    make(
      "div",
      "logTools",
      button("rules", "Kopieren", () => copyText(text())),
      button("down", "Herunterladen", () => save("protokoll-" + new Date().toISOString().slice(0, 10) + ".txt", text())),
      button("trash", "Leeren", () =>
        ask("Protokoll leeren?", "Alle Einträge dieses Bots verschwinden.", "Leeren", async () => {
          try {
            await request(path, "DELETE");
            take(await request(path));
          } catch (e) {
            message(e.message);
          }
        }),
      ),
    ),
  );
  body.append(box);
  box.querySelector(".logBar").addEventListener("show-warnings", () => {
    slot = null;
    span.value = "168";
    level.value = "warn";
    area.value = server.value = search.value = "";
    draw();
    level.focus();
  });
  entries = recent.get(bot.id) || [];
  draw();
  queueMicrotask(load);
}
function finding({ state, title, text, help }, bot) {
  const row = make("div", "finding " + state);
  row.innerHTML = icon({ good: "check", note: "help", bad: "x" }[state], 17);
  row.append(make("div", "", make("strong", "", title), make("p", "", text)));
  const owner = may(bot, "owner");
  const [label, action] =
    {
      token: owner && ["Token ändern", () => editToken(bot)],
      ai: owner && ["Schlüssel hinterlegen", () => editKey(bot)],
      start: ["Starten", () => change(bot.id, "start")],
      restart: ["Neu starten", () => restart(bot)],
      map: ["Zur Bot-Map", () => showMap(bot.id)],
      portal: ["Developer Portal", () => window.open("https://discord.com/developers/applications", "_blank", "noopener")],
    }[help] || [];
  if (label) row.append(button("", label, action));
  return row;
}
async function restart(bot) {
  await change(bot.id, "stop");
  await change(bot.id, "start");
}
// Aktivität: was bei allen Bots, im Programm und in diesem Tab passiert ist, zum Filtern.
const activity = { entries: [], tab: [], off: new Set(["debug"]), slot: null, most: 100, opened: new Set(), number: 0 };
const activityFields = ["Query", "Span", "Bot", "Area", "Server"].map((name) => $("#activity" + name));
function log(text) {
  activity.tab.unshift({ id: "tab" + ++activity.number, at: Date.now(), level: "info", text, bot: "tab", times: 1 });
  activity.tab.length = Math.min(activity.tab.length, 200);
}
const sourceName = (key) => (key === "tab" ? "Dieser Browser" : key ? bots.find((bot) => bot.id === key)?.name || "Bot" : "Programm");
async function loadActivity() {
  const [all, program] = await Promise.all([
    api("/activity").catch((e) => {
      activity.error = e.message;
      return null;
    }),
    me?.admin ? api("/log").catch(() => []) : [],
  ]);
  if (all) activity.error = "";
  const old = activity.entries.filter((entry) => entry.bot && entry.bot !== "tab");
  // Jeder Bot zählt für sich, erst zusammen mit ihm ist eine Nummer eindeutig.
  const own = (entry) => (typeof entry.id === "number" ? { ...entry, id: entry.bot + ":" + entry.id } : entry);
  activity.entries = [...(all?.map(own) || old), ...program.map((entry) => own({ ...entry, bot: "" })), ...activity.tab].sort((a, b) => b.at - a.at);
  // Wer gerade Text markiert, verliert die Auswahl nicht.
  if (!getSelection().toString()) drawActivity();
}
const activityChart = logChart((range) => {
  activity.slot = activity.slot?.[0] === range[0] ? null : range;
  drawActivity();
});
$("#activityChart").append(activityChart);
function drawActivity() {
  const [query, span, bot, area, server] = activityFields.map((field) => field.value),
    wanted = query.toLowerCase().trim().split(/\s+/).filter(Boolean),
    width = { 168: 4 * 3600000, 24: 1800000, 1: 120000 }[span],
    end = Math.ceil(Date.now() / width) * width,
    begin = end - span * 3600000,
    [from, to] = activity.slot || [begin, Infinity],
    fits = (entry) => {
      if (entry.at < begin || (area && (entry.area || "-") !== area) || (server && entry.server !== server)) return false;
      if (bot && (entry.bot || "-") !== bot) return false;
      const text = (entry.text + " " + sourceName(entry.bot) + " " + areaNames(entry.area)).toLowerCase();
      return wanted.every((word) => text.includes(word));
    };
  const all = activity.entries,
    found = all.filter(fits),
    leveled = found.filter((entry) => !activity.off.has(entry.level)),
    shown = leveled.filter((entry) => entry.at >= from && entry.at < to);
  // Nur was vorkommt, steht zur Auswahl.
  const offer = (field, keys, none, name) => {
    const names = [...new Set([...keys, ...(field.value ? [field.value] : [])])].map((key) => [key, name(key)]).sort((a, b) => a[1].localeCompare(b[1]));
    fillFilter(field, none, names, field.value);
  };
  offer($("#activityBot"), all.map((entry) => entry.bot || "-"), "Alle Quellen", (key) => sourceName(key === "-" ? "" : key));
  offer($("#activityArea"), all.map((entry) => entry.area || "-"), "Alle Module", (key) => (key === "-" ? "Allgemein" : areaNames(key)));
  const place = (id) => bots.flatMap((other) => other.servers).find((other) => other.id === id)?.name || "Server " + id;
  offer($("#activityServer"), all.map((entry) => entry.server).filter(Boolean), "Alle Server", place);
  $("#activityServer").hidden = $("#activityServer").options.length < 2;
  const levels = $("#activityLevels"),
    held = levels.contains(document.activeElement) && document.activeElement.dataset.level;
  levels.replaceChildren(
    ...[...logOrder].reverse().map((level) => {
      const on = !activity.off.has(level),
        el = button("", { error: "Fehler", warn: "Warnungen", info: "Infos", debug: "Details" }[level], () => {
          on ? activity.off.add(level) : activity.off.delete(level);
          drawActivity();
        }, "levelChip " + level);
      el.append(make("b", "", String(found.filter((entry) => entry.level === level).length)));
      el.dataset.level = level;
      el.setAttribute("aria-pressed", on);
      return el;
    }),
  );
  if (held) levels.querySelector(`[data-level="${held}"]`).focus({ preventScroll: true });
  if (activity.slot) {
    const time = activity.slot.map((at) => new Date(at).toLocaleString("de-DE", { weekday: "short", hour: "2-digit", minute: "2-digit" })).join(" bis ");
    levels.append(button("x", time, () => ((activity.slot = null), drawActivity()), "text"));
  }
  $("#activityReset").hidden = !(query || bot || area || server || activity.slot || activity.off.size !== 1 || !activity.off.has("debug"));
  activityChart.show(leveled, begin, end, width);
  activity.shown = shown;
  const list = $("#activityList"),
    at = [...list.querySelectorAll("summary,button")].indexOf(document.activeElement),
    more = shown.length > activity.most && button("", "Weitere " + Math.min(100, shown.length - activity.most) + " von " + shown.length + " anzeigen", () => ((activity.most += 100), drawActivity()), "outline more");
  logList(list, shown.slice(0, activity.most), null, activity.error || (all.length ? "Dazu gibt es keine Einträge. Ändere die Filter oder den Zeitraum." : "Hier ist noch nichts passiert."), {
    ids: activity.opened,
    only: (entry) => {
      $("#activityArea").value = entry.area;
      drawActivity();
    },
    row: activityRow,
  });
  if (more) list.append(more);
  if (at >= 0) list.querySelectorAll("summary,button")[at]?.focus({ preventScroll: true });
}
function activityRow(entry) {
  const row = logRow(entry, bots.find((bot) => bot.id === entry.bot)),
    from = make("span", "logFrom", sourceName(entry.bot));
  row.querySelector(".logText").after(from);
  return row;
}
for (const field of activityFields)
  field[field.type === "search" ? "oninput" : "onchange"] = () => {
    activity.most = 100;
    if (field.id === "activitySpan") activity.slot = null;
    drawActivity();
  };
$("#activityReset").onclick = () => {
  for (const field of activityFields) if (field.id !== "activitySpan") field.value = "";
  activity.off = new Set(["debug"]);
  activity.slot = null;
  drawActivity();
  $("#activityQuery").focus();
};
$("#activitySave").onclick = () => {
  const lines = (activity.shown || []).map((entry) => "[" + sourceName(entry.bot) + "] " + logLine(entry, bots.find((bot) => bot.id === entry.bot)));
  save("aktivitaet-" + new Date().toISOString().slice(0, 10) + ".txt", lines.join("\n") + "\n");
};
setInterval(() => document.hidden || $("#activity").hidden || document.querySelector("dialog[open]") || loadActivity(), 10000);

// Baukasten: eigene Befehle, Antworten, Abläufe, geplante und feste Nachrichten
let customPart = "commands";
const placeholders = {
  "{user}": "Wer den Befehl nutzt oder geschrieben hat, als Erwähnung",
  "{name}": "Dessen Name, ohne Erwähnung",
  "{server}": "Name des Servers",
  "{mitglieder}": "Zahl der Mitglieder",
  "{kanal}": "Der Kanal",
  "{text}": "Der eingegebene Text oder die Nachricht",
  "{mitglied}": "Das ausgesuchte Mitglied, nur bei Befehlen",
  "{anzahl}": "Wie oft der Befehl schon lief, nur bei Befehlen",
  "{datum}": "Heutiges Datum",
  "{uhrzeit}": "Uhrzeit",
  "{zahl:1-6}": "Zufällige Zahl",
  "{zufall:a|b|c}": "Eines davon, zufällig",
};
// Wie es ungefähr aussehen wird. Zufall zeigt immer das Erste.
function sample(text) {
  const now = new Date(),
    server = settingsServer.selectedOptions[0]?.textContent || "Server";
  const values = {
    user: "@Alex",
    name: "Alex",
    server,
    mitglieder: "128",
    members: "128",
    kanal: "#allgemein",
    channel: "#allgemein",
    text: "Beispieltext",
    mitglied: "@Robin",
    member: "@Robin",
    anzahl: "42",
    count: "42",
    datum: now.toLocaleDateString("de-DE", { day: "2-digit", month: "2-digit", year: "numeric" }),
    uhrzeit: now.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" }),
  };
  values.date = values.datum;
  values.time = values.uhrzeit;
  return text
    .replace(/\{(\w+)\}/g, (all, key) => (Object.hasOwn(values, key) ? values[key] : all))
    .replace(/\{(?:zahl|number):\s*(\d+)-\d+\}/g, "$1")
    .replace(/\{(?:zufall|random):([^{}|]*)[^{}]*\}/g, "$1");
}
function moreBox(title, open, ...parts) {
  const box = make("details", "moreBox", make("summary", "", title), ...parts);
  box.open = !!open;
  return box;
}
// Mehrere Rollen oder Kanäle.
function pickMany(kind, chosen, add, name) {
  const all = new Set(chosen || []),
    chips = make("div", "chips"),
    box = make("div", "many", chips);
  const draw = () => {
    const select = named(pick("", kind, "", add), name),
      names = new Map(Array.from(select.options, (o) => [o.value, o.textContent]));
    for (const option of Array.from(select.options)) if (all.has(option.value)) option.remove();
    select.onchange = () => {
      all.add(select.value);
      draw();
      box.querySelector("select").focus();
    };
    chips.replaceChildren(
      ...Array.from(all, (value) => {
        const chip = button("x", names.get(value) || (kind === "channel" ? "Gelöschter Kanal" : "Gelöschte Rolle"), () => {
          all.delete(value);
          draw();
          box.querySelector("select").focus();
        }, "chip");
        chip.title = "Entfernen";
        return chip;
      }),
    );
    box.replaceChildren(chips, select);
    chips.hidden = !all.size;
  };
  draw();
  return [box, () => Array.from(all)];
}
const pauses = [
  ["Keine", 0],
  ["5 Sekunden", 5],
  ["30 Sekunden", 30],
  ["1 Minute", 60],
  ["5 Minuten", 300],
  ["15 Minuten", 900],
  ["1 Stunde", 3600],
  ["6 Stunden", 21600],
  ["1 Tag", 86400],
];
function pauseBox(value = 0) {
  const known = pauses.some(([, seconds]) => seconds === value);
  return choose("", known ? pauses : [...pauses, [value + " Sekunden", value]], value);
}
// Eine Nachricht mit Platzhaltern, Gestaltung, Schaltflächen und Vorschau.
function draftBox(item, label, optional) {
  const text = textBox("", item?.text ?? "", 2000, 3),
    title = lineBox("", item?.title ?? "", 200, "Ohne Überschrift"),
    colour = document.createElement("input"),
    image = lineBox("", item?.image ?? "", 500, "https://…"),
    footer = lineBox("", item?.footer ?? "", 200, "Klein unter dem Text"),
    preview = make("div", "preview");
  const plain = !item?.colour;
  Object.assign(colour, { type: "color", value: item?.colour || "#5865f2" });
  const coloured = tick("", "Eigene Farbe", !plain);
  coloured.append(colour);
  const paint = () => (colour.hidden = !coloured.firstChild.checked);
  paint();

  const chips = make("div", "chips");
  for (const [mark, about] of Object.entries(placeholders)) {
    const chip = button("", mark, () => {
      text.setRangeText(mark, text.selectionStart, text.selectionEnd, "end");
      text.focus();
      draw();
    }, "chip");
    chip.title = about;
    chips.append(chip);
  }
  const links = lines(
    "Schaltflächen mit Link",
    item?.links || [],
    (link) => [
      named(lineBox("", link?.label ?? "", 80, "Beschriftung"), "Beschriftung"),
      named(lineBox("", link?.url ?? "", 500, "https://…"), "Link"),
    ],
    "Schaltfläche",
    "line link",
  );
  const value = () => ({
    text: text.value.trim(),
    title: title.value.trim(),
    colour: coloured.firstChild.checked ? colour.value : "",
    image: image.value.trim(),
    footer: footer.value.trim(),
    links: Array.from(links.querySelectorAll(".link"), (row) => {
      const [name, url] = row.querySelectorAll("input");
      return { label: name.value.trim(), url: url.value.trim() };
    }).filter((link) => link.label || link.url),
  });
  // Dieselbe Regel wie im Bot: mit Überschrift, Farbe, Bild oder Fußzeile wird es eine Karte.
  const draw = () => {
    const v = value(),
      card = v.title || v.colour || v.image || v.footer,
      body = make("div", card ? "embed" : "plain");
    if (card) body.style.borderColor = v.colour || "#5865f2";
    if (v.title) body.append(make("strong", "", sample(v.title)));
    if (v.text) body.append(make("p", "", sample(v.text)));
    if (v.image) body.append(make("div", "picture", "Bild"));
    if (v.footer) body.append(make("small", "", sample(v.footer)));
    preview.replaceChildren(make("span", "previewName", "So sieht es aus"), body);
    if (v.links.length) preview.append(make("div", "chips", ...v.links.map((l) => make("span", "chip", l.label || "…"))));
    preview.hidden = !v.text && !card;
  };
  const styled = item && (item.title || item.colour || item.image || item.footer || item.links?.length);
  const box = make(
    "div",
    "draft",
    field(label, text),
    moreBox("Platzhalter einfügen", false, chips),
    moreBox(
      "Gestalten: Überschrift, Farbe, Bild, Schaltflächen",
      styled,
      field("Überschrift", title),
      coloured,
      field("Bildadresse", image),
      field("Fußzeile", footer),
      links,
    ),
    preview,
  );
  if (optional) text.placeholder = "Leer: keine Nachricht";
  box.addEventListener("input", () => {
    paint();
    draw();
  });
  box.addEventListener("click", (e) => e.target.closest("button") && setTimeout(draw));
  draw();
  return [box, value];
}
// Aufklappbare Karte eines Bausteins. `make` liefert die Felder und wie man sie liest.
function partCard(item, fresh, build) {
  const box = make("details", "part"),
    head = document.createElement("summary"),
    title = make("strong"),
    info = make("small"),
    remove = button("trash", "", () => {
      const next = box.nextElementSibling;
      box.remove();
      next?.querySelector("summary,button,select")?.focus();
    }, "icon");
  remove.setAttribute("aria-label", "Entfernen");
  remove.title = "Entfernen";
  const { fields, value, caption } = build(item);
  const off = tick("", "Ausgeschaltet", !!item?.off);
  head.innerHTML = icon("chevron", 14);
  head.append(make("span", "", title, info));
  const draw = () => {
    const [name, text] = caption();
    title.textContent = name;
    info.textContent = (off.firstChild.checked ? "Aus · " : "") + text;
    box.classList.toggle("off", off.firstChild.checked);
  };
  box.append(head, make("div", "partBody", ...fields, make("div", "partEnd", off, remove)));
  box.addEventListener("input", draw);
  box.open = fresh;
  box.value = () => ({ ...value(), off: off.firstChild.checked });
  draw();
  return box;
}
function partList(key, intro, items, templates, build, add) {
  const list = make("div", "parts"),
    empty = make("p", "hint", "Noch nichts angelegt."),
    from = choose("", [["Leer beginnen", ""], ...templates.map(([name], i) => ["Vorlage: " + name, i])], "");
  named(from, "Vorlage");
  list.append(...items.map((item) => partCard(item, false, build)));
  const count = () => (empty.hidden = !!list.children.length);
  new MutationObserver(count).observe(list, { childList: true });
  count();
  const more = button("plus", add, () => {
    const item = from.value === "" ? null : templates[from.value][1]();
    const card = partCard(item, true, build);
    list.append(card);
    from.value = "";
    card.scrollIntoView({ block: "nearest" });
    card.querySelector(".partBody :is(input,select,textarea)").focus();
  });
  const box = make("div", "customPart", make("p", "hint", intro), list, empty, make("div", "addLine", from, more));
  box.dataset.part = key;
  return box;
}
const asks = [
  ["Nein", "no"],
  ["Ja, freiwillig", "optional"],
  ["Ja, ist Pflicht", "required"],
];
const shorter = (text, max = 60) => (text.length > max ? text.slice(0, max - 1) + "…" : text);

function commandFields(item) {
  const name = lineBox("", item?.name ?? "", 33, "regeln"),
    about = lineBox("", item?.about ?? "", 100, "Steht in Discord unter dem Namen"),
    [draft, message] = draftBox(item, "Antwort"),
    askText = choose("", asks, item?.ask ?? "no"),
    hint = lineBox("", item?.hint ?? "", 100, "z. B. Was ist passiert?"),
    askMember = choose("", asks, item?.member ?? "no"),
    [roles, roleValues] = pickMany("role", item?.roles, "Rolle hinzufügen …", "Erlaubte Rolle"),
    [channels, channelValues] = pickMany("channel", item?.channels, "Kanal hinzufügen …", "Erlaubter Kanal"),
    pause = pauseBox(item?.pause),
    quiet = tick("", "Nur wer den Befehl nutzt, sieht die Antwort", !!item?.private),
    action = choose("", [["bekommen", "give"], ["verlieren", "take"], ["an- und ausschalten", "toggle"]], item?.action ?? "give"),
    role = pick("", "assign", item?.role, "Keine Rolle"),
    to = pick("", "channel", item?.to, "Dort, wo der Befehl genutzt wird");
  const asked = item && (askText.value !== "no" || askMember.value !== "no"),
    limited = item && (item.roles?.length || item.channels?.length || item.pause || item.private),
    acts = item && (item.role || item.to);
  return {
    fields: [
      field("Name des Befehls", name, "Kleinbuchstaben, Ziffern und Bindestriche, ohne Leerzeichen"),
      field("Beschreibung", about),
      draft,
      moreBox(
        "Nachfragen: Text oder Mitglied",
        asked,
        field("Nach einem Text fragen", askText, "Steht dann in {text}"),
        field("Was dort stehen soll", hint),
        field("Nach einem Mitglied fragen", askMember, "Steht dann in {mitglied}"),
      ),
      moreBox(
        "Wer ihn wo nutzen darf",
        limited,
        make("div", "fieldBox", make("strong", "", "Nur diese Rollen"), roles, make("small", "", "Ohne Auswahl dürfen alle. Wer den Server verwaltet, darf immer.")),
        make("div", "fieldBox", make("strong", "", "Nur in diesen Kanälen"), channels),
        field("Pause je Mitglied", pause),
        quiet,
      ),
      moreBox(
        "Zusätzlich: Rolle geben, woanders antworten",
        acts,
        field("Wer den Befehl nutzt, soll diese Rolle", role),
        field("Was damit passiert", action),
        field("Antwort senden in", to, "Zum Beispiel für Meldungen an dein Team"),
      ),
    ],
    value: () => ({
      name: name.value.trim(),
      about: about.value.trim(),
      ...message(),
      private: quiet.firstChild.checked,
      ask: askText.value,
      hint: hint.value.trim(),
      member: askMember.value,
      roles: roleValues(),
      channels: channelValues(),
      pause: Number(pause.value),
      role: role.value || null,
      action: action.value,
      to: to.value || null,
    }),
    caption: () => {
      const used = item?.used ? item.used.toLocaleString("de-DE") + "-mal genutzt" : "";
      const text = about.value.trim() || shorter(message().text);
      return ["/" + (name.value.trim().replace(/^\//, "") || "neuer-befehl"), [text, used].filter(Boolean).join(" · ")];
    },
  };
}
function replyFields(item) {
  const word = lineBox("", item?.word ?? "", 100, "Wort oder Satz"),
    exact = choose("", [["Kommt in der Nachricht vor", ""], ["Ist die ganze Nachricht", "on"]], item?.exact ? "on" : ""),
    [draft, message] = draftBox(item, "Antwort", true),
    emojis = lineBox("", item?.emojis ?? "", 200, "👋 🎉"),
    [channels, channelValues] = pickMany("channel", item?.channels, "Kanal hinzufügen …", "Kanal"),
    pause = pauseBox(item?.pause);
  return {
    fields: [
      field("Wenn jemand das schreibt", word),
      field("Genauer", exact),
      draft,
      field("Mit Emojis reagieren", emojis, "Bis zu fünf, mit Leerzeichen getrennt"),
      moreBox(
        "Wo und wie oft",
        item && (item.channels?.length || item.pause),
        make("div", "fieldBox", make("strong", "", "Nur in diesen Kanälen"), channels),
        field("Pause danach", pause, "Gilt für den ganzen Server, gegen Spam"),
      ),
    ],
    value: () => ({
      word: word.value.trim(),
      ...message(),
      exact: exact.value === "on",
      emojis: emojis.value.trim(),
      channels: channelValues(),
      pause: Number(pause.value),
    }),
    caption: () => ["„" + (word.value.trim() || "…") + "“", shorter([emojis.value.trim(), message().text].filter(Boolean).join(" "))],
  };
}
const moments = [
  ["Jemand schreibt eine Nachricht", "message"],
  ["Jemand kommt auf den Server", "join"],
  ["Jemand verlässt den Server", "leave"],
  ["Jemand bekommt eine Rolle", "gained"],
  ["Jemand verliert eine Rolle", "lost"],
  ["Jemand betritt einen Sprachkanal", "voice"],
];
function flowFields(item) {
  const name = lineBox("", item?.name ?? "", 50, "z. B. Vorschläge"),
    when = choose("", moments, item?.when ?? "message"),
    channel = pick("", "channel", item?.when === "voice" ? "" : item?.channel, "In jedem Kanal"),
    voice = pick("", "voice", item?.when === "voice" ? item?.channel : "", "In jedem Sprachkanal"),
    only = choose("", [["Jede Nachricht", "all"], ["Nur mit Bild oder Datei", "files"], ["Nur ohne Bild oder Datei", "text"]], item?.only ?? "all"),
    word = lineBox("", item?.word ?? "", 100, "Egal welches"),
    role = pick("", "role", item?.role, "Rolle wählen"),
    [draft, message] = draftBox(item, "Nachricht senden", true),
    to = pick("", "channel", item?.to, "Im selben Kanal"),
    quiet = tick("", "Stattdessen als Direktnachricht an das Mitglied", !!item?.private),
    give = pick("", "assign", item?.give, "Keine"),
    take = pick("", "assign", item?.take, "Keine"),
    emojis = lineBox("", item?.emojis ?? "", 200, "👍 👎"),
    thread = lineBox("", item?.thread ?? "", 80, "Kein Thread, sonst sein Name"),
    erase = tick("", "Die Nachricht löschen", !!item?.delete),
    pause = pauseBox(item?.pause);
  const inText = field("Kanal", channel),
    inVoice = field("Sprachkanal", voice),
    kind = field("Art der Nachricht", only),
    about = field("Nur mit diesem Wort", word),
    which = field("Rolle", role),
    target = field("Kanal für die Nachricht", to),
    gives = field("Rolle geben", give),
    takes = field("Rolle wegnehmen", take),
    reacts = field("Mit Emojis reagieren", emojis),
    opens = field("Thread darunter öffnen", thread);
  const show = () => {
    const at = when.value,
      text = at === "message";
    for (const el of [inText, kind, about, reacts, opens, erase]) el.hidden = !text;
    inVoice.hidden = at !== "voice";
    which.hidden = at !== "gained" && at !== "lost";
    gives.hidden = takes.hidden = quiet.hidden = at === "leave";
    target.hidden = !quiet.hidden && quiet.firstChild.checked;
    to.options[0].textContent = text ? "Im selben Kanal" : "Kanal wählen";
  };
  when.onchange = quiet.firstChild.onchange = show;
  show();
  // Die Karte kennt zusätzlich, ob der Ablauf ausgeschaltet ist.
  const trial = rehearsalBox(() => trial.closest(".part").value());
  return {
    fields: [
      field("Name", name, "Nur für dich, im Protokoll steht er dabei"),
      make("h4", "", "Wenn"),
      field("Auslöser", when),
      inText,
      inVoice,
      kind,
      about,
      which,
      make("h4", "", "Dann"),
      draft,
      quiet,
      target,
      gives,
      takes,
      reacts,
      opens,
      erase,
      field("Pause je Mitglied", pause),
      trial,
    ],
    // Was beim Auslöser nicht zu sehen ist, zählt auch nicht.
    value: () => {
      const at = when.value,
        text = at === "message",
        gone = at === "leave",
        direct = !gone && quiet.firstChild.checked;
      return {
        name: name.value.trim(),
        when: at,
        channel: (text ? channel.value : at === "voice" ? voice.value : "") || null,
        only: text ? only.value : "all",
        word: text ? word.value.trim() : "",
        role: (["gained", "lost"].includes(at) && role.value) || null,
        ...message(),
        to: (!direct && to.value) || null,
        private: direct,
        give: (!gone && give.value) || null,
        take: (!gone && take.value) || null,
        emojis: text ? emojis.value.trim() : "",
        thread: text ? thread.value.trim() : "",
        delete: text && erase.firstChild.checked,
        pause: Number(pause.value),
      };
    },
    caption: () => [name.value.trim() || "Neuer Ablauf", when.selectedOptions[0].textContent],
  };
}
function plannedFields(item) {
  const every = String(item?.every ?? ""),
    known = repeats.some(([, value]) => value === every),
    channel = pick("", "channel", item?.channel, "Kanal wählen"),
    time = timeBox("", item?.at),
    repeat = choose("", known ? repeats : [...repeats, [`Alle ${item.every / 60} Minuten`, every]], every),
    text = textBox("", item?.text ?? "", 2000, 3);
  // Ein Pflichtfeld in einer zugeklappten Karte könnte der Browser nicht zeigen.
  time.required = false;
  return {
    fields: [field("Kanal", channel), field("Zeitpunkt", time), field("Wiederholung", repeat), field("Text", text)],
    value: () => {
      if (!channel.value) throw Error("Wähle für jede geplante Nachricht einen Kanal.");
      if (!time.value) throw Error("Wähle für jede geplante Nachricht einen Zeitpunkt.");
      return {
        id: item?.id ?? null,
        channel: channel.value,
        text: text.value.trim(),
        at: Math.floor(new Date(time.value).getTime() / 1000),
        every: repeat.value ? Number(repeat.value) : null,
      };
    },
    caption: () => [
      time.value ? new Date(time.value).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" }) : "Neue Nachricht",
      [repeat.value ? repeat.selectedOptions[0].textContent : "", shorter(text.value.trim())].filter(Boolean).join(" · "),
    ],
  };
}
function stickyFields(item) {
  const channel = pick("", "channel", item?.channel, "Kanal wählen"),
    text = textBox("", item?.text ?? "", 2000, 3);
  return {
    fields: [field("Kanal", channel), field("Text, der immer unten steht", text)],
    value: () => {
      if (!channel.value) throw Error("Wähle für jede feste Nachricht einen Kanal.");
      return { channel: channel.value, text: text.value.trim() };
    },
    caption: () => [channel.value ? channel.selectedOptions[0].textContent : "Neue Nachricht", shorter(text.value.trim())],
  };
}
const commandTemplates = [
  ["Regeln", () => ({ name: "regeln", about: "Die Regeln dieses Servers", title: "Regeln auf {server}", colour: "#5865f2", text: "1. Seid freundlich.\n2. Kein Spam.\n3. Hört auf das Team." })],
  ["Links", () => ({ name: "links", about: "Alle wichtigen Links", text: "Hier findest du uns:", links: [{ label: "Webseite", url: "https://example.org" }] })],
  ["Meldung an das Team", () => ({ name: "melden", about: "Etwas an das Team melden", title: "Neue Meldung", colour: "#e5484d", text: "{user} in {kanal}: {text}", ask: "required", hint: "Was ist passiert?", private: true, pause: 60 })],
  ["Rolle an und aus", () => ({ name: "news", about: "Neuigkeiten an- und abbestellen", action: "toggle", private: true })],
  ["Jemanden umarmen", () => ({ name: "umarmen", about: "Umarmt ein Mitglied", member: "required", text: "{user} {zufall:umarmt|knuddelt|drückt} {mitglied} 🤗" })],
  ["Würfel", () => ({ name: "wurf", about: "Würfelt eine Zahl", text: "🎲 {name} würfelt eine {zahl:1-6}." })],
];
const replyTemplates = [
  ["Begrüßen", () => ({ word: "hallo", text: "{zufall:Hallo|Hey|Willkommen}, {name}!", emojis: "👋", pause: 30 })],
  ["Häufige Frage", () => ({ word: "wie bekomme ich eine rolle", text: "Rollen holst du dir im Kanal für Rollen.", pause: 60 })],
];
const flowTemplates = [
  ["Vorschläge abstimmen", () => ({ name: "Vorschläge", when: "message", emojis: "👍 👎", thread: "Vorschlag von {name}" })],
  ["Kanal nur für Bilder", () => ({ name: "Nur Bilder", when: "message", only: "text", delete: true, private: true, text: "In {kanal} auf {server} sind nur Bilder erlaubt." })],
  ["Neue Mitglieder anschreiben", () => ({ name: "Willkommen", when: "join", private: true, text: "Willkommen auf {server}, {name}! Lies dir zuerst die Regeln durch." })],
  ["Rolle feiern", () => ({ name: "Danke", when: "gained", title: "Danke!", colour: "#f47fff", text: "{user} hat eine neue Rolle bekommen." })],
  ["Sprachkanal melden", () => ({ name: "Jemand wartet", when: "voice", text: "{name} wartet im Sprachkanal.", pause: 900 })],
  ["Abschied", () => ({ name: "Abschied", when: "leave", text: "{name} hat den Server verlassen. Wir sind jetzt {mitglieder}." })],
];
settingForms.custom = {
  intro: "Baue eigene Befehle, Antworten und Abläufe. Alles gilt für den gewählten Server.",
  build(v) {
    const strip = make("div", "tabs"),
      parts = [
        ["commands", "Befehle", "Slash-Befehle, die du dir selbst ausdenkst.", v.commands, commandTemplates, commandFields, "Befehl hinzufügen"],
        ["replies", "Antworten", "Der Bot antwortet, wenn ein Wort im Chat fällt. Dafür muss der Message Content Intent an sein.", v.replies, replyTemplates, replyFields, "Antwort hinzufügen"],
        ["flows", "Abläufe", "Wenn etwas auf dem Server passiert, macht der Bot etwas daraus.", v.flows, flowTemplates, flowFields, "Ablauf hinzufügen"],
        ["planned", "Geplant", "Nachrichten zu einer festen Zeit. Platzhalter gelten hier nicht.", v.planned, [], plannedFields, "Nachricht planen"],
        ["sticky", "Fest", "Bleibt immer die unterste Nachricht im Kanal.", v.sticky, [], stickyFields, "Feste Nachricht hinzufügen"],
      ];
    strip.setAttribute("role", "tablist");
    strip.setAttribute("aria-label", "Bausteine");
    const boxes = parts.map(([key, name, intro, items, templates, build, add]) => {
      const tab = button("", name, null, "");
      tab.setAttribute("role", "tab");
      tab.dataset.tab = key;
      strip.append(tab);
      const box = partList(key, intro, items, templates, build, add);
      // Geplante und feste Nachrichten lassen sich nur löschen, nicht ausschalten.
      if (["planned", "sticky"].includes(key)) box.classList.add("noOff");
      if (!templates.length) box.querySelector(".addLine select").hidden = true;
      return box;
    });
    const root = make("div", "custom", strip, ...boxes);
    tabsOf(root, (key) => (customPart = key));
    root.querySelector(`[data-tab="${customPart}"]`).click();
    return [root];
  },
  read() {
    const all = (key) =>
      Array.from(settingsFields.querySelectorAll(`[data-part="${key}"] > .parts > .part`), (card) => {
        try {
          return card.value();
        } catch (error) {
          settingsFields.querySelector(`[data-tab="${key}"]`).click();
          card.open = true;
          card.scrollIntoView({ block: "nearest" });
          throw error;
        }
      });
    const plain = (key) => all(key).map(({ off, ...rest }) => rest);
    return { commands: all("commands"), replies: all("replies"), flows: all("flows"), planned: plain("planned"), sticky: plain("sticky") };
  },
};
