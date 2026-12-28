"use strict";

const $ = (selector) => document.querySelector(selector);
// Der Schlüssel steht hinter dem #. So landet er in keinem Protokoll eines Servers.
let key = location.hash.slice(1);
let state,
  taken = 0,
  timer,
  busy = false,
  run = 0,
  noted = 0;

function make(tag, name, text) {
  const el = document.createElement(tag);
  if (name) el.className = name;
  if (text) el.textContent = text;
  return el;
}
// Titel kommen mit den Zeichen, die sie in Discord als Code zeigen.
const bare = (title) => title.replaceAll("`", "");
function clock(all) {
  const rest = String(all % 60).padStart(2, "0"),
    minutes = Math.floor(all / 60);
  if (minutes < 60) return minutes + ":" + rest;
  return Math.floor(minutes / 60) + ":" + String(minutes % 60).padStart(2, "0") + ":" + rest;
}
function note(text, good) {
  $("#note").textContent = text;
  $("#note").classList.toggle("fine", !!good);
  noted = text ? Date.now() : 0;
}
// Zwischen zwei Antworten läuft die Zeit von selbst weiter.
function tick() {
  const now = state?.now;
  $("#line").hidden = !now?.length;
  if (!now?.length) return;
  const more = now.paused ? 0 : Math.floor((Date.now() - taken) / 1000),
    at = Math.min(now.length, now.seconds + more);
  $("#passed").textContent = clock(at);
  $("#length").textContent = clock(now.length);
  $("#bar").style.width = (at / now.length) * 100 + "%";
}
function show() {
  const { now, queue, waiting, level, connected } = state,
    steers = level === "steer";
  document.title = state.name + " · " + state.bot;
  $("#title").textContent = state.name;
  $("#where").textContent = !now ? state.bot : now.paused ? "Pausiert · " + state.bot : "Läuft gerade · " + state.bot;
  $("#track").textContent = now
    ? bare(now.title)
    : waiting
      ? "Der nächste Titel wird geladen …"
      : connected
        ? "Es läuft gerade nichts"
        : "Der Bot ist in keinem Sprachkanal";
  $("#now").className = "hero" + (now && !now.paused ? " playing good" : "");
  tick();
  $("#buttons").hidden = !steers || !now;
  const toggle = $("#buttons .main");
  toggle.dataset.order = now?.paused ? "resume" : "pause";
  toggle.textContent = now?.paused ? "Weiter" : "Pause";
  $("#buttons [data-order=shuffle]").disabled = waiting < 2;
  $("#wish").hidden = level === "look" || !connected;
  $("#queue").hidden = false;
  $("#count").textContent = waiting || "";
  const list = $("#list"),
    print = JSON.stringify([queue, steers]);
  // Nur bei Änderungen neu aufbauen, sonst ginge der Tastaturfokus verloren.
  if (list.dataset.all === print) return;
  list.dataset.all = print;
  list.replaceChildren(
    ...queue.map(({ number, title }) => {
      const item = make("li");
      item.append(make("span", "number", String(number)), make("span", "name", bare(title)));
      if (steers) {
        const button = make("button", "", "Entfernen");
        button.type = "button";
        button.setAttribute("aria-label", bare(title) + " entfernen");
        button.onclick = () => send({ action: "remove", number, title });
        item.append(button);
      }
      return item;
    }),
  );
  if (waiting > queue.length) list.append(make("li", "more", "… und " + (waiting - queue.length) + " weitere"));
  if (!waiting) list.append(make("li", "more", level === "look" || !connected ? "Es wartet nichts." : "Es wartet nichts. Wünsch dir etwas."));
}
// Ohne Auftrag nur der aktuelle Stand.
async function send(order) {
  if (busy) return false;
  clearTimeout(timer);
  const own = ++run;
  busy = !!order;
  document.body.classList.toggle("busy", busy);
  let wait = 5000,
    done = false;
  try {
    const response = await fetch("/queue.json", {
      method: order ? "POST" : "GET",
      headers: { "x-bmi-queue": key, ...(order && { "content-type": "application/json" }) },
      body: order && JSON.stringify(order),
      cache: "no-store",
      signal: AbortSignal.timeout(30000),
    });
    const answer = await response.json().catch(() => ({}));
    if (own !== run) return false;
    if (!response.ok) {
      const error = Error(answer.error || "Der Server antwortet gerade nicht.");
      error.status = response.status;
      throw error;
    }
    state = answer;
    taken = Date.now();
    show();
    // Eine Meldung bleibt lange genug stehen, um sie zu lesen.
    if (order || !$("#note").classList.contains("fine") || Date.now() - noted > 6000) note("");
    $("#updated").textContent = "Dieser Link gilt bis " + new Date(state.ends * 1000).toLocaleDateString("de-DE", { dateStyle: "medium" }) + ".";
    done = true;
  } catch (error) {
    if (own !== run) return false;
    const gone = error.status === 404;
    note(error.status ? error.message : "Der Server ist gerade nicht erreichbar. Die Seite versucht es weiter.");
    wait = gone ? 60000 : 10000;
    if (gone || !state) {
      state = null;
      $("#now").className = "hero";
      $("#where").textContent = "";
      $("#track").textContent = gone ? "Hier gibt es nichts zu hören" : "Gerade nicht erreichbar";
      for (const id of ["#line", "#buttons", "#wish", "#queue"]) $(id).hidden = true;
      $("#updated").textContent = "";
    }
  } finally {
    if (own === run) {
      busy = false;
      document.body.classList.remove("busy");
      timer = setTimeout(() => document.hidden || send(), wait);
    }
  }
  return done;
}
$("#wish").onsubmit = async (event) => {
  event.preventDefault();
  const query = $("#query").value.trim();
  if (!query) return $("#query").focus();
  if (await send({ action: "play", query })) {
    $("#query").value = "";
    note("Dein Wunsch ist angekommen.", true);
  }
};
for (const button of document.querySelectorAll("#buttons button")) button.onclick = () => send({ action: button.dataset.order });
addEventListener("hashchange", () => {
  key = location.hash.slice(1);
  state = null;
  busy = false;
  send();
});
document.addEventListener("visibilitychange", () => document.hidden || send());
setInterval(tick, 1000);
send();
