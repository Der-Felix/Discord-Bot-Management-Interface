"use strict";
// Anmeldungen bei YouTube im eigenen Konto: hochladen, prüfen und Bots oder Servern zuweisen.
// Läuft vor account.js. Die Musikquellen und die Glocke in app.js und notices.js nutzen es mit.
const loginsApi = (path, method, data, limit) => request(path, method, data, "/api/logins", limit);
// Eigene Anmeldungen und, nur für eigene Bots, was dort gerade gilt.
let loginStore = { logins: [], places: [] };
async function loadLogins() {
  if (!me || me.guest || me.must) return;
  const before = JSON.stringify(loginStore.places);
  loginStore = await loginsApi();
  // Die Seite eines Bots zeigt, wenn seine Anmeldung nicht mehr gilt.
  if (JSON.stringify(loginStore.places) !== before) render();
}
const loginOf = (id) => loginStore.logins.find((one) => one.id === id);
const botTrouble = (bot) => loginStore.places.some((place) => place.bot === bot.id && place.bad);

const loginResults = {
  good: "Geprüft: YouTube nimmt die Anmeldung an.",
  expired: "YouTube nimmt die Anmeldung nicht mehr an. Exportiere die Cookies noch einmal und lade die neue Datei hoch.",
  refused: "YouTube verlangt trotz dieser Cookies eine Anmeldung. Exportiere sie noch einmal, am besten in einem privaten Fenster, das du danach schließt.",
  missing: "In der Datei steckt keine Anmeldung bei YouTube. Melde dich im Browser zuerst bei YouTube an und exportiere sie dann.",
  tool: "Auf dem Server fehlt yt-dlp, deshalb lässt sich die Anmeldung nicht prüfen.",
  unknown: "YouTube hat nicht wie erwartet geantwortet. Versuch es später noch einmal.",
};
// yt-dlp darf eine Minute brauchen.
async function testLogin(url) {
  const { result } = await request("/test", "POST", {}, url, 80000);
  return { result, text: loginResults[result] || loginResults.unknown };
}
// Kurz und lang, was YouTube zuletzt von einer Anmeldung hielt.
function loginState({ ok, bad }) {
  if (bad) return { tone: "bad", short: "Gilt nicht mehr", text: "YouTube nimmt sie seit " + when(bad.since) + " nicht mehr an." };
  if (ok) return { tone: "good", short: "Gültig", text: "Zuletzt angenommen " + when(ok) + "." };
  return { tone: "", short: "Noch nicht geprüft", text: "" };
}
const newLoginName = () => "YouTube " + new Date().toLocaleDateString("de-DE");
// Jede Datei bekommt einen eigenen Schlüssel vom Server.
async function sendLogin(file, id, name) {
  const path = id ? "/" + id : "";
  const key = await loginsApi(path, "POST", {});
  const sealed = await encryptUpload(file, key);
  const made = await loginsApi(path, "PUT", id ? { file: sealed } : { name, file: sealed });
  return id || made.id;
}
const placeLogin = (id, bot, server, on) => loginsApi("/" + id + "/places", "PUT", { bot: bot || null, server: server || null, on });

