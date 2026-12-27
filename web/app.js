"use strict";
const $ = (selector) => document.querySelector(selector);
const icons = {
  check: "M5 12l5 5L20 6",
  chevron: "M9 5l7 7-7 7",
  server: "M3 3h18v7H3zM3 14h18v7H3zM7 6.5h.01M7 17.5h.01",
  network: "M9 2h6v6H9zM2 16h6v6H2zM16 16h6v6h-6zM12 8v4M5 16v-4h14v4",
  grid: "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
  box: "M12 2 3 7v10l9 5 9-5V7z M3 7l9 5 9-5 M12 12v10 M7.5 4.5l9 5",
  pulse: "M2 12h5l3-9 4 18 3-9h5",
  user: "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0 M4 21v-1q0-6 8-6t8 6v1",
  help: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0 M9 9a3 3 0 1 1 4.5 2.6Q12 12.4 12 14 M12 17h.01",
  sliders: "M3 7h3m4 0h11M3 17h11m4 0h3 M10 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0 M18 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  plus: "M12 4v16M4 12h16",
  x: "M5 5l14 14M5 19 19 5",
  down: "M6 9l6 6 6-6",
  search: "M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0M16 16l5 5",
  trash: "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",
  play: "M6 4l14 8-14 8z",
  stop: "M5 5h14v14H5z",
  bot: "M5 8h14q2 0 2 2v9q0 2-2 2H5q-2 0-2-2v-9q0-2 2-2 M12 8V3H9 M1 13v3m22-3v3 M8 13v3m8-3v3",
};
function icon(key, size = 17) {
  return `<svg class="ico" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${icons[key]}"/></svg>`;
}
document
  .querySelectorAll("[data-icon]")
  .forEach((el) => el.insertAdjacentHTML("afterbegin", icon(el.dataset.icon, el.id === "help" ? 20 : 18)));

Object.assign(icons, {
  all: "M12 2 2 7l10 5 10-5z M2 12l10 5 10-5 M2 17l10 5 10-5",
  ping: "M13 2 4 14h7l-1 8 10-13h-8z",
  music:
    "M9 18V5l12-3v13M9 9l12-3M9 18a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0M21 15a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0",
  giveaway: "M2 8h20v5H2zM4 13v8h16v-8M12 8v13M12 8C1 8 5-2 10 4l2 4c11 0 7-10 2-4z",
  reaction: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0 M8 14q4 5 8 0 M9 9h.01M15 9h.01",
  rules: "M12 6Q8 3 2 5v15q6-2 10 1 4-3 10-1V5q-6-2-10 1v15",
  moderation: "M12 2q4 3 9 3v6q0 7-9 11-9-4-9-11V5q5 0 9-3z M8 12l3 3 5-6",
  poll: "M3 3v18h18M8 16v-5M13 16V4M18 16V8",
  welcome: "M13 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0 M2 21v-2q0-5 7-5t7 5v2 M19 8v6M16 11h6",
  arrow: "M4 12h16m-6-6 6 6-6 6",
  automod: "M3 4h18l-7 9v7l-4-2v-5z",
  logs: "M5 2h10l4 4v16H5z M15 2v4h4 M9 11h6M9 15h6M9 19h3",
  protection: "M5 11h14v10H5z M8 11V7a4 4 0 0 1 8 0v4 M12 15v2",
  tickets: "M2 6h20v4a2 2 0 0 0 0 4v4H2v-4a2 2 0 0 0 0-4z M14 6v3m0 2v2m0 2v3",
  custom: "M8 6l-6 6 6 6M16 6l6 6-6 6M14 4l-4 16",
  backup: "M12 3v11m-5-5 5 5 5-5 M3 16v5h18v-5",
  levels: "M7 3h10v6a5 5 0 0 1-10 0z M7 5H3q0 5 4 5M17 5h4q0 5-4 5 M12 14v4M8 21h8M9 18h6v3H9z",
  community: "M12 2l3 7 7 .6-5.3 4.7 1.7 7.2L12 17.6l-6.4 3.9 1.7-7.2L2 9.6 9 9z",
  stats: "M3 21h18M5 17l5-6 4 3 6-9M16 5h4v4",
  events: "M3 5h18v16H3z M3 10h18M8 2v5M16 2v5 M8 15l3 3 5-5",
  voice: "M12 2a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3 M5 11a7 7 0 0 0 14 0M12 18v4M8 22h8",
  economy: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0 M15 8q-6-3-6 1 0 2 3 3t3 3q0 4-6 1M12 5v2m0 10v2",
  games: "M7 7h10q5 0 5 7 0 5-3 5-2 0-4-4H9q-2 4-4 4-3 0-3-5 0-7 5-7 M8 10v4M6 12h4M16 11h.01M18 13h.01",
  cards: "M8 3h12v15H8z M8 6H4v15h12v-3 M14 7l2.5 3.5L14 14l-2.5-3.5z",
  feeds: "M4 11a9 9 0 0 1 9 9M4 4a16 16 0 0 1 16 16M6 18h.01",
  translate: "M3 5h10M8 3v2M11 5q-1 6-7 9M5 9q2 4 6 5 M12 21l4.5-11L21 21M14 17h5",
  ai: "M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2z M19 16v5M16.5 18.5h5",
});
const presets = {
  ping: ["Basics", "Prüfe die Latenz und zeige Infos zu Servern und Mitgliedern."],
  music: ["Musik", "Spiele Audio im Sprachkanal und verwalte die Warteschlange."],
  giveaway: ["Gewinnspiele", "Verlose Preise und lass den Bot die Gewinner ziehen."],
  reaction: ["Reaktionsrollen", "Mitglieder wählen ihre Rollen per Emoji aus."],
  rules: ["Regeln", "Hinterlege die Serverregeln für den Befehl /rules."],
  moderation: ["Moderation", "Verwarne, kicke, banne und räume den Chat auf."],
  poll: ["Umfragen", "Starte Abstimmungen direkt in Discord."],
  welcome: ["Willkommen", "Begrüße neue Mitglieder mit Text, Bild und Rolle."],
  automod: ["AutoMod", "Filtere Wörter, Links, Einladungen und Spam automatisch."],
  logs: ["Protokoll", "Halte gelöschte Nachrichten, Beitritte und Banns fest."],
  protection: ["Schutz", "Stoppe Raids und prüfe neue Mitglieder."],
  tickets: ["Tickets", "Biete Support in privaten Kanälen an."],
  custom: ["Eigene Befehle", "Baue Befehle, Antworten und Embeds."],
  backup: ["Backup", "Sichere Rollen und Kanäle und stelle sie wieder her."],
  levels: ["Level", "Belohne aktive Mitglieder mit XP, Rang und Rollen."],
  community: ["Community", "Starboard, Geburtstage, Vorschläge und Erinnerungen."],
  stats: ["Statistik", "Sieh Einladungen, Aktivität und Zählkanäle."],
  events: ["Termine", "Plane Treffen mit Anmeldung und Erinnerung."],
  voice: ["Sprachkanäle", "Eigene Räume, Vorlesen und Aufnahmen."],
  economy: ["Spielgeld", "Tägliche Belohnung, Shop und Casino ohne echtes Geld."],
  games: ["Spiele", "Minispiele, Quiz, Zählkanal und Memes."],
  cards: ["Sammelkarten", "Karten ziehen, sammeln und tauschen."],
  feeds: ["Meldungen", "Neues von Twitch, YouTube, Reddit und RSS."],
  translate: ["Übersetzer", "Übersetze Texte und Nachrichten."],
  ai: ["KI-Chat", "Chatte mit Claude über deinen eigenen API-Schlüssel."],
};
const commands = {
  ping: "/ping · /roll · /serverinfo · /userinfo",
  music:
    "/menu · /play · /upload · /queue · /nowplaying · /pause · /resume · /skip · /stop · /loop · /shuffle · /seek · /remove · /volume · /playlist · /sound · /manage sound · /dj · /autoplay · /stay · /lyrics",
  giveaway: "/giveaway start · list · end · reroll",
  reaction: "/reactionrole add · list · remove · /rolepanel",
  rules: "/rules",
  moderation: "/timeout · /untimeout · /kick · /ban · /unban · /warn · /clear · /slowmode · /lock · /unlock · /nick",
  poll: "/poll",
  welcome: "/welcome message · role · picture · private · goodbye · test · show · off",
  automod: "/automod words · invites · links · mentions · spam · insults · show · off",
  logs: "/logs channel · events · show · off",
  protection: "/antiraid on · age · show · off · /verify setup · off",
  tickets: "/manage ticket setup · /ticket close · claim · add · remove",
  custom: "/command · /autoreply · /embed · /schedule",
  backup: "/backup create · list · restore · export · import · delete",
  levels: "/rank · /leaderboard · /level",
  community: "/starboard · /birthday · /suggestion · /remind · /afk · /manage birthday · suggestion",
  stats: "/invites · /activity · /counter",
  events: "/events · /event create · cancel",
  voice: "/room · /tts · /record · /manage room · tts",
  economy: "/money · /shop · /casino · /manage money · shop",
  games: "/game · /counting · /meme",
  cards: "/cards pull · album · show · trade · sell · top",
  feeds: "/feed add · list · remove",
  translate: "/translate",
  ai: "/ai ask · forget · /manage ai channel · persona · model · limit",
};
// Dieselbe Einteilung wie in /menu (AREAS in src/discord/menu.rs), ein Test vergleicht beide.
const areas = [
  ["audio", "Musik & Sprache", "music voice", "music", "Musik hören, Sounds abspielen, eigene Sprachkanäle"],
  [
    "safety",
    "Moderation & Schutz",
    "moderation automod protection logs rules",
    "moderation",
    "Regeln, Filter, Protokoll, Werkzeuge fürs Team",
  ],
  [
    "community",
    "Community",
    "welcome levels community reaction poll events giveaway",
    "welcome",
    "Begrüßung, Level, Umfragen, Termine, Gewinnspiele",
  ],
  ["games", "Spiele", "games economy cards", "games", "Minispiele, Spielgeld, Sammelkarten"],
  [
    "tools",
    "Server-Werkzeuge",
    "tickets custom stats backup ping",
    "box",
    "Tickets, eigene Befehle, Statistik, Backup",
  ],
  ["web", "Internet & KI", "feeds translate ai", "feeds", "Meldungen, Übersetzer, KI-Chat"],
].map(([key, name, modules, symbol, text]) => ({ key, name, symbol, text, modules: modules.split(" ") }));
const moduleKeys = areas.flatMap((area) => area.modules);
// Fertige Pakete. Ein Test prüft, dass es ihre Module gibt.
const packs = [
  ["pack:music", "Musik-Bot", "music ping", "Nur Musik und Soundboard"],
  [
    "pack:community",
    "Community",
    "ping rules welcome levels community reaction poll events giveaway tickets moderation automod logs",
    "Begrüßung, Level, Tickets, Moderation",
  ],
  [
    "pack:gaming",
    "Gaming",
    "ping music voice games economy cards levels poll events giveaway",
    "Musik, Spiele, eigene Räume, Termine",
  ],
  ["pack:all", "Alles", moduleKeys.join(" "), "Jede Funktion in einem Bot"],
].map(([key, name, modules, text]) => ({ key, name, text, modules: modules.split(" ") }));
Object.assign(icons, {
  "pack:music": icons.music,
  "pack:community": icons.welcome,
  "pack:gaming": icons.games,
  "pack:all": icons.all,
});
const findPack = (key) => packs.find((pack) => pack.key === key);
// Module mit Formular in der Oberfläche.
const adjustable = ["welcome", "logs", "tickets", "levels", "feeds"];
// Discord-Rechte als Bitnummern: Kanäle sehen, schreiben, einbetten, anhängen, Verlauf lesen, Emojis, Threads.
const baseRights = [10, 11, 14, 15, 16, 18, 38];
const rights = {
  music: [20, 21],
  reaction: [6, 28],
  moderation: [1, 2, 4, 13, 27, 28, 40],
  poll: [49],
  welcome: [28],
  automod: [5, 40],
  logs: [7],
  protection: [1, 2, 4, 28, 40],
  tickets: [4, 28],
  backup: [4, 28],
  levels: [28],
  community: [6],
  stats: [4, 5],
  voice: [4, 20, 21, 24, 28],
  economy: [28],
  games: [6],
};
function permissionBits(modules) {
  const bits = new Set([...baseRights, ...modules.flatMap((key) => rights[key] || [])]);
  return [...bits].reduce((sum, bit) => sum + 2 ** bit, 0);
}
// Ein Bereich zum Aufklappen. Der Inhalt kommt vom Aufrufer.
function areaBox(area) {
  const box = document.createElement("details");
  box.className = "area";
  box.dataset.area = area.key;
  box.innerHTML = `<summary>${icon(area.symbol, 20)}<span><strong></strong><small></small></span><span class="areaCount"></span>${icon("chevron", 14)}</summary>`;
  box.querySelector("strong").textContent = area.name;
  box.querySelector("small").textContent = area.text;
  return box;
}
for (const area of areas) {
  const box = areaBox(area),
    body = document.createElement("div");
  body.className = "areaBody";
  for (const key of area.modules) {
    const entry = document.createElement("p"),
      name = document.createElement("strong"),
      code = document.createElement("code");
    name.textContent = presets[key][0];
    code.textContent = commands[key];
    entry.append(name, " · " + presets[key][1], document.createElement("br"), code);
    body.append(entry);
  }
  box.append(body);
  $("#commands").append(box);
}
function art(key) {
  return '<span class="art" aria-hidden="true">' + icon(key, 24) + "</span>";
}
function tile(key, name, text, action) {
  return `<button class="tile" data-key="${key}">${art(key)}<strong>${name}</strong><small>${text}</small><span class="detail">${action} ${icon("arrow", 16)}</span></button>`;
}
$("#tiles").innerHTML =
  `<h3>Fertige Pakete</h3><div class="tiles">${packs.map((pack) => tile(pack.key, pack.name, pack.text + ` · ${pack.modules.length} Module`, "Auswählen")).join("")}</div>` +
  areas
    .map(
      (area) =>
        `<h3>${area.name.replace("&", "&amp;")}</h3><div class="tiles">${area.modules.map((key) => tile(key, ...presets[key], "Einrichten")).join("")}</div>`,
    )
    .join("");
