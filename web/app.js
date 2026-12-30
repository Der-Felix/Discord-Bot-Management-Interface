"use strict";
const $ = (selector) => document.querySelector(selector);
const icons = {
  music: "M9 18V5l12-3v13M9 9l12-3M9 18a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0M21 15a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0",
  youtube: "M6 5h12a4 4 0 0 1 4 4v6a4 4 0 0 1-4 4H6a4 4 0 0 1-4-4V9a4 4 0 0 1 4-4z M10 9l5 3-5 3z",
  check: "M5 12l5 5L20 6",
  chevron: "M9 5l7 7-7 7",
  download: "M12 3v12M7 10l5 5 5-5M4 20h16",
  server: "M3 3h18v7H3zM3 14h18v7H3zM7 6.5h.01M7 17.5h.01",
  network: "M9 2h6v6H9zM2 16h6v6H2zM16 16h6v6h-6zM12 8v4M5 16v-4h14v4",
  grid: "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
  box: "M12 2 3 7v10l9 5 9-5V7z M3 7l9 5 9-5 M12 12v10 M7.5 4.5l9 5",
  pulse: "M2 12h5l3-9 4 18 3-9h5",
  user: "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0 M4 21v-1q0-6 8-6t8 6v1",
  help: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0 M9 9a3 3 0 1 1 4.5 2.6Q12 12.4 12 14 M12 17h.01",
  sliders: "M3 7h3m4 0h11M3 17h11m4 0h3 M10 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0 M18 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  plus: "M12 4v16M4 12h16",
  star: "M12 3l2.8 5.8 6.2.9-4.5 4.4 1.1 6.3L12 17.4l-5.6 3 1.1-6.3L3 9.7l6.2-.9z",
  history: "M4 6v5h5 M4.5 11a8.5 8.5 0 1 1 .3 4.5 M12 8v5l3 2",
  x: "M5 5l14 14M5 19 19 5",
  down: "M6 9l6 6 6-6",
  search: "M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0M16 16l5 5",
  trash: "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",
  play: "M6 4l14 8-14 8z",
  stop: "M5 5h14v14H5z",
  key: "M14 8a5 5 0 1 1-10 0 5 5 0 0 1 10 0 M12.5 11.5 21 20 M17 16l-2.5 2.5M20 19l-1.5 1.5",
  shield: "M12 2q4 3 9 3v6q0 7-9 11-9-4-9-11V5q5 0 9-3z M8 12l3 3 5-6",
  home: "M3 11 12 3l9 8 M5 9.5V21h14V9.5 M10 21v-6h4v6",
  globe: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0 M2 12h20 M12 2q5 4.5 5 10t-5 10q-5-4.5-5-10t5-10",
  bolt: "M13 2 4 14h7l-1 8 9-12h-7z",
  anchor: "M14.5 5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0 M12 7.5V21 M8 11h8 M4 13q0 8 8 8t8-8",
  gauge: "M4.5 19a10 10 0 1 1 15 0 M12 14l4.5-5 M12 14h.01",
  move: "M9 5h.01M15 5h.01M9 12h.01M15 12h.01M9 19h.01M15 19h.01",
  more: "M4 6h16M4 12h16M4 18h16",
  minus: "M4 12h16",
  fit: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
  sun: "M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0 M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5",
  moon: "M20.9 13A9 9 0 0 1 11 3.1 9 9 0 1 0 20.9 13Z",
  phone: "M7 2h10v20H7z M11 18h2",
  mail: "M3 5h18v14H3z M3 7l9 7 9-7",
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
  modmail: "M3 5h18v12h-9l-5 4v-4H3z M7 9l5 3.5L17 9",
  applications: "M5 3h14v18H5z M9 8h6M9 12h6 M9 16l2 2 4-4",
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
  adventure: "M20 4v4L10 18l-4-4L16 4z M4 12l8 8 M7 17l-4 4",
  pets:
    "M12 12q5 3 5 6 0 3-3 3l-2-1-2 1q-3 0-3-3 0-3 5-6 M7 9a2 2 0 1 1-4 0 2 2 0 1 1 4 0M11.5 5a2 2 0 1 1-4 0 2 2 0 1 1 4 0M16.5 5a2 2 0 1 1-4 0 2 2 0 1 1 4 0M21 9a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  fishing: "M3 12q8-10 14 0-6 10-14 0z M17 12l5-5v10z M7.5 11h.01",
  channels: "M9 3 7 21M17 3l-2 18M4 8h17M3 16h17",
  temproles: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0 M12 6v6l4 2",
  daily: "M3 4h18v13h-8l-5 4v-4H3z M10 9q0-2 2-2t2 2q0 1-2 2M12 14h.01",
  confess: "M3 6q9-4 18 0 0 14-9 15Q3 20 3 6z M7 11h3M14 11h3M9 16q3 2 6 0",
  bump: "M12 3l8 9h-5v9H9v-9H4z",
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
  modmail: ["Modmail", "Beantworte im Team, was Mitglieder dem Bot privat schreiben."],
  applications: ["Bewerbungen", "Stelle Fragen und entscheide per Schaltfläche."],
  custom: ["Eigene Befehle", "Baue Befehle, Antworten, Abläufe und feste Nachrichten."],
  backup: ["Backup", "Sichere Rollen und Kanäle und stelle sie wieder her."],
  levels: ["Level", "Belohne aktive Mitglieder mit XP, Rang und Rollen."],
  community: ["Community", "Starboard, Geburtstage, Vorschläge und Erinnerungen."],
  stats: ["Statistik", "Sieh Einladungen, Aktivität und Zählkanäle."],
  events: ["Termine", "Plane Treffen mit Anmeldung und Erinnerung."],
  voice: ["Sprachkanäle", "Eigene Räume, Vorlesen und Aufnahmen."],
  economy: ["Spielgeld", "Tägliche Belohnung, Shop und Casino ohne echtes Geld."],
  games: ["Spiele", "Minispiele, Quiz, Zählkanal und Memes."],
  cards: ["Sammelkarten", "Karten ziehen, sammeln und tauschen."],
  adventure: ["Abenteuer", "Eigene Figur, Kämpfe und ein Gegner des Tages."],
  pets: ["Haustiere", "Füttern, spielen, trainieren und besuchen."],
  fishing: ["Angeln", "Fische fangen, sammeln und verkaufen."],
  feeds: ["Meldungen", "Neues von Twitch, YouTube, Reddit und RSS."],
  translate: ["Übersetzer", "Übersetze Texte und Nachrichten."],
  ai: ["KI-Chat", "Chatte mit Claude über deinen eigenen API-Schlüssel."],
  channels: ["Kanal-Automatik", "Threads, Reaktionen, nur Bilder und Aufräumen je Kanal."],
  temproles: ["Rollen auf Zeit", "Gib Rollen, die von selbst wieder verschwinden."],
  daily: ["Frage des Tages", "Bring jeden Tag ein neues Gespräch in Gang."],
  confess: ["Anonyme Beiträge", "Lass Mitglieder schreiben, ohne ihren Namen zu zeigen."],
  bump: ["Bump-Erinnerung", "Verpasse keinen Bump bei DISBOARD mehr."],
  // Kein Modul: gilt für jeden Server.
  privacy: ["Datenschutz", "Löschfristen und Auskunft über Mitglieder."],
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
  modmail: "/modmail reply · close · block · unblock",
  applications: "/apply",
  custom: "/command · /autoreply · /embed · /schedule · /sticky on · off",
  backup: "/backup create · list · restore · export · import · delete",
  levels: "/rank · /leaderboard · /level",
  community: "/starboard · /birthday · /suggestion · /remind · /afk · /manage birthday · suggestion",
  stats: "/invites · /activity · /counter",
  events: "/events · /event create · cancel",
  voice: "/room · /tts · /record · /manage room · tts",
  economy: "/money · /shop · /casino · /manage money · shop",
  games: "/game · /counting · /meme",
  cards: "/cards pull · album · show · trade · sell · top",
  adventure: "/adventure start · hero · explore · shop · boss · duel · top",
  pets: "/pet adopt · show · feed · play · sleep · train · visit · compete · top · rename · release",
  fishing: "/fishing cast · collection · sell · shop · top",
  feeds: "/feed add · list · remove",
  translate: "/translate",
  ai: "/ai ask · forget · /manage ai channel · persona · model · limit",
  channels: "/autochannel set · off · list",
  temproles: "/temprole add · end · list · join",
  daily: "/question setup · off · now · add · list · remove",
  confess: "/confess · /manage confess setup · off · block · unblock",
  bump: "/bumps · /manage bumps setup · off",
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
    "welcome levels community reaction poll events giveaway temproles daily confess",
    "welcome",
    "Begrüßung, Level, Umfragen, Termine, Gewinnspiele",
  ],
  [
    "games",
    "Spiele",
    "games economy cards adventure pets fishing",
    "games",
    "Minispiele, Abenteuer, Haustiere, Angeln, Spielgeld",
  ],
  [
    "tools",
    "Server-Werkzeuge",
    "tickets modmail applications custom stats backup ping channels bump",
    "box",
    "Tickets, Bewerbungen, eigene Befehle, Statistik",
  ],
  ["web", "Internet & KI", "feeds translate ai", "feeds", "Meldungen, Übersetzer, KI-Chat"],
].map(([key, name, modules, symbol, text]) => ({ key, name, symbol, text, modules: modules.split(" ") }));
const moduleKeys = areas.flatMap((area) => area.modules);
// Dieselben Bereiche, so wie dieses Konto sie angeordnet hat. Neue Module stehen am üblichen Platz.
function myAreas() {
  const saved = me?.tastes?.modules;
  if (!saved) return areas;
  const rest = new Map(areas.map((area) => [area.key, { ...area, modules: [] }])),
    left = new Set(moduleKeys),
    all = [];
  for (const { area, modules } of saved) {
    const box = rest.get(area);
    if (!box) continue;
    rest.delete(area);
    box.modules = modules.filter((key) => left.delete(key));
    all.push(box);
  }
  all.push(...rest.values());
  for (const area of areas) for (const key of area.modules) if (left.delete(key)) all.find((box) => box.key === area.key).modules.push(key);
  return all;
}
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
    "ping music voice games economy cards adventure pets fishing levels poll events giveaway",
    "Musik, Spiele, eigene Räume, Termine",
  ],
  ["pack:all", "Alles", moduleKeys.join(" "), "Jede Funktion in einem Bot"],
].map(([key, name, modules, text]) => ({ key, name, text, modules: modules.split(" ") }));
Object.assign(icons, {
  privacy: icons.shield,
  "pack:music": icons.music,
  "pack:community": icons.welcome,
  "pack:gaming": icons.games,
  "pack:all": icons.all,
});
const findPack = (key) => packs.find((pack) => pack.key === key);
// Module mit Formular in der Oberfläche.
const adjustable =
  "ping welcome logs tickets levels feeds automod protection moderation custom community economy games voice stats ai music reaction applications modmail adventure pets fishing channels temproles daily confess bump".split(
    " ",
  );
