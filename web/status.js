"use strict";

const $ = (selector) => document.querySelector(selector);
// `/` zeigt alle Bots, `/ID` nur einen.
const only = decodeURIComponent(location.pathname.slice(1));
const labels = { online: "Online", connecting: "Verbindet", down: "Nicht erreichbar", stopped: "Pausiert" };
const kinds = { issue: "Störung", maintenance: "Wartung" };
const number = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 2 });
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
function span(started, ended) {
  return ended ? moment(started) + " bis " + moment(ended) : "seit " + moment(started);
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
    day.title = date + ": " + (value === null ? "keine Messwerte" : number.format(value) + " %");
    row.append(day);
  }
  return row;
}
function card(bot, at) {
  const box = make("article"),
    head = make("div", "head"),
    note = active(bot),
    maintenance = bot.state !== "online" && note?.kind === "maintenance";
  head.append(
    make("h2", "", bot.name),
    make("span", "state " + (maintenance ? "maintenance" : bot.state), maintenance ? kinds.maintenance : labels[bot.state]),
  );
  const scale = make("div", "scale");
  scale.append(
    make("span", "", `vor ${bot.days.length} Tagen`),
    make("strong", "", bot.uptime === null ? "Noch keine Messwerte" : number.format(bot.uptime) + " % erreichbar"),
    make("span", "", "heute"),
  );
  box.append(head, bars(bot, at), scale);
  for (const entry of bot.incidents) {
    const item = make("section", "incident " + (entry.ended ? "over" : entry.kind));
    item.append(
      make("h3", "", kinds[entry.kind] + ": " + entry.title),
      make("time", "", (entry.ended ? "Beendet, " : "") + span(entry.started, entry.ended)),
    );
    if (entry.text) item.append(make("p", "", entry.text));
    box.append(item);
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
// Zum Abonnieren. Damit finden auch Feed-Leser die Adressen von selbst.
function showFeeds(feeds) {
  const line = $("#feeds");
  line.hidden = !feeds.length;
  line.replaceChildren("Abonnieren: ");
  document.querySelectorAll("link[rel=alternate]").forEach((link) => link.remove());
  feeds.forEach(({ title, path }, at) => {
    const link = make("a", "", title),
      found = make("link");
    link.href = path;
    if (at) line.append(" · ");
    line.append(link);
    Object.assign(found, { rel: "alternate", type: "application/rss+xml", title, href: path });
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
  const text = $("#summary");
  try {
    const response = await fetch("/status.json", { signal: AbortSignal.timeout(10000) });
    if (!response.ok) throw Error();
    const { at, bots, feeds } = await response.json(),
      shown = bots.filter((b) => !only || b.id === only),
      opened = [...document.querySelectorAll("details")].map((d) => d.open);
    $("#bots").replaceChildren(...shown.map((bot) => card(bot, at)));
    // Ein offener Bereich bleibt beim Aktualisieren offen.
    if (opened.some(Boolean)) document.querySelectorAll("details").forEach((d, i) => (d.open = !!opened[i]));
    [text.className, text.textContent] = summary(shown);
    if (only && shown.length) document.title = shown[0].name + " · Bot-Status";
    $("#all").hidden = !only;
    showFeeds(feeds);
    $("#updated").textContent = at
      ? "Stand: " + new Date(at * 1000).toLocaleTimeString("de-DE") + ". Pausen auf Wunsch zählen nicht als Ausfall."
      : "";
    loaded = Date.now();
  } catch {
    // Alte Werte als aktuell zu zeigen, wäre schlimmer als gar keine.
    if (Date.now() - loaded > 90000) {
      text.className = "bad";
      text.textContent = "Der Status ist gerade nicht abrufbar";
      $("#bots").replaceChildren();
      $("#updated").textContent = "Die Seite versucht es weiter.";
    }
  }
}
load();
setInterval(() => document.hidden || load(), 20000);
document.addEventListener("visibilitychange", () => document.hidden || load());