for (const area of areas) {
  const box = areaBox(area);
  const options = area.modules.map(
    (key) =>
      `<label class="option">${art(key)}<span>${presets[key][0]}<small>${presets[key][1]}</small></span><input type="checkbox" name="module" value="${key}"></label>`,
  );
  box.insertAdjacentHTML("beforeend", `<div class="areaBody optionGrid">${options.join("")}</div>`);
  $("#options").append(box);
}
for (const pack of packs) {
  const button = document.createElement("button"),
    name = document.createElement("strong"),
    text = document.createElement("small");
  button.type = "button";
  button.className = "pack";
  button.dataset.pack = pack.key;
  name.textContent = pack.name;
  text.textContent = pack.text;
  button.insertAdjacentHTML("beforeend", icon(pack.key, 20));
  button.append(name, text);
  button.onclick = () => {
    choosePack(pack);
    updateSelection();
  };
  $("#packs").append(button);
}
// Aufgeklappte Bereiche der Übersicht. Sie wird bei jeder Änderung neu gebaut.
const openAreas = new Set();
function showArea(bot, key) {
  openAreas.add(key);
  selectBot(bot.id);
  $(`#home [data-area="${key}"]`)?.scrollIntoView({ block: "nearest" });
}

function selectBot(id) {
  activeId = id;
  if (location.hash !== "#home") history.pushState(null, "", "#home");
  navigate();
}
function renderWorkspace() {
  const target = $("#home"),
    bot = bots.find((b) => b.id === activeId) || bots[0];
  const shortcuts = $("#shortcuts");
  activeId = bot?.id || "";
  $("#total").textContent = bots.length;
  shortcuts.replaceChildren();
  for (const entry of bots) {
    const button = document.createElement("button");
    button.className = "shortcut " + entry.status;
    button.innerHTML = icon("bot", 16) + "<span></span><i></i>";
    button.querySelector("span").textContent = entry.name;
    button.title = entry.name + " · " + (entry.has_token ? labels[entry.status] : "Entwurf");
    if (!target.hidden && entry.id === activeId) button.setAttribute("aria-current", "page");
    button.onclick = () => selectBot(entry.id);
    shortcuts.append(button);
  }
  if (!bots.length) shortcuts.textContent = "Noch keine Bots";
  if (target.hidden) return;
  $("#pageName").textContent = bot?.name || "Übersicht";
  if (!connected) {
    target.textContent =
      connected === false ? "Keine Verbindung zum lokalen Server." : "Bots werden geladen …";
    return;
  }
  if (!bot && !canCreate()) {
    target.innerHTML = `<div class="firstBot">${icon("bot", 40)}<h1>Noch nichts freigegeben</h1>
      <p>Sobald dir jemand Zugriff auf einen Bot gibt, erscheint er hier.</p></div>`;
    return;
  }
  if (!bot) {
    target.innerHTML = `<div class="firstBot">
      ${icon("bot", 40)}<h1>Ersten Bot anlegen</h1>
      <p>Wähle einen Namen für den Bot. Token und Module kannst du später hinzufügen.</p>
      <button class="primary">${icon("plus")}Bot erstellen</button>
    </div>`;
    target.querySelector("button").onclick = () => newDraft();
    return;
  }
  const running = !["error", "stopped"].includes(bot.status),
    online = bot.status === "online";
  const linked = bot.servers.some((s) => s.available) && online;
  const draft = !bot.has_token;
  target.innerHTML = `<div class="workspaceHeader">
    <div class="identity"><div class="avatar">${icon("bot", 29)}</div><div><h1></h1><span class="status ${bot.status}">${draft ? "Entwurf" : labels[bot.status]}</span><span class="handle"></span></div></div>
    <div class="tools"><button class="outline shareBot">${icon("welcome", 16)}Freigeben</button><button class="outline faceBot">${icon("user", 16)}Profil &amp; Status</button>
    <button class="outline editBot">${icon("sliders", 16)}Verwalten</button>
    <button class="primary runBot">${icon(draft ? "plus" : running ? "stop" : "play", 16)}${draft ? "Token hinzufügen" : running ? "Stoppen" : "Starten"}</button></div>
  </div>
  <p class="err" role="alert"></p>
  <div class="workspaceGrid">
    <section class="workspacePanel functions"><div class="sectionLine"><h3>Module</h3><span>${bot.modules.length} von ${moduleKeys.length} aktiviert</span></div>
      <div class="moduleRows"></div>
      <button class="editModules">${icon("sliders", 15)}Module verwalten</button>
    </section>
    <div class="sidePanels">
      <section class="workspacePanel onboarding">
        <div class="sectionLine"><h3>Einrichtung</h3><span class="stepCount"></span></div>
        <div class="tasks"></div>
      </section>
      <section class="workspacePanel guildList">
        <div class="sectionLine"><h3>Discord-Server</h3><button class="mapLink">${icon("network", 15)}Bot-Map</button></div>
        <div class="serverRows"></div>
      </section>
      <section class="workspacePanel uptimePanel">
        <div class="sectionLine"><h3>Verfügbarkeit</h3><button class="uptimeLink">${icon("pulse", 15)}Öffnen</button></div>
        <p>Ausfälle, öffentliche Statusseite und Warnungen in Discord.</p>
      </section>
    </div>
  </div>`;
  const q = (selector) => target.querySelector(selector);
  q("h1").textContent = bot.name;
  q(".err").textContent = bot.error || "";
  q(".handle").textContent = bot.username || "";
  showPicture(q(".avatar"), bot.avatar, 29);
  q(".faceBot").onclick = () => openPersona(bot);
  q(".shareBot").onclick = () => openShare(bot);
  const edits = may(bot, "edit"),
    owns = may(bot, "owner");
  q(".shareBot").hidden = !owns;
  q(".faceBot").hidden = q(".editBot").hidden = q(".editModules").hidden = q(".onboarding").hidden = !edits;
  q(".runBot").hidden = draft ? !owns : !edits;
  q(".editBot").onclick = q(".editModules").onclick = () => openWizard(null, bot);
  q(".runBot").onclick = () => (draft ? editToken(bot) : change(bot.id, running ? "stop" : "start"));
  q(".mapLink").onclick = () => showMap(bot.id);
  q(".uptimeLink").onclick = () => openUptime(bot);
  for (const area of areas) {
    const box = areaBox(area);
    const active = area.modules.filter((key) => bot.modules.includes(key)).length;
    box.open = openAreas.has(area.key);
    box.ontoggle = () => (box.open ? openAreas.add(area.key) : openAreas.delete(area.key));
    box.querySelector(".areaCount").textContent = active + " von " + area.modules.length + " an";
    for (const key of area.modules) {
      const row = document.createElement("button"),
        on = bot.modules.includes(key),
        form = edits && on && adjustable.includes(key);
      row.className = "moduleRow";
      row.innerHTML = `${icon(key, 18)}<strong>${presets[key][0]}</strong><span class="rowAction">${form ? "Einstellen" : on || !edits ? "Anleitung" : "Einrichten"}</span><span class="moduleState ${on ? "enabled" : ""}">${on ? "Aktiv" : "Aus"}</span>${icon("chevron", 14)}`;
      row.onclick = () => (form ? openSettings(bot, key) : lesson(bot, key));
      box.append(row);
    }
    q(".moduleRows").append(box);
  }
  const tasks = [
    ["Bot angelegt", true, () => openWizard(null, bot)],
    ["Token hinterlegen", !draft && bot.status !== "error", () => editToken(bot), running || !owns],
    ["Module auswählen", !!bot.modules.length, () => openWizard(null, bot)],
    ["Bot starten", online, () => change(bot.id, "start"), draft || running],
    ["Server verbinden", linked, () => showMap(bot.id), !online],
  ];
  const current = tasks.findIndex((t) => !t[1]);
  q(".stepCount").textContent = tasks.filter((t) => t[1]).length + " / " + tasks.length;
  for (const [i, [name, done, action, disabled]] of tasks.entries()) {
    const item = document.createElement("button");
    item.className = "task" + (done ? " complete" : current === i ? " nextTask" : "");
    item.innerHTML = `<span>${done ? icon("check", 13) : i + 1}</span>${name}${current === i && !disabled ? icon("arrow", 16) : ""}`;
    item.disabled = !!disabled;
    item.onclick = action;
    q(".tasks").append(item);
  }
  if (!bot.servers.length) {
    q(".serverRows").innerHTML =
      icon("server", 19) +
      "<p>" +
      (online
        ? "Noch kein Server verbunden. Lade den Bot über die Bot-Map ein."
        : "Nach dem Start siehst du hier die verbundenen Server.") +
      "</p>";
  } else {
    q(".serverRows").classList.add("populated");
    for (const server of bot.servers) {
      const entry = document.createElement("button");
      entry.className = "status " + (online && server.available ? "online" : "stopped");
      entry.textContent = server.name || server.id;
      entry.title = online && server.available ? "Verbunden" : "Zuletzt bekannt";
      entry.onclick = () => {
        showMap("", server.id);
      };
      q(".serverRows").append(entry);
    }
  }
  if (pending.has(bot.id)) target.querySelectorAll("button").forEach((el) => (el.disabled = true));
}

// Dashboard
const labels = {
  online: "Online",
  starting: "Verbindet",
  reconnecting: "Verbindet erneut",
  stopped: "Gestoppt",
  error: "Fehler",
};
const form = $("#form"),
  wizard = $("#wizard");
const pending = new Set();
let bots = [],
  connected,
  version = 0,
  toastTimer;
