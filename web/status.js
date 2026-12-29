"use strict";

const $ = (selector) => document.querySelector(selector);
// `/` zeigt alle Bots, `/ID` nur einen. Als Startseite des Dashboards heißt es `/bot/ID`, und
// Warteschlangen und Feeds liegen an der Adresse der Statusseite, falls es eine gibt.
const { bots: home = "/", place } = document.documentElement.dataset,
  hasPlace = place !== "",
  only = location.pathname.startsWith(home) ? decodeURIComponent(location.pathname.slice(home.length)) : "";
const labels = { online: "Online", connecting: "Verbindet", down: "Nicht erreichbar", stopped: "Pausiert" };
const kinds = { issue: "Störung", maintenance: "Wartung" };
const number = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 2 });
const whole = new Intl.NumberFormat("de-DE");
// Dieselben Namen wie im Dashboard.
const skills = {
  ping: "Basics",
  music: "Musik",
  giveaway: "Gewinnspiele",
  reaction: "Reaktionsrollen",
  rules: "Regeln",
  moderation: "Moderation",
  poll: "Umfragen",
  welcome: "Willkommen",
  automod: "AutoMod",
  logs: "Protokoll",
  protection: "Schutz",
  tickets: "Tickets",
  modmail: "Modmail",
  applications: "Bewerbungen",
  custom: "Eigene Befehle",
  backup: "Backup",
  levels: "Level",
  community: "Community",
  stats: "Statistik",
  events: "Termine",
  voice: "Sprachkanäle",
  economy: "Spielgeld",
  games: "Spiele",
  cards: "Sammelkarten",
  adventure: "Abenteuer",
  pets: "Haustiere",
  fishing: "Angeln",
  feeds: "Meldungen",
  translate: "Übersetzer",
  ai: "KI-Chat",
  channels: "Kanal-Automatik",
  temproles: "Rollen auf Zeit",
  daily: "Frage des Tages",
  confess: "Anonyme Beiträge",
  bump: "Bump-Erinnerung",
};
let loaded = 0;

