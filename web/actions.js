"use strict";
// Aktionen aus dem Dashboard heraus. Welche es gibt und welche Felder sie haben, sagt der Server.
const actionDialog = $("#actions"),
  actionServer = $("#actionServer"),
  actionSearch = $("#actionSearch"),
  actionList = $("#actionList"),
  actionForm = $("#actionForm"),
  actionState = $("#actionState");
const actionSymbols = {
  message: "mail",
  rules: "rules",
  "sticky-on": "custom",
  "sticky-off": "custom",
  speak: "voice",
  poll: "poll",
  "giveaway-start": "giveaway",
  "giveaway-end": "giveaway",
  "giveaway-reroll": "giveaway",
  quiz: "games",
  hangman: "games",
  number: "games",
  question: "daily",
  event: "events",
  temprole: "temproles",
  money: "economy",
  level: "levels",
  "ticket-panel": "tickets",
  "verify-panel": "protection",
  "role-panel": "reaction",
  backup: "backup",
};
const actionGroups = { Nachrichten: "mail", Mitmachen: "games", Moderation: "moderation", Mitglieder: "user", Server: "server" };
let actionBot,
  actionData,
  actionKey = "",
  actionRun = 0,
  // Was schon ausgefüllt war, bleibt beim Wechsel zwischen Aktionen und nach dem Senden stehen.
  actionDrafts = {};
const symbolOf = (name) => (icons[name] ? name : "play");
const actionPath = (key = "") => "/" + actionBot.id + "/servers/" + actionServer.value + "/actions" + (key && "/" + key);