function message(text) {
  clearTimeout(toastTimer);
  $("#toast").textContent = text;
  $("#toast").hidden = false;
  toastTimer = setTimeout(() => ($("#toast").hidden = true), 5000);
}
function log(text) {
  const item = document.createElement("div"),
    stamp = document.createElement("time");
  stamp.textContent = new Date().toLocaleTimeString("de-DE");
  item.append(stamp, text);
  const items = $("#events");
  items.prepend(item);
  if (items.children.length > 200) items.lastElementChild.remove();
}
let activeId = "";
// Das eigene Konto: Name, Admin und Zahl der erlaubten eigenen Bots.
let me;
const levels = { view: "Ansehen", edit: "Verwalten", owner: "Besitzer" };
function may(bot, level) {
  const order = Object.keys(levels);
  return order.indexOf(bot.level) >= order.indexOf(level);
}
// Einmaliger Link: Einladung oder neues Passwort.
function ticket() {
  const [, kind, token] = location.hash.match(/^#(invite|reset)=([0-9a-f]{64})$/) || [];
  return kind && { kind, token };
}
function navigate() {
  const views = ["#bots", "#log", "#map", "#modules", ...(me?.admin ? ["#users"] : [])];
  const view = views.includes(location.hash) ? location.hash : "#home";
  document.querySelectorAll("nav a").forEach((a) => {
    const active = a.hash === view;
    a.classList.toggle("selected", active);
    if (active) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  });
  $("#home").hidden = view !== "#home";
  $("#instances").hidden = view !== "#bots";
  $("#library").hidden = view !== "#modules";
  $("#pageName").textContent =
    { "#bots": "Alle Bots", "#log": "Aktivität", "#modules": "Module", "#map": "Bot-Map", "#users": "Benutzer" }[view] ||
    "Übersicht";
  renderWorkspace();
  $("#people").hidden = view !== "#users";
  if (view === "#users") loadUsers();
  $("#maps").hidden = view !== "#map";
  if (view === "#map") renderMaps();
  $("#activity").hidden = view !== "#log";
  $("#another").hidden = view !== "#bots";
  window.scrollTo(0, 0);
}
window.addEventListener("hashchange", () => (ticket() ? location.reload() : navigate()));
document.querySelectorAll("nav a,.brand,.crumb a").forEach(
  (a) =>
    (a.onclick = (e) => {
      e.preventDefault();
      history.pushState(null, "", a.hash);
      navigate();
    }),
);
$("#help").onclick = () => $("#guide").showModal();
$("#clear").onclick = () => {
  $("#events").replaceChildren();
  log("Verlauf geleert");
};
for (const btn of document.querySelectorAll(".close")) btn.onclick = () => btn.closest("dialog").close();
const switches = Array.from(form.querySelectorAll("[name=module]"));
let editing = null;
wizard.onclose = () => {
  form.reset();
  editing = null;
};
function choosePack(pack) {
  switches.forEach((opt) => (opt.checked = pack.modules.includes(opt.value)));
}
function updateSelection() {
  const chosen = switches.filter((opt) => opt.checked).map((opt) => opt.value),
    count = chosen.length;
  for (const button of document.querySelectorAll("#packs .pack")) {
    const pack = findPack(button.dataset.pack);
    button.setAttribute(
      "aria-pressed",
      count === pack.modules.length && pack.modules.every((key) => chosen.includes(key)),
    );
  }
  const dropped = (editing?.modules || []).filter((key) => !chosen.includes(key));
  $("#dropped").hidden = !dropped.length;
  $("#dropped").textContent =
    "Wird abgeschaltet: " +
    dropped.map((key) => presets[key][0]).join(", ") +
    ". Die Einstellungen dazu bleiben gespeichert.";
  for (const hint of document.querySelectorAll("[data-permission]"))
    hint.hidden = !switches.some((opt) => opt.checked && opt.value === hint.dataset.permission);
  $("#rulebox").hidden = !$('input[value="rules"]').checked;
  for (const box of document.querySelectorAll("#options .area")) {
    const all = box.querySelectorAll("[name=module]"),
      on = Array.from(all).filter((opt) => opt.checked).length;
    box.querySelector(".areaCount").textContent = on + " von " + all.length + " an";
  }
  $("#selection").textContent = count + " von " + switches.length + " ausgewählt";
  $("#selectNone").hidden = !count;
  const live = editing && !["stopped", "error"].includes(editing.status);
  $("#reconnectNote").hidden =
    !live || !switches.some((opt) => opt.checked !== editing.modules.includes(opt.value));
}
$("#options").onchange = updateSelection;
$("#selectNone").onclick = () => {
  switches.forEach((opt) => (opt.checked = false));
  updateSelection();
};
function openWizard(key, bot) {
  if (!bot) return newDraft(key);
  form.reset();
  $("#permissions").open = false;
  editing = bot;
  $("#editorTitle").textContent = "Bot verwalten";
  $("#form [type=submit]").textContent = "Speichern";
  form.elements.name.value = bot.name;
  form.elements.rules.value = bot.rules;
  const pack = findPack(key);
  if (pack) choosePack(pack);
  else for (const opt of switches) opt.checked = opt.value === key || bot.modules.includes(opt.value);
  for (const box of document.querySelectorAll("#options .area"))
    box.open = !!key && !!box.querySelector(`[value="${key}"]`);
  $("#form .err").textContent = "";
  updateSelection();
  wizard.showModal();
  wizard.scrollTop = 0;
}
function canCreate() {
  return me?.admin || me?.bots > 0;
}
function chooseTarget(key) {
  const own = bots.filter((bot) => may(bot, "edit"));
  if (!own.length) return canCreate() ? openWizard(key) : message("Du darfst noch keinen Bot einstellen.");
  const dialog = $("#choose");
  $("#chooseTitle").textContent = findPack(key)?.name || presets[key]?.[0] || "Module kombinieren";
  $("#targets").replaceChildren();
  for (const bot of own) {
    const btn = document.createElement("button");
    btn.className = "outline";
    btn.disabled = pending.has(bot.id);
    const title = document.createElement("strong"),
      detail = document.createElement("small");
    title.textContent = bot.name;
    detail.textContent = bot.modules.includes(key)
      ? "Bereits aktiv"
      : bot.modules.length + " / " + moduleKeys.length + " Module";
    btn.append(title, detail);
    btn.onclick = () => {
      dialog.close();
      openWizard(key, bot);
    };
    $("#targets").append(btn);
  }
  $("#createTarget").onclick = () => {
    dialog.close();
    openWizard(key);
  };
  dialog.showModal();
}
document.querySelectorAll(".new").forEach((btn) => (btn.onclick = () => openWizard()));
$("#custom").onclick = () => chooseTarget();
document.querySelectorAll(".tile").forEach((btn) => (btn.onclick = () => chooseTarget(btn.dataset.key)));

// Die Anmeldung ist abgelaufen oder woanders beendet worden: zurück zur Anmeldeseite.
function expired(response) {
  if (response.status === 401 && !document.body.classList.contains("locked")) location.reload();
}
async function request(path = "", method = "GET", data, base = "/api/bots", limit = 22000) {
  let response;
  try {
    response = await fetch(base + path, {
      method,
      headers: data ? { "Content-Type": "application/json" } : {},
      body: data ? JSON.stringify(data) : undefined,
      signal: AbortSignal.timeout(limit),
    });
  } catch {
    throw Error("Keine Antwort vom lokalen Server. Bitte prüfe die Verbindung.");
  }
  expired(response);
  const result = response.status === 204 ? null : await response.json();
  if (!response.ok) throw Error(result?.error || "Anfrage fehlgeschlagen.");
  return result;
}
function render() {
  renderWorkspace();
  if (!$("#maps").hidden) renderMaps();
  const list = $("#list"),
    q = $("#query").value.toLowerCase().trim(),
    status = $("#filter").value;
  $("#count").textContent = bots.length;
  const filtered = bots.filter(
    (b) =>
      (!status ||
        status === (b.has_token ? b.status : "draft") ||
        (status === "starting" && b.status === "reconnecting")) &&
      [b.name, b.username, ...b.modules.map((k) => presets[k][0])].join(" ").toLowerCase().includes(q),
  );
  list.replaceChildren();
  function empty(title, details) {
    list.innerHTML = `<div class="empty">${icon("bot", 34)}<strong>${title}</strong>${details}</div>`;
  }
  if (!connected)
    return empty("Server nicht erreichbar", "Die Verbindung wird automatisch wiederhergestellt.");
  if (!bots.length)
    return canCreate()
      ? empty("Noch keine Instanzen", "Erstelle deinen ersten Bot, um loszulegen.")
      : empty("Noch nichts freigegeben", "Sobald dir jemand Zugriff auf einen Bot gibt, erscheint er hier.");
  if (!filtered.length) return empty("Keine Treffer", "Ändere den Suchbegriff oder den Statusfilter.");
  for (const b of filtered) {
    const row = document.createElement("article");
    row.className = "row";
    const running = !["stopped", "error"].includes(b.status);
    row.innerHTML = `${b.modules.length === 1 ? art(b.modules[0]) : icon("bot", 35)}
      <div class="info"><strong></strong><p></p><p class="err"></p></div>
      <span class="status ${b.status}">${b.has_token ? labels[b.status] : "Entwurf"}</span>
      <button class="mapLink">${icon("network")}Bot-Map</button>
      <button class="manage">${icon("sliders")}Verwalten</button>
      <button class="outline">${icon(running ? "stop" : "play", 16)}${!b.has_token ? "Einrichten" : running ? "Stoppen" : "Starten"}</button>
      <button class="icon" aria-label="Instanz löschen" title="Instanz löschen">${icon("trash", 19)}</button>`;
    const link = document.createElement("button");
    link.className = "botName";
    link.textContent = b.name;
    link.onclick = () => selectBot(b.id);
    row.querySelector("strong").append(link);
    row.querySelector("p").textContent = [
      b.username,
      b.guilds != null ? b.guilds + " Server" : "",
      b.modules.length === moduleKeys.length
        ? "Alle Module aktiv"
        : b.modules.map((k) => presets[k][0]).join(", "),
    ]
      .filter(Boolean)
      .join(" · ");
    row.querySelector(".err").textContent = b.error || "";
    row.querySelector(".manage").onclick = () => openWizard(null, b);
    row.querySelector(".mapLink").onclick = () => showMap(b.id);
    row.querySelector(".outline").onclick = () =>
      !b.has_token ? showMap(b.id) : change(b.id, running ? "stop" : "start");
    row.querySelector(".manage").hidden = !may(b, "edit");
    row.querySelector(".outline").hidden = !may(b, b.has_token ? "edit" : "owner");
    row.querySelector(".icon").hidden = !may(b, "owner");
    row.querySelector(".icon").onclick = () =>
      ask(
        "Instanz löschen?",
        "„" + b.name + "“ wird gestoppt und hier entfernt. Die Discord-Anwendung bleibt bestehen.",
        "Löschen",
        () => change(b.id, "delete"),
      );
    row.querySelectorAll("button").forEach((btn) => (btn.disabled = pending.has(b.id)));
    list.append(row);
  }
}
$("#query").oninput = render;
$("#filter").onchange = render;
async function refresh() {
  const n = ++version;
  try {
    const next = await request();
    if (n !== version) return;
    const changed = !connected || JSON.stringify(next) !== JSON.stringify(bots);
    if (!connected) log("Lokaler Server verbunden");
    connected = true;
    $("#server").className = "online";
    $("#server").textContent = "Server online";
    if (changed) {
      const prev = new Map(bots.map((b) => [b.id, b]));
      for (const b of next) {
        if (prev.get(b.id)?.status !== b.status)
          log(b.name + " · " + labels[b.status] + (b.error ? " · " + b.error : ""));
        prev.delete(b.id);
      }
      for (const b of prev.values()) log(b.name + " · Entfernt");
      bots = next;
      render();
    }
  } catch {
    if (n !== version) return;
    if (connected !== false) log("Verbindung zum Server verloren");
    connected = false;
    $("#server").className = "error";
    $("#server").textContent = "Server offline";
    render();
  }
}
// Rückfrage vor etwas, das sich nicht zurücknehmen lässt.
function ask(title, text, button, action) {
  $("#remove h2").textContent = title;
  $("#remove p").textContent = text;
  $("#confirm").textContent = button;
  $("#confirm").onclick = () => {
    $("#remove").close();
    action();
  };
  $("#remove").showModal();
}
async function change(id, op) {
  if (pending.has(id)) return;
  pending.add(id);
  render();
  try {
    if (op === "delete") await request("/" + id, "DELETE");
    else await request("/" + id + "/" + op, "POST");
  } catch (e) {
    message(e.message);
  } finally {
    pending.delete(id);
    await refresh();
    render();
  }
}
form.onsubmit = async (e) => {
  e.preventDefault();
  const values = new FormData(form),
    modules = values.getAll("module");
  const error = $("#form .err");
  error.textContent = "";
  const submit = $("#form [type=submit]");
  const current = editing;
  if (
    current &&
    current.name === values.get("name").trim() &&
    current.rules === values.get("rules").trim() &&
    modules.length === current.modules.length &&
    modules.every((k) => current.modules.includes(k))
  ) {
    wizard.close();
    return;
  }
  const controls = Array.from(form.querySelectorAll("button,input,textarea")).filter((el) => !el.disabled);
  controls.forEach((el) => (el.disabled = true));
  const caption = submit.textContent;
  submit.textContent = "Speichert …";
  wizard.oncancel = (event) => event.preventDefault();
  let b;
  try {
    const config = {
      name: values.get("name").trim(),
      modules,
      rules: values.get("rules").trim(),
    };
    if (current) {
      const latest = (await request()).find((bot) => bot.id === current.id);
      if (!latest) throw Error("Diese Instanz wurde entfernt.");
      if (
        latest.name !== current.name ||
        latest.rules !== current.rules ||
        latest.modules.join() !== current.modules.join()
      )
        throw Error("Die Einstellungen wurden in einem anderen Tab geändert. Öffne die Verwaltung erneut.");
    }
    b = await request("/" + current.id, "PUT", config);
  } catch (e) {
    error.textContent = e.message;
    error.scrollIntoView({ block: "center" });
    return;
  } finally {
    submit.textContent = caption;
    controls.forEach((el) => (el.disabled = false));
    wizard.oncancel = null;
  }
  wizard.close();
  $("#query").value = "";
  $("#filter").value = "";
  await refresh();
  if (!$("#instances").hidden) $("#instances").scrollIntoView({ block: "nearest" });
  log(b.name + " · Module gespeichert");
  const added = modules.some((key) => !current.modules.includes(key));
  message(
    "Änderungen für " +
      b.name +
      " gespeichert." +
      (added && b.servers.length ? " /setup zeigt in Discord, ob dem Bot dafür Rechte fehlen." : ""),
  );
};
async function monitor() {
  await refresh();
  setTimeout(monitor, document.hidden ? 10000 : 2500);
}
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) refresh();
});

// Guided setup. Draft creation and token entry are separate requests.
let draftModule,
  tokenBot,
  selectedBot = "",
  selectedServer = "";