function initLogins() {
  const list = $("#loginList"),
    file = $("#loginFile"),
    name = $("#loginName"),
    add = $("#loginAdd"),
    note = $("#loginNote");
  // Welche Karte offen ist und was die letzte Prüfung ergab.
  let open = "",
    results = {},
    testing = "";

  async function show() {
    if (me.guest) return;
    try {
      await loadLogins();
    } catch (e) {
      accountError.textContent = e.message;
      return;
    }
    draw();
  }
  function draw() {
    const { logins } = loginStore,
      at = document.activeElement?.dataset?.key;
    list.replaceChildren(...(logins.length ? logins.map(card) : [emptyBox("youtube", "Noch keine Anmeldung", "Lade unten die cookies.txt deines Musikkontos hoch.")]));
    if (at) [...list.querySelectorAll("[data-key]")].find((el) => el.dataset.key === at)?.focus({ preventScroll: true });
  }
  function placeName({ bot, server }) {
    if (!bot) return "alle Bots";
    const known = bots.find((one) => one.id === bot);
    if (!known) return "ein Bot, den du nicht mehr siehst";
    const guild = known.servers.find((one) => one.id === server);
    return known.name + (server ? " · " + (guild?.name || "früherer Server") : "");
  }
  function card(one) {
    const state = loginState(one),
      box = make("article", "loginCard"),
      badge = make("span", "loginState " + state.tone, testing === one.id ? "Wird geprüft …" : state.short),
      used = one.used.length ? "Gilt für " + one.used.map(placeName).join(", ") + "." : "Noch keinem Bot zugewiesen.",
      tools = make("div", "loginTools");
    const tool = (symbol, caption, action, kind) => {
      const el = button(symbol, caption, action, kind);
      el.dataset.key = one.id + caption;
      tools.append(el);
      return el;
    };
    tool("pulse", "Testen", () => test(one)).disabled = !!testing;
    const places = tool("server", "Zuweisen", () => ((open = open === one.id ? "" : one.id), draw()));
    places.setAttribute("aria-expanded", open === one.id);
    tool("download", "Datei ersetzen", () => replace(one));
    tool("trash", "Löschen", () => remove(one));
    box.append(
      make("div", "loginHead", make("strong", "", one.name), badge),
      make("p", "", used),
      make("small", "", ["Datei vom " + when(one.saved || one.created) + ".", state.text].filter(Boolean).join(" ")),
    );
    if (results[one.id]) {
      const result = make("p", "loginResult " + (results[one.id].result === "good" ? "good" : "bad"), results[one.id].text);
      result.setAttribute("role", "status");
      box.append(result);
    }
    box.append(tools);
    if (open === one.id) box.append(assignment(one));
    return box;
  }
  async function test(one) {
    testing = one.id;
    delete results[one.id];
    draw();
    await own(async () => {
      results[one.id] = await testLogin("/api/logins/" + one.id);
    });
    testing = "";
    await show();
  }
  function replace(one) {
    const pick = Object.assign(document.createElement("input"), { type: "file", accept: ".txt,text/plain" });
    pick.onchange = () =>
      own(async () => {
        const error = await checkMusicFile(pick.files[0]);
        if (error) throw Error(error);
        await sendLogin(pick.files[0], one.id);
        message("Datei ersetzt. Sie gilt überall, wo du sie zugewiesen hast.");
        test(one);
      });
    pick.click();
  }
  const remove = (one) =>
    ask(
      "Anmeldung „" + one.name + "“ löschen?",
      (one.used.length ? "Sie gilt dann nirgends mehr: " + one.used.map(placeName).join(", ") + ". Was damit geladen wurde, verschwindet dort auch. " : "") +
        "Melde dich danach bei YouTube von diesem Gerät ab, wenn du die Datei nicht mehr brauchst.",
      "Löschen",
      () => own(() => loginsApi("/" + one.id, "DELETE"), "Anmeldung gelöscht.", show),
    );

  // Der offene Teil einer Karte: Name und alle Stellen, an denen sie gelten kann.
  function assignment(one) {
    const box = make("div", "loginPlaces"),
      line = make("div", "nameLine"),
      input = Object.assign(document.createElement("input"), { type: "text", value: one.name, maxLength: 80, autocomplete: "off" }),
      rename = () => own(() => loginsApi("/" + one.id, "PUT", { name: input.value }), "Name geändert.", show);
    input.dataset.key = one.id + "name";
    input.onkeydown = (event) => {
      if (event.key === "Enter") event.preventDefault(), rename();
    };
    line.append(make("label", "", "Name", input), button("", "Ändern", rename));
    box.append(line, make("p", "", "Ohne eigene Anmeldung nutzt ein Server die seines Bots und ein Bot die für alle Bots."));
    const mine = bots.filter((bot) => may(bot, "owner")),
      listed = new Set(),
      row = (bot, server, title, kind = "") => {
        listed.add((bot || "") + "/" + (server || ""));
        return placeRow(one, bot, server, title, kind);
      };
    if (me.admin) box.append(row(null, null, "Alle Bots ohne eigene Anmeldung"));
    for (const bot of mine) {
      const group = make("div", "loginBot", row(bot.id, null, bot.name));
      for (const server of bot.servers) group.append(row(bot.id, server.id, server.name, "nested"));
      box.append(group);
    }
    if (!mine.length) box.append(make("p", "", "Zuweisen kannst du sie Bots, die dir gehören."));
    // Zurücknehmen geht auch dort, wo inzwischen das Recht fehlt.
    for (const { bot, server } of one.used) if (!listed.has((bot || "") + "/" + (server || ""))) box.append(row(bot, server, placeName({ bot, server })));
    return box;
  }
  function placeRow(one, bot, server, title, kind) {
    const same = (place) => (place.bot || null) === (bot || null) && (place.server || null) === (server || null),
      on = one.used.some(same),
      there = loginStore.places.find(same),
      other = !on && there && (there.login ? "„" + loginOf(there.login)?.name + "“" : there.foreign ? "Anmeldung eines anderen Kontos" : "direkt hochgeladene Datei"),
      box = Object.assign(document.createElement("input"), { type: "checkbox", checked: on }),
      label = make("label", ("check " + kind).trim(), box, make("span", "", title));
    box.dataset.key = one.id + bot + "/" + server;
    if (other) label.append(make("small", "", "gerade " + other));
    const change = (on) => own(() => placeLogin(one.id, bot, server, on), on ? "Zugewiesen." : "Weggenommen.", show);
    box.onchange = () => {
      if (!box.checked || !other) return change(box.checked);
      box.checked = false;
      const lost = there.login ? "" : there.foreign ? " Im anderen Konto bleibt sie erhalten." : " Die dort hochgeladene Datei wird gelöscht.";
      ask("Anmeldung ersetzen?", title + ": Dort gilt gerade " + other + "." + lost, "Ersetzen", () => change(true));
    };
    return label;
  }

  add.onclick = async () => {
    const [chosen] = file.files;
    note.textContent = "";
    if (!chosen) return (note.textContent = "Wähle zuerst die cookies.txt aus.");
    add.disabled = true;
    note.textContent = "Datei wird geprüft und verschlüsselt …";
    await own(async () => {
      try {
        const error = await checkMusicFile(chosen);
        if (error) throw Error(error);
        open = await sendLogin(chosen, "", name.value.trim() || newLoginName());
        file.value = name.value = note.textContent = "";
        message("Verschlüsselt gespeichert. Weise die Anmeldung jetzt einem Bot zu.");
      } catch (e) {
        note.textContent = e.message;
        throw e;
      } finally {
        add.disabled = false;
      }
      await show();
      const made = loginOf(open);
      if (made) test(made);
    });
  };
  return show;
}
const showLogins = initLogins();
function openLogins() {
  showOwn();
  chooseAccount("logins");
  if (!login.open) login.showModal();
}