function openActions(bot, server, key = "") {
  actionBot = bot;
  actionKey = key;
  actionDrafts = {};
  actionSearch.value = "";
  $("#actionsTitle").textContent = "Aktionen · " + bot.name;
  actionServer.replaceChildren(...bot.servers.map((s) => new Option(s.name || s.id, s.id)));
  if (bot.servers.some((s) => s.id === server)) actionServer.value = server;
  actionServer.parentElement.hidden = bot.servers.length < 2;
  if (!actionDialog.open) actionDialog.showModal();
  loadActions();
}
async function loadActions() {
  const run = ++actionRun,
    wide = matchMedia("(min-width: 761px)").matches;
  actionData = null;
  actionList.replaceChildren();
  actionForm.replaceChildren();
  actionDialog.classList.remove("chosen");
  if (!actionBot.servers.length) {
    actionState.textContent = "Starte den Bot und lade ihn auf einen Server ein, dann kannst du hier etwas auslösen.";
    return;
  }
  actionState.replaceChildren(skeleton("Kanäle und Rollen werden geladen …", 4));
  try {
    const data = await request(actionPath(), "GET", undefined, undefined, 40000);
    if (run !== actionRun) return;
    actionData = data;
    actionState.textContent = data.actions.length ? "" : "Für diesen Server ist gerade keine Aktion möglich.";
    drawActions();
    const first = data.actions.find((a) => a.key === actionKey) || (wide && data.actions[0]);
    if (first) chooseAction(first.key);
  } catch (e) {
    if (run === actionRun) actionState.textContent = e.message;
  }
}
function drawActions() {
  if (!actionData) return;
  const wanted = actionSearch.value.trim().toLowerCase(),
    groups = new Map();
  for (const action of actionData.actions) {
    if (wanted && !(action.name + " " + action.text + " " + action.group).toLowerCase().includes(wanted)) continue;
    if (!groups.has(action.group)) groups.set(action.group, []);
    groups.get(action.group).push(action);
  }
  actionList.replaceChildren();
  for (const [group, all] of groups) {
    const box = make("div", "actionGroup", make("h3", "", group));
    for (const action of all) {
      const row = button(symbolOf(actionSymbols[action.key] || actionGroups[action.group]), action.name, () => chooseAction(action.key), "actionRow" + (action.danger ? " danger" : ""));
      row.dataset.key = action.key;
      row.setAttribute("aria-pressed", String(action.key === actionKey));
      if (action.running && !actionData.online) row.classList.add("resting");
      box.append(row);
    }
    actionList.append(box);
  }
  if (!groups.size && actionData.actions.length) actionList.append(make("p", "hint", "Dazu gibt es keine Aktion."));
}
function actionControl(field, draft) {
  const { kind, name } = field;
  let control;
  if (kind === "area") {
    control = document.createElement("textarea");
    control.rows = 4;
  } else if (["channel", "voice", "role", "choice"].includes(kind)) {
    const { channels, roles } = actionData.places,
      all =
        kind === "choice"
          ? field.options
          : kind === "role"
            ? roles.filter((role) => role.assignable || !field.assign).map((role) => ["@" + role.name, role.id])
            : channels.filter((c) => (kind === "voice") === (c.kind === "voice")).map((c) => [(kind === "voice" ? "" : "#") + c.name, c.id]);
    control = document.createElement("select");
    control.append(new Option(all.length ? (field.required ? "Bitte wählen" : "Keine Auswahl") : "Nichts zur Auswahl", ""));
    control.append(...all.map(([label, value]) => new Option(label, value)));
  } else {
    control = document.createElement("input");
    control.type = kind === "number" ? "number" : kind === "tick" ? "checkbox" : "text";
    control.autocomplete = "off";
    if (kind === "number") {
      if (field.min != null) control.min = field.min;
      if (field.max != null) control.max = field.max;
    }
    if (kind === "member" || kind === "duration") {
      control.spellcheck = false;
      control.autocapitalize = "none";
    }
  }
  control.name = name;
  control.required = field.required && kind !== "tick";
  if (field.most) control.maxLength = field.most;
  const value = draft?.[name] ?? field.value;
  if (kind === "tick") control.checked = !!value;
  else if (value != null && (control.tagName !== "SELECT" || [...control.options].some((o) => o.value === String(value)))) control.value = value;
  if (kind === "tick") {
    const label = make("label", "check", control, field.label);
    return label;
  }
  const label = make("label", kind === "area" ? "wideField" : "", field.label + (field.required ? "" : " (freiwillig)"), control);
  if (field.hint) label.append(make("small", "", field.hint));
  return label;
}
function readAction(action) {
  const data = {};
  for (const { name, kind } of action.fields) {
    const control = actionForm.elements[name];
    if (kind === "tick") data[name] = control.checked;
    else if (control.value.trim()) data[name] = kind === "number" ? Number(control.value) : control.value.trim();
  }
  return data;
}
function keepAction() {
  const before = actionData?.actions.find((a) => a.key === actionForm.dataset.key);
  if (before && actionForm.elements.length) actionDrafts[before.key] = readAction(before);
}
function chooseAction(key) {
  const action = actionData.actions.find((a) => a.key === key);
  if (!action) return;
  keepAction();
  actionKey = key;
  for (const row of actionList.querySelectorAll(".actionRow")) row.setAttribute("aria-pressed", String(row.dataset.key === key));
  const asleep = action.running && !actionData.online,
    back = button("chevron", "Alle Aktionen", () => actionDialog.classList.remove("chosen"), "text actionBack"),
    send = make("button", action.danger ? "primary danger" : "primary", "Ausführen"),
    result = make("p", "actionResult"),
    fields = make("div", "fields", ...action.fields.map((field) => actionControl(field, actionDrafts[key])));
  send.type = "submit";
  send.disabled = asleep;
  result.setAttribute("role", "status");
  if (asleep) result.textContent = "Dafür muss der Bot laufen.";
  actionForm.dataset.key = key;
  actionForm.replaceChildren(back, make("h3", "", action.name), make("p", "hint", action.text), fields, result, make("div", "actions", send));
  actionForm.scrollTop = 0;
  actionDialog.classList.add("chosen");
}
actionForm.onsubmit = (event) => {
  event.preventDefault();
  const action = actionData?.actions.find((a) => a.key === actionForm.dataset.key);
  if (!action) return;
  const place = actionServer.selectedOptions[0]?.text,
    go = () => runAction(action, readAction(action));
  if (action.danger) ask(action.name + "?", "Das gilt sofort auf dem Server „" + place + "“.", "Ausführen", go);
  else go();
};
async function runAction(action, data) {
  const run = actionRun,
    path = actionPath(action.key),
    send = actionForm.querySelector("[type=submit]"),
    result = actionForm.querySelector(".actionResult");
  send.disabled = true;
  send.textContent = "Läuft …";
  result.className = "actionResult";
  result.textContent = "";
  try {
    const { text } = await request(path, "POST", data, undefined, 60000);
    result.classList.add("good");
    result.textContent = text;
    if (!actionDialog.open) message(text);
    // Danach kann es andere Auswahlen geben, zum Beispiel ein neues Gewinnspiel.
    if (action.key.startsWith("giveaway")) {
      const fresh = await request(actionPath(), "GET", undefined, undefined, 40000);
      if (run === actionRun) {
        actionData = fresh;
        drawActions();
      }
    }
  } catch (e) {
    if (result.classList.contains("good")) return;
    result.classList.add("bad");
    result.textContent = e.message;
    if (!actionDialog.open) message(e.message);
  } finally {
    send.disabled = false;
    send.textContent = "Ausführen";
  }
}
actionServer.onchange = () => {
  keepAction();
  // Kanäle und Rollen gibt es auf dem anderen Server nicht.
  actionForm.dataset.key = "";
  loadActions();
};
actionSearch.oninput = drawActions;
actionDialog.onclose = () => {
  if (actionDialog.open) return;
  actionRun++;
  actionData = null;
  actionForm.dataset.key = "";
  actionForm.replaceChildren();
  actionList.replaceChildren();
};