function newDraft(key) {
  draftModule = key;
  $("#draftForm").reset();
  $("#draft .err").textContent = "";
  $("#draft").showModal();
  $("#draftForm input").focus();
}
function editToken(bot) {
  tokenBot = bot;
  $("#connectName").textContent = bot.name;
  $("#replaceWarning").hidden = !bot.has_token;
  $("#connect .err").textContent = "";
  $("#connect").showModal();
}
$("#connect").onclose = () => $("#tokenForm").reset();
for (const id of ["draft", "connect"]) {
  const dialog = $("#" + id),
    editor = dialog.querySelector("form");
  editor.onsubmit = async (event) => {
    event.preventDefault();
    const data = new FormData(editor);
    const controls = Array.from(editor.querySelectorAll("input,button"));
    controls.forEach((el) => (el.disabled = true));
    dialog.oncancel = (e) => e.preventDefault();
    let result;
    try {
      result =
        id === "draft"
          ? await request("", "POST", { name: data.get("name").trim() })
          : await request("/" + tokenBot.id + "/token", "PUT", { token: data.get("token").trim() });
    } catch (error) {
      editor.querySelector(".err").textContent = error.message;
      return;
    } finally {
      controls.forEach((el) => (el.disabled = false));
      dialog.oncancel = null;
    }
    editor.reset();
    dialog.close();
    await refresh();
    activeId = result.id;
    showMap(result.id);
    if (id === "draft" && draftModule) openWizard(draftModule, result);
    if (id === "connect") message("Token gespeichert. Discord prüft ihn beim Start.");
  };
}
const tutorials = {
  ping: [
    "Aktiviere Basics und speichere die Auswahl.",
    "Starte den Bot und lade ihn auf deinen Server ein.",
    "Gib /ping in einem Textkanal ein. Der Bot antwortet mit Pong und der Latenz.",
  ],
  music: [
    "Erlaube dem Bot, Sprachkanäle zu betreten und zu sprechen.",
    "Öffne /menu im Textchat, wähle „Musik & Sprache“ und dann „Titel suchen oder Link öffnen“. Gib einen Namen oder Link ein.",
    "Betritt zum Abspielen einen Sprachkanal. Links lädt der Bot mit yt-dlp. Fehlt die Datei zu einem Spotify-Link, klicke auf „Datei zuordnen“ und sende deine eigene Datei mit /upload im selben Textkanal.",
    "Unter „Jetzt läuft“ steuerst du die Wiedergabe per Schaltfläche. „Klang“ oder /volume öffnet Lautstärke, Bass, Höhen und Effekte, eigene Listen speichert /playlist save.",
    "Sounds legst du unten im Soundboard oder mit /manage sound add an. Jeder bekommt auf dem Server seinen eigenen Befehl. Mit /sound intro läuft einer, wenn du den Sprachkanal betrittst.",
    "Mit /dj legst du eine Rolle fest, die die Musik steuert. Alle anderen stimmen mit /skip ab.",
    "/autoplay spielt nach dem letzten Titel Ähnliches weiter. Mit /stay bleibt der Bot dauerhaft im Kanal, auf Wunsch mit Radio. /lyrics zeigt den Songtext.",
  ],
  rules: [
    "Aktiviere Regeln und hinterlege den Text im Feld „Serverregeln“.",
    "Speichere die Auswahl. Der Text gilt für alle Server dieses Bots.",
    "Rufe /rules in Discord auf, um die Regeln anzuzeigen.",
  ],
  reaction: [
    "Erlaube „Rollen verwalten“, „Reaktionen hinzufügen“ und „Nachrichtenverlauf anzeigen“. Ordne die Bot-Rolle über der Zielrolle ein.",
    "Aktiviere in Discord den Entwicklermodus und kopiere die ID einer Nachricht.",
    "Rufe im selben Kanal /reactionrole add auf und wähle Nachrichten-ID, Emoji und Rolle. Teste mit einer Reaktion.",
    "/rolepanel sendet stattdessen eine Nachricht mit Rollen zum Anklicken.",
  ],
  giveaway: [
    "Aktiviere das Modul und erlaube dem Bot, Nachrichten mit eingebetteten Inhalten zu senden.",
    "Rufe als Serververwaltung /giveaway start auf und gib Preis und Dauer in Minuten an.",
    "Optional legst du Bedingungen fest: eine Rolle, ein Level, eine Mindestzeit auf dem Server oder eine Rolle mit mehr Losen.",
    "Mitglieder nehmen per Button teil. Mit /giveaway list siehst du die laufenden Gewinnspiele.",
  ],
  moderation: [
    "Erlaube dem Bot, Mitglieder zu moderieren und Nachrichten zu verwalten. Beachte die Rollenhierarchie.",
    "Mit /timeout kannst du ein Mitglied für eine Anzahl Minuten stummschalten. /kick und /ban entfernen es, /ban auch auf Zeit.",
    "/warn add verwarnt mit Verlauf. /warn auto bestraft ab einer Anzahl von Verwarnungen von selbst.",
    "/clear löscht Nachrichten dauerhaft. Prüfe vor dem Absenden Kanal, Anzahl und Mitglied.",
  ],
  poll: [
    "Erlaube dem Bot und deiner Rolle, Umfragen zu erstellen.",
    "Starte /poll in einem Kanal mit einer Frage und zwei bis zehn Antworten.",
    "Wähle optional eine Dauer und Mehrfachauswahl. Ohne Zeitangabe läuft die Umfrage 24 Stunden.",
  ],
  welcome: [
    "Schalte im Discord Developer Portal unter „Bot“ den „Server Members Intent“ ein und starte den Bot danach neu. Ohne ihn meldet Discord neue Mitglieder nicht.",
    "Rufe /welcome message auf und wähle Kanal und Text. {user}, {server} und {anzahl} ersetzt der Bot.",
    "Mit /welcome role vergibst du automatisch eine Rolle. Der Bot braucht dafür „Rollen verwalten“ und eine höhere Rolle. /welcome test zeigt dir die Begrüßung vorab.",
    "/welcome picture fügt eine Bildkarte hinzu, dafür braucht der Rechner des Bots FFmpeg. /welcome private schreibt eine Direktnachricht, /welcome goodbye verabschiedet.",
  ],
  automod: [
    "Erlaube dem Bot „Server verwalten“ und „Mitglieder moderieren“. Er richtet die Filter direkt in Discords AutoMod ein.",
    "Schalte Filter einzeln ein, zum Beispiel /automod words oder /automod invites. /automod show zeigt, was aktiv ist.",
    "Die Filter arbeiten auch weiter, wenn der Bot offline ist. /automod off schaltet sie ab.",
  ],
  logs: [
    "Schalte im Developer Portal unter „Bot“ den „Message Content Intent“ und den „Server Members Intent“ ein. Sonst fehlen gelöschte Texte und Beitritte.",
    "Lege mit /logs channel einen Kanal fest, den nur dein Team sieht.",
    "Mit /logs events schaltest du einzelne Arten von Einträgen ab.",
  ],
  protection: [
    "Schalte den „Server Members Intent“ ein und setze die Bot-Rolle weit nach oben.",
    "/antiraid on greift ein, wenn zu viele auf einmal beitreten. /antiraid age kickt sehr neue Konten.",
    "/verify setup sendet eine Schaltfläche. Erst nach der Bestätigung bekommen Neue die gewählte Rolle.",
  ],
  tickets: [
    "Erlaube dem Bot, Kanäle und Rollen zu verwalten.",
    "Rufe /manage ticket setup auf und wähle den Kanal, in dem Mitglieder Tickets öffnen sollen, und die Rolle deines Teams.",
    "Dein Team übernimmt mit /ticket claim und beendet mit /ticket close. Der Verlauf wird gespeichert.",
  ],
  custom: [
    "/command add legt einen eigenen Slash-Befehl mit Antwort an. Je Server sind 100 möglich, zusammen mit den Sounds.",
    "/embed gestaltet eine Nachricht, /schedule add sendet sie später oder regelmäßig.",
    "/autoreply antwortet auf Wörter. Dafür muss im Developer Portal der „Message Content Intent“ eingeschaltet sein.",
  ],
  backup: [
    "/backup create sichert Rollen, Kanäle und ihre Rechte. Nachrichten und Mitglieder sind nicht enthalten.",
    "/backup restore legt an, was fehlt. Vorhandenes bleibt unverändert.",
    "Mit export und import überträgst du den Aufbau auf einen anderen Server.",
  ],
  levels: [
    "Mitglieder sammeln XP durch Schreiben und im Sprachkanal. /rank zeigt den Stand als Karte.",
    "/level reward vergibt ab einem Level eine Rolle. Die Bot-Rolle muss darüber stehen.",
    "/level ignore nimmt Kanäle aus, /level rate ändert das Tempo.",
  ],
  community: [
    "/starboard on wählt einen Kanal für Nachrichten mit vielen Sternen.",
    "/manage birthday channel legt fest, wo der Bot gratuliert. Mitglieder tragen sich mit /birthday set ein.",
    "/manage suggestion channel öffnet Vorschläge mit Abstimmung. /remind me und /afk funktionieren sofort.",
  ],
  stats: [
    "Schalte den „Server Members Intent“ ein und erlaube dem Bot „Server verwalten“, damit er Einladungen zuordnen kann.",
    "/invites zeigt, wer wen eingeladen hat, /activity die letzten 30 Tage.",
    "/counter add legt einen Kanal an, dessen Name zum Beispiel die Mitgliederzahl zeigt.",
  ],
  events: [
    "Wer „Veranstaltungen verwalten“ darf, legt mit /event create einen Termin an. /events zeigt allen die nächsten.",
    "Mitglieder sagen per Schaltfläche zu oder ab.",
    "Vor dem Beginn erinnert der Bot alle Zusagen.",
  ],
  voice: [
    "/manage room setup legt einen Sprachkanal an. Wer ihn betritt, bekommt einen eigenen Raum, der leer wieder verschwindet.",
    "/tts say liest vor, /manage tts channel liest einen ganzen Kanal mit. Für den Kanal brauchst du den „Message Content Intent“.",
    "/record start nimmt höchstens 45 Minuten auf. Zu hören ist nur, wer per Schaltfläche zustimmt.",
  ],
  economy: [
    "Mitglieder holen mit /money daily und /money work Spielgeld. Es hat keinen echten Wert.",
    "/manage shop add bietet Rollen oder eigene Dinge an. Für Rollen braucht der Bot „Rollen verwalten“.",
    "/casino bietet Automat, Münzwurf, Roulette und Blackjack um Spielgeld.",
  ],
  games: [
    "/game startet Tic-Tac-Toe, Vier gewinnt, Galgenraten, Quiz und mehr. Ist Spielgeld aktiv, gibt es kleine Gewinne.",
    "/counting macht einen Kanal zum Zählkanal. Dafür brauchst du den „Message Content Intent“.",
    "/meme holt ein zufälliges Bild von Reddit, ohne Inhalte ab 18.",
  ],
  cards: [
    "Jedes Mitglied zieht mit /cards pull stündlich eine Karte mit eigenen Figuren.",
    "/cards album zeigt die Sammlung, /cards trade bietet einen Tausch an.",
    "Doppelte Karten verkauft /cards sell gegen Spielgeld, wenn das Modul aktiv ist.",
  ],
  feeds: [
    "Rufe /feed add auf und wähle Twitch, YouTube, Reddit oder RSS, die Quelle und den Zielkanal.",
    "Der Bot prüft alle fünf Minuten und meldet nur, was danach neu dazukommt.",
    "Für Twitch muss yt-dlp neben dem Programm liegen. Reddit begrenzt Abrufe ohne Konto, dort können Meldungen fehlen.",
  ],
  translate: [
    "/translate übersetzt einen Text in 16 Sprachen.",
    "Oder: Rechtsklick auf eine Nachricht, „Apps“, „Übersetzen“. Das Ergebnis siehst nur du.",
    "Die Texte gehen an den kostenlosen Dienst MyMemory. Er begrenzt die Menge pro Tag. Übersetze nichts Vertrauliches.",
  ],
  ai: [
    "Lege in der Claude Console einen API-Schlüssel an und trage ihn unten ein. Anthropic berechnet jede Antwort deinem Konto. Setze dort am besten ein Ausgabenlimit.",
    "Mitglieder fragen mit /ai ask oder erwähnen den Bot. /manage ai channel lässt ihn in einem Kanal auf alles antworten, dafür brauchst du den „Message Content Intent“.",
    "/manage ai persona gibt ihm eine Rolle, /manage ai model wählt ein günstigeres Modell, /manage ai limit begrenzt die Fragen je Mitglied und Tag.",
    "Fragen, Namen und die letzten Nachrichten des Gesprächs gehen an Anthropic. Sag das deinen Mitgliedern.",
  ],
};
function lesson(bot, key) {
  const dialog = $("#lesson");
  $("#lessonTitle").innerHTML = art(key) + presets[key][0];
  $("#lessonBot").textContent = bot.name + " · " + (bot.modules.includes(key) ? "Aktiviert" : "Deaktiviert");
  $("#lesson ol").replaceChildren(
    ...tutorials[key].map((text) => {
      const li = document.createElement("li");
      li.textContent = text;
      return li;
    }),
  );
  $("#lesson code").textContent = commands[key];
  const edits = may(bot, "edit");
  $("#lessonEdit").hidden = !edits;
  $("#openSettings").hidden = !edits || !adjustable.includes(key) || !bot.modules.includes(key);
  $("#openSettings").onclick = () => {
    dialog.close();
    openSettings(bots.find((b) => b.id === bot.id) || bot, key);
  };
  $("#openKey").hidden = key !== "ai" || !may(bot, "owner");
  $("#openKey").textContent = bot.has_ai_key ? "API-Schlüssel ändern" : "API-Schlüssel eintragen";
  $("#openKey").onclick = () => editKey(bot);
  $("#openSounds").hidden = !edits || key !== "music";
  // Musikquellen gelten für alle Bots.
  $("#openSources").hidden = !me.admin || key !== "music";
  $("#openSounds").onclick = () => openSounds(bots.find((b) => b.id === bot.id) || bot);
  $("#lessonEdit").textContent = bot.modules.includes(key) ? "Verwalten" : "Modul einrichten";
  $("#lessonEdit").onclick = () => {
    dialog.close();
    openWizard(key, bots.find((b) => b.id === bot.id) || bot);
  };
  dialog.showModal();
}
// Einstellungen eines Moduls je Server
const settingsDialog = $("#settings"),
  settingsForm = $("#settingsForm"),
  settingsServer = $("#settingsServer"),
  settingsFields = $("#settingsFields"),
  settingsError = $("#settingsForm .err");
let settingsBot,
  settingsModule,
  places,
  settingsRun = 0;