function make(tag, name, text) {
  const el = document.createElement(tag);
  if (name) el.className = name;
  if (text) el.textContent = text;
  return el;
}
function moment(at) {
  return new Date(at * 1000).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" });
}
function span(started, ended, ends) {
  if (ended) return moment(started) + " bis " + moment(ended);
  return "seit " + moment(started) + (ends ? ", voraussichtlich bis " + moment(ends) : "");
}
function duration(seconds) {
  const minutes = Math.max(1, Math.round(seconds / 60)),
    hours = Math.floor(minutes / 60);
  if (hours) return hours + " Std. " + (minutes % 60) + " Min.";
  return minutes === 1 ? "1 Minute" : minutes + " Minuten";
}
function active(bot) {
  return bot.incidents.find((i) => !i.ended);
}
function bars(bot, at) {
  const row = make("div", "days");
  row.setAttribute("role", "img");
  row.setAttribute(
    "aria-label",
    bot.uptime === null
      ? "Noch keine Messwerte"
      : `In den letzten ${bot.days.length} Tagen zu ${number.format(bot.uptime)} % erreichbar`,
  );
  for (const [i, value] of bot.days.entries()) {
    const day = make("i", value === null ? "" : value >= 99.9 ? "good" : value >= 95 ? "some" : "bad");
    const date = new Date((at - (bot.days.length - 1 - i) * 86400) * 1000).toLocaleDateString("de-DE");
    day.dataset.tip = date + ": " + (value === null ? "keine Messwerte" : number.format(value) + " %");
    row.append(day);
  }
  return row;
}
function card(bot, at) {
  const box = make("article"),
    head = make("div", "head"),
    note = active(bot),
    maintenance = bot.state !== "online" && note?.kind === "maintenance";
  const name = make("h2");
  if (bot.picture) {
    const face = make("img", "face");
    face.src = bot.picture;
    face.alt = "";
    face.width = face.height = only ? 56 : 40;
    head.append(face);
  }
  if (only) name.textContent = bot.name;
  else {
    const link = make("a", "", bot.name);
    link.href = home + bot.id;
    name.append(link);
  }
  head.append(
    name,
    make("span", "state " + (maintenance ? "maintenance" : bot.state), maintenance ? kinds.maintenance : labels[bot.state]),
  );
  const scale = make("div", "scale");
  scale.append(
    make("span", "", `vor ${bot.days.length} Tagen`),
    make("strong", "", bot.uptime === null ? "Noch keine Messwerte" : number.format(bot.uptime) + " % erreichbar"),
    make("span", "", "heute"),
  );
  box.append(head);
  if (bot.about) box.append(make("p", "about", bot.about));
  if (bot.song || bot.queue) box.append(music(bot));
  box.append(bars(bot, at), scale);
  const about = facts(bot, at);
  if (about) box.append(about);
  if (bot.modules?.length) box.append(abilities(bot));
  if (bot.invite) {
    const link = make("a", "button", "Zum eigenen Server einladen");
    link.href = bot.invite;
    link.target = "_blank";
    link.rel = "noopener noreferrer";
    box.append(link);
  }
  // Was gerade läuft, steht schon ganz oben auf der Seite.
  const over = bot.incidents.filter((entry) => entry.ended);
  if (only) box.append(...over.map((entry) => incident(entry)));
  else if (over.length) {
    const list = make("details");
    list.append(
      make("summary", "", over.length === 1 ? "Eine frühere Meldung" : over.length + " frühere Meldungen"),
      ...over.map((entry) => incident(entry)),
    );
    box.append(list);
  }
  if (bot.outages.length) {
    const list = make("details"),
      count = bot.outages.length;
    list.append(make("summary", "", (count === 1 ? "1 Ausfall" : count + " Ausfälle") + " in den letzten 14 Tagen"));
    for (const { started, ended } of bot.outages)
      list.append(make("p", "", span(started, ended) + " (" + duration((ended || at) - started) + ")"));
    box.append(list);
  }
  return box;
}
function age(seconds) {
  const days = Math.floor(seconds / 86400);
  if (days) return days === 1 ? "1 Tag" : days + " Tage";
  return duration(seconds);
}
// Nur was der Besitzer freigegeben hat, steht überhaupt in der Antwort.
function facts(bot, at) {
  const all = [
    bot.servers !== undefined && ["Server", whole.format(bot.servers)],
    bot.members !== undefined && ["Mitglieder", whole.format(bot.members)],
    bot.since !== undefined && ["Verbunden seit", age(at - bot.since)],
    bot.latency !== undefined && ["Antwortzeit", bot.latency + " ms"],
    bot.commands !== undefined && ["Befehle", whole.format(bot.commands)],
  ].filter(Boolean);
  if (!all.length) return null;
  const list = make("dl", "facts");
  for (const [name, value] of all) {
    const item = make("div");
    item.append(make("dt", "", name), make("dd", "", value));
    list.append(item);
  }
  return list;
}
function abilities({ id, modules }) {
  const box = make("div", "skills"),
    most = only ? modules.length : 8,
    rest = modules.slice(most);
  box.append(...modules.slice(0, most).map((key) => make("span", "", skills[key] || key)));
  if (rest.length) {
    const more = make("a", "", "+ " + rest.length + " weitere");
    more.href = home + id;
    box.append(more);
  }
  return box;
}
function music(bot) {
  const box = make("div", "music" + (bot.song ? " playing" : "")),
    text = make("p");
  text.append(make("small", "", bot.song ? "Läuft gerade" : "Musik"), make("strong", "", bot.song || "Warteschlange für alle"));
  const disc = make("div", "disc");
  disc.setAttribute("aria-hidden", "true");
  disc.append(make("i"), make("i"), make("i"), make("i"));
  box.append(disc, text);
  if (bot.queue && hasPlace) {
    const link = make("a", "button", "Warteschlange öffnen");
    link.href = (place || "") + "/musik#" + bot.queue;
    box.append(link);
  }
  return box;
}
function incident(entry, bot) {
  const item = make("section", "incident " + (entry.ended ? "over" : entry.kind));
  item.append(
    make("h3", "", (bot ? bot.name + " · " : "") + kinds[entry.kind] + ": " + entry.title),
    make("time", "", (entry.ended ? "Beendet, " : "") + span(entry.started, entry.ended, entry.ends)),
  );
  if (entry.text) item.append(make("p", "", entry.text));
  return item;
}
// Die nächsten drei stehen offen da, der Rest lässt sich aufklappen.
function plans(bots) {
  const all = bots
    .flatMap((bot) => (bot.planned || []).map((entry) => ({ entry, bot })))
    .sort((a, b) => a.entry.starts - b.entry.starts)
    .map(({ entry, bot }) => {
      const item = make("section", "incident planned");
      item.append(make("h3", "", bot.name + " · Geplante Wartung: " + entry.title), make("time", "", moment(entry.starts) + " bis " + moment(entry.ends)));
      if (entry.text) item.append(make("p", "", entry.text));
      return item;
    });
  if (all.length < 5) return all;
  const more = make("details"),
    rest = all.splice(3);
  more.open = !!$("#notes details[open]");
  more.append(make("summary", "", rest.length + " weitere geplante Wartungen"), ...rest);
  return [...all, more];
}
function figures(bots) {
  const known = bots.filter((bot) => bot.uptime !== null),
    average = known.reduce((sum, bot) => sum + bot.uptime, 0) / known.length,
    outages = bots.reduce((sum, bot) => sum + bot.outages.length, 0);
  const all = [
    !only && ["Online", bots.filter((bot) => bot.state === "online").length + " von " + bots.length],
    known.length && [`Erreichbar, ${bots[0].days.length} Tage`, number.format(average) + " %"],
    ["Ausfälle, 14 Tage", String(outages)],
  ];
  $("#figures").replaceChildren(
    ...all.filter(Boolean).map(([name, value]) => {
      const item = make("div");
      item.append(make("dt", "", name), make("dd", "", value));
      return item;
    }),
  );
  $("#figures").hidden = !bots.length;
}
// Suche und Auswahl lohnen sich erst ab ein paar Bots.
let known = { at: 0, bots: [] },
  wanted = "";