// Discord-Rechte als Bitnummern: Kanäle sehen, schreiben, einbetten, anhängen, Verlauf lesen, Emojis, Threads.
const baseRights = [10, 11, 14, 15, 16, 18, 38];
const rights = {
  custom: [6, 13, 28, 35],
  music: [20, 21],
  reaction: [6, 28],
  moderation: [1, 2, 4, 13, 27, 28, 40],
  poll: [49],
  welcome: [28],
  automod: [5, 40],
  logs: [7],
  protection: [1, 2, 4, 28, 40],
  tickets: [4, 28],
  modmail: [6, 34, 35],
  applications: [28],
  backup: [4, 28],
  levels: [28],
  community: [6],
  stats: [4, 5],
  voice: [4, 20, 21, 24, 28],
  economy: [28],
  games: [6],
  channels: [6, 13, 35],
  temproles: [28],
  daily: [35],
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
  `<section class="tiles"><h3>Fertige Pakete</h3>${packs.map((pack) => tile(pack.key, pack.name, pack.text + ` · ${pack.modules.length} Module`, "Auswählen")).join("")}</section>` +
  areas
    .map(
      (area) =>
        `<section class="tiles"><h3>${area.name.replace("&", "&amp;")}</h3>${area.modules.map((key) => tile(key, ...presets[key], "Einrichten")).join("")}</section>`,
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
  moduleQuery = "";
  botTab = "modules";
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
  // Der gewählte Bot steht immer dabei, der Rest unter „Alle Bots“.
  const listed = bots.filter((entry, at) => at < 50 || entry === bot);
  for (const entry of listed) {
    const button = document.createElement("button");
    button.className = "shortcut " + entry.status;
    button.innerHTML = icon("bot", 16) + "<span></span><i></i>";
    button.querySelector("span").textContent = entry.name;
    button.title = entry.name + " · " + (entry.has_token ? labels[entry.status] : "Entwurf");
    if (!target.hidden && entry.id === activeId) button.setAttribute("aria-current", "page");
    button.onclick = () => selectBot(entry.id);
    shortcuts.append(button);
  }
  if (!bots.length) shortcuts.textContent = connected ? "Noch keine Bots" : connected === false ? "Keine Verbindung" : "Wird geladen …";
  if (listed.length < bots.length) {
    const rest = document.createElement("button");
    rest.className = "shortcut";
    rest.textContent = "… und " + (bots.length - listed.length) + " weitere";
    rest.onclick = () => (location.hash = "#bots");
    shortcuts.append(rest);
  }
  // Wer gerade ein Modul verschiebt, verliert es nicht durch frische Daten.
  if (target.hidden || target.querySelector(".sortGap")) return;
  $("#pageName").textContent = bot?.name || "Übersicht";
  if (!connected) {
    target.replaceChildren(
      connected === false
        ? emptyBox("server", "Keine Verbindung zum Server", "Sie wird von selbst wiederhergestellt.")
        : skeleton("Bots werden geladen …", 4),
    );
    return;
  }
  if (!bot && !canCreate()) {
    target.innerHTML = `<div class="firstBot">${icon("bot", 40)}<h1>Noch nichts freigegeben</h1>
      <p>${me?.guest ? "Auf deinen Servern ist gerade kein Bot, den du einstellen kannst. Kam ein Server neu dazu, melde dich ab und wieder an." : "Sobald dir jemand Zugriff auf einen Bot gibt, erscheint er hier."}</p></div>`;
    return;
  }
  if (!bot) {
    target.innerHTML = `<div class="firstBot">
      ${icon("bot", 40)}<h1>Ersten Bot anlegen</h1>
      <p>Die Einrichtung führt dich vom Developer Portal bis zum ersten Befehl auf deinem Server. Du kannst sie jederzeit unterbrechen.</p>
      <button class="primary">${icon("plus")}Einrichtung starten</button>
    </div>`;
    target.querySelector("button").onclick = () => openBmiSetup();
    return;
  }
  renderBot(target, bot);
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

let activeId = "";
// Das eigene Konto: Name, Admin und Zahl der erlaubten eigenen Bots.
let me;
const levels = { view: "Ansehen", edit: "Verwalten", owner: "Besitzer" };
function may(bot, level) {
  const order = Object.keys(levels);
  return order.indexOf(bot.level) >= order.indexOf(level);
}
// Wer mit Discord angemeldet ist, stellt den Bot nur auf seinen eigenen Servern ein.
function mayAdjust(bot) {
  return bot.level === "guest" || may(bot, "edit");
}
// Verwaltung sieht, wer Konten verwaltet oder den Verlauf lesen darf.
function canManage() {
  return !!(me?.users || me?.history);
}
// Alle mit defer geladenen Skripte und ihre gemeinsamen Helfer stehen jetzt bereit.
document.addEventListener("DOMContentLoaded", () => {
  initAppearance();
  initNavigate();
  initNotices();
  initMetrics();
  initConfigs();
  initStates();
  initSetup();
}, { once: true });
// Einmaliger Link: Einladung, neues Passwort oder bestätigte E-Mail-Adresse.
function ticket() {
  const [, kind, token] = location.hash.match(/^#(invite|reset|mail)=([0-9a-f]{64})$/) || [];
  return kind && { kind, token };
}
// Speichert eine Einstellung des eigenen Kontos.
async function saveTaste(key, value) {
  const saved = await request("/tastes/" + key, "PUT", value, "/api");
  me.tastes = { ...me.tastes, [key]: saved };
  return saved;
}
function navigate() {
  const views = me?.guest
    ? ["#bots"]
    : ["#board", "#bots", "#log", "#map", "#modules", "#public", "#version", ...(canManage() ? ["#users"] : [])];
  const view = views.includes(location.hash) ? location.hash : "#home";
  openRail(false);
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
    {
      "#board": "Dashboard",
      "#bots": "Alle Bots",
      "#log": "Aktivität",
      "#modules": "Module",
      "#map": "Bot-Map",
      "#public": "Statusseite",
      "#users": "Verwaltung",
      "#version": "Version & Updates",
    }[view] || "Übersicht";
  renderWorkspace();
  $("#boardPage").hidden = view !== "#board";
  showBoards(view === "#board");
  $("#publicPage").hidden = view !== "#public";
  if (view === "#public") showPublic();
  $("#versionPage").hidden = view !== "#version";
  if (view === "#version") showVersion();
  $("#people").hidden = view !== "#users";
  if (view === "#users") openAdmin();
  $("#maps").hidden = view !== "#map";
  if (view === "#map") renderMaps();
  $("#activity").hidden = view !== "#log";
  if (view === "#log") loadActivity();
  $("#another").hidden = view !== "#bots";
  musicShortcut();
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

// Seitenleiste: auf großen Schirmen schmal oder breit, sonst ein Menü, das von links kommt.
const drawer = matchMedia("(max-width: 1023px)");
function openRail(on) {
  const open = on && drawer.matches,
    was = document.body.classList.contains("railOpen");
  document.body.classList.toggle("railOpen", open);
  $("#shade").hidden = !open;
  $("main").inert = open;
  $("#rail").inert = drawer.matches && !open;
  $("#burger").setAttribute("aria-expanded", drawer.matches ? open : !document.body.classList.contains("slim"));
  if (open) $("#rail a[aria-current], #rail nav a").focus({ preventScroll: true });
  else if (was) $("#burger").focus({ preventScroll: true });
}
function slimRail(on) {
  document.body.classList.toggle("slim", on && !drawer.matches);
  for (const a of document.querySelectorAll("nav a")) a.title = document.body.classList.contains("slim") ? a.querySelector("span").textContent : "";
}
function savedRail(value) {
  try {
    if (value !== undefined) localStorage.setItem("bmi.rail", value);
    return localStorage.getItem("bmi.rail") === "slim";
  } catch {
    // Ohne Speicher gilt es nur bis zum nächsten Laden.
    return value === "slim";
  }
}
$("#burger").onclick = () => {
  if (drawer.matches) return openRail(true);
  const slim = !document.body.classList.contains("slim");
  savedRail(slim ? "slim" : "wide");
  slimRail(slim);
  openRail(false);
};
$("#shade").onclick = () => openRail(false);
$("#rail").onkeydown = (event) => event.key === "Escape" && openRail(false);
drawer.onchange = () => {
  slimRail(savedRail());
  openRail(false);
};
drawer.onchange();
// Mit dem Finger nach links wischen schließt das Menü.
let swipe;
$("#rail").addEventListener("touchstart", (event) => (swipe = [event.touches[0].clientX, event.touches[0].clientY]), { passive: true });
$("#rail").addEventListener("touchend", (event) => {
  const { clientX, clientY } = event.changedTouches[0];
  if (swipe && swipe[0] - clientX > 60 && Math.abs(swipe[1] - clientY) < 50) openRail(false);
});

// Nur den Ausgangszustand der bearbeiteten Formulare im Arbeitsspeicher behalten.
// Bei erfolgreichem Speichern schließen die Formulare direkt, ohne Rückfrage.
const editsInProgress = new Map();
function initialFields(dialog) {
  const fields = [...dialog.querySelectorAll("input,select,textarea")].filter(
    (el) => !el.closest(".rehearsal,.sheet,#cookies,#musicAccess") && !el.matches("#settingsServer,#personaServer,[type=search],[type=password],[type=file]"),
  );
  return JSON.stringify(fields.map((el) => [el.name, el.type, el.value, el.checked]));
}
function rememberFields(dialog) {
  if (dialog.open) editsInProgress.set(dialog, initialFields(dialog));
}
function changedFields(dialog) {
  if (!dialog.open || !editsInProgress.has(dialog)) return false;
  if (dialog.id === "persona" && Object.keys(personaImages).length) return true;
  return editsInProgress.get(dialog) !== initialFields(dialog);
}
function leaveEditor(dialog, next) {
  if (!changedFields(dialog)) return next();
  ask("Änderungen verwerfen?", "Du hast noch nicht gespeichert. Mit „Abbrechen“ kannst du weiterarbeiten.", "Verwerfen", next);
}
for (const dialog of document.querySelectorAll("#draft,#wizard,#settings,#persona,#feed,#post,#person,#group,#sources")) {
  new MutationObserver(() => {
    if (!dialog.open) editsInProgress.delete(dialog);
    else rememberFields(dialog);
  }).observe(dialog, { attributes: true, attributeFilter: ["open"] });
  dialog.addEventListener("cancel", (event) => {
    if (event.defaultPrevented || !changedFields(dialog)) return;
    event.preventDefault();
    leaveEditor(dialog, () => dialog.close());
  });
}
for (const btn of document.querySelectorAll(".close")) {
  const dialog = btn.closest("dialog");
  if (dialog) btn.onclick = () => leaveEditor(dialog, () => dialog.close());
}
window.addEventListener("beforeunload", (event) => {
  if (![...editsInProgress.keys()].some(changedFields)) return;
  event.preventDefault();
  event.returnValue = true;
});
function guardServerChange(select, dialog, load) {
  const next = select.value;
  if (select.dataset.loaded === next) return;
  if (select.dataset.loaded) select.value = select.dataset.loaded;
  leaveEditor(dialog, () => {
    select.value = next;
    load();
  });
}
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
  const affected = $("#affectedServers");
  affected.hidden = !editing?.servers.length;
  if (!affected.hidden) {
    const servers = editing.servers;
    const names = servers.slice(0, 4).map((server) => server.name || server.id).join(", ");
    affected.textContent = "Gilt für " + servers.length + " Server · " + names +
      (servers.length > 4 ? " und " + (servers.length - 4) + " weitere" : "");
  }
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
  if (response.status === 401 && !document.body.classList.contains("locked")) toLogin();
}
// Unter / sehen Besucher vielleicht eine andere Startseite, die Anmeldung gibt es immer hier.
function toLogin() {
  editsInProgress.clear();
  if (location.pathname === "/anmelden") location.reload();
  else location.assign("/anmelden" + location.hash);
}
async function request(path = "", method = "GET", data, base = "/api/bots", limit = 22000, tag, again) {
  let response;
  const headers = data ? { "Content-Type": "application/json" } : {};
  if (tag) headers["If-None-Match"] = tag;
  try {
    response = await fetch(base + path, {
      method,
      headers,
      body: data ? JSON.stringify(data) : undefined,
      signal: AbortSignal.timeout(limit),
    });
  } catch {
    throw Error("Keine Antwort vom Server. Bitte prüfe die Verbindung.");
  }
  expired(response);
  // Vor heiklen Änderungen fragt der Server nach, ob noch dieselbe Person am Gerät sitzt.
  if (response.status === 428 && !again) {
    if (await proveSelf()) return request(path, method, data, base, limit, tag, true);
    throw Error("Nicht bestätigt, deshalb wurde nichts geändert.");
  }
  // Unverändert seit der Antwort mit dieser Kennung.
  if (tag && response.status === 304) return null;
  const text = response.status === 204 ? "" : await response.text();
  const result = text ? JSON.parse(text) : null;
  if (!response.ok) throw Error(result?.error || "Anfrage fehlgeschlagen.");
  if (Array.isArray(result)) result.tag = response.headers.get("ETag");
  return result;
}
// Lange Listen kommen in Portionen, sonst wird der Browser bei Hunderten Bots zäh.
const portions = {};
function portion(name, all, size, draw, again) {
  const count = Math.max(portions[name] || 0, size),
    rows = all.slice(0, count).map(draw);
  if (all.length > count) {
    const more = document.createElement("button");
    more.className = "outline more";
    more.textContent = "Weitere " + Math.min(size, all.length - count) + " von " + all.length + " anzeigen";
    more.onclick = () => {
      portions[name] = count + size;
      again();
    };
    rows.push(more);
  }
  return rows;
}
function render() {
  renderWorkspace();
  renewSetup();
  renewPublic();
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
  function empty(symbol, title, details, ...next) {
    const box = emptyBox(symbol, title, details);
    box.append(...next);
    list.replaceChildren(box);
  }
  // Bis zur ersten Antwort zeigt die leere Liste ihre Platzhalter.
  if (connected === undefined) return;
  if (!connected) return empty("server", "Keine Verbindung zum Server", "Sie wird von selbst wiederhergestellt.");
  if (!bots.length)
    return canCreate()
      ? empty("bot", "Noch keine Bots", "Lege deinen ersten Bot an, um loszulegen.", button("plus", "Einrichtung starten", () => openBmiSetup(), "primary"))
      : empty("bot", "Noch nichts freigegeben", "Sobald dir jemand Zugriff auf einen Bot gibt, erscheint er hier.");
  if (!filtered.length)
    return empty(
      "search",
      "Keine Treffer",
      "Ändere den Suchbegriff oder den Statusfilter.",
      button("x", "Filter aufheben", () => {
        $("#query").value = $("#filter").value = "";
        render();
        $("#query").focus();
      }),
    );
  const drawRow = (b) => {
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
    return row;
  };
  list.replaceChildren(...portion("bots", filtered, 100, drawRow, render));
}
$("#query").oninput = render;
$("#filter").onchange = render;
async function refresh() {
  const n = ++version;
  try {
    const next = (await request("", "GET", undefined, "/api/bots", 22000, bots.tag)) || bots;
    if (n !== version) return;
    const changed = !connected || next !== bots;
    if (!connected) log("Mit dem Server verbunden");
    connected = true;
    $("#offline").hidden = true;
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
        musicShortcut();
      if (!$("#activity").hidden) drawActivity();
    }
  } catch {
    if (n !== version) return;
    if (connected !== false) log("Verbindung zum Server verloren");
    connected = false;
    $("#offline").hidden = false;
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
    if (id === "draft") draftModule ? openWizard(draftModule, result) : openBmiSetup(bots.find((bot) => bot.id === result.id));
    if (id === "connect") message("Token gespeichert. Discord prüft ihn beim Start.");
  };
}
const tutorials = {
  ping: [
    "Aktiviere Basics und speichere die Auswahl.",
    "Starte den Bot und lade ihn auf deinen Server ein.",
    "Gib /ping in einem Textkanal ein. Der Bot antwortet mit Pong und der Latenz.",
    "Soll der Bot auf einem Server Englisch sprechen? Wähle die Sprache unter „Einstellen“ oder mit /setup.",
  ],
  music: [
    "Erlaube dem Bot, Sprachkanäle zu betreten und zu sprechen.",
    "Öffne /menu im Textchat, wähle „Musik & Sprache“ und dann „Titel suchen oder Link öffnen“. Gib einen Namen oder Link ein.",
    "Betritt zum Abspielen einen Sprachkanal. Links lädt der Bot mit yt-dlp. Fehlt die Datei zu einem Spotify-Link, klicke auf „Datei zuordnen“ und sende deine eigene Datei mit /upload im selben Textkanal.",
    "Unter „Jetzt läuft“ steuerst du die Wiedergabe per Schaltfläche. „Klang“ oder /volume öffnet Lautstärke, Bass, Höhen und Effekte.",
    "/playlist save speichert die Warteschlange, auf Wunsch nur für dich. /playlist like merkt sich den laufenden Titel, /playlist recent zeigt, was zuletzt lief.",
    "Sounds legst du unten im Soundboard oder mit /manage sound add an. Jeder bekommt auf dem Server seinen eigenen Befehl. Mit /sound intro läuft einer, wenn du den Sprachkanal betrittst.",
    "Mit /dj legst du fest, welche Rollen die Musik steuern. Alle anderen stimmen mit /skip ab. Einzelne Rechte und den Standardklang stellst du unter „Einstellen“ ein.",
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
  modmail: [
    "Wähle unter „Einstellen“ einen Kanal, den nur dein Team sieht, und die Rolle deines Teams.",
    "Schreibt jemand dem Bot eine Direktnachricht, entsteht dort ein Thread. Was dein Team hineinschreibt, geht an das Mitglied. Beginnt eine Nachricht mit //, bleibt sie im Team.",
    "Dafür muss im Developer Portal der „Message Content Intent“ eingeschaltet sein. /modmail reply geht auch ohne. /modmail close beendet das Gespräch.",
  ],
  applications: [
    "Lege unter „Einstellen“ ein Formular mit bis zu fünf Fragen an und wähle den Kanal, in dem dein Team entscheidet.",
    "Mitglieder bewerben sich mit /apply oder über die Schaltfläche, die du in einen Kanal sendest.",
    "Dein Team nimmt an oder lehnt ab. Das Mitglied bekommt eine Nachricht und bei einer Zusage die gewählte Rolle.",
  ],
  custom: [
    "Unter „Einstellen“ baust du Befehle mit Karte, Bild und Schaltflächen, legst fest, wer sie wo nutzen darf, und lässt sie Rollen vergeben. Je Server sind 100 möglich, zusammen mit den Sounds.",
    "Abläufe verbinden ein Ereignis mit einer Folge, zum Beispiel: Wer in „vorschläge“ schreibt, bekommt 👍 und 👎 und einen Thread darunter. Für fast alles gibt es Vorlagen.",
    "In Discord legt /command add schnell einen Befehl an und /command toggle schaltet ihn aus.",
    "/embed gestaltet eine Nachricht, /schedule add sendet sie später oder regelmäßig. /sticky on hält einen Text immer unten im Kanal.",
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
    "/game startet 18 Spiele, zum Beispiel Vier gewinnt, Schiffe versenken, 2048, Wortraten und Quiz. Allein geht es gegen den Bot. Ist Spielgeld aktiv, gibt es kleine Gewinne.",
    "/game stats zeigt, wer wie oft gewonnen hat.",
    "/counting macht einen Kanal zum Zählkanal. Dafür brauchst du den „Message Content Intent“.",
    "/meme holt ein zufälliges Bild von Reddit, ohne Inhalte ab 18.",
  ],
  cards: [
    "Jedes Mitglied zieht mit /cards pull stündlich eine Karte mit eigenen Figuren.",
    "/cards album zeigt die Sammlung, /cards trade bietet einen Tausch an.",
    "Doppelte Karten verkauft /cards sell gegen Spielgeld, wenn das Modul aktiv ist.",
  ],
  adventure: [
    "/adventure start erstellt eine Figur: Krieger, Magier, Waldläufer oder Heiler. /adventure explore schickt sie los, gekämpft wird mit Schaltflächen.",
    "Gold bringt bessere Ausrüstung im /adventure shop. Wer verliert, büßt nur etwas Gold ein.",
    "Jeden Tag wartet mit /adventure boss ein Gegner, den alle zusammen besiegen. /adventure duel fordert ein Mitglied heraus, beide kämpfen auf demselben Level.",
  ],
  pets: [
    "/pet adopt holt ein Haustier nach Hause. Füttern, Spielen und Schlafen gehen direkt unter der Karte von /pet show.",
    "Hunger und Müdigkeit kommen langsam. Kein Tier wird krank oder läuft weg, auch nicht nach einem Urlaub.",
    "/pet train verbessert Kraft, Tempo oder Klugheit für Wettbewerbe mit /pet compete. /pet visit hebt bei beiden Tieren die Laune.",
  ],
  fishing: [
    "/fishing cast wirft die Angel aus. Alle paar Minuten kommt ein Wurf dazu, bis zu zehn sammeln sich an.",
    "/fishing sell verkauft den Fang gegen Spielgeld. Ohne das Modul „Spielgeld“ zählen eigene Punkte.",
    "Bessere Angeln und Köder aus /fishing shop locken seltenere Fische an. /fishing collection zeigt, was noch fehlt.",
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
    "Fragen, Namen und die letzten Nachrichten des Gesprächs gehen an Anthropic. Vor der ersten Frage zeigt der Bot das jedem Mitglied an und fragt, ob das in Ordnung ist.",
  ],
  channels: [
    "Lege mit /autochannel set oder unten je Kanal fest, was der Bot dort übernimmt: Threads, Reaktionen, nur Bilder, Ankündigungen veröffentlichen oder alte Nachrichten löschen.",
    "Bots und dein Team stört er nicht: Threads und Reaktionen gibt es nur für Nachrichten von Mitgliedern, und wer Nachrichten verwalten darf, kann in Bilderkanälen auch Text schreiben.",
    "Nach der eingestellten Zeit verschwinden alle neuen Nachrichten, auch die deines Teams. Angepinnte bleiben immer.",
    "Für Kanäle nur mit Bildern brauchst du den „Message Content Intent“ im Developer Portal.",
  ],
  temproles: [
    "Gib mit /temprole add eine Rolle für eine Weile, zum Beispiel 3d für drei Tage. /temprole end nimmt sie früher zurück.",
    "/temprole join gibt allen neuen Mitgliedern eine Rolle für einige Tage. Dafür brauchst du den „Server Members Intent“.",
    "Die Rolle des Bots muss über den Rollen stehen, die er vergibt. Du selbst kannst nur Rollen unter deiner eigenen vergeben.",
  ],
  daily: [
    "Wähle mit /question setup oder unten Kanal und Uhrzeit. Auf Wunsch erwähnt der Bot eine Rolle und öffnet einen Thread.",
    "Eigene Fragen fügst du mit /question add hinzu, sie kommen zuerst dran. Danach folgt die eingebaute Liste.",
    "/question now stellt sofort eine Frage.",
  ],
  confess: [
    "Wähle den Kanal für die Beiträge und sende eine Schaltfläche. Mitglieder schreiben auch mit /confess.",
    "Mit einem Prüfkanal gibt dein Team jeden Beitrag erst frei. Den Namen sieht es dabei nicht.",
    "Störer sperrst du beim Prüfen oder mit /manage confess block und der Nummer des Beitrags, ohne zu erfahren, wer es war.",
    "Ganz spurlos ist es nicht: Der Bot merkt sich sieben Tage lang eine Prüfsumme, und Discord kennt immer das Konto.",
  ],
  bump: [
    "Lade den Bot DISBOARD ein und bringe deinen Server dort mit /bump nach oben.",
    "Schalte unten die Erinnerung ein und wähle die Rolle, die der Bot erwähnen soll. Zwei Stunden nach jedem Bump meldet er sich.",
    "Damit er den Bump erkennt, brauchst du den „Message Content Intent“ im Developer Portal. /bumps zeigt die Fleißigsten.",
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
  $("#openSettings").hidden = !mayAdjust(bot) || !adjustable.includes(key) || !bot.modules.includes(key);
  $("#openSettings").onclick = () => {
    dialog.close();
    openSettings(bots.find((b) => b.id === bot.id) || bot, key);
  };
  $("#openKey").hidden = key !== "ai" || !may(bot, "owner");
  $("#openKey").textContent = bot.has_ai_key ? "API-Schlüssel ändern" : "API-Schlüssel eintragen";
  $("#openKey").onclick = () => editKey(bot);
  $("#openPlayer").hidden = !mayAdjust(bot) || key !== "music" || bot.status !== "online" || !bot.modules.includes("music");
  $("#openPlayer").onclick = () => {
    dialog.close();
    openPlayer(bots.find((b) => b.id === bot.id) || bot);
  };
  $("#openSounds").hidden = !edits || key !== "music";
  $("#openSources").hidden = !may(bot, "owner") || key !== "music";
  $("#openSources").onclick = () => openMusicSources(bot.id);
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
  choices,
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
// kind: channel, voice, category, role oder assign (Rolle, die der Bot selbst vergibt)
function pick(name, kind, value, none) {
  const select = document.createElement("select");
  select.name = name;
  const roles = kind === "role" || kind === "assign";
  const all = roles
    ? places.roles
    : places.channels.filter((c) => c.kind === (kind === "channel" ? "text" : kind));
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
function lineBox(name, value, max, placeholder = "") {
  const box = document.createElement("input");
  Object.assign(box, { type: "text", name, value, maxLength: max, placeholder, autocomplete: "off" });
  return box;
}
// Auswahl aus festen Werten: [[Name, Wert], …]
function choose(name, all, value) {
  const select = document.createElement("select");
  select.name = name;
  select.append(...all.map(([text, key]) => new Option(text, key)));
  select.value = value;
  return select;
}
// Abschnitt mit Schalter. Ausgeschaltet zählen seine Felder nicht mit.
function section(name, value, text, on, controls) {
  const group = document.createElement("fieldset"),
    inner = document.createElement("fieldset"),
    toggle = tick(name, text, on, value);
  group.className = "section";
  inner.append(...controls);
  const show = () => (inner.hidden = inner.disabled = !toggle.firstChild.checked);
  toggle.firstChild.onchange = show;
  show();
  group.append(toggle, inner);
  return group;
}
// Zeitpunkt in Sekunden als Eingabe in der Zeitzone des Browsers.
function timeBox(name, seconds) {
  const box = document.createElement("input");
  Object.assign(box, { type: "datetime-local", name, required: true });
  const local = (at) => new Date((at - new Date(at * 1000).getTimezoneOffset() * 60) * 1000).toISOString().slice(0, 16);
  if (seconds) box.value = local(seconds);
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
function lines(title, items, make, add, kind = "line") {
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
    row.className = kind;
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
function hintLine(text) {
  const line = document.createElement("p");
  line.className = "hint";
  line.textContent = text;
  return line;
}
const musicLevels = ["aus", "leicht", "mittel", "stark"].map((name) => [name, name]),
  musicEffects = ["aus", "nightcore", "slowed", "8d"].map((name) => [name, name]),
  musicTasks = [
    ["add", "Titel hinzufügen"],
    ["skip", "Sofort überspringen"],
    ["steer", "Pause und Spulen"],
    ["queue", "Warteschlange ändern"],
    ["stop", "Wiedergabe beenden"],
    ["sound", "Lautstärke und Klang"],
    ["lists", "Server-Playlists speichern"],
    ["soundboard", "Soundboard abspielen"],
  ];
function musicRights(rights) {
  const group = document.createElement("fieldset"),
    legend = document.createElement("legend"),
    grid = document.createElement("div");
  legend.textContent = "Wer was darf";
  group.className = "musicRights";
  const who = [
    ["Alle", "everyone"],
    ["DJ-Rollen", "dj"],
    ["Nur Verwaltung", "team"],
  ];
  grid.append(...musicTasks.map(([key, text]) => field(text, choose("right-" + key, who, rights[key]))));
  group.append(legend, grid);
  return group;
}
const repeats = [
  ["Einmal", ""],
  ["Jede Stunde", "3600"],
  ["Alle 6 Stunden", "21600"],
  ["Alle 12 Stunden", "43200"],
  ["Jeden Tag", "86400"],
  ["Jede Woche", "604800"],
  ["Alle zwei Wochen", "1209600"],
];
const filters = [
  ["words", "Wörter blockieren", "Wörter, mit Komma getrennt", "* steht für beliebige Zeichen, z. B. *kauf jetzt*"],
  ["invites", "Einladungen zu anderen Servern blockieren"],
  ["links", "Links blockieren", "Trotzdem erlaubte Seiten, mit Komma getrennt", "Zum Beispiel youtube.com, twitch.tv"],
  ["mentions", "Zu viele Erwähnungen blockieren"],
  ["spam", "Spam blockieren, den Discord erkennt"],
  ["insults", "Beleidigungen nach Discords Wortlisten blockieren"],
];
// Auskunft über ein Mitglied und Löschen seiner Daten, unabhängig vom Formular darum.
function memberData() {
  const group = document.createElement("fieldset"),
    legend = document.createElement("legend"),
    row = document.createElement("div"),
    id = lineBox("", "", 20, "z. B. 123456789012345678"),
    show = document.createElement("button"),
    state = document.createElement("p"),
    list = document.createElement("ul"),
    erase = document.createElement("button");
  legend.textContent = "Daten eines Mitglieds";
  row.className = "nameLine";
  id.inputMode = "numeric";
  show.type = erase.type = "button";
  show.className = erase.className = "outline";
  show.textContent = "Anzeigen";
  erase.textContent = "Alles davon löschen";
  erase.hidden = true;
  state.setAttribute("role", "status");
  state.textContent =
    "Die Nummer bekommst du in Discord mit einem Rechtsklick auf das Mitglied und „Nutzer-ID kopieren“. Dafür muss in Discord der Entwicklermodus an sein.";
  const member = (method) =>
    request("/members/" + encodeURIComponent(id.value.trim()), method, undefined, "/api/bots/" + settingsBot + "/servers/" + settingsServer.value);
  async function run(action) {
    show.disabled = erase.disabled = true;
    try {
      await action();
    } catch (e) {
      state.textContent = e.message;
      list.replaceChildren();
      erase.hidden = true;
    } finally {
      show.disabled = erase.disabled = false;
    }
  }
  show.onclick = () =>
    run(async () => {
      if (!id.value.trim()) return id.focus();
      const { about } = await member("GET");
      list.replaceChildren(
        ...about.map((line) => {
          const li = document.createElement("li");
          li.textContent = line;
          return li;
        }),
      );
      state.textContent = about.length ? "" : "Über dieses Mitglied ist auf diesem Server nichts gespeichert.";
      erase.hidden = !about.length;
    });
  id.oninput = () => {
    list.replaceChildren();
    erase.hidden = true;
  };
  id.onkeydown = (event) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    show.click();
  };
  erase.onclick = () =>
    ask(
      "Alle Daten dieses Mitglieds löschen?",
      "Auch Verwarnungen, offene Tickets und Gespräche mit dem Team verschwinden aus dem Speicher des Bots. Das lässt sich nicht rückgängig machen.",
      "Löschen",
      () =>
        run(async () => {
          await member("DELETE");
          list.replaceChildren();
          erase.hidden = true;
          state.textContent = "Alles gelöscht.";
        }),
    );
  row.append(field("Nutzer-ID", id), show);
  group.className = "memberData";
  group.append(legend, row, state, list, erase);
  return group;
}
// So heißen sie in ihrer eigenen Sprache.
const languages = [
  ["Deutsch", "german"],
  ["English", "english"],
  ["Español", "spanish"],
  ["Français", "french"],
  ["Português (Brasil)", "portuguese"],
  ["Русский", "russian"],
  ["简体中文", "chinese"],
  ["हिन्दी", "hindi"],
  ["العربية", "arabic"],
  ["বাংলা", "bengali"],
  ["Bahasa Indonesia", "indonesian"],
];
const settingForms = {
  privacy: {
    intro: "Mit /privacy sieht jedes Mitglied selbst, was der Bot gespeichert hat, und kann es löschen. Hier legst du fest, was von allein verschwindet.",
    build: (v) => [
      field(
        "Daten löschen nach dem Austritt (Tage)",
        numberBox("days", v.days, 1, 365),
        "Gilt auch für alle Einstellungen, wenn der Bot vom Server entfernt wird. Wer vorher zurückkommt, findet alles wie vorher.",
      ),
      field(
        "Verwarnungen löschen nach (Tage)",
        numberBox("warnings", v.warnings, 1, 1825),
        "Alte Verwarnungen zählen danach auch nicht mehr für automatische Strafen.",
      ),
      memberData(),
    ],
    read: (f) => ({ days: Number(f.get("days")), warnings: Number(f.get("warnings")) }),
  },
  ping: {
    intro: "In dieser Sprache antwortet der Bot auf dem Server. Texte, die du selbst geschrieben hast, bleiben, wie sie sind.",
    build: (v) => [
      field(
        "Sprache",
        choose("language", languages, v.language),
        "Die Befehle in der Liste zeigt Discord jedem in der Sprache an, die er in Discord eingestellt hat.",
      ),
    ],
    read: (f) => ({ language: f.get("language") }),
  },
  automod: {
    intro: "Discord blockiert die Nachrichten selbst. Wer „Server verwalten“ hat, ist ausgenommen.",
    build: (v) =>
      filters.map(([kind, title, list, hint]) => {
        const filter = v[kind] || {};
        const all = [];
        if (list) all.push(field(list, textBox(kind + ".list", filter.list || "", 60000, 3), hint));
        if (kind === "mentions")
          all.push(field("Höchstens erlaubt", numberBox(kind + ".limit", filter.limit || 5, 1, 50)));
        // Bei diesen beiden erlaubt Discord keinen Timeout.
        if (kind !== "spam" && kind !== "insults")
          all.push(
            field("Dazu so viele Minuten stummschalten", numberBox(kind + ".timeout", filter.timeout || 0, 0, 40320)),
          );
        all.push(field("Melden in", pick(kind + ".channel", "channel", filter.channel, "Nicht melden")));
        return section("filter", kind, title, kind in v, all);
      }),
    read: (f) =>
      Object.fromEntries(
        f.getAll("filter").map((kind) => [
          kind,
          {
            list: f.get(kind + ".list") || "",
            limit: Number(f.get(kind + ".limit")),
            timeout: Number(f.get(kind + ".timeout")),
            channel: id(f, kind + ".channel"),
          },
        ]),
      ),
  },
  protection: {
    intro: "Bremst Angriffe mit vielen Konten und lässt neue Mitglieder zeigen, dass sie Menschen sind.",
    build: (v) => [
      section("raid", "on", "Alle bestrafen, wenn zu viele auf einmal beitreten", v.raid, [
        field("Beitritte", numberBox("joins", v.joins, 3, 100)),
        field("In so vielen Sekunden", numberBox("seconds", v.seconds, 5, 600)),
        field("Strafe", choose("punishment", choices.punishments, v.punishment)),
      ]),
      field(
        "Mindestalter eines Kontos in Tagen",
        numberBox("age", v.age, 0, 365),
        "Jüngere Konten werden gekickt. 0 schaltet das ab.",
      ),
      field(
        "Rolle nach der Bestätigung",
        pick("role", "assign", v.role, "Keine Bestätigung"),
        "Blende die übrigen Kanäle für @everyone aus und gib sie für diese Rolle frei.",
      ),
      field(
        "Schaltfläche senden in",
        pick("panel", "channel", v.panel, "Jetzt keine senden"),
        "Beim Speichern sendet der Bot dort eine Nachricht mit der Schaltfläche „Bestätigen“.",
      ),
    ],
    read: (f) => ({
      raid: f.has("raid"),
      joins: Number(f.get("joins") || 8),
      seconds: Number(f.get("seconds") || 30),
      punishment: f.get("punishment") || "timeout",
      age: Number(f.get("age")),
      role: id(f, "role"),
      panel: id(f, "panel"),
    }),
  },
  moderation: {
    intro: "Verwarnungen vergibt dein Team mit /warn add. Hier legst du fest, was nach mehreren passiert.",
    build: (v) => [
      section("on", "on", "Nach mehreren Verwarnungen automatisch bestrafen", v.after > 0, [
        field("Ab so vielen Verwarnungen", numberBox("after", v.after || 3, 1, 20)),
        field("Strafe", choose("punishment", choices.punishments, v.punishment)),
      ]),
    ],
    read: (f) => ({ after: Number(f.get("after") || 0), punishment: f.get("punishment") || "timeout" }),
  },
  modmail: {
    intro:
      "Mitglieder schreiben dem Bot eine Direktnachricht. Dein Team antwortet in einem Thread, jedes Gespräch hat seinen eigenen.",
    build: (v) => [
      field(
        "Threads anlegen in",
        pick("channel", "channel", v.channel, "Modmail abgeschaltet"),
        "Nimm einen Kanal, den nur dein Team sieht.",
      ),
      field(
        "Rolle deines Teams",
        pick("team", "role", v.team, "Alle, die im Kanal schreiben dürfen"),
        "Die Rolle wird bei jedem neuen Gespräch erwähnt.",
      ),
      field(
        "Antwort auf die erste Nachricht",
        textBox("greeting", v.greeting, 1000),
        "Leer: „Deine Nachricht ist beim Team. Die Antwort kommt hier an.“",
      ),
    ],
    read: (f) => ({ channel: id(f, "channel"), team: id(f, "team"), greeting: f.get("greeting") }),
  },
  applications: {
    intro: "Mitglieder beantworten deine Fragen, dein Team nimmt an oder lehnt ab. Offene Bewerbungen bleiben beim Speichern erhalten.",
    build: (v) => [
      lines(
        "Formulare",
        v.sheets,
        (item) => {
          const number = lineBox("sheet", item?.id ?? "", 12),
            name = lineBox("name", item?.name ?? "", 40, "Name, z. B. Moderator"),
            questions = textBox("questions", (item?.questions || []).join("\n"), 600, 5);
          number.type = "hidden";
          name.required = questions.required = true;
          questions.placeholder = "Eine Frage je Zeile, höchstens fünf";
          return [
            number,
            named(name, "Name"),
            named(questions, "Fragen, eine je Zeile"),
            field("Hier entscheidet dein Team", pick("decide", "channel", item?.channel, "Kanal wählen")),
            field("Wer entscheidet", pick("team", "role", item?.team, "Nur die Serververwaltung")),
            field("Rolle bei einer Zusage", pick("reward", "assign", item?.role, "Keine Rolle")),
            named(
              choose(
                "open",
                [
                  ["Nimmt Bewerbungen an", "on"],
                  ["Geschlossen", ""],
                ],
                item && !item.open ? "" : "on",
              ),
              "Zustand",
            ),
          ];
        },
        "Formular hinzufügen",
        "card",
      ),
      field(
        "Schaltflächen senden in",
        pick("panel", "channel", v.panel, "Jetzt keine senden"),
        "Beim Speichern sendet der Bot dort eine Nachricht mit einer Schaltfläche je Formular. /apply zeigt sie immer.",
      ),
      field("Text über den Schaltflächen", textBox("text", v.text, 1000)),
    ],
    read(f) {
      const all = (name) => f.getAll(name);
      const names = all("name"),
        questions = all("questions"),
        channels = all("decide"),
        teams = all("team"),
        roles = all("reward"),
        open = all("open");
      return {
        sheets: all("sheet").map((number, i) => ({
          id: number ? Number(number) : null,
          name: names[i],
          questions: questions[i]
            .split("\n")
            .map((line) => line.trim())
            .filter(Boolean),
          channel: channels[i] || null,
          team: teams[i] || null,
          role: roles[i] || null,
          open: open[i] === "on",
        })),
        panel: id(f, "panel"),
        text: f.get("text"),
      };
    },
  },
  community: {
    intro: "Geburtstage, Vorschläge und Erinnerungen tragen deine Mitglieder selbst ein.",
    build: (v) => [
      field("Beliebte Nachrichten sammeln in", pick("star_channel", "channel", v.star_channel, "Kein Starboard")),
      field("Dafür nötige ⭐", numberBox("star_count", v.star_count, 1, 100)),
      field("Zum Geburtstag gratulieren in", pick("birthday_channel", "channel", v.birthday_channel, "Nicht gratulieren")),
      field("Rolle am Geburtstag", pick("birthday_role", "assign", v.birthday_role, "Keine Rolle")),
      field("Vorschläge sammeln in", pick("idea_channel", "channel", v.idea_channel, "Keine Vorschläge")),
    ],
    read: (f) => ({
      star_channel: id(f, "star_channel"),
      star_count: Number(f.get("star_count")),
      birthday_channel: id(f, "birthday_channel"),
      birthday_role: id(f, "birthday_role"),
      idea_channel: id(f, "idea_channel"),
    }),
  },
  economy: {
    intro: "Das Guthaben deiner Mitglieder bleibt beim Speichern erhalten.",
    build: (v) => [
      field("Währung", lineBox("unit", v.unit, 20, "🪙"), "Name oder Emoji"),
      lines(
        "Angebote im Shop",
        v.offers,
        (item) => [
          named(lineBox("offer", item?.name ?? "", 50, "Name"), "Name"),
          named(numberBox("price", item?.price ?? "", 1, 1000000000000), "Preis"),
          named(pick("offerRole", "assign", item?.role, "Ohne Rolle"), "Rolle nach dem Kauf"),
        ],
        "Angebot hinzufügen",
        "card",
      ),
    ],
    read(f) {
      const prices = f.getAll("price"),
        roles = f.getAll("offerRole");
      return {
        unit: f.get("unit"),
        offers: f
          .getAll("offer")
          .map((name, i) => ({ name, price: Number(prices[i]), role: roles[i] || null })),
      };
    },
  },
  games: {
    intro: "Im Zählkanal zählen alle gemeinsam ab 1 nach oben. Niemand darf zweimal hintereinander.",
    build: (v) => [
      field(
        "Zählkanal",
        pick("channel", "channel", v.channel, "Kein Zählkanal"),
        "Ein anderer Kanal beginnt wieder bei 1.",
      ),
    ],
    read: (f) => ({ channel: id(f, "channel") }),
  },
  adventure: {
    intro: "Figuren, Gold und Ausrüstung deiner Mitglieder bleiben beim Speichern erhalten.",
    build: (v) => [
      field("Gespielt wird in", pick("channel", "channel", v.channel, "Überall"), "Threads in diesem Kanal zählen mit."),
      field(
        "Minuten für einen Punkt Energie",
        numberBox("minutes", v.minutes, 1, 60),
        "Einmal losziehen kostet einen Punkt, höchstens zehn sammeln sich an.",
      ),
      field(
        "Stärke des Tagesgegners in Prozent",
        numberBox("boss", v.boss, 50, 300),
        "100 passt für die meisten Server. Gilt ab dem nächsten Tag.",
      ),
      tick("duels", "Duelle zwischen Mitgliedern erlauben", v.duels),
    ],
    read: (f) => ({
      channel: id(f, "channel"),
      minutes: Number(f.get("minutes")),
      boss: Number(f.get("boss")),
      duels: f.has("duels"),
    }),
  },
  pets: {
    intro: "Die Haustiere deiner Mitglieder bleiben beim Speichern erhalten.",
    build: (v) => [
      field("Gespielt wird in", pick("channel", "channel", v.channel, "Überall"), "Threads in diesem Kanal zählen mit."),
      field(
        "Stunden von satt bis hungrig",
        numberBox("hours", v.hours, 12, 336),
        "Gilt genauso für Laune und Müdigkeit. Krank wird kein Tier.",
      ),
      tick("contests", "Wettbewerbe zwischen Haustieren erlauben", v.contests),
    ],
    read: (f) => ({ channel: id(f, "channel"), hours: Number(f.get("hours")), contests: f.has("contests") }),
  },
  fishing: {
    intro: "Fänge und Ausrüstung deiner Mitglieder bleiben beim Speichern erhalten.",
    build: (v) => [
      field("Geangelt wird in", pick("channel", "channel", v.channel, "Überall"), "Threads in diesem Kanal zählen mit."),
      field(
        "Minuten bis zum nächsten Wurf",
        numberBox("minutes", v.minutes, 1, 60),
        "Höchstens zehn Würfe sammeln sich an.",
      ),
    ],
    read: (f) => ({ channel: id(f, "channel"), minutes: Number(f.get("minutes")) }),
  },
  voice: {
    intro: "Wer den Sprachkanal „➕ Raum öffnen“ betritt, bekommt einen eigenen Raum. Er verschwindet, wenn er leer ist.",
    build: (v) => [
      tick("rooms", "Eigene Räume anbieten", v.rooms),
      field(
        "Kategorie",
        pick("category", "category", v.category, "Ohne Kategorie"),
        "Gilt, wenn der Kanal beim Speichern neu entsteht. Verschieben kannst du ihn in Discord.",
      ),
      field(
        "Nachrichten vorlesen aus",
        pick("read", "channel", v.read, "Nichts vorlesen"),
        "Vorgelesen wird, wenn die schreibende Person in einem Sprachkanal ist.",
      ),
      field(
        "Sprache der Stimme",
        choose("language", choices.languages, v.language),
        "Die Stimme muss dort installiert sein, wo der Bot läuft.",
      ),
    ],
    read: (f) => ({
      rooms: f.has("rooms"),
      category: id(f, "category"),
      read: id(f, "read"),
      language: f.get("language"),
    }),
  },
  stats: {
    intro: "Zählkanäle zeigen eine Zahl im Namen. Der Bot aktualisiert sie alle zehn Minuten.",
    build(v) {
      const group = document.createElement("fieldset"),
        legend = document.createElement("legend");
      legend.textContent = "Zählkanäle";
      group.append(
        legend,
        ...choices.counters.map(([text, kind]) => tick("counter", text, v.counters.includes(kind), kind)),
      );
      return [group];
    },
    read: (f) => ({ counters: f.getAll("counter") }),
  },
  ai: {
    intro: "Der Bot antwortet auf /ai ask und wenn ihn jemand erwähnt. Bessere Modelle kosten mehr.",
    build: (v) => [
      field("Auf jede Nachricht antworten in", pick("channel", "channel", v.channel, "Keinem Kanal")),
      field("Charakter", textBox("persona", v.persona, 1000, 3), "Zum Beispiel: Du bist ein Pirat."),
      field("Modell", choose("model", choices.models, v.model)),
      field("Fragen je Mitglied und Tag", numberBox("limit", v.limit, 1, 1000)),
    ],
    read: (f) => ({
      channel: id(f, "channel"),
      persona: f.get("persona"),
      model: f.get("model"),
      limit: Number(f.get("limit")),
    }),
  },
  music: {
    intro: "Lege fest, wer die Musik steuert und wie sie klingt. Playlists und Sounds bleiben beim Speichern erhalten.",
    build: (v) => [
      lines(
        "DJ-Rollen",
        v.djs,
        (role) => [named(pick("dj", "role", role, "Rolle wählen"), "DJ-Rolle")],
        "DJ-Rolle hinzufügen",
      ),
      hintLine("Ohne DJ-Rolle gelten alle im Sprachkanal als DJ. Die Serververwaltung darf immer alles."),
      musicRights(v.rights),
      hintLine("Wer nicht überspringen darf, stimmt mit /skip ab."),
      section("standard", "on", "Jede Wiedergabe mit demselben Klang beginnen", !!v.standard, [
        field("Lautstärke in Prozent", numberBox("volume", v.standard?.volume ?? 100, 0, 200)),
        field("Bass", choose("bass", musicLevels, v.standard?.bass || "aus")),
        field("Höhen", choose("treble", musicLevels, v.standard?.treble || "aus")),
        field(
          "Effekt",
          choose("effect", musicEffects, v.standard?.effect || "aus"),
          "Änderungen während der Musik gelten bis zum Ende der Wiedergabe.",
        ),
      ]),
      tick("autoplay", "Weiterspielen, wenn die Warteschlange leer ist", v.autoplay),
      field("Dauerhaft bleiben in", pick("home", "voice", v.home, "Keinem Sprachkanal")),
      field(
        "Dort spielen, wenn sonst nichts läuft",
        lineBox("link", v.link, 1000, "https://…"),
        "Zum Beispiel ein Webradio. Leer lassen für Stille.",
      ),
    ],
    read: (f) => ({
      djs: [...new Set(f.getAll("dj").filter(Boolean))],
      rights: Object.fromEntries(musicTasks.map(([key]) => [key, f.get("right-" + key)])),
      standard: f.has("standard")
        ? { volume: Number(f.get("volume")), bass: f.get("bass"), treble: f.get("treble"), effect: f.get("effect") }
        : null,
      autoplay: f.has("autoplay"),
      home: id(f, "home"),
      link: f.get("link"),
    }),
  },
  reaction: {
    intro: "Sendet eine Nachricht, in der sich Mitglieder ihre Rollen selbst anklicken.",
    submit: "Senden",
    build: (v) => {
      const channel = pick("channel", "channel", v.channel, "Kanal wählen"),
        title = lineBox("title", v.title, 200, "Zum Beispiel: Wähle deine Spiele");
      channel.required = title.required = true;
      return [
        field("Senden in", channel),
        field("Überschrift", title),
        lines(
          "Rollen, höchstens zehn",
          v.roles.length ? v.roles : [null],
          (item) => [named(pick("role", "assign", item, "Rolle wählen"), "Rolle")],
          "Rolle hinzufügen",
        ),
        tick("menu", "Auswahlmenü statt Schaltflächen", v.menu),
        tick("single", "Nur eine Rolle zur selben Zeit", v.single),
      ];
    },
    read: (f) => ({
      channel: id(f, "channel"),
      title: f.get("title"),
      roles: f.getAll("role").filter(Boolean),
      menu: f.has("menu"),
      single: f.has("single"),
    }),
  },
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
  channels: {
    intro: "Feste Regeln je Kanal. Angepinnte Nachrichten löscht der Bot nie.",
    build: (v) => [
      lines(
        "Kanäle",
        v.rules,
        (item) => {
          const yes = (name, value, on, off) => {
            const all = [
              [off, ""],
              [on, "on"],
            ];
            return choose(name, all, value ? "on" : "");
          };
          return [
            field("Kanal", pick("ruleChannel", "channel", item?.channel, "Kanal wählen")),
            field("Unter jeder Nachricht", yes("ruleThread", item?.thread, "Einen Thread öffnen", "Keinen Thread öffnen")),
            field("Reaktionen auf jede Nachricht", lineBox("ruleEmojis", item?.emojis ?? "", 200, "👍 👎"), "Höchstens fünf Emojis"),
            field(
              "Erlaubt sind",
              yes("ruleMedia", item?.media, "Nur Bilder und Dateien", "Alle Nachrichten"),
              "Wer Nachrichten verwalten darf, kann weiter Text schreiben.",
            ),
            field("Ankündigungen", yes("rulePublish", item?.publish, "Automatisch veröffentlichen", "Von Hand veröffentlichen")),
            field(
              "Nachrichten löschen nach Minuten",
              numberBox("ruleMinutes", item?.minutes ?? 0, 0, 10080),
              "0 löscht nichts. Das trifft alle neuen Nachrichten, auch die deines Teams.",
            ),
          ];
        },
        "Kanal hinzufügen",
        "card",
      ),
    ],
    read(f) {
      const all = (name) => f.getAll(name);
      const threads = all("ruleThread"),
        emojis = all("ruleEmojis"),
        media = all("ruleMedia"),
        publish = all("rulePublish"),
        minutes = all("ruleMinutes");
      return {
        rules: all("ruleChannel").map((channel, i) => ({
          channel: channel || null,
          thread: threads[i] === "on",
          emojis: emojis[i],
          media: media[i] === "on",
          publish: publish[i] === "on",
          minutes: Number(minutes[i]),
        })),
      };
    },
  },
  temproles: {
    intro: "Einzelnen Mitgliedern gibst du mit /temprole add eine Rolle auf Zeit. Hier legst du fest, was neue Mitglieder bekommen.",
    build: (v) => [
      field("Rolle für neue Mitglieder", pick("role", "assign", v.role, "Keine Rolle")),
      field(
        "Für so viele Tage",
        numberBox("days", v.days, 1, 365),
        "Danach nimmt der Bot die Rolle zurück, auch nach einem Neustart.",
      ),
    ],
    read: (f) => ({ role: id(f, "role"), days: Number(f.get("days")) }),
  },
  daily: {
    intro: "Eigene Fragen kommen zuerst. Keine wiederholt sich, bevor alle dran waren.",
    build: (v) => [
      field("Fragen stellen in", pick("channel", "channel", v.channel, "Keine Fragen stellen")),
      field("Uhrzeit in Deutschland", numberBox("hour", v.hour, 0, 23), "Volle Stunde, 0 bis 23"),
      field("Erwähnen", pick("role", "role", v.role, "Niemanden")),
      tick("thread", "Einen Thread für die Antworten öffnen", v.thread),
      tick("list", "Auch Fragen aus der eingebauten Liste stellen", v.list),
      field("Eigene Fragen", textBox("questions", v.questions.join("\n"), 90000, 8), "Eine Frage je Zeile, höchstens 300"),
    ],
    read: (f) => ({
      channel: id(f, "channel"),
      hour: Number(f.get("hour")),
      role: id(f, "role"),
      thread: f.has("thread"),
      list: f.has("list"),
      questions: f
        .get("questions")
        .split("\n")
        .map((line) => line.trim())
        .filter(Boolean),
    }),
  },
  confess: {
    intro:
      "Auf dem Server sieht niemand, von wem ein Beitrag ist, auch dein Team nicht. Zum Sperren merkt sich der Bot sieben Tage lang eine Prüfsumme. Wer Zugriff auf die Datenbank des Bots hat, könnte sie mit Aufwand zuordnen.",
    build: (v) => [
      field("Beiträge veröffentlichen in", pick("channel", "channel", v.channel, "Abgeschaltet")),
      field(
        "Vorher prüfen in",
        pick("review", "channel", v.review, "Sofort veröffentlichen"),
        "Nimm einen Kanal, den nur dein Team sieht. Dort lassen sich Störer auch sperren.",
      ),
      field("Pause zwischen zwei Beiträgen in Minuten", numberBox("pause", v.pause, 0, 1440)),
      field(
        "Schaltfläche senden in",
        pick("panel", "channel", v.panel, "Jetzt keine senden"),
        "Beim Speichern sendet der Bot dort eine Nachricht mit der Schaltfläche „Anonym schreiben“.",
      ),
    ],
    read: (f) => ({
      channel: id(f, "channel"),
      review: id(f, "review"),
      pause: Number(f.get("pause")),
      panel: id(f, "panel"),
    }),
  },
  bump: {
    intro: "Der Bot erkennt, wenn jemand den Server mit /bump bei DISBOARD nach oben bringt, und erinnert zwei Stunden später.",
    build: (v) => [
      section("on", "on", "An den nächsten Bump erinnern", v.on, [
        field("Rolle erwähnen", pick("role", "role", v.role, "Niemanden")),
        field("Erinnern in", pick("channel", "channel", v.channel, "Dort, wo gebumpt wurde")),
        tick("thanks", "Nach jedem Bump danken", v.thanks),
      ]),
    ],
    read: (f) => ({ on: f.has("on"), role: id(f, "role"), channel: id(f, "channel"), thanks: f.has("thanks") }),
  },
};
function showSettings(settings) {
  settingsFields.replaceChildren(...settingForms[settingsModule].build(settings[settingsModule]));
  settingsFields.hidden = $("#settingsSave").hidden = false;
  rememberFields(settingsDialog);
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
    if (method === "GET") {
      ({ places, choices } = result);
      // Die Regeln von AutoMod stehen bei Discord.
      if (settingsModule === "automod")
        result.settings.automod = await request("/filters", "GET", undefined, base, 90000);
      if (run !== settingsRun) return false;
      showSettings(result.settings);
    } else if (settingsModule === "feeds") showSettings(result);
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
  settingsServer.dataset.loaded = settingsServer.value;
  settingsFields.replaceChildren();
  rememberFields(settingsDialog);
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
  $("#settingsHelp").hidden = !tutorials[key];
  $("#settingsHelp").onclick = () => {
    leaveEditor(settingsDialog, () => {
      settingsDialog.close();
      lesson(bots.find((b) => b.id === bot.id) || bot, key);
    });
  };
  settingsServer.replaceChildren(...bot.servers.map((s) => new Option(s.name || s.id, s.id)));
  settingsServer.parentElement.hidden = !bot.servers.length;
  settingsError.textContent = "";
  settingsDialog.showModal();
  if (bot.servers.length) return loadSettings();
  settingsFields.hidden = $("#settingsSave").hidden = $("#settingsState").hidden = true;
  settingsError.textContent = "Starte den Bot und lade ihn auf einen Server ein, dann kannst du ihn hier einstellen.";
}
settingsServer.onchange = () => guardServerChange(settingsServer, settingsDialog, loadSettings);
settingsDialog.onclose = () => {
  // Das Ereignis kommt verspätet, der Dialog kann schon wieder offen sein.
  if (settingsDialog.open) return;
  settingsRun++;
  settingsFields.replaceChildren();
};
settingsForm.onsubmit = async (event) => {
  event.preventDefault();
  const module = settingsModule;
  let data;
  try {
    data = settingForms[module].read(new FormData(settingsForm));
  } catch (error) {
    return (settingsError.textContent = error.message);
  }
  const feed = module === "feeds";
  if (!(await runSettings(feed ? "/feeds" : "/settings/" + module, feed ? "POST" : "PUT", data))) return;
  if (!feed) settingsDialog.close();
  message(presets[module][0] + (feed ? " · Abo angelegt." : module === "reaction" ? " · Gesendet." : " · Gespeichert."));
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
  rememberFields(persona);
}
// Nur die letzte Anfrage zählt, falls inzwischen ein anderer Bereich gewählt wurde.
async function loadPersona() {
  personaServer.dataset.loaded = personaServer.value;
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
  rememberFields(persona);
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
    if (on) button.scrollIntoView({ block: "nearest", inline: "nearest" });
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
  button.onclick = () => {
    if (button.dataset.tab !== personaTab) leaveEditor(persona, () => choosePersona(button.dataset.tab));
  };
  button.onkeydown = (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    const next = personaButtons[(i + step + personaButtons.length) % personaButtons.length];
    next.focus();
    next.click();
  };
});
personaServer.onchange = () => guardServerChange(personaServer, persona, loadPersona);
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
// Der Schlüssel geht nur an den Server und kommt nie zurück.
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
let soundsBot, soundsRun = 0;
// Hochladen und Umwandeln dauert länger als andere Anfragen.
async function soundsApi(method = "GET", name = "", body) {
  const path = "/" + soundsBot + "/servers/" + soundServer.value + "/sounds" + (name && "/" + encodeURIComponent(name));
  let response;
  try {
    response = await fetch("/api/bots" + path, { method, body, signal: AbortSignal.timeout(180000) });
  } catch {
    throw Error("Keine Antwort vom Server. Bitte prüfe die Verbindung.");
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
  const run = ++soundsRun;
  soundsLoading.hidden = action !== soundsApi;
  if (!soundsLoading.hidden) $("#soundEmpty").hidden = true;
  soundsError.textContent = "";
  const controls = Array.from(soundsForm.querySelectorAll("button:not(.close),input,select"));
  controls.forEach((el) => (el.disabled = true));
  try {
    const names = await action();
    if (run !== soundsRun) return false;
    showSounds(names);
    return true;
  } catch (error) {
    if (run === soundsRun) soundsError.textContent = error.message;
    return false;
  } finally {
    if (run === soundsRun) {
      soundsLoading.hidden = true;
      soundsForm.querySelectorAll("button,input,select").forEach((el) => (el.disabled = false));
    }
  }
}
function openSounds(bot) {
  soundsRun++;
  soundsLoading.hidden = true;
  $("#soundAdd").textContent = "Hochladen";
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
  const saving = runSounds(() => soundsApi("PUT", name, file));
  const run = soundsRun;
  if (await saving) {
    $("#soundName").value = $("#soundFile").value = "";
    message("Sound /" + name + " gespeichert.");
  }
  if (run === soundsRun) button.textContent = "Hochladen";
};
// Musik steuern. Solange der Dialog offen ist, fragt er alle drei Sekunden nach.
const playerDialog = $("#player"),
  playerForm = $("#playerForm"),
  playerServer = $("#playerServer"),
  playerFields = $("#playerFields"),
  playerError = $("#playerForm .err");
let playerBot,
  playerRun = 0,
  playerBusy = false,
  playerState,
  playerTimer;
const clock = (all) => {
  const rest = String(all % 60).padStart(2, "0"),
    minutes = Math.floor(all / 60);
  if (minutes < 60) return minutes + ":" + rest;
  return Math.floor(minutes / 60) + ":" + String(minutes % 60).padStart(2, "0") + ":" + rest;
};
// Titel kommen mit den Zeichen, die sie in Discord als Code zeigen.
const bare = (title) => title.replaceAll("`", "");
// Was jemand gerade bedient, überschreibt die nächste Antwort nicht.
function set(control, value) {
  if (control !== document.activeElement) control.value = value;
}
function fill(select, all, value) {
  if (select === document.activeElement) return;
  const key = JSON.stringify(all);
  if (select.dataset.all !== key) {
    select.replaceChildren(...all.map(([text, id]) => new Option(text, id)));
    select.dataset.all = key;
  }
  if (value !== undefined) select.value = value;
}
const cookieLevels = {
  server: "mit den Cookies dieses Servers",
  bot: "mit den Cookies des Bots",
  global: "mit den globalen Cookies",
  none: "ohne Cookies",
};
function songSource({ site, login }) {
  if (site === "file") return "Quelle: eigene Datei";
  return "Quelle: " + (site || "unbekannt") + (cookieLevels[login] ? " · " + cookieLevels[login] : "");
}
// Gemerkte Titel gehören zum Konto. Wer sich nur über Discord anmeldet, hat keins.
const starredSongs = () => (me?.guest ? [] : me?.tastes?.music || []);
const isStarred = (link) => starredSongs().some((song) => song.link === link);
async function starSong(title, link) {
  const others = starredSongs().filter((song) => song.link !== link);
  // Nach Zeichen gekürzt, sonst bliebe von einem Emoji ein halbes übrig.
  const name = Array.from(bare(title).trim() || link).slice(0, 120).join("");
  try {
    await saveTaste("music", isStarred(link) ? others : [{ title: name, link }, ...others]);
    if (playerDialog.open && playerState) showPlayer(playerState);
  } catch (error) {
    playerError.textContent = error.message;
  }
}
function songKey(symbol, label, action) {
  const key = document.createElement("button");
  key.type = "button";
  key.className = "icon";
  key.innerHTML = icon(symbol, 16);
  key.setAttribute("aria-label", label);
  key.title = label;
  key.onclick = action;
  return key;
}
function starKey(title, link) {
  const on = isStarred(link),
    key = songKey("star", bare(title) + (on ? " nicht mehr merken" : " merken"), () => starSong(title, link));
  key.classList.add("starKey");
  key.setAttribute("aria-pressed", on);
  return key;
}
// Baut eine Liste nur bei Änderungen neu und behält dabei den Tastaturfokus.
function fillSongs(list, items, make, more) {
  const key = JSON.stringify([playerBot, playerServer.value, items, more]);
  if (list.dataset.all === key) return;
  list.dataset.all = key;
  const at = Array.from(list.querySelectorAll("button")).indexOf(document.activeElement);
  list.replaceChildren(
    ...items.map((item) => {
      const li = document.createElement("li"),
        text = document.createElement("span"),
        [title, note, ...keys] = make(item);
      text.textContent = title;
      if (note) {
        const small = document.createElement("small");
        small.textContent = note;
        text.append(small);
      }
      li.append(text, ...keys);
      return li;
    }),
  );
  if (at < 0) return;
  const keys = list.querySelectorAll("button");
  (keys[Math.min(at, keys.length - 1)] || list.closest("details").querySelector("summary")).focus();
}
function showSongs({ now, recent, playlists, waiting }) {
  const channel = () => $("#playerChannel").value || null,
    songs = starredSongs();
  $("#playerStars").hidden = !!me?.guest;
  $("#playerStarCount").textContent = songs.length || "";
  fillSongs($("#playerStarList"), songs, ({ title, link }) => [
    title,
    "",
    songKey("play", title + " spielen", () => steer({ action: "play", query: link, channel: channel() })),
    songKey("trash", title + " nicht mehr merken", () => starSong(title, link)),
  ]);
  $("#playerRecentCount").textContent = recent.length || "";
  $("#playerForget").hidden = !recent.length;
  fillSongs(
    $("#playerRecentList"),
    recent,
    ({ number, title, link }) => [
      bare(title),
      "",
      ...(link && !me?.guest ? [starKey(title, link)] : []),
      songKey("play", bare(title) + " noch einmal spielen", () => steer({ action: "recent", number, title, channel: channel() })),
    ],
    songs.map((song) => song.link),
  );
  $("#playerListCount").textContent = playlists.length || "";
  fillSongs($("#playerListList"), playlists, ({ name, titles }) => [
    name,
    titles === 1 ? "1 Titel" : titles + " Titel",
    songKey("play", name + " spielen", () => steer({ action: "list", name, channel: channel() })),
    songKey("trash", name + " löschen", () =>
      ask("Playlist löschen?", "„" + name + "“ ist danach für alle auf diesem Server weg.", "Löschen", () => steer({ action: "drop", name })),
    ),
  ]);
  $("#playerKeep").disabled = !now && !waiting;
}
function showPlayer(state) {
  const { now, channel } = state;
  playerState = state;
  $("#playerBack").hidden = !state.reconnecting;
  $("#playerSource").hidden = !now;
  $("#playerSource").textContent = now ? songSource(now.source) : "";
  const star = $("#playerStar");
  star.hidden = !now?.link || !!me?.guest;
  if (!star.hidden) {
    const on = isStarred(now.link);
    star.setAttribute("aria-pressed", on);
    star.title = on ? "Nicht mehr merken" : "Titel merken";
  }
  showSongs(state);
  const place = state.channels.find((c) => c.id === channel);
  playerFields.hidden = false;
  $("#playerTrack").textContent = now ? bare(now.title) : state.waiting ? "Der nächste Titel wird geladen …" : "Es läuft gerade nichts.";
  $("#playerPlace").textContent = place
    ? "In " + place.name + " · " + (place.listeners === 1 ? "eine Person hört zu" : place.listeners + " Personen hören zu")
    : "Der Bot ist in keinem Sprachkanal.";
  const seek = $("#playerSeek");
  seek.hidden = $("#playerTime").hidden = !now?.length;
  if (now?.length) {
    seek.max = now.length;
    set(seek, now.seconds);
    $("#playerTime").firstChild.textContent = clock(now.seconds);
    $("#playerTime").lastChild.textContent = clock(now.length);
  }
  const toggle = playerForm.querySelector("#playerButtons .primary");
  toggle.dataset.order = now?.paused ? "resume" : "pause";
  toggle.textContent = now?.paused ? "Weiter" : "Pause";
  playerForm.querySelectorAll("[data-order]").forEach((el) => {
    const stop = el.dataset.order === "stop" && (channel || state.waiting);
    el.disabled = !now && !stop;
  });
  // Ist der Bot schon da, spielt er dort weiter.
  const add = $("#playerChannel");
  add.hidden = !!channel;
  const best = state.channels.reduce((a, b) => (b.listeners > (a?.listeners ?? -1) ? b : a), null);
  const chosen = state.channels.some((c) => c.id === add.value) ? add.value : best?.id;
  fill(
    add,
    state.channels.map((c) => [c.listeners ? c.name + " (" + c.listeners + ")" : c.name, c.id]),
    chosen,
  );
  $("#playerVolume").max = state.max_volume;
  set($("#playerVolume"), state.volume);
  $("#playerPercent").textContent = state.volume + " %";
  for (const el of playerForm.querySelectorAll("[data-sound]")) {
    const all = el.dataset.sound === "effect" ? state.effects : state.levels;
    fill(
      el,
      all.map((name) => [name, name]),
      state[el.dataset.sound],
    );
  }
  fill(
    $("#playerLoop"),
    [
      ["aus", "aus"],
      ["Titel", "titel"],
      ["Warteschlange", "warteschlange"],
    ],
    state.repeat,
  );
  $("#playerAuto").checked = state.autoplay;
  $("#playerCount").textContent = state.waiting ? "(" + state.waiting + ")" : "";
  const queue = $("#playerQueue"),
    key = JSON.stringify(state.queue);
  // Nur bei Änderungen neu aufbauen, sonst ginge der Tastaturfokus verloren.
  if (queue.dataset.all !== key) {
    queue.dataset.all = key;
    queue.replaceChildren(
      ...state.queue.map(({ number, title }) => {
        const li = document.createElement("li"),
          name = document.createElement("span"),
          button = document.createElement("button");
        name.textContent = bare(title);
        button.type = "button";
        button.className = "icon";
        button.innerHTML = icon("trash", 16);
        button.setAttribute("aria-label", bare(title) + " entfernen");
        button.onclick = () => steer({ action: "remove", number, title });
        li.append(name, button);
        return li;
      }),
    );
    if (state.waiting > state.queue.length) {
      const li = document.createElement("li");
      li.textContent = "… und " + (state.waiting - state.queue.length) + " weitere";
      queue.append(li);
    }
  }
  playerError.textContent = state.notice ? bare(state.notice) : "";
}
// Ohne Auftrag nur der aktuelle Stand.
async function steer(order) {
  if (playerBusy && !order) return;
  clearTimeout(playerTimer);
  const run = ++playerRun,
    path = "/" + playerBot + "/servers/" + playerServer.value + "/music";
  playerBusy = !!order;
  playerLoading.hidden = !playerFields.hidden;
  playerForm.classList.toggle("busy", playerBusy);
  let done = true;
  try {
    const state = await request(path, order ? "POST" : "GET", order, undefined, 60000);
    if (run === playerRun) showPlayer(state);
  } catch (error) {
    done = false;
    if (run === playerRun) playerError.textContent = error.message;
  }
  if (run === playerRun) {
    playerLoading.hidden = true;
    playerBusy = false;
    playerForm.classList.remove("busy");
    if (playerDialog.open) playerTimer = setTimeout(steer, done ? 3000 : 8000);
  }
  return done;
}
function openPlayer(bot, server) {
  playerLoading.hidden = true;
  playerBot = bot.id;
  playerState = null;
  $("#playerListName").value = "";
  for (const box of playerDialog.querySelectorAll("details.songs")) box.open = false;
  playerBusy = false;
  playerFields.hidden = true;
  playerError.textContent = "";
  $("#playerQuery").value = "";
  playerServer.replaceChildren(...bot.servers.map((s) => new Option(s.name || s.id, s.id)));
  if (server) playerServer.value = server;
  playerServer.parentElement.hidden = !bot.servers.length;
  playerShare.hidden = !bot.servers.length || !may(bot, "owner");
  $("#playerAccess").hidden = !may(bot, "owner");
  $("#playerAccess").onclick = () => openMusicSources(bot.id, playerServer.value);
  playerShare.open = false;
  playerDialog.showModal();
  if (bot.servers.length) steer();
  else playerError.textContent = "Lade den Bot zuerst auf einen Server ein.";
}
playerServer.onchange = () => {
  playerBusy = false;
  playerFields.hidden = true;
  playerError.textContent = "";
  playerShare.open = false;
  steer();
};
// Links für Gäste. Der Schlüssel eines Links kommt nur einmal, beim Anlegen.
const playerShare = $("#playerShare"),
  linkLevels = { look: "nur zuschauen", wish: "Titel wünschen", steer: "wünschen und steuern" };
function linkHints() {
  const listed = $("#linkListed").checked;
  $("#linkHint").textContent = listed
    ? "Jeder, der die Statusseite öffnet, kommt dann an die Warteschlange. Steuern geht so nicht."
    : "Den Zugang hat nur, wem du den Link gibst. Er steht nur direkt nach dem Anlegen hier, also gleich kopieren.";
  const steers = $("#linkLevel").querySelector("[value=steer]");
  steers.disabled = listed;
  if (listed && $("#linkLevel").value === "steer") {
    $("#linkLevel").value = "wish";
    $("#linkLevel").dispatchEvent(new Event("change", { bubbles: true }));
  }
}
function showLinks({ links, start, shown, local, key }) {
  $("#playerLinks").replaceChildren(
    ...links.map((link) => {
      const line = document.createElement("div"),
        text = document.createElement("div"),
        name = document.createElement("strong"),
        about = document.createElement("small"),
        remove = document.createElement("button");
      line.className = "line";
      name.textContent = link.name;
      about.textContent =
        linkLevels[link.level] + " · bis " + when(link.ends) + (link.listed ? (shown ? " · auf der Statusseite" : " · wartet, bis der Bot auf der Statusseite steht") : "");
      text.append(name, about);
      remove.type = "button";
      remove.className = "icon";
      remove.innerHTML = icon("trash", 17);
      remove.setAttribute("aria-label", "Link löschen: " + link.name);
      remove.onclick = () => runLinks("/" + link.id, "DELETE");
      line.append(text, remove);
      return line;
    }),
  );
  const fresh = $("#playerFresh");
  fresh.hidden = !key;
  if (!key) return;
  fresh.querySelector("p").textContent = "Der Link ist fertig:";
  fresh.querySelector("input").value = start + key;
  $("#playerLocal").hidden = !local;
}
async function runLinks(path = "", method = "GET", data) {
  const place = "/" + playerBot + "/servers/" + playerServer.value + "/queue";
  playerError.textContent = "";
  try {
    const all = await request(place + path, method, data);
    if (place === "/" + playerBot + "/servers/" + playerServer.value + "/queue") showLinks(all);
    return true;
  } catch (error) {
    playerError.textContent = error.message;
    return false;
  }
}
playerShare.ontoggle = () => {
  if (!playerShare.open) return;
  $("#playerFresh").hidden = true;
  $("#playerLinks").replaceChildren();
  linkHints();
  runLinks();
};
for (const [box, symbol] of [["#playerStars", "star"], ["#playerRecent", "history"], ["#playerLists", "more"], ["#playerShare", "welcome"]]) {
  $(box + " summary").insertAdjacentHTML("afterbegin", icon(symbol, 20));
  $(box + " summary").insertAdjacentHTML("beforeend", icon("chevron", 14));
}
$("#linkListed").onchange = linkHints;
// Sonst wünschte die Eingabetaste einen Titel.
$("#linkName").onkeydown = (event) => {
  if (event.key !== "Enter") return;
  event.preventDefault();
  $("#linkAdd").click();
};
$("#playerStar").innerHTML = icon("star", 18);
$("#playerStar").onclick = () => playerState?.now?.link && starSong(playerState.now.title, playerState.now.link);
$("#playerForget").onclick = () =>
  ask("Liste leeren?", "Die zuletzt gespielten Titel dieses Servers verschwinden für alle.", "Leeren", () => steer({ action: "forget" }));
$("#playerKeep").onclick = async () => {
  const box = $("#playerListName"),
    name = box.value.trim();
  if (!name) return box.focus();
  if (await steer({ action: "keep", name })) box.value = "";
};
$("#playerListName").onkeydown = (event) => {
  if (event.key !== "Enter") return;
  event.preventDefault();
  $("#playerKeep").click();
};
$("#playerFresh button").onclick = () => copy($("#playerFresh input"));
$("#linkAdd").onclick = async (event) => {
  const button = event.currentTarget,
    name = $("#linkName");
  if (!name.value.trim()) return name.focus();
  button.disabled = true;
  const data = { name: name.value.trim(), level: $("#linkLevel").value, days: Number($("#linkDays").value), listed: $("#linkListed").checked };
  if (await runLinks("", "POST", data)) name.value = "";
  button.disabled = false;
};
playerDialog.onclose = () => {
  if (playerDialog.open) return;
  clearTimeout(playerTimer);
  playerRun++;
};
playerForm.onsubmit = async (event) => {
  event.preventDefault();
  const query = $("#playerQuery").value.trim();
  if (!query) return $("#playerQuery").focus();
  if (await steer({ action: "play", query, channel: $("#playerChannel").value || null })) $("#playerQuery").value = "";
};
playerForm.querySelectorAll("[data-order]").forEach((el) => (el.onclick = () => steer({ action: el.dataset.order })));
playerForm.querySelectorAll("[data-sound]").forEach((el) => {
  el.onchange = () => steer({ action: "sound", name: el.dataset.sound, value: el.value });
});
$("#playerLoop").onchange = (event) => steer({ action: "loop", value: event.target.value });
$("#playerAuto").onchange = (event) => steer({ action: "autoplay", on: event.target.checked });
$("#playerSeek").onchange = (event) => {
  event.target.blur();
  steer({ action: "seek", seconds: Number(event.target.value) });
};
$("#playerVolume").oninput = (event) => ($("#playerPercent").textContent = event.target.value + " %");
$("#playerVolume").onchange = (event) => steer({ action: "sound", name: "volume", value: event.target.value });
const sourcesDialog = $("#sources");
const sourceList = $("#sourceList");
const sourcesError = $("#sourcesForm .err");
const saveSources = $("#sourcesForm [type=submit]");
const sourcesApi = (method, data) => request("", method, data, "/api/music/sources");
const cookieFile = $("#cookieFile");
const fileCheck = $("#fileCheck");
const cookieBot = $("#cookieBot"), cookieServer = $("#cookieServer");
const cookieLogin = $("#cookieLogin"), cookieTest = $("#cookieTest");
let cookieRead = 0, sourcesOpen = 0, cookieStatus = {};
const mayOpenMusicSources = () => !!me?.admin || bots.some((bot) => may(bot, "owner"));
function cookieTarget() {
  const id = cookieBot.value, server = cookieServer.value;
  const path = id ? "/api/bots/" + id + (server ? "/servers/" + server : "") : "/api";
  const label = cookieBot.selectedOptions[0].text + (id ? " · " + cookieServer.selectedOptions[0].text : "");
  return { url: path + "/music/cookies", label };
}
// Lädt, was am gewählten Ziel gilt. `work` ändert es vorher und sagt, was geschehen ist.
async function runCookies(working = "Wird geladen …", work) {
  fileCheck.hidden = true;
  const { url } = cookieTarget(), n = ++cookieRead;
  const state = $("#musicAccessState"), remove = $("#cookieRemove");
  const bot = bots.find((item) => item.id === cookieBot.value);
  const server = bot?.servers?.find((item) => String(item.id) === cookieServer.value);
  $("#musicAccessScope").textContent = !bot
    ? "Global für alle Bots und Server ohne eigene Anmeldung."
    : server ? "Nur für „" + bot.name + "“ auf „" + server.name + "“. Eine eigene Anmeldung hier hat Vorrang."
    : "Nur für „" + bot.name + "“ auf allen Servern ohne eigene Anmeldung." +
      (bot.servers?.length ? "" : " Verbinde den Bot, um einzelne Server auszuwählen.");
  const current = () => n === cookieRead && sourcesDialog.open;
  sourcesError.textContent = "";
  state.textContent = working;
  showCookieHealth();
  cookieFile.disabled = cookieLogin.disabled = true;
  remove.hidden = cookieTest.hidden = true;
  cookieBot.disabled = cookieServer.disabled = !!work;
  try {
    const done = work && (await work(url));
    if (!current()) return;
    const [status] = await Promise.all([request("", "GET", undefined, url), loadLogins()]);
    if (!current()) return;
    cookieStatus = status;
    const { saved, source } = status, own = loginOf(status.login);
    state.textContent = own ? "„" + own.name + "“ aus deinem Konto, Datei vom " + when(saved) + "." :
      status.foreign ? "Anmeldung aus einem anderen Konto hinterlegt." :
      saved ? "Eigene Anmeldung hinterlegt seit " + when(saved) + "." :
      source === "bot" ? "Anmeldung vom Bot übernommen." :
      source === "global" ? "Globale Anmeldung übernommen." : "Keine Anmeldung hinterlegt.";
    $("#accessHelp").open = !$("#accessHelp").hidden && !saved && source !== "bot" && source !== "global";
    if (done) {
      state.textContent = done + " " + state.textContent;
      message(done);
    }
    cookieLogin.replaceChildren(
      new Option(!saved || own ? "Keine eigene" : status.foreign ? "Aus einem anderen Konto" : "Direkt hochgeladene Datei", ""),
      ...loginStore.logins.map((one) => new Option(one.name + (one.bad ? " · gilt nicht mehr" : ""), one.id)),
    );
    cookieLogin.value = own?.id || "";
    $("#cookieLoginRow").hidden = !loginStore.logins.length;
    $("#cookieNameRow").hidden = !!own;
    showCookieHealth(loginState(status));
    remove.hidden = !saved;
    cookieTest.hidden = !saved && (!source || source === "none");
    cookieFile.disabled = cookieLogin.disabled = false;
    return true;
  } catch (error) {
    if (current()) {
      state.textContent = "Bitte wähle das Ziel erneut oder öffne die Musikquellen noch einmal.";
      sourcesError.textContent = error.message;
      cookieFile.disabled = !work;
    }
  } finally {
    if (current()) cookieBot.disabled = cookieServer.disabled = false;
  }
}
function showCookieHealth({ tone = "", text = "" } = {}) {
  const health = $("#musicAccessHealth");
  health.className = tone;
  health.textContent = text;
}
async function testCookies() {
  const { url } = cookieTarget(), n = cookieRead;
  const current = () => n === cookieRead && sourcesDialog.open;
  cookieTest.disabled = true;
  showCookieHealth({ text: "Der Server fragt bei YouTube nach. Das dauert bis zu einer Minute …" });
  try {
    const { result, text } = await testLogin(url);
    if (current()) showCookieHealth({ tone: result === "good" ? "good" : "bad", text });
    await loadLogins();
  } catch (error) {
    if (current()) showCookieHealth({ tone: "bad", text: error.message });
  } finally {
    cookieTest.disabled = false;
  }
}
cookieTest.onclick = testCookies;
cookieLogin.onchange = () => {
  const { label, url } = cookieTarget(), { id, bot, server } = { id: cookieLogin.value, bot: cookieBot.value, server: cookieServer.value };
  const { saved, login: before, foreign } = cookieStatus;
  // Bis zur Bestätigung bleibt die bisherige Wahl stehen.
  cookieLogin.value = before && loginOf(before) ? before : "";
  if (!id) return $("#cookieRemove").click();
  const assign = () => {
    if (!sourcesDialog.open || cookieTarget().url !== url) return;
    runCookies("Wird zugewiesen …", async () => (await placeLogin(id, bot, server, true), "Zugewiesen."));
  };
  if (!saved || before) return assign();
  ask("Anmeldung ersetzen?", "Für „" + label + "“ gilt dann „" + loginOf(id).name + "“. " +
    (foreign ? "Im anderen Konto bleibt die bisherige erhalten." : "Die dort hochgeladene Datei wird gelöscht."), "Ersetzen", assign);
};
function selectCookieBot(serverId) {
  const bot = bots.find((b) => b.id === cookieBot.value);
  const servers = bot?.servers || [];
  cookieServer.replaceChildren(new Option("Alle Server dieses Bots", ""), ...servers.map((s) => new Option(s.name + " (" + s.id + ")", s.id)));
  $("#cookieServerRow").hidden = !servers.length;
  if (serverId && servers.some((s) => String(s.id) === serverId)) cookieServer.value = serverId;
  runCookies();
}
cookieBot.onchange = () => selectCookieBot();
cookieServer.onchange = () => runCookies();
// Nur die Struktur prüfen. Keine Zeileninhalte in Meldungen übernehmen.
async function checkMusicFile(file) {
  if (file.size > 512 * 1024) return "Die Datei ist zu groß, erlaubt sind 512 KiB.";
  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
  } catch {
    return "Die Datei lässt sich nicht als UTF-8-Text lesen.";
  }
  if (/^\s*[[{]/.test(text)) return "JSON wird nicht unterstützt. Wähle eine cookies.txt im Netscape-Format.";
  let found = false;
  for (const [i, line] of text.split(/\r?\n/).entries()) {
    if (!line.trim() || (line.startsWith("#") && !line.startsWith("#HttpOnly_"))) continue;
    const fields = line.split("\t");
    const [domain, all, path, secure, until] = fields;
    const flag = (value) => value === "TRUE" || value === "FALSE";
    if (fields.length !== 7 || !domain.includes(".") || /\s/.test(domain) || !flag(all) ||
        !path.startsWith("/") || !flag(secure) || !/^(?:-1|\d*)$/.test(until.split(".")[0]) ||
        /\p{Cc}/u.test(line.replaceAll("\t", ""))) {
      return "Zeile " + (i + 1) + " entspricht nicht dem Netscape-Format. Die Datei wurde nicht hochgeladen.";
    }
    found = true;
  }
  return found ? "" : "Die Datei enthält keine Cookies.";
}
cookieFile.onchange = async () => {
  const file = cookieFile.files[0];
  cookieFile.value = "";
  cookieFile.dispatchEvent(new Event("cleared"));
  if (!file || cookieFile.disabled) return;
  const { label, url } = cookieTarget();
  const read = ++cookieRead;
  const current = () => sourcesDialog.open && cookieRead === read && cookieTarget().url === url;
  sourcesError.textContent = "";
  cookieFile.disabled = true;
  fileCheck.hidden = false;
  fileCheck.textContent = "Datei wird auf diesem Gerät geprüft …";
  const error = await checkMusicFile(file);
  if (!current()) return;
  cookieFile.disabled = false;
  fileCheck.textContent = error || "Dateiformat geprüft. Noch nichts hochgeladen.";
  if (error) return;
  const own = loginOf(cookieStatus.login), bot = cookieBot.value, server = cookieServer.value;
  const name = $("#cookieName").value.trim() || newLoginName();
  const text = own
    ? "Dateiformat geprüft. Die Datei von „" + own.name + "“ ersetzen? Die neue gilt überall, wo du sie zugewiesen hast, auch für „" + label + "“."
    : "Dateiformat geprüft. Als „" + name + "“ in deinem Konto speichern und für „" + label + "“ verwenden? Dort vorhandene Cookies werden ersetzt.";
  ask("Anmeldung speichern?", text, "Verschlüsselt hochladen", async () => {
    if (!current()) return;
    const saved = await runCookies("Datei wird verschlüsselt …", async () => {
      const id = await sendLogin(file, own?.id, name);
      if (!own) await placeLogin(id, bot, server, true);
      return "Verschlüsselt gespeichert.";
    });
    if (!saved) return;
    $("#cookieName").value = "";
    $("#accessUpload").open = false;
    testCookies();
  });
  // Auch bei Abbruch keine Referenz auf die Datei im Bestätigungsfenster behalten.
  const prompt = $("#remove"), confirm = $("#confirm"), chosen = confirm.onclick;
  const cleanup = new AbortController();
  const release = () => {
    if (confirm.onclick === chosen) confirm.onclick = null;
    cleanup.abort();
  };
  for (const event of ["cancel", "close"]) prompt.addEventListener(event, release, { signal: cleanup.signal });
  prompt.addEventListener("click", (e) => {
    if (e.target.closest("button")) release();
  }, { signal: cleanup.signal });
};
$("#cookieRemove").onclick = () => {
  const { label, url } = cookieTarget();
  const kept = cookieStatus.login ? "In deinem Konto bleibt sie. " : cookieStatus.foreign ? "Im anderen Konto bleibt sie. " : "Die Datei wird gelöscht. ";
  ask("Anmeldung entfernen?", "Nur für „" + label + "“. " + kept + "Danach gilt dort wieder die übergeordnete Einstellung.", "Entfernen", () => {
    if (sourcesDialog.open && cookieTarget().url === url)
      return runCookies("Wird entfernt …", async () => (await request("", "DELETE", undefined, url), "Anmeldung entfernt."));
  });
};
sourcesDialog.addEventListener("close", () => { cookieRead++; sourcesOpen++; });
function musicShortcut() {
  const upload = location.hash === "#music-upload";
  if ((!upload && location.hash !== "#music-cookies") || !connected || !me) return;
  history.replaceState(null, "", "#home");
  if (mayOpenMusicSources()) openMusicSources(activeId, undefined, upload);
  else message("Für Musikquellen brauchst du einen eigenen Bot oder Adminrechte.");
}
async function openMusicSources(id, serverId, upload = false) {
  if (!mayOpenMusicSources() || sourcesDialog.open) return;
  const n = ++sourcesOpen;
  const own = bots.filter((b) => may(b, "owner"));
  if (upload && !own.length) return message("Für den Upload brauchst du einen eigenen Bot.");
  $("#sourcesTitle").textContent = upload ? "Anmeldung hochladen" : "YouTube-Anmeldung & Musikquellen";
  $("#accessHelp").hidden = $("#musicAddon").hidden = upload;
  cookieBot.replaceChildren(...own.map((b) => new Option(b.name + " · " + b.id.slice(0, 8), b.id)));
  if (me.admin && !upload) cookieBot.add(new Option("Global · alle Bots", ""));
  if (own.some((b) => b.id === id)) cookieBot.value = id;
  $("#musicFolders").hidden = !me.admin || upload;
  $("#musicFolders").open = false;
  $("#accessUpload").open = upload;
  $("#accessHelp").open = false;
  $("#musicAddon").open = false;
  sourceList.value = "";
  sourceList.placeholder = "Wird geladen …";
  saveSources.disabled = sourceList.disabled = true;
  sourcesDialog.showModal();
  selectCookieBot(serverId);
  if (!me.admin || upload) return;
  try {
    const sources = await sourcesApi("GET");
    if (n !== sourcesOpen) return;
    sourceList.value = sources.join("\n");
    rememberFields(sourcesDialog);
    saveSources.disabled = sourceList.disabled = false;
  } catch (error) {
    if (n === sourcesOpen) sourcesError.textContent = error.message;
  } finally {
    if (n === sourcesOpen) sourceList.placeholder = "https://media.example.org/meine-musik/";
  }
}
$("#sourcesForm").onsubmit = async (event) => {
  event.preventDefault();
  if (!me.admin || saveSources.disabled || !$("#musicFolders").open) return;
  const entries = sourceList.value.split("\n").map((s) => s.trim()).filter(Boolean);
  sourcesError.textContent = "";
  const controls = [saveSources, sourceList];
  controls.forEach((el) => (el.disabled = true));
  sourcesDialog.oncancel = (e) => e.preventDefault();
  try {
    await sourcesApi("PUT", entries);
    sourcesDialog.close();
    message("Musikordner gespeichert.");
  } catch (error) {
    sourcesError.textContent = error.message;
  } finally {
    controls.forEach((el) => (el.disabled = false));
    sourcesDialog.oncancel = null;
  }
};
// Die Seite baut sich beim Laden sichtbar auf: Hilfslinien, Rahmen, Platzhalter für Texte und Symbole,
// dann füllt sich Block für Block. Gemessen wird die echte Seite, deshalb passt es zu jeder Ansicht.
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const usualLook = { strength: 100, length: 25, start: "home" };
const lookOf = () => ({ ...usualLook, ...me?.tastes?.look });
// Stärke 1 und Dauer 1 sind der übliche Effekt.
function setEffect({ strength, length }) {
  const style = document.documentElement.style;
  style.setProperty("--effect", strength / 100);
  style.setProperty("--pace", length / 25);
  try {
    // Für den Moment, in dem noch niemand weiß, wer da kommt.
    localStorage.setItem("bmi.effect", strength / 100);
  } catch {
    // Ohne Speicher beginnt die Seite mit dem üblichen Raster.
  }
}
async function buildPage(done) {
  const look = lookOf(),
    layer = $("#blueprint");
  setEffect(look);
  const finish = () => {
    layer.replaceChildren();
    layer.classList.remove("drawn");
    layer.getAnimations().forEach((animation) => animation.cancel());
    document.body.classList.remove("boot");
    if (typeof done === "function") done();
  };
  if (calm.matches || !look.strength) return finish();
  document.body.classList.add("boot");
  // Ohne die Bots wäre die Seite noch leer. Länger als eine Sekunde wartet niemand.
  const start = performance.now();
  while (connected === undefined && performance.now() - start < 1000) await new Promise((r) => setTimeout(r, 30));
  await new Promise((r) => setTimeout(r, 90));
  let length = 0;
  try {
    length = drawPage(layer, look.length / 25, look.strength / 100);
  } catch {
    // Der Aufbau ist nur Schmuck und darf die Seite nie verdecken.
  }
  if (!length) return finish();
  // Wer schon loslegt, muss nicht zusehen.
  const events = ["pointerdown", "keydown", "wheel", "touchmove", "resize", "hashchange"],
    width = innerWidth;
  const skip = (event) => {
    // Auf dem Handy ändert schon die Adressleiste die Höhe.
    if (event?.type === "resize" && innerWidth === width) return;
    events.forEach((name) => removeEventListener(name, skip));
    clearTimeout(timer);
    layer.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 160, fill: "forwards" });
    setTimeout(finish, 160);
  };
  const timer = setTimeout(() => skip(), length);
  events.forEach((name) => addEventListener(name, skip, { passive: true }));
}
// Zerlegt die sichtbare Seite in Rahmen und kleine Teile.
function measurePage() {
  const width = innerWidth,
    height = innerHeight,
    frames = [],
    parts = [],
    bars = [];
  const solid = (colour) => {
    const alpha = colour.match(/[\d.]+/g)?.map(Number) || [];
    return alpha.length < 4 ? colour !== "transparent" : alpha[3] > 0.5;
  };
  const add = (list, box, more) => {
    if (box.width < 2 || box.height < 2 || box.top >= height || box.bottom <= 0 || box.left >= width || box.right <= 0) return;
    let { top, bottom, left, right } = box;
    // Was über den Rand eines Feldes hinausragt, wie Symbole der Bot-Map, ist dort abgeschnitten.
    if (more.clip) {
      top = Math.max(top, more.clip.top);
      bottom = Math.min(bottom, more.clip.bottom);
      left = Math.max(left, more.clip.left);
      right = Math.min(right, more.clip.right);
      if (bottom - top < 2 || right - left < 2) return;
    }
    // Was hinter einer festen Leiste liegt, wie der Navigation auf dem Handy, ist nicht zu sehen.
    for (const bar of more.fixed ? [] : bars) {
      if (box.right <= bar.left || box.left >= bar.right) continue;
      if (bottom > bar.top && top < bar.top) bottom = bar.top;
      else if (top < bar.bottom && bottom > bar.bottom) top = bar.bottom;
      else if (top >= bar.top && bottom <= bar.bottom) return;
    }
    // Oben und links zuerst.
    const turn = Math.min(1, Math.max(0, (top / height) * 0.75 + (left / width) * 0.25));
    list.push({ x: left, y: top, width: right - left, height: bottom - top, turn, ...more });
  };
  const walk = (item, ground, depth, fixed, clip) => {
    // Die Linien der Bot-Map sind ein einziges großes Bild und kein Symbol.
    if (parts.length > 320 || item.matches("dialog,script,[hidden],#mapEdges")) return;
    const style = getComputedStyle(item);
    if (style.display === "none" || style.visibility === "hidden") return;
    const box = item.getBoundingClientRect();
    if (style.position === "fixed" && box.width && box.height) {
      fixed = true;
      bars.push(box);
    }
    if (item.matches("svg,img")) return add(parts, box, { kind: "icon", ground, fixed, clip });
    const filled = solid(style.backgroundColor) && style.backgroundColor !== ground,
      edged = ["Top", "Right", "Bottom", "Left"].every((side) => parseFloat(style["border" + side + "Width"]) > 0);
    const inside = filled ? style.backgroundColor : ground;
    if (item.matches("input,select,textarea")) return add(parts, box, { kind: "control", ground, fixed, clip });
    if (filled || edged) {
      const small = box.width < 18 && box.height < 18;
      if (small) add(parts, box, { kind: "bar", ground, fixed, clip });
      else if (box.width * box.height < width * height * 0.9)
        add(frames, box, { ground, depth, fixed, clip, radius: Math.min(parseFloat(style.borderRadius) || 0, box.height / 2) });
      depth++;
    }
    if (style.overflowX !== "visible" && box.width && box.height)
      clip = {
        top: Math.max(box.top, clip?.top ?? 0),
        bottom: Math.min(box.bottom, clip?.bottom ?? height),
        left: Math.max(box.left, clip?.left ?? 0),
        right: Math.min(box.right, clip?.right ?? width),
      };
    for (const node of item.childNodes) {
      if (node.nodeType === 1) walk(node, inside, depth, fixed, clip);
      else if (node.nodeType === 3 && node.data.trim()) {
        const range = document.createRange();
        range.selectNodeContents(node);
        for (const line of [...range.getClientRects()].slice(0, 4)) add(parts, line, { kind: "bar", ground: inside, fixed, clip });
      }
    }
  };
  const page = getComputedStyle(document.body).backgroundColor;
  for (const item of document.querySelectorAll("body > header,body > main")) walk(item, page, 0, false);
  return { width, height, page, frames, parts };
}
// Gibt zurück, wie viele Millisekunden der Aufbau dauert.
function drawPage(layer, pace, strength) {
  const { width, height, page, frames, parts } = measurePage();
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const draw = (name, attributes, kind = "") => {
    const shape = document.createElementNS(svg.namespaceURI, name);
    for (const [key, value] of Object.entries(attributes)) shape.setAttribute(key, value);
    if (kind) shape.setAttribute("class", kind);
    svg.append(shape);
    return shape;
  };
  const play = (shape, frames, delay, duration, easing = "ease-out", fill = "both") =>
    shape.animate(frames, { delay: delay * pace, duration: duration * pace, easing, fill });
  const fade = [{ opacity: 1 }, { opacity: 0 }],
    trace = [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }];
  const shown = (frame) => 1250 + frame.turn * 650,
    filled = (part) => 1500 + part.turn * 750;
  const area = ({ x, y, width, height }, grow) => ({
    x: x - grow,
    y: y - grow,
    width: Math.max(1, width + 2 * grow),
    height: Math.max(1, height + 2 * grow),
  });
  // Abdeckungen: unten die Teile, darüber die Rahmen, außen zuoberst, ganz oben die leere Seite.
  for (const part of parts) play(draw("rect", { ...area(part, 1), fill: part.ground }), fade, filled(part), 260);
  for (const frame of [...frames].sort((a, b) => b.depth - a.depth))
    play(draw("rect", { ...area(frame, 1), fill: frame.ground }), fade, shown(frame), 340);
  play(draw("rect", { x: 0, y: 0, width, height, fill: page }), fade, 1050, 260);

  // Hilfslinien an den Kanten der großen Blöcke
  const large = frames.filter((frame) => frame.width > 150 && frame.height > 60);
  const edges = (values, limit) => [...new Set(values.map(Math.round))].filter((v) => v > 2 && v < limit - 2).slice(0, 14);
  const guide = (attributes, n) => {
    const line = draw("line", { ...attributes, pathLength: 1 }, "guide");
    play(line, trace, n * 28, 520, "cubic-bezier(.3,0,.2,1)");
    play(line, [{ opacity: 0.5 }, { opacity: 0 }], 1250 + n * 25, 500);
  };
  edges(large.flatMap((f) => [f.x, f.x + f.width]), width).forEach((x, n) => guide({ x1: x, x2: x, y1: 0, y2: height }, n));
  edges(large.flatMap((f) => [f.y, f.y + f.height]), height).forEach((y, n) => guide({ x1: 0, x2: width, y1: y, y2: y }, n));

  for (const frame of frames) {
    const box = draw("rect", { ...area(frame, -0.5), rx: frame.radius, pathLength: 1 }, "frame");
    play(box, trace, 180 + Math.min(frame.depth, 3) * 110 + frame.turn * 380, 560, "cubic-bezier(.4,0,.2,1)");
    // Beim Füllen leuchtet der Block kurz auf.
    const glow = Math.min(0.5, 0.16 * strength);
    play(box, [{ fillOpacity: 0 }, { fillOpacity: glow, offset: 0.35 }, { fillOpacity: 0 }], shown(frame) - 120, 620);
    play(box, fade, shown(frame) + 260, 420);
  }
  for (const part of parts) {
    const from = 620 + part.turn * 480;
    let shape;
    if (part.kind === "bar") {
      const thick = Math.min(part.height * 0.5, 14);
      shape = draw("rect", { ...area(part, 0), y: part.y + (part.height - thick) / 2, height: thick, rx: Math.min(3, thick / 2) }, "words");
      play(shape, [{ transform: "scaleX(0)" }, { transform: "scaleX(1)" }], from, 340, "cubic-bezier(.2,0,.1,1)");
    } else {
      const { x, y, width: w, height: h } = part;
      const cross = part.kind === "icon" ? `M${x} ${y}l${w} ${h}M${x + w} ${y}l${-w} ${h}` : "";
      shape = draw("path", { d: `M${x} ${y}h${w}v${h}h${-w}z` + cross, pathLength: 1 }, "symbol");
      play(shape, trace, from, 380);
    }
    play(shape, fade, filled(part), 260);
  }
  layer.append(svg);
  layer.classList.add("drawn");
  return 2520 * pace;
}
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
    if (bot !== shareBot) return false;
    showShares(all);
    return true;
  } catch (e) {
    if (bot !== shareBot) return false;
    error.textContent = e.message;
    // Eine abgelehnte Auswahl zeigt wieder den gespeicherten Stand.
    if (data) request("/" + bot + "/rights").then((all) => {
      if (bot === shareBot) showShares(all);
    }, () => {});
    else $("#shareList").replaceChildren();
    return false;
  }
}
async function showGuests(bot, method, data) {
  const box = shareForm.elements.guests,
    text = $("#shareGuests span");
  box.disabled = true;
  try {
    const { open, possible } = await request("/" + bot + "/guests", method, data);
    if (bot !== shareBot) return;
    box.checked = open;
    box.disabled = !possible && !open;
    text.textContent = possible
      ? "Wer auf Discord einen Server mit diesem Bot verwaltet, darf ihn dort selbst einstellen. Dafür reicht das Discord-Konto."
      : "Die Anmeldung mit Discord ist noch nicht eingerichtet. Ein Admin macht das unter „Verwaltung“ → „Discord“.";
  } catch (e) {
    shareForm.querySelector(".err").textContent = e.message;
    box.checked = !box.checked;
    box.disabled = false;
  }
}
shareForm.elements.guests.onchange = (event) => showGuests(shareBot, "PUT", { open: event.target.checked });
async function openShare(bot) {
  shareBot = bot.id;
  shareForm.reset();
  $("#shareGuests span").textContent = "Wird geladen …";
  showGuests(bot.id);
  $("#shareTitle").textContent = bot.name + " freigeben";
  $("#shareList").replaceChildren(skeleton("Freigaben werden geladen …", 2));
  levelSelect(shareForm.elements.level, "view");
  $("#share").showModal();
  runShare("GET");
  if (!me.users) return;
  const { users } = await api("/users").catch(() => ({ users: [] }));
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
function period({ started, ended, ends }) {
  if (ended) return when(started) + " bis " + when(ended);
  return "seit " + when(started) + (ends ? ", endet von selbst " + when(ends) : "");
}
// Eine geplante Wartung. Der Server entscheidet beim Absagen, ob sie schon läuft.
function plannedLine({ id, title: name, starts, ends }, edits) {
  const line = document.createElement("div"),
    text = document.createElement("div"),
    title = document.createElement("strong"),
    time = document.createElement("small");
  line.className = "line";
  title.textContent = "Geplante Wartung: " + name;
  time.textContent = when(starts) + " bis " + when(ends);
  text.append(title, time);
  line.append(text);
  if (!edits) return line;
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "outline";
  cancel.textContent = "Absagen";
  cancel.setAttribute("aria-label", "Geplante Wartung absagen: " + name);
  cancel.onclick = () => runUptime("/incidents/" + id + "/end", "POST");
  line.append(cancel);
  return line;
}
function showIncidentTimes() {
  const { kind, starts, ends } = $("#incidentForm").elements,
    on = kind.value === "maintenance";
  $("#incidentTimes").hidden = !on;
  starts.disabled = ends.disabled = !on;
  ends.required = on && !!starts.value;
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
  $("#uptimeLink").hidden = $("#uptimeExtras").hidden = !details.shown;
  for (const box of $("#uptimeExtras").querySelectorAll("[type=checkbox]")) box.checked = details.extras.includes(box.value);
  set($("#uptimeAbout"), details.about);
  $("#uptimeLink input").value = link;
  $("#uptimeLocal").hidden = !details.shown || !local;
  $("#uptimeHook").textContent = details.hook
    ? details.hook_error
      ? "Die letzte Warnung kam nicht an: " + details.hook_error
      : "Eingeschaltet. Ist der Bot länger als 2 Minuten weg, kommt eine Nachricht, danach eine Entwarnung."
    : "Ausgeschaltet. Mit einem Webhook meldet sich das Dashboard, wenn der Bot länger als 2 Minuten weg ist.";
  $("#hookOff").hidden = !details.hook;
  $("#incidentForm").hidden = !edits;
  const planned = details.planned || [];
  $("#incidents").replaceChildren(
    ...planned.map((entry) => plannedLine(entry, edits)),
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
  $("#uptimeReport").hidden = !edits && !details.incidents.length && !planned.length;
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
  showIncidentTimes();
  $("#uptimeTitle").textContent = "Verfügbarkeit von " + bot.name;
  if (await runUptime()) $("#uptime").showModal();
  else message($("#uptime .err").textContent);
}
$("#uptimeShown").onchange = async (event) => {
  const box = event.target,
    shown = box.checked;
  if (!(await runUptime("/public", "PUT", { shown }))) box.checked = !shown;
};
$("#uptimeExtras").onchange = async (event) => {
  const boxes = [...$("#uptimeExtras").querySelectorAll("[type=checkbox]")],
    extras = boxes.filter((box) => box.checked).map((box) => box.value),
    data = event.target.id === "uptimeAbout" ? { about: event.target.value } : { extras };
  if (!(await runUptime("/public", "PUT", { shown: true, ...data })) && event.target.type === "checkbox") event.target.checked = !event.target.checked;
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
$("#incidentForm").onchange = showIncidentTimes;
$("#incidentForm").onsubmit = async (event) => {
  event.preventDefault();
  const form = event.target,
    { kind, title, text, starts, ends } = form.elements,
    button = form.querySelector("button"),
    data = { kind: kind.value, title: title.value, text: text.value };
  // Eingetippt in der Zeitzone des Browsers, verschickt als Sekunden seit 1970.
  for (const box of [starts, ends]) if (!box.disabled && box.value) data[box.name] = Math.floor(new Date(box.value).getTime() / 1000);
  button.disabled = true;
  if (await runUptime("/incidents", "POST", data)) {
    form.reset();
    showIncidentTimes();
  }
  button.disabled = false;
};