function field(text, control, hint) {
  const label = document.createElement("label");
  label.append(text, control);
  if (hint) {
    const small = document.createElement("small");
    small.textContent = hint;
    label.append(small);
  }
  return label;
}
// kind: channel, category, role oder assign (Rolle, die der Bot selbst vergibt)
function pick(name, kind, value, none) {
  const select = document.createElement("select");
  select.name = name;
  const roles = kind === "role" || kind === "assign";
  const all = roles
    ? places.roles
    : places.channels.filter((c) => c.category === (kind === "category"));
  select.append(new Option(none, ""));
  for (const entry of all) {
    const blocked = kind === "assign" && !entry.assignable;
    const prefix = roles ? "@" : kind === "channel" ? "#" : "";
    const option = new Option(prefix + entry.name + (blocked ? " (kann der Bot nicht vergeben)" : ""), entry.id);
    // Eine gesperrte Auswahl fehlt in den Formulardaten, die aktuelle bleibt deshalb wählbar.
    option.disabled = blocked && entry.id !== value;
    select.append(option);
  }
  if (value && !all.some((entry) => entry.id === value))
    select.append(new Option(roles ? "Gelöschte Rolle" : "Gelöschter Kanal", value));
  select.value = value || "";
  return select;
}
function textBox(name, value, max, rows = 2) {
  const box = document.createElement("textarea");
  Object.assign(box, { name, value, maxLength: max, rows });
  return box;
}
function numberBox(name, value, min, max) {
  const box = document.createElement("input");
  Object.assign(box, { type: "number", name, min, max, value, required: true });
  return box;
}
function tick(name, text, checked, value = "on") {
  const label = document.createElement("label"),
    box = document.createElement("input");
  label.className = "check";
  Object.assign(box, { type: "checkbox", name, value, checked });
  label.append(box, text);
  return label;
}
// Liste mit beliebig vielen Zeilen, zum Beispiel Belohnungen.
function lines(title, items, make, add) {
  const group = document.createElement("fieldset"),
    legend = document.createElement("legend"),
    more = document.createElement("button");
  legend.textContent = title;
  more.type = "button";
  more.className = "text";
  more.innerHTML = icon("plus", 15);
  more.append(add);
  const line = (item) => {
    const row = document.createElement("div"),
      remove = document.createElement("button");
    row.className = "line";
    remove.type = "button";
    remove.className = "icon";
    remove.innerHTML = icon("trash", 16);
    remove.setAttribute("aria-label", "Zeile entfernen");
    remove.onclick = () => row.remove();
    row.append(...make(item), remove);
    return row;
  };
  more.onclick = () => {
    const row = line();
    more.before(row);
    row.querySelector("input,select").focus();
  };
  group.append(legend, ...items.map(line), more);
  return group;
}
function named(control, name) {
  control.setAttribute("aria-label", name);
  return control;
}
const id = (data, name) => data.get(name) || null;
const settingForms = {
  welcome: {
    intro: "In den Texten ersetzt der Bot {user}, {server} und {anzahl}.",
    build: (v) => [
      field("Begrüßen in", pick("channel", "channel", v.channel, "Nicht begrüßen")),
      field("Begrüßung", textBox("text", v.text, 1000)),
      tick("picture", "Bild mit Name und Profilbild anhängen", v.picture),
      field("Rolle für neue Mitglieder", pick("role", "assign", v.role, "Keine Rolle")),
      field("Direktnachricht", textBox("private", v.private, 1000), "Leer lassen, wenn der Bot keine senden soll."),
      field("Verabschieden in", pick("bye_channel", "channel", v.bye_channel, "Nicht verabschieden")),
      field("Abschied", textBox("bye", v.bye, 1000)),
    ],
    read: (f) => ({
      channel: id(f, "channel"),
      text: f.get("text"),
      picture: f.has("picture"),
      role: id(f, "role"),
      private: f.get("private"),
      bye_channel: id(f, "bye_channel"),
      bye: f.get("bye"),
    }),
  },
  logs: {
    intro: "Wähle einen Kanal, den nur dein Team sieht.",
    kinds: {
      messages: "Gelöschte und bearbeitete Nachrichten",
      members: "Beitritte und Austritte",
      moderation: "Moderation",
      voice: "Sprachkanäle",
      server: "Kanäle und Rollen",
    },
    build(v) {
      const group = document.createElement("fieldset"),
        legend = document.createElement("legend");
      legend.textContent = "Was protokolliert wird";
      group.append(
        legend,
        ...Object.entries(this.kinds).map(([key, text]) => tick("kind", text, !v.off.includes(key), key)),
      );
      return [field("Protokollkanal", pick("channel", "channel", v.channel, "Kein Protokoll")), group];
    },
    read(f) {
      const on = f.getAll("kind");
      return { channel: id(f, "channel"), off: Object.keys(this.kinds).filter((key) => !on.includes(key)) };
    },
  },
  tickets: {
    intro: "Mitglieder öffnen Tickets per Schaltfläche. Nur sie selbst und dein Team sehen den Kanal.",
    build: (v) => [
      field("Rolle deines Teams", pick("team", "role", v.team, "Tickets abgeschaltet")),
      field("Kategorie für neue Tickets", pick("category", "category", v.category, "Ohne Kategorie")),
      field("Verlauf geschlossener Tickets", pick("log", "channel", v.log, "Nicht speichern")),
      field(
        "Schaltfläche senden in",
        pick("panel", "channel", v.panel, "Jetzt keine senden"),
        "Beim Speichern sendet der Bot dort eine Nachricht mit der Schaltfläche „Ticket öffnen“.",
      ),
      field(
        "Text über der Schaltfläche",
        textBox("text", v.text, 1000),
        "Leer: „Du brauchst Hilfe? Öffne ein Ticket. Nur du und das Team sehen es.“",
      ),
    ],
    read: (f) => ({
      team: id(f, "team"),
      category: id(f, "category"),
      log: id(f, "log"),
      panel: id(f, "panel"),
      text: f.get("text"),
    }),
  },
  levels: {
    intro: "Im Text ersetzt der Bot {user} und {level}. Die Punkte deiner Mitglieder bleiben beim Speichern erhalten.",
    build: (v) => [
      tick("announce", "Aufstiege melden", !v.silent),
      field("Melden in", pick("channel", "channel", v.channel, "Dort, wo geschrieben wurde")),
      field("Text", textBox("text", v.text, 500)),
      field("Tempo in Prozent", numberBox("rate", v.rate, 10, 1000), "100 ist normal, 200 doppelt so schnell."),
      lines(
        "Rollen als Belohnung",
        v.rewards,
        (item) => [
          named(numberBox("level", item?.level ?? "", 1, 500), "Ab Level"),
          named(pick("reward", "assign", item?.role, "Rolle wählen"), "Rolle"),
        ],
        "Belohnung hinzufügen",
      ),
      lines(
        "Kanäle ohne Punkte",
        v.ignored,
        (item) => [named(pick("ignored", "channel", item, "Kanal wählen"), "Kanal")],
        "Kanal hinzufügen",
      ),
    ],
    read(f) {
      const roles = f.getAll("reward");
      return {
        channel: id(f, "channel"),
        silent: !f.has("announce"),
        text: f.get("text"),
        rate: Number(f.get("rate")),
        // Zeilen ohne Auswahl zählen nicht.
        rewards: f
          .getAll("level")
          .map((level, i) => ({ level: Number(level), role: roles[i] }))
          .filter((reward) => reward.role),
        ignored: f.getAll("ignored").filter(Boolean),
      };
    },
  },
  feeds: {
    intro: "Der Bot prüft alle fünf Minuten und meldet, was neu dazukommt.",
    submit: "Abonnieren",
    kinds: { youtube: "YouTube-Kanal", twitch: "Twitch-Kanal", reddit: "Reddit", rss: "RSS oder Atom" },
    build(v) {
      const list = document.createElement("ul"),
        kind = document.createElement("select"),
        source = document.createElement("input");
      for (const feed of v) {
        const li = document.createElement("li"),
          text = document.createElement("span"),
          remove = document.createElement("button");
        const channel = places.channels.find((c) => c.id === feed.channel);
        text.textContent =
          `${feed.name} · ${this.kinds[feed.kind] || feed.kind} → ` +
          (channel ? "#" + channel.name : "gelöschter Kanal") +
          (feed.failing ? " · nicht erreichbar" : "");
        remove.type = "button";
        remove.className = "icon";
        remove.innerHTML = icon("trash", 16);
        remove.setAttribute("aria-label", feed.name + " nicht mehr melden");
        remove.onclick = () => runSettings("/feeds/" + feed.id, "DELETE");
        li.append(text, remove);
        list.append(li);
      }
      if (!v.length) list.textContent = "Noch keine Meldungen eingerichtet.";
      kind.name = "kind";
      kind.append(...Object.entries(this.kinds).map(([key, name]) => new Option(name, key)));
      Object.assign(source, { name: "source", required: true, maxLength: 300, autocomplete: "off" });
      source.placeholder = "Link oder Name, z. B. @kanal";
      const channel = pick("channel", "channel", null, "Kanal wählen");
      channel.required = true;
      return [
        list,
        field("Quelle", kind),
        field("Link oder Name", source),
        field("Melden in", channel),
        field("Rolle erwähnen", pick("role", "role", null, "Niemanden")),
      ];
    },
    read: (f) => ({
      kind: f.get("kind"),
      source: f.get("source").trim(),
      channel: f.get("channel"),
      role: id(f, "role"),
    }),
  },
};
function showSettings(settings) {
  settingsFields.replaceChildren(...settingForms[settingsModule].build(settings[settingsModule]));
  settingsFields.hidden = $("#settingsSave").hidden = false;
}
// Nur die letzte Anfrage zählt, falls inzwischen ein anderer Server gewählt wurde.
async function runSettings(path, method = "GET", data) {
  const run = ++settingsRun;
  const save = $("#settingsSave"),
    caption = save.textContent;
  settingsError.textContent = "";
  const controls = Array.from(settingsForm.querySelectorAll("button:not(.close),input,select,textarea")).filter(
    (el) => el !== settingsServer && !el.disabled,
  );
  controls.forEach((el) => (el.disabled = true));
  if (data) save.textContent = path === "/feeds" ? "Wird geprüft …" : "Speichert …";
  try {
    // Twitch- und YouTube-Quellen zu prüfen dauert länger.
    const base = "/api/bots/" + settingsBot + "/servers/" + settingsServer.value;
    const result = await request(path, method, data, base, 90000);
    if (run !== settingsRun) return false;
    if (method === "GET") places = result.places;
    showSettings(method === "GET" ? result.settings : result);
    return true;
  } catch (error) {
    if (run === settingsRun) settingsError.textContent = error.message;
    return false;
  } finally {
    controls.forEach((el) => (el.disabled = false));
    save.textContent = caption;
    if (run === settingsRun) $("#settingsState").hidden = true;
  }
}
function loadSettings() {
  settingsFields.replaceChildren();
  settingsFields.hidden = $("#settingsSave").hidden = true;
  $("#settingsState").hidden = false;
  runSettings("/settings");
}
function openSettings(bot, key) {
  const config = settingForms[key];
  settingsBot = bot.id;
  settingsModule = key;
  $("#settingsTitle").innerHTML = art(key) + presets[key][0];
  $("#settingsIntro").textContent = config.intro;
  $("#settingsSave").textContent = config.submit || "Speichern";
  $("#settingsHelp").onclick = () => {
    settingsDialog.close();
    lesson(bots.find((b) => b.id === bot.id) || bot, key);
  };
  settingsServer.replaceChildren(...bot.servers.map((s) => new Option(s.name || s.id, s.id)));
  settingsServer.parentElement.hidden = !bot.servers.length;
  settingsError.textContent = "";
  settingsDialog.showModal();
  if (bot.servers.length) return loadSettings();
  settingsFields.hidden = $("#settingsSave").hidden = $("#settingsState").hidden = true;
  settingsError.textContent = "Starte den Bot und lade ihn auf einen Server ein, dann kannst du ihn hier einstellen.";
}
settingsServer.onchange = loadSettings;
settingsDialog.onclose = () => {
  // Das Ereignis kommt verspätet, der Dialog kann schon wieder offen sein.
  if (settingsDialog.open) return;
  settingsRun++;
  settingsFields.replaceChildren();
};
settingsForm.onsubmit = async (event) => {
  event.preventDefault();
  const module = settingsModule,
    data = settingForms[module].read(new FormData(settingsForm));
  const feed = module === "feeds";
  if (!(await runSettings(feed ? "/feeds" : "/settings/" + module, feed ? "POST" : "PUT", data))) return;
  if (!feed) settingsDialog.close();
  message(presets[module][0] + (feed ? " · Abo angelegt." : " · Gespeichert."));
};
// Profil & Status. Den Status merkt sich dieser Server, das Profil liegt bei Discord.
const persona = $("#persona"),
  personaForm = $("#personaForm"),
  personaFields = $("#personaFields"),
  personaServer = $("#personaServer"),
  personaError = $("#personaForm .err");
let personaBot,
  personaTab,
  personaData,
  personaImages = {},
  personaRun = 0;