function show() {
  const { at, bots } = known,
    query = $("#query").value.toLowerCase().trim(),
    calm = (bot) => bot.state === "online" && !active(bot),
    shown = bots.filter(
      (bot) => bot.name.toLowerCase().includes(query) && (!wanted || (wanted === "online" ? bot.state === "online" : bot.state !== "stopped" && !calm(bot))),
    ),
    open = new Set([...document.querySelectorAll("article:has(details[open])")].map((box) => box.dataset.id)),
    box = $("#bots");
  $("#tools").hidden = only || bots.length < 5;
  box.classList.toggle("single", !!only || bots.length === 1);
  box.replaceChildren(
    ...shown.map((bot) => {
      const item = card(bot, at);
      item.dataset.id = bot.id;
      // Ein offener Bereich bleibt beim Aktualisieren offen.
      if (open.has(bot.id)) item.querySelectorAll("details").forEach((d) => (d.open = true));
      return item;
    }),
  );
  if (bots.length && !shown.length) box.append(make("p", "nothing", "Dazu gibt es keinen Bot."));
}
$("#query").oninput = show;
for (const button of document.querySelectorAll("#states button"))
  button.onclick = () => {
    wanted = button.dataset.show;
    for (const other of document.querySelectorAll("#states button")) other.setAttribute("aria-pressed", other === button);
    show();
  };
// Der Hinweis zu einem Tag, auch auf dem Handy mit dem Finger.
const tip = $("#tip");
$("#bots").addEventListener("pointermove", (event) => {
  const text = event.target.dataset?.tip;
  tip.hidden = !text;
  if (!text) return;
  tip.textContent = text;
  const place = event.target.getBoundingClientRect(),
    { width, height } = tip.getBoundingClientRect();
  tip.style.left = Math.min(Math.max(8, place.left + place.width / 2 - width / 2), innerWidth - width - 8) + "px";
  tip.style.top = Math.max(8, place.top - height - 8) + "px";
});
for (const name of ["pointerleave", "pointercancel"]) $("#bots").addEventListener(name, () => (tip.hidden = true));
addEventListener("scroll", () => (tip.hidden = true), { passive: true });