// Kachel auf dem Dashboard. Sie öffnet nur, geladen wird erst dann.
const quickActions = [
  ["message", "Nachricht senden"],
  ["poll", "Umfrage", "poll"],
  ["giveaway-start", "Gewinnspiel", "giveaway"],
  ["quiz", "Quizfrage", "games"],
  ["event", "Termin", "events"],
  ["speak", "Vorlesen", "voice"],
  ["clear", "Aufräumen", "moderation"],
  ["timeout", "Stummschalten", "moderation"],
  ["role-give", "Rolle geben"],
];
// Knöpfe, die eine Aktion direkt öffnen, höchstens `most` und dann einer für alle.
function actionKeys(bot, server, most = quickActions.length) {
  const shown = quickActions.filter(([, , module]) => !module || bot.modules.includes(module)).slice(0, most);
  // Der Bot kann inzwischen andere Module haben.
  const open = (key) => openActions(bots.find((b) => b.id === bot.id) || bot, typeof server === "function" ? server() : server, key);
  return [
    ...shown.map(([key, name, module]) => button(symbolOf(actionSymbols[key] || module || "user"), name, () => open(key), "quickKey")),
    button("grid", "Alle Aktionen", () => open(""), "quickKey"),
  ];
}
function drawActionTile(box, id) {
  const select = document.createElement("select"),
    keys = make("div", "quickKeys");
  let known = "";
  select.setAttribute("aria-label", "Server");
  return () => {
    const bot = bots.find((b) => b.id === id);
    if (!bot || !bot.servers.length) {
      known = "";
      return void box.replaceChildren(make("p", "hint", bot ? "Der Bot ist noch auf keinem Server." : "Diesen Bot gibt es nicht mehr."));
    }
    const now = JSON.stringify([bot.servers.map((s) => [s.id, s.name]), bot.modules]);
    if (now === known) return;
    known = now;
    const before = select.value;
    select.replaceChildren(...bot.servers.map((s) => new Option(s.name || s.id, s.id)));
    if (bot.servers.some((s) => s.id === before)) select.value = before;
    keys.replaceChildren(...actionKeys(bot, () => select.value));
    box.replaceChildren(...(bot.servers.length > 1 ? [select] : []), keys);
  };
}