const statuses = {
  online: "Online",
  idle: "Abwesend",
  dnd: "Bitte nicht stören",
  invisible: "Unsichtbar",
};
// Auswahltext und wie Discord die Aktivität anzeigt.
const activities = {
  playing: ["Spielt", (text) => "Spielt " + text],
  listening: ["Hört", (text) => "Hört " + text + " zu"],
  watching: ["Schaut", (text) => "Schaut " + text],
  competing: ["Tritt an in", (text) => "Tritt an in: " + text],
  custom: ["Eigener Text", (text) => text],
  streaming: ["Streamt", (text) => "Streamt " + text],
};
function showPicture(target, url, size) {
  target.innerHTML = icon("bot", size);
  if (!url) return;
  const image = new Image();
  image.alt = "";
  // Ohne Internet bleibt das Symbol stehen.
  image.onload = () => target.replaceChildren(image);
  image.src = url;
}
function activityLine(item) {
  const kind = document.createElement("select"),
    text = document.createElement("input"),
    url = document.createElement("input");
  kind.name = "kind";
  kind.append(...Object.entries(activities).map(([key, [name]]) => new Option(name, key)));
  kind.value = item?.kind || "playing";
  Object.assign(text, { name: "text", value: item?.text || "", maxLength: 128, required: true, autocomplete: "off" });
  Object.assign(url, { type: "url", name: "url", value: item?.url || "", maxLength: 300, autocomplete: "off" });
  url.placeholder = "https://twitch.tv/…";
  const update = () => {
    url.hidden = kind.value !== "streaming";
    url.required = !url.hidden;
  };
  kind.onchange = update;
  update();
  return [named(kind, "Art"), named(text, "Text"), named(url, "Link zum Stream")];
}
function imageField(key, title, hint) {
  const group = document.createElement("fieldset"),
    legend = document.createElement("legend"),
    file = document.createElement("input"),
    remove = document.createElement("button"),
    small = document.createElement("small");
  legend.textContent = title;
  Object.assign(file, { type: "file", accept: "image/png,image/jpeg,image/gif" });
  named(file, title);
  remove.type = "button";
  remove.className = "text";
  remove.innerHTML = icon("trash", 15) + "Entfernen";
  remove.hidden = !personaData[key];
  small.textContent = hint;
  file.onchange = () => {
    const chosen = file.files[0];
    personaError.textContent = "";
    if (!chosen) return;
    if (chosen.size > 8 * 1024 * 1024) {
      file.value = "";
      personaError.textContent = "Ein Bild darf höchstens 8 MiB groß sein.";
      return;
    }
    const reader = new FileReader(),
      run = personaRun;
    reader.onload = () => {
      if (run !== personaRun) return;
      personaImages[key] = reader.result;
      remove.hidden = false;
      preview();
    };
    reader.readAsDataURL(chosen);
  };
  remove.onclick = () => {
    file.value = "";
    // Ein bloß ausgesuchtes Bild verwerfen, ein gespeichertes bei Discord löschen.
    if (personaData[key]) personaImages[key] = null;
    else delete personaImages[key];
    remove.hidden = true;
    preview();
  };
  const row = document.createElement("div");
  row.className = "line";
  row.append(file, remove);
  group.append(legend, row, small);
  return group;
}
function textLine(name, value, min, max) {
  const box = document.createElement("input");
  Object.assign(box, { name, value, minLength: min, maxLength: max, required: min > 0, autocomplete: "off" });
  return box;
}
const personaTabs = {
  presence: {
    path: "/presence",
    build(v) {
      const status = document.createElement("select");
      status.name = "status";
      status.append(...Object.entries(statuses).map(([key, name]) => new Option(name, key)));
      status.value = v.status;
      const rows = lines("Aktivität", v.lines, activityLine, "Aktivität hinzufügen");
      rows.classList.add("activities");
      const hint = document.createElement("small");
      hint.textContent = "{server} zeigt die Zahl der Server, {mitglieder} die aller Mitglieder.";
      rows.append(hint);
      return [
        field("Status", status),
        rows,
        field(
          "Wechsel nach Sekunden",
          numberBox("every", v.every, 15, 3600),
          "Bei mehreren Aktivitäten zeigt der Bot sie reihum.",
        ),
        tick("song", "Läuft Musik, stattdessen den Titel zeigen", v.song),
      ];
    },
    read(f) {
      const text = f.getAll("text"),
        url = f.getAll("url");
      return {
        status: f.get("status"),
        lines: f.getAll("kind").map((kind, i) => ({
          kind,
          text: text[i],
          ...(kind === "streaming" ? { url: url[i].trim() } : {}),
        })),
        every: Number(f.get("every")),
        song: f.has("song"),
      };
    },
  },
  profile: {
    path: "/profile",
    build: (v) => [
      field("Name", textLine("username", v.username, 2, 32), "Discord erlaubt nur wenige Namenswechsel pro Stunde."),
      field("Über mich", textBox("about", v.about, 400, 3)),
      imageField("avatar", "Profilbild", "PNG, JPEG oder GIF bis 8 MiB, am besten quadratisch."),
      imageField("banner", "Banner", "PNG, JPEG oder GIF bis 8 MiB, am besten 680 × 240 Pixel."),
    ],
    // Nur Geändertes senden, Discord zählt jeden Namenswechsel.
    read(f) {
      const data = { ...personaImages };
      for (const key of ["username", "about"]) {
        const value = f.get(key).trim();
        if (value !== personaData[key].trim().replace(/\r?\n/g, "\n")) data[key] = value;
      }
      return data;
    },
  },
  local: {
    get path() {
      return "/servers/" + personaServer.value + "/profile";
    },
    build: (v) => [
      field("Name auf diesem Server", textLine("nick", v.nick || "", 0, 32), "Leer: der Name aus dem Profil."),
      imageField("avatar", "Profilbild auf diesem Server", "Ohne eigenes Bild gilt das aus dem Profil."),
      imageField("banner", "Banner auf diesem Server", "Ohne eigenes Banner gilt das aus dem Profil."),
    ],
    read(f) {
      const nick = f.get("nick").trim();
      return { ...personaImages, ...(nick !== (personaData.nick || "") ? { nick } : {}) };
    },
  },
};
// Zeigt den Bot so, wie er nach dem Speichern aussieht.
function preview() {
  const bot = personaBot,
    face = $("#persona .face"),
    data = personaData || {},
    f = new FormData(personaForm);
  const image = (key) => (key in personaImages ? personaImages[key] : data[key]);
  const presence = personaTab === "presence" ? personaTabs.presence.read(f) : bot.presence;
  const line = presence.lines[0];
  const text = line?.text.replaceAll("{server}", bot.servers.length).replaceAll("{mitglieder}", "…");
  const own = personaTab === "presence" ? bot.avatar : image("avatar") || (personaTab === "local" && bot.avatar);
  face.className = "face " + presence.status;
  face.querySelector("strong").textContent =
    f.get("nick") || f.get("username") || bot.username?.replace(/#\d+$/, "") || bot.name;
  face.querySelector("p").textContent = text ? activities[line.kind][1](text) : statuses[presence.status];
  if (face.dataset.picture !== (own || "")) {
    face.dataset.picture = own || "";
    showPicture(face.querySelector(".facePicture"), own, 30);
  }
  const banner = personaTab === "presence" ? null : image("banner");
  face.querySelector(".faceBanner").style.backgroundImage = banner ? `url("${banner}")` : "";
}
function showPersona(data) {
  personaData = data;
  personaImages = {};
  personaFields.replaceChildren(...personaTabs[personaTab].build(data));
  personaFields.hidden = $("#personaSave").hidden = false;
  preview();
}
// Nur die letzte Anfrage zählt, falls inzwischen ein anderer Bereich gewählt wurde.
async function loadPersona() {
  const run = ++personaRun,
    bot = personaBot,
    tab = personaTabs[personaTab];
  personaError.textContent = "";
  personaFields.replaceChildren();
  personaFields.hidden = $("#personaSave").hidden = true;
  $("#personaState").hidden = true;
  $("#personaPlace").hidden = personaTab !== "local" || !bot.servers.length;
  personaData = null;
  personaImages = {};
  preview();
  if (personaTab === "presence") return showPersona(bot.presence);
  if (!bot.has_token) {
    personaError.textContent = "Hinterlege zuerst den Token, dann kannst du das Profil hier ändern.";
    return;
  }
  if (personaTab === "local" && !bot.servers.length) {
    personaError.textContent = "Starte den Bot und lade ihn auf einen Server ein, dann kannst du ihn hier anpassen.";
    return;
  }
  $("#personaState").hidden = false;
  try {
    const data = await request("/" + bot.id + tab.path, "GET", null, "/api/bots", 60000);
    if (run === personaRun) showPersona(data);
  } catch (error) {
    if (run === personaRun) personaError.textContent = error.message;
  } finally {
    if (run === personaRun) $("#personaState").hidden = true;
  }
}
function choosePersona(tab) {
  personaTab = tab;
  for (const button of document.querySelectorAll("#persona [role=tab]")) {
    const on = button.dataset.tab === tab;
    button.setAttribute("aria-selected", on);
    button.tabIndex = on ? 0 : -1;
  }
  loadPersona();
}
function openPersona(bot) {
  personaBot = bot;
  personaServer.replaceChildren(...bot.servers.map((s) => new Option(s.name || s.id, s.id)));
  choosePersona("presence");
  persona.showModal();
  persona.scrollTop = 0;
}
const personaButtons = Array.from(document.querySelectorAll("#persona [role=tab]"));
personaButtons.forEach((button, i) => {
  button.onclick = () => choosePersona(button.dataset.tab);
  button.onkeydown = (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    const next = personaButtons[(i + step + personaButtons.length) % personaButtons.length];
    next.focus();
    next.click();
  };
});
personaServer.onchange = loadPersona;
personaForm.oninput = () => personaData && preview();
persona.onclose = () => {
  if (persona.open) return;
  personaRun++;
  personaFields.replaceChildren();
};
personaForm.onsubmit = async (event) => {
  event.preventDefault();
  const tab = personaTab,
    bot = personaBot,
    data = personaTabs[tab].read(new FormData(personaForm)),
    path = "/" + bot.id + personaTabs[tab].path;
  if (!Object.keys(data).length) return persona.close();
  const controls = Array.from(personaForm.querySelectorAll("button:not(.close),input,select,textarea")).filter(
    (el) => !el.disabled,
  );
  const run = personaRun,
    save = $("#personaSave");
  controls.forEach((el) => (el.disabled = true));
  personaError.textContent = "";
  save.textContent = "Speichert …";
  let error;
  try {
    await request(path, "PUT", data, "/api/bots", 120000);
  } catch (e) {
    error = e.message;
  }
  controls.forEach((el) => (el.disabled = false));
  save.textContent = "Speichern";
  if (error) {
    if (run === personaRun) personaError.textContent = error;
    else message(error);
    return;
  }
  if (run === personaRun) persona.close();
  const done = { presence: "Status gespeichert.", profile: "Profil gespeichert.", local: "Profil auf dem Server gespeichert." };
  const later = tab === "presence" && bot.status !== "online" ? " Er gilt, sobald der Bot online ist." : "";
  message(done[tab] + later);
  await refresh();
};
// Der Schlüssel geht nur an den lokalen Server und kommt nie zurück.
const keyForm = $("#keyForm");
let keyBot;
function editKey(bot) {
  keyBot = bot.id;
  keyForm.reset();
  $("#keyForm .err").textContent = "";
  $("#keyRemove").hidden = !bot.has_ai_key;
  $("#lesson").close();
  $("#aiKey").showModal();
}
async function saveKey(key) {
  const controls = keyForm.querySelectorAll("input,button");
  controls.forEach((el) => (el.disabled = true));
  try {
    await request("/" + keyBot + "/ai-key", "PUT", { key });
    $("#aiKey").close();
    message(key ? "API-Schlüssel gespeichert." : "API-Schlüssel entfernt.");
    await refresh();
  } catch (error) {
    $("#keyForm .err").textContent = error.message;
  } finally {
    controls.forEach((el) => (el.disabled = false));
  }
}
$("#aiKey").onclose = () => keyForm.reset();
$("#keyRemove").onclick = () => saveKey("");
keyForm.onsubmit = (event) => {
  event.preventDefault();
  saveKey(new FormData(keyForm).get("key").trim());
};
const soundsDialog = $("#sounds");
const soundsForm = $("#soundsForm");
const soundServer = $("#soundServer");
const soundsError = $("#soundsForm .err");
let soundsBot;
// Hochladen und Umwandeln dauert länger als andere Anfragen.
async function soundsApi(method = "GET", name = "", body) {
  const path = "/" + soundsBot + "/servers/" + soundServer.value + "/sounds" + (name && "/" + encodeURIComponent(name));
  let response;
  try {
    response = await fetch("/api/bots" + path, { method, body, signal: AbortSignal.timeout(180000) });
  } catch {
    throw Error("Keine Antwort vom lokalen Server. Bitte prüfe die Verbindung.");
  }
  expired(response);
  const result = await response.json();
  if (!response.ok) throw Error(result.error || "Anfrage fehlgeschlagen.");
  return result;
}
function showSounds(names) {
  $("#soundList").replaceChildren(
    ...names.map((name) => {
      const li = document.createElement("li");
      const code = document.createElement("code");
      const button = document.createElement("button");
      code.textContent = "/" + name;
      button.type = "button";
      button.className = "icon";
      button.innerHTML = icon("trash", 16);
      button.setAttribute("aria-label", name + " löschen");
      button.onclick = () => runSounds(() => soundsApi("DELETE", name));
      li.append(code, button);
      return li;
    }),
  );
  $("#soundEmpty").hidden = names.length > 0;
}
async function runSounds(action) {
  const server = soundServer.value;
  soundsError.textContent = "";
  const controls = Array.from(soundsForm.querySelectorAll("button:not(.close),input,select"));
  controls.forEach((el) => (el.disabled = true));
  try {
    const names = await action();
    if (server === soundServer.value) showSounds(names);
    return true;
  } catch (error) {
    soundsError.textContent = error.message;
    return false;
  } finally {
    soundsForm.querySelectorAll("button,input,select").forEach((el) => (el.disabled = false));
  }
}
function openSounds(bot) {
  soundsBot = bot.id;
  soundsForm.reset();
  soundsError.textContent = "";
  showSounds([]);
  soundServer.replaceChildren(...bot.servers.map((s) => new Option(s.name, s.id)));
  $("#soundFields").hidden = $("#soundAdd").hidden = !bot.servers.length;
  soundsDialog.showModal();
  if (bot.servers.length) runSounds(soundsApi);
  else soundsError.textContent = "Starte den Bot und lade ihn auf einen Server ein, dann kannst du hier Sounds anlegen.";
}
soundServer.onchange = () => {
  showSounds([]);
  runSounds(soundsApi);
};
soundsForm.onsubmit = async (event) => {
  event.preventDefault();
  const file = $("#soundFile").files[0];
  const name = $("#soundName").value.trim().toLowerCase().replace(/^\//, "");
  if (!file || !name) return;
  if (file.size > 25 * 1024 * 1024) {
    soundsError.textContent = "Die Datei darf höchstens 25 MiB groß sein.";
    return;
  }
  const button = $("#soundAdd");
  button.textContent = "Wird umgewandelt …";
  if (await runSounds(() => soundsApi("PUT", name, file))) {
    $("#soundName").value = $("#soundFile").value = "";
    message("Sound /" + name + " gespeichert.");
  }
  button.textContent = "Hochladen";
};
const sourcesDialog = $("#sources");
const sourceList = $("#sourceList");
const sourcesError = $("#sourcesForm .err");
const saveSources = $("#sourcesForm [type=submit]");
const sourcesApi = (method, data) => request("", method, data, "/api/music/sources");
$("#openSources").onclick = async () => {
  sourcesError.textContent = "";
  sourceList.value = "";
  sourceList.placeholder = "Wird geladen …";
  saveSources.disabled = sourceList.disabled = true;
  sourcesDialog.showModal();
  try {
    const sources = await sourcesApi("GET");
    sourceList.value = sources.join("\n");
    saveSources.disabled = sourceList.disabled = false;
    if (sourcesDialog.open) sourceList.focus();
  } catch (error) {
    sourcesError.textContent = error.message;
  } finally {
    sourceList.placeholder = "https://media.example.org/meine-musik/";
  }
};
$("#sourcesForm").onsubmit = async (event) => {
  event.preventDefault();
  const entries = sourceList.value.split("\n").map((s) => s.trim()).filter(Boolean);
  sourcesError.textContent = "";
  const controls = Array.from(event.currentTarget.querySelectorAll("button,textarea"));
  controls.forEach((el) => (el.disabled = true));
  sourcesDialog.oncancel = (e) => e.preventDefault();
  try {
    const stored = await sourcesApi("PUT", entries);
    sourcesDialog.close();
    $("#openSources").textContent = "Musikquellen verwalten (" + stored.length + ")";
  } catch (error) {
    sourcesError.textContent = error.message;
  } finally {
    controls.forEach((el) => (el.disabled = false));
    sourcesDialog.oncancel = null;
  }
};
function showMap(id, serverId = "") {
  selectedBot = id;
  selectedServer = serverId;
  if (location.hash !== "#map") history.pushState(null, "", "#map");
  navigate();
}
$("#mapBot").onchange = (e) => {
  selectedBot = e.target.value;
  selectedServer = "";
  renderMaps();
};
$("#mapServer").onchange = (e) => {
  selectedServer = e.target.value;
  selectedBot = "";
  renderMaps();
};
function fillFilter(el, all, items, selected) {
  el.replaceChildren(new Option(all, ""), ...items.map(([id, name]) => new Option(name, id)));
  el.value = selected;
}
function renderMaps() {
  const target = $("#graphs");
  if (!connected) {
    target.textContent =
      connected === false ? "Keine Verbindung zum lokalen Server." : "Bot-Map wird geladen …";
    return;
  }
  const servers = new Map();
  for (const bot of bots) for (const server of bot.servers) servers.set(server.id, server.name || server.id);
  if (!bots.some((bot) => bot.id === selectedBot)) selectedBot = "";
  if (!servers.has(selectedServer)) selectedServer = "";
  fillFilter(
    $("#mapBot"),
    "Alle Bots",
    bots.map((b) => [b.id, b.name]),
    selectedBot,
  );
  fillFilter($("#mapServer"), "Alle Server", Array.from(servers), selectedServer);
  const visible = bots.filter(
    (bot) =>
      (!selectedBot || bot.id === selectedBot) &&
      (!selectedServer || bot.servers.some((s) => s.id === selectedServer)),
  );
  target.replaceChildren(...visible.map(botGraph));
  if (!visible.length) {
    if (!canCreate()) {
      target.innerHTML = `<div class="empty mapEmpty">${icon("network", 44)}<strong>Noch nichts freigegeben</strong><p>Sobald dir jemand Zugriff auf einen Bot gibt, erscheint er hier.</p></div>`;
      return;
    }
    target.innerHTML = `<div class="empty mapEmpty">${icon("network", 44)}<strong>Deine erste Bot-Map</strong><p>Beginne mit einem Namen. Verbinde danach Discord und füge Module hinzu.</p><button class="primary">${icon("plus")}Bot anlegen</button></div>`;
    target.querySelector("button").onclick = () => newDraft();
  }
}
function botGraph(bot) {
  const panel = document.createElement("article");
  panel.className = "graph";
  const running = !["error", "stopped"].includes(bot.status),
    online = bot.status === "online";
  const linked = online && bot.servers.some((s) => s.available);
  const loadingServers = online && bot.guilds > bot.servers.length;
  const enabled = bot.modules.length;
  const step = !bot.has_token || bot.status === "error" ? 0 : !enabled ? 1 : !online ? 2 : !linked ? 3 : 4;
  const invite = bot.application_id && /^\d+$/.test(bot.application_id);
  panel.innerHTML = `<div class="graphHead">
    <div><h3></h3><span class="status ${bot.status}">${bot.has_token ? labels[bot.status] : "Entwurf"}</span></div>
    <div class="tools"><button class="text configure">${icon("sliders")}Verwalten</button>
    <button class="outline token"> ${bot.has_token ? "Token ändern" : "Token hinzufügen"}</button>
    <button class="primary power">${icon(running ? "stop" : "play")}${running ? "Stoppen" : "Starten"}</button></div></div>
    <p class="err"></p>
    <section class="setup"><div class="progress"></div><div class="next"><p></p><button class="text"></button></div></section>
    <div class="network">
      <svg class="edges" width="100%" height="100%" aria-hidden="true"></svg>
      <div class="branch modules"><h4>Module · ${enabled}/${moduleKeys.length}</h4></div>
      <div class="hub">${icon("bot", 44)}<strong></strong><small></small></div>
      <div class="branch servers"><h4>${online ? "Discord-Server" : "Zuletzt bekannt"} · ${bot.servers.length}</h4></div>
    </div>
    <footer>Wähle einen Bereich, um seine Module einzustellen. Die Auswahl gilt für alle Server des Bots.</footer>`;
  const q = (s) => panel.querySelector(s);
  q("h3").textContent = bot.name;
  q(".err").textContent = bot.error || "";
  q(".hub strong").textContent = bot.name;
  q(".hub small").textContent = bot.username || (bot.has_token ? "Token hinterlegt" : "Ohne Token");
  const edits = may(bot, "edit"),
    owns = may(bot, "owner");
  q(".configure").hidden = q(".power").hidden = q(".setup").hidden = !edits;
  q(".token").hidden = !owns;
  if (!edits) q("footer").textContent = "Du kannst diesen Bot ansehen, aber nicht ändern.";
  q(".configure").onclick = () => openWizard(null, bot);
  q(".token").disabled = running;
  if (running) q(".token").title = "Zum Ändern zuerst stoppen";
  q(".token").onclick = () => editToken(bot);
  q(".power").disabled = !bot.has_token;
  q(".power").onclick = () => change(bot.id, running ? "stop" : "start");
  const steps = ["Token", "Module", "Start", "Server"];
  const tips = [
    "Erstelle im Discord Developer Portal eine Anwendung und hinterlege den Bot-Token.",
    "Wähle dein erstes Modul. Mit Basics kannst du den Bot später über /ping testen.",
    running
      ? "Der Bot verbindet sich mit Discord. Die Map wird automatisch aktualisiert."
      : "Starte den Bot, damit er den Token prüft und die Slash-Befehle registriert.",
    loadingServers
      ? "Discord übermittelt noch Serverdaten. Die Map wird automatisch aktualisiert."
      : "Lade den Bot ein und prüfe seine Rechte unter „Verwalten“. Nach der Bestätigung erscheint der Server hier.",
    "Verbunden! Gib in Discord /setup ein, dann prüft der Bot seine Rechte und führt dich durch die Einrichtung. Oder klicke einen Bereich an, um seine Module einzustellen.",
  ];
  const actions = [
    () => editToken(bot),
    () => openWizard(null, bot),
    () => change(bot.id, "start"),
    () => {
      const url = invite
        ? "https://discord.com/oauth2/authorize?client_id=" +
          bot.application_id +
          "&scope=bot%20applications.commands&permissions=" +
          permissionBits(bot.modules)
        : "https://discord.com/developers/applications";
      window.open(url, "_blank", "noopener,noreferrer");
    },
  ];
  const done = [bot.has_token && bot.status !== "error", enabled > 0, online, linked];
  steps.forEach((name, i) => {
    const button = document.createElement("button");
    button.textContent = (done[i] ? "✓ " : i + 1 + " · ") + name;
    button.className = done[i] ? "done" : step === i ? "current" : "";
    button.disabled = [running || !owns, false, running || !bot.has_token, !online][i];
    button.onclick = actions[i];
    q(".progress").append(button);
  });
  q(".next p").textContent = tips[step];
  const next = q(".next button");
  next.textContent = [
    "Token einrichten",
    "Module wählen",
    "Jetzt starten",
    "Bot einladen ↗",
    "Weiterer Server ↗",
  ][step];
  next.hidden = (step === 2 && running) || (step === 0 && !owns);
  next.onclick = actions[Math.min(step, 3)];
  for (const area of areas) {
    const btn = document.createElement("button");
    const active = area.modules.filter((key) => bot.modules.includes(key)).length;
    btn.className = "node" + (active ? " active" : "");
    btn.innerHTML = art(area.symbol) + "<strong></strong><small></small>";
    btn.querySelector("strong").textContent = area.name;
    btn.querySelector("small").textContent = active + "/" + area.modules.length;
    btn.onclick = () => showArea(bot, area.key);
    q(".modules").append(btn);
  }
  const group = q(".servers");
  for (const server of bot.servers) {
    const node = document.createElement("button");
    const live = online && server.available;
    node.className = "node" + (live ? " active" : "") + (selectedServer === server.id ? " picked" : "");
    node.innerHTML = icon("box", 20) + "<span><strong></strong><small></small></span>";
    node.querySelector("strong").textContent = server.name || server.id;
    node.querySelector("small").textContent = live ? "Verbunden" : online ? "Nicht verfügbar" : "Getrennt";
    node.title = "Alle Bots auf diesem Server anzeigen · " + server.id;
    node.onclick = () => {
      selectedServer = selectedServer === server.id ? "" : server.id;
      selectedBot = "";
      renderMaps();
    };
    group.append(node);
  }
  if (!bot.servers.length) {
    const empty = document.createElement("div");
    empty.className = "node unlinked";
    empty.textContent = loadingServers
      ? "Serverdaten werden geladen …"
      : online
        ? "Noch kein Server verbunden"
        : "Server erscheinen nach dem Verbinden";
    group.append(empty);
  }
  if (pending.has(bot.id)) panel.querySelectorAll("button").forEach((el) => (el.disabled = true));
  return panel;
}
function drawConnections() {
  for (const graph of document.querySelectorAll(".network")) {
    const svg = graph.querySelector(".edges"),
      bounds = graph.getBoundingClientRect();
    const hub = graph.querySelector(".hub").getBoundingClientRect();
    const vertical = matchMedia("(max-width: 700px)").matches;
    const paths = [];
    for (const node of graph.querySelectorAll(".node")) {
      const r = node.getBoundingClientRect(),
        left = !!node.closest(".modules");
      let x = (left ? r.right : r.left) - bounds.left,
        y = r.top + r.height / 2 - bounds.top;
      let u = (left ? hub.left : hub.right) - bounds.left,
        v = hub.top + hub.height / 2 - bounds.top;
      let d = `M${x},${y} C${(x + u) / 2},${y} ${(x + u) / 2},${v} ${u},${v}`;
      if (vertical) {
        x = r.left + r.width / 2 - bounds.left;
        y = (left ? r.bottom : r.top) - bounds.top;
        u = hub.left + hub.width / 2 - bounds.left;
        v = (left ? hub.top : hub.bottom) - bounds.top;
        d = `M${x},${y} C${x},${(v + y) / 2} ${u},${(v + y) / 2} ${u},${v}`;
      }
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      path.setAttribute("d", d);
      if (node.classList.contains("active")) path.classList.add("live");
      paths.push(path);
    }
    svg.replaceChildren(...paths);
  }
}
const observeGraphs = new MutationObserver(() => requestAnimationFrame(drawConnections));
observeGraphs.observe($("#graphs"), { childList: true });
window.addEventListener("resize", drawConnections);
document.fonts?.ready.then(drawConnections);

// Trace the actual layout, including the navigation and the currently selected view.
function buildPage() {
  const layer = $("#blueprint");
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
    layer.remove();
    document.body.classList.remove("boot");
    return;
  }
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const width = innerWidth,
    height = innerHeight;
  svg.setAttribute("viewBox", `0 0 ${width} ${height}`);
  const elements = document.querySelectorAll(
    "header,.brand,nav a,.bar,.workspaceHeader,.workspacePanel,.moduleRow,.task,.heading h2,.heading button,.tile,.tile strong,.tile small,.tile .art,.tools label,.empty,.row,.graph,.mapFilters label,.setup,.network,.node,.hub,#events>div",
  );
  for (const item of elements) {
    const r = item.getBoundingClientRect();
    if (!r.width || !r.height || r.y > height || r.bottom < 0) continue;
    const rect = document.createElementNS(svg.namespaceURI, "rect");
    const attrs = {
      x: r.x + 1,
      y: r.y + 1,
      width: Math.max(1, r.width - 2),
      height: Math.max(1, r.height - 2),
      rx: Math.min(14, r.height / 5),
      pathLength: 1,
    };
    for (const [k, v] of Object.entries(attrs)) rect.setAttribute(k, v);
    rect.style.animationDelay = (Math.max(0, r.top) / height) * 0.38 + (r.left / width) * 0.13 + "s";
    if (item.matches(".tile,.workspacePanel,.row,.graph,header,.empty")) rect.classList.add("outlineBox");
    svg.append(rect);
  }
  layer.append(svg);
  setTimeout(() => {
    layer.remove();
    document.body.classList.remove("boot");
  }, 1800);
}
// Anmeldung. Bis der Server zustimmt, bleibt das Dashboard verborgen und fragt nichts ab.
const gate = $("#gateForm");
const login = $("#login");
const passwordForm = $("#passwordForm");
function unlock(session) {
  me = session;
  // Der Link ist verbraucht.
  if (ticket()) history.replaceState(null, "", "#home");
  $("#usersLink").hidden = !me.admin;
  document.body.classList.toggle("noCreate", !canCreate());
  $("#gate").hidden = true;
  gate.reset();
  document.body.classList.remove("locked");
  navigate();
  monitor();
  requestAnimationFrame(buildPage);
}
const gates = {
  login: { title: "Anmelden", button: "Anmelden", path: "/login" },
  first: {
    title: "Erstes Konto anlegen",
    text: "Es bekommt alle Rechte als Admin. Weitere Leute lädst du danach unter „Benutzer“ ein.",
    button: "Anlegen und anmelden",
    path: "/setup",
  },
  away: {
    title: "Noch nicht eingerichtet",
    text: "Dieses Dashboard hat noch kein Konto. Lege das erste über den SSH-Tunnel an, danach kannst du dich hier anmelden.",
  },
  invite: {
    title: "Konto anlegen",
    text: "Du wurdest eingeladen. Wähle einen Namen und ein Passwort.",
    button: "Anlegen und anmelden",
    path: "/join",
  },
  reset: {
    title: "Neues Passwort",
    text: "Lege ein neues Passwort für dein Konto fest.",
    button: "Festlegen und anmelden",
    path: "/join",
  },
};
function showGate(kind, token) {
  const { title, text = "", button: caption, path } = gates[kind];
  const { name, password, repeat } = gate.elements;
  const fresh = kind !== "login",
    away = kind === "away";
  $("#gateTitle").textContent = title;
  $("#gateText").textContent =
    text + (fresh && !away ? " Das Passwort braucht mindestens 10 Zeichen, am besten mehrere Wörter hintereinander." : "");
  $("#gateName").hidden = away || kind === "reset";
  name.required = !$("#gateName").hidden;
  $("#gateRepeat").hidden = !fresh || away;
  $("#gateHelp").hidden = fresh;
  repeat.required = fresh;
  password.minLength = fresh ? 10 : 0;
  password.autocomplete = fresh ? "new-password" : "current-password";
  password.closest("label").hidden = away;
  const button = gate.querySelector("button");
  button.hidden = away;
  button.textContent = caption;
  gate.onsubmit = async (e) => {
    e.preventDefault();
    const error = gate.querySelector(".err");
    error.textContent = "";
    if (fresh && password.value !== repeat.value) {
      error.textContent = "Die beiden Passwörter sind nicht gleich.";
      return;
    }
    const data = { password: password.value };
    if (kind !== "reset") data.name = name.value;
    if (token) data.token = token;
    button.disabled = true;
    try {
      await request(path, "POST", data, "/api");
      unlock(await request("/session", "GET", undefined, "/api"));
    } catch (e) {
      error.textContent = e.message;
      if (kind === "login") password.select();
    } finally {
      button.disabled = false;
    }
  };
  document.body.classList.remove("boot");
  $("#gate").hidden = false;
  if (!away) (kind === "reset" ? password : name).focus();
}
async function enter() {
  try {
    const state = await request("/session", "GET", undefined, "/api");
    const link = ticket();
    if (link) showGate(link.kind, link.token);
    else if (state.signed_in) unlock(state);
    else showGate(state.accounts ? "login" : state.local ? "first" : "away");
  } catch (e) {
    $("#gate").hidden = false;
    $("#gateText").textContent = e.message + " Neuer Versuch in wenigen Sekunden.";
    for (const el of gate.querySelectorAll("label, button, details")) el.hidden = true;
    setTimeout(enter, 3000);
  }
}
$("#address").textContent = location.host;
$("#account").onclick = () => {
  passwordForm.reset();
  passwordForm.querySelector(".err").textContent = "";
  $("#ownName").value = passwordForm.elements.user.value = me.name;
  $("#ownRole").textContent = me.admin
    ? "Du bist Admin und siehst alle Bots."
    : me.bots
      ? "Du darfst " + me.bots + (me.bots === 1 ? " eigenen Bot" : " eigene Bots") + " anlegen."
      : "Du siehst die Bots, die dir jemand freigibt.";
  login.showModal();
};
$("#ownName").onkeydown = (event) => {
  if (event.key !== "Enter") return;
  event.preventDefault();
  $("#saveName").click();
};
$("#saveName").onclick = async () => {
  const error = passwordForm.querySelector(".err");
  const name = $("#ownName").value.trim();
  error.textContent = "";
  try {
    await request("/name", "PUT", { name }, "/api");
    me.name = passwordForm.elements.user.value = name;
    message("Du meldest dich ab jetzt mit „" + name + "“ an.");
    if (!$("#people").hidden) loadUsers();
  } catch (e) {
    error.textContent = e.message;
  }
};
async function leave(path) {
  try {
    await request(path, "POST", undefined, "/api");
    location.reload();
  } catch (e) {
    passwordForm.querySelector(".err").textContent = e.message;
  }
}
$("#signOut").onclick = () => leave("/logout");
$("#signOutAll").onclick = () => leave("/logout-all");
passwordForm.onsubmit = async (e) => {
  e.preventDefault();
  const { old, password, repeat } = passwordForm.elements;
  const error = passwordForm.querySelector(".err");
  const button = passwordForm.querySelector(".primary");
  error.textContent = "";
  if (password.value !== repeat.value) {
    error.textContent = "Die beiden neuen Passwörter sind nicht gleich.";
    return;
  }
  button.disabled = true;
  try {
    await request("/password", "PUT", { old: old.value, new: password.value }, "/api");
    login.close();
    message("Passwort geändert. Deine anderen Geräte sind abgemeldet.");
  } catch (e) {
    error.textContent = e.message;
  } finally {
    button.disabled = false;
  }
};
// Benutzerverwaltung, nur für Admins
const person = $("#personForm");
const usersApi = (path, method, data) => request(path, method, data, "/api");
function countOf(n, one, many) {
  return n + " " + (n === 1 ? one : many);
}
function personRow(symbol, title, details, buttons) {
  const row = document.createElement("article");
  row.className = "row";
  row.innerHTML = icon(symbol, 26) + '<div class="info"><strong></strong><p></p></div>';
  row.querySelector("strong").textContent = title;
  row.querySelector("p").textContent = details.filter(Boolean).join(" · ");
  for (const [caption, action, symbol] of buttons) {
    const button = document.createElement("button");
    if (symbol) {
      button.className = "icon";
      button.title = caption;
      button.setAttribute("aria-label", caption + ": " + title);
      button.innerHTML = icon(symbol, 19);
    } else {
      button.className = "outline";
      button.textContent = caption;
    }
    button.onclick = action;
    row.append(button);
  }
  return row;
}
async function loadUsers() {
  const error = $("#people .err");
  let data, entries;
  try {
    [data, entries] = await Promise.all([usersApi("/users"), usersApi("/history")]);
  } catch (e) {
    error.textContent = e.message;
    return;
  }
  error.textContent = "";
  $("#userList").replaceChildren(
    ...data.users.map((user) => {
      const own = user.id === data.me;
      const details = [
        own && "Du",
        user.admin ? "Admin" : "Benutzer",
        user.admin ? user.own && countOf(user.own, "eigener Bot", "eigene Bots") : user.own || user.bots
            ? `${user.own} von ${user.bots} eigenen Bots`
            : "keine eigenen Bots",
        user.shared && countOf(user.shared, "Freigabe", "Freigaben"),
        user.locked && "Wartet auf ein neues Passwort",
      ];
      const buttons = [["Rechte", () => editPerson(user)]];
      if (!own)
        buttons.push(
          ["Neues Passwort", () => renewPassword(user)],
          ["Konto löschen", () => removeUser(user), "trash"],
        );
      return personRow("user", user.name, details, buttons);
    }),
  );
  const invites = data.invites.map((invite) =>
    personRow(
      "welcome",
      invite.admin ? "Einladung als Admin" : "Einladung",
      [
        !invite.admin && countOf(invite.bots, "eigener Bot", "eigene Bots"),
        "gilt bis " + new Date(invite.expires * 1000).toLocaleDateString("de-DE"),
      ],
      [["Zurückziehen", () => act(() => usersApi("/invites/" + invite.id, "DELETE"), "Einladung zurückgezogen.")]],
    ),
  );
  if (invites.length) {
    const title = document.createElement("h3");
    title.textContent = "Offene Einladungen";
    invites.unshift(title);
  }
  $("#inviteList").replaceChildren(...invites);
  $("#history").replaceChildren(
    ...entries.map((entry) => {
      const line = document.createElement("div"),
        stamp = document.createElement("time"),
        who = document.createElement("strong");
      stamp.textContent = new Date(entry.at * 1000).toLocaleString("de-DE", { dateStyle: "short", timeStyle: "short" });
      who.textContent = entry.who;
      line.append(stamp, who, [entry.bot, entry.what].filter(Boolean).join(" · "));
      return line;
    }),
  );
  if (!entries.length) $("#history").textContent = "Noch keine Änderungen.";
}
async function act(action, done) {
  try {
    await action();
    if (done) message(done);
  } catch (e) {
    message(e.message);
  }
  await loadUsers();
}
function showLink(title, text, { link, local }) {
  $("#linkTitle").textContent = title;
  $("#linkText").textContent = text;
  $("#linkValue").value = link;
  $("#linkLocal").hidden = !local;
  $("#link").showModal();
  $("#linkValue").select();
}
$("#link").onclose = () => ($("#linkValue").value = "");
async function copy(input) {
  input.select();
  try {
    await navigator.clipboard.writeText(input.value);
    message("Link kopiert.");
  } catch {
    message("Kopieren ging nicht. Der Link ist markiert, kopiere ihn mit Strg+C.");
  }
}
$("#copyLink").onclick = () => copy($("#linkValue"));
function renewPassword(user) {
  ask(
    "Neues Passwort für " + user.name + "?",
    "Das bisherige Passwort gilt dann sofort nicht mehr und alle Geräte dieses Kontos werden abgemeldet.",
    "Link erstellen",
    () =>
      act(async () => {
        const link = await usersApi("/users/" + user.id + "/password", "POST");
        showLink("Link für " + user.name, "Schicke diesen Link an " + user.name + ". Er gilt 24 Stunden.", link);
      }),
  );
}
function removeUser(user) {
  ask(
    "Konto von " + user.name + " löschen?",
    user.own
      ? countOf(user.own, "eigener Bot läuft", "eigene Bots laufen") +
          " unverändert weiter. Danach haben darauf nur noch Admins und andere Besitzer vollen Zugriff."
      : "Die Person wird sofort abgemeldet und verliert alle Freigaben.",
    "Löschen",
    () => act(() => usersApi("/users/" + user.id, "DELETE"), "Konto gelöscht."),
  );
}
function showRole() {
  const admin = person.elements.role.value === "admin";
  $("#roleHint").textContent = admin
    ? "Sieht und verwaltet alle Bots, Tokens und Konten. Gib das nur Leuten, denen du ganz vertraust."
    : "Sieht nur eigene und freigegebene Bots.";
  $("#personBots").hidden = $("#botsHint").hidden = admin;
}
person.elements.role.onchange = showRole;
// Ohne Konto: neue Einladung.
function editPerson(user) {
  $("#personTitle").textContent = user ? "Rechte von " + user.name : "Jemanden einladen";
  $("#personText").textContent = user
    ? "Die Änderung gilt sofort. Bereits angelegte Bots bleiben."
    : "Du bekommst einen Link zum Weitergeben. Name und Passwort wählt die Person selbst.";
  person.querySelector("[type=submit]").textContent = user ? "Speichern" : "Link erstellen";
  person.querySelector(".err").textContent = "";
  person.elements.role.value = user?.admin ? "admin" : "user";
  person.elements.bots.value = user && !user.admin ? user.bots : 1;
  showRole();
  person.onsubmit = async (event) => {
    event.preventDefault();
    const admin = person.elements.role.value === "admin";
    const data = { admin, bots: admin ? 0 : Number(person.elements.bots.value) };
    const button = person.querySelector("[type=submit]");
    button.disabled = true;
    try {
      const link = await (user ? usersApi("/users/" + user.id, "PUT", data) : usersApi("/invites", "POST", data));
      $("#person").close();
      if (link) showLink("Einladung", "Schicke diesen Link an die Person. Er gilt 7 Tage.", link);
      else message("Rechte gespeichert.");
      await loadUsers();
    } catch (e) {
      person.querySelector(".err").textContent = e.message;
    } finally {
      button.disabled = false;
    }
  };
  $("#person").showModal();
}
$("#invite").onclick = () => editPerson();

// Freigaben eines Bots
const shareForm = $("#shareForm");
let shareBot;
function levelSelect(select, value) {
  const all = Object.entries(levels).filter(([key]) => key !== "owner" || me.admin);
  select.replaceChildren(...all.map(([key, text]) => new Option(text, key)));
  select.value = value;
  return select;
}
function showShares(all) {
  $("#shareList").replaceChildren(
    ...all.map(({ name, level }) => {
      const line = document.createElement("div"),
        title = document.createElement("strong");
      line.className = "line";
      title.textContent = name;
      line.append(title);
      if (level === "owner" && !me.admin) {
        line.append(levels.owner);
        return line;
      }
      const select = levelSelect(document.createElement("select"), level),
        remove = document.createElement("button");
      select.setAttribute("aria-label", "Recht von " + name);
      select.onchange = () => runShare("PUT", { name, level: select.value });
      remove.type = "button";
      remove.className = "icon";
      remove.innerHTML = icon("trash", 17);
      remove.setAttribute("aria-label", "Freigabe für " + name + " beenden");
      remove.onclick = () => runShare("PUT", { name, level: null });
      line.append(select, remove);
      return line;
    }),
  );
  if (!all.length) $("#shareList").textContent = "Bisher haben nur Admins Zugriff.";
}
async function runShare(method, data) {
  const error = shareForm.querySelector(".err"),
    bot = shareBot;
  error.textContent = "";
  try {
    const all = await request("/" + bot + "/rights", method, data);
    if (bot === shareBot) showShares(all);
    return true;
  } catch (e) {
    error.textContent = e.message;
    // Eine abgelehnte Auswahl zeigt wieder den gespeicherten Stand.
    if (data) request("/" + bot + "/rights").then(showShares, () => {});
    return false;
  }
}
async function openShare(bot) {
  shareBot = bot.id;
  shareForm.reset();
  $("#shareTitle").textContent = bot.name + " freigeben";
  $("#shareList").textContent = "Wird geladen …";
  levelSelect(shareForm.elements.level, "view");
  $("#share").showModal();
  runShare("GET");
  if (!me.admin) return;
  const { users } = await usersApi("/users").catch(() => ({ users: [] }));
  $("#names").replaceChildren(...users.filter((user) => !user.admin).map((user) => new Option(user.name)));
}
shareForm.onsubmit = async (event) => {
  event.preventDefault();
  const { name, level } = shareForm.elements;
  if (await runShare("PUT", { name: name.value.trim(), level: level.value })) name.value = "";
};

// Verfügbarkeit, Statusseite und Warnungen
const percent = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 2 });
let uptimeBot;
function when(at) {
  return new Date(at * 1000).toLocaleString("de-DE", { dateStyle: "short", timeStyle: "short" });
}
function period({ started, ended }) {
  return ended ? when(started) + " bis " + when(ended) : "seit " + when(started);
}
function showUptime({ details, link, local }) {
  const edits = may(uptimeBot, "edit"),
    owns = may(uptimeBot, "owner");
  $("#uptimeText").textContent =
    details.uptime === null
      ? "Noch keine Messwerte. Gemessen wird, sobald der Bot läuft."
      : "In den letzten 90 Tagen zu " + percent.format(details.uptime) + " % erreichbar. Wenn du ihn stoppst, zählt das nicht als Ausfall.";
  $("#uptimeDays").setAttribute("aria-label", $("#uptimeText").textContent);
  $("#uptimeDays").replaceChildren(
    ...details.days.map((value, i) => {
      const day = document.createElement("i"),
        date = new Date(Date.now() - (details.days.length - 1 - i) * 86400000).toLocaleDateString("de-DE");
      day.className = value === null ? "" : value >= 99.9 ? "good" : value >= 95 ? "some" : "bad";
      day.title = date + ": " + (value === null ? "keine Messwerte" : percent.format(value) + " %");
      return day;
    }),
  );
  $("#uptimeOutages").replaceChildren(
    ...details.outages.slice(0, 5).map((outage) => {
      const line = document.createElement("div");
      line.textContent = "Ausfall " + period(outage);
      return line;
    }),
  );
  $("#uptimePublic").hidden = $("#uptimeWarn").hidden = !owns;
  $("#uptimeShown").checked = details.shown;
  $("#uptimeLink").hidden = !details.shown;
  $("#uptimeLink input").value = link;
  $("#uptimeLocal").hidden = !details.shown || !local;
  $("#uptimeHook").textContent = details.hook
    ? details.hook_error
      ? "Die letzte Warnung kam nicht an: " + details.hook_error
      : "Eingeschaltet. Ist der Bot länger als 2 Minuten weg, kommt eine Nachricht, danach eine Entwarnung."
    : "Ausgeschaltet. Mit einem Webhook meldet sich das Dashboard, wenn der Bot länger als 2 Minuten weg ist.";
  $("#hookOff").hidden = !details.hook;
  $("#incidentForm").hidden = !edits;
  $("#incidents").replaceChildren(
    ...details.incidents.map((entry) => {
      const line = document.createElement("div"),
        text = document.createElement("div"),
        title = document.createElement("strong"),
        time = document.createElement("small");
      line.className = "line";
      title.textContent = (entry.kind === "issue" ? "Störung: " : "Wartung: ") + entry.title;
      time.textContent = period(entry);
      text.append(title, time);
      line.append(text);
      if (!edits) return line;
      const path = "/incidents/" + entry.id;
      if (!entry.ended) {
        const end = document.createElement("button");
        end.type = "button";
        end.className = "outline";
        end.textContent = "Beenden";
        end.onclick = () => runUptime(path + "/end", "POST");
        line.append(end);
      }
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "icon";
      remove.innerHTML = icon("trash", 17);
      remove.setAttribute("aria-label", "Meldung löschen: " + entry.title);
      remove.onclick = () => runUptime(path, "DELETE");
      line.append(remove);
      return line;
    }),
  );
  $("#uptimeReport").hidden = !edits && !details.incidents.length;
}
async function runUptime(path = "", method = "GET", data) {
  const error = $("#uptime .err"),
    bot = uptimeBot;
  error.textContent = "";
  try {
    const result = await request("/" + bot.id + "/uptime" + path, method, data);
    if (bot === uptimeBot) showUptime(result);
    return true;
  } catch (e) {
    error.textContent = e.message;
    return false;
  }
}
async function openUptime(bot) {
  uptimeBot = bot;
  $("#hookForm").reset();
  $("#incidentForm").reset();
  $("#uptimeTitle").textContent = "Verfügbarkeit von " + bot.name;
  if (await runUptime()) $("#uptime").showModal();
  else message($("#uptime .err").textContent);
}
$("#uptimeShown").onchange = async (event) => {
  const box = event.target,
    shown = box.checked;
  if (!(await runUptime("/public", "PUT", { shown }))) box.checked = !shown;
};
$("#uptimeLink button").onclick = () => copy($("#uptimeLink input"));
$("#hookForm").onsubmit = async (event) => {
  event.preventDefault();
  const form = event.target,
    button = form.querySelector("button");
  button.disabled = true;
  if (await runUptime("/webhook", "PUT", { url: form.elements.url.value })) {
    form.reset();
    message("Gespeichert. In Discord ist eine Testnachricht angekommen.");
  }
  button.disabled = false;
};
$("#hookOff").onclick = () => runUptime("/webhook", "PUT", { url: "" });
$("#incidentForm").onsubmit = async (event) => {
  event.preventDefault();
  const form = event.target,
    { kind, title, text } = form.elements,
    button = form.querySelector("button");
  button.disabled = true;
  if (await runUptime("/incidents", "POST", { kind: kind.value, title: title.value, text: text.value })) form.reset();
  button.disabled = false;
};
enter();