// Zum Abonnieren. Damit finden auch Feed-Leser die Adressen von selbst.
function showFeeds(all) {
  const line = $("#feeds"),
    feeds = hasPlace ? all : [];
  line.hidden = !feeds.length;
  line.replaceChildren("Abonnieren: ");
  document.querySelectorAll("link[rel=alternate]").forEach((link) => link.remove());
  feeds.forEach(({ title, path }, at) => {
    const link = make("a", "", title),
      found = make("link"),
      address = (place || "") + path;
    link.href = address;
    if (at) line.append(" · ");
    line.append(link);
    Object.assign(found, { rel: "alternate", type: "application/rss+xml", title, href: address });
    document.head.append(found);
  });
}
function summary(bots) {
  if (!bots.length) return ["", only ? "Dieser Bot steht nicht auf der Statusseite." : "Hier steht noch kein Bot."];
  const down = bots.filter((b) => b.state === "down" && active(b)?.kind !== "maintenance").length,
    issue = bots.some((b) => active(b)?.kind === "issue"),
    maintenance = bots.some((b) => active(b)?.kind === "maintenance");
  if (down === bots.length) return ["bad", bots.length > 1 ? "Kein Bot ist erreichbar" : "Der Bot ist nicht erreichbar"];
  if (down) return ["bad", down === 1 ? "Ein Bot ist nicht erreichbar" : down + " Bots sind nicht erreichbar"];
  if (issue) return ["some", "Es gibt eine gemeldete Störung"];
  if (maintenance) return ["some", "Es wird gerade gewartet"];
  if (bots.some((b) => b.state === "connecting")) return ["some", "Eine Verbindung wird gerade aufgebaut"];
  if (bots.every((b) => b.state === "stopped")) return ["", bots.length > 1 ? "Alle Bots sind pausiert" : "Der Bot ist pausiert"];
  return ["good", bots.length > 1 ? "Alles läuft" : "Der Bot läuft"];
}
async function load() {
  const text = $("#summary"),
    hero = $(".hero");
  let tone;
  try {
    const response = await fetch("/status.json", { signal: AbortSignal.timeout(10000) });
    if (!response.ok) throw Error();
    const { at, bots, feeds } = await response.json(),
      shown = bots.filter((b) => !only || b.id === only);
    known = { at, bots: shown };
    show();
    figures(shown);
    const now = shown.flatMap((bot) => bot.incidents.filter((entry) => !entry.ended).map((entry) => incident(entry, bot)));
    now.push(...plans(shown));
    $("#notes").replaceChildren(...now);
    $("#notes").hidden = !now.length;
    [tone, text.textContent] = summary(shown);
    hero.className = "hero " + tone;
    if (only && shown.length) document.title = shown[0].name + " · Bot-Status";
    $("#all").hidden = !only;
    showFeeds(feeds);
    $("#updated").textContent = at
      ? "Stand: " + new Date(at * 1000).toLocaleTimeString("de-DE") + ". Pausen auf Wunsch zählen nicht als Ausfall."
      : "";
    // Nur beim ersten Mal gleiten die Kästen herein.
    if (loaded) $("#bots").classList.add("still");
    loaded = Date.now();
  } catch {
    // Alte Werte als aktuell zu zeigen, wäre schlimmer als gar keine.
    if (Date.now() - loaded > 90000) {
      hero.className = "hero bad";
      text.textContent = "Der Status ist gerade nicht abrufbar";
      known = { at: 0, bots: [] };
      show();
      $("#notes").hidden = $("#figures").hidden = true;
      $("#updated").textContent = "Die Seite versucht es weiter.";
    }
  }
}
load();
setInterval(() => document.hidden || load(), 20000);
document.addEventListener("visibilitychange", () => document.hidden || load());
