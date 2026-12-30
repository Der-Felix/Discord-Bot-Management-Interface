"use strict";
// Anmeldung, eigenes Konto und Verwaltung. Läuft nach app.js und startet das Dashboard.
const api = (path, method, data, limit) => request(path, method, data, "/api", limit);
function countOf(n, one, many) {
  return n + " " + (n === 1 ? one : many);
}
const dateOf = (at) => new Date(at * 1000).toLocaleDateString("de-DE");
const momentOf = (at) => new Date(at * 1000).toLocaleString("de-DE", { dateStyle: "short", timeStyle: "short" });

// Passkeys. Der Browser rechnet mit Bytes, der Server spricht Base64url.
const toText = (buffer) =>
  btoa(String.fromCharCode(...new Uint8Array(buffer)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
const toBytes = (text) =>
  Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (letter) => letter.charCodeAt(0));
const canPasskey = (session) => !!(session?.passkeys && window.PublicKeyCredential);
async function withDevice(action) {
  try {
    return await action();
  } catch (e) {
    if (e.name === "InvalidStateError") throw Error("Dieses Gerät hat schon einen Passkey für dein Konto.");
    if (e.name === "NotAllowedError") throw Error("Abgebrochen, oder es hat zu lange gedauert.");
    throw Error("Dieses Gerät konnte den Passkey nicht verwenden.");
  }
}
async function makePasskey(name) {
  const options = await api("/passkeys/new");
  options.challenge = toBytes(options.challenge);
  options.user.id = toBytes(options.user.id);
  for (const known of options.excludeCredentials) known.id = toBytes(known.id);
  const made = await withDevice(() => navigator.credentials.create({ publicKey: options }));
  const data = toText(made.response.getAuthenticatorData());
  return api("/passkeys", "POST", { name, id: made.id, client: toText(made.response.clientDataJSON), data });
}
async function usePasskey(options) {
  options.challenge = toBytes(options.challenge);
  const found = await withDevice(() => navigator.credentials.get({ publicKey: options }));
  const { clientDataJSON, authenticatorData, signature, userHandle } = found.response;
  return {
    id: found.id,
    client: toText(clientDataJSON),
    data: toText(authenticatorData),
    signature: toText(signature),
    user: userHandle ? toText(userHandle) : null,
  };
}
function deviceName() {
  const names = { iPhone: "iPhone", iPad: "iPad", Android: "Android-Handy", Windows: "Windows-PC", Mac: "Mac", Linux: "Linux-PC" };
  const found = Object.keys(names).find((key) => navigator.userAgent.includes(key));
  return names[found] || "Mein Gerät";
}

// Reiter eines Bereichs. `show` zeigt den Teil mit demselben Namen und lädt ihn.
function tabsOf(root, show) {
  const buttons = Array.from(root.querySelectorAll("[role=tab]"));
  const upright = root.querySelector("[role=tablist]")?.getAttribute("aria-orientation") === "vertical";
  function choose(name) {
    for (const button of buttons) {
      const on = button.dataset.tab === name;
      button.setAttribute("aria-selected", on);
      button.tabIndex = on ? 0 : -1;
      if (on) button.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
    for (const part of root.querySelectorAll("[data-part]")) part.hidden = part.dataset.part !== name;
    show(name);
  }
  for (const button of buttons) {
    button.onclick = () => choose(button.dataset.tab);
    button.onkeydown = (event) => {
      const step = { ArrowRight: 1, ArrowLeft: -1, ...(upright && { ArrowDown: 1, ArrowUp: -1 }) }[event.key];
      const edge = { Home: 0, End: -1 }[event.key];
      if (!step && edge === undefined) return;
      event.preventDefault();
      const usable = buttons.filter((other) => !other.hidden);
      const next = step ? usable[(usable.indexOf(button) + step + usable.length) % usable.length] : usable.at(edge);
      next.focus();
      next.click();
    };
  }
  return choose;
}
// Eine Zeile mit Symbol, Titel, Angaben und Knöpfen.
function personRow(symbol, title, details, buttons) {
  const row = document.createElement("article");
  row.className = "row";
  row.innerHTML = icon(symbol, 26) + '<div class="info"><strong></strong><p></p></div>';
  row.querySelector("strong").textContent = title;
  row.querySelector("p").textContent = details.filter(Boolean).join(" · ");
  for (const [caption, action, symbol] of buttons) {
    const button = document.createElement("button");
    button.type = "button";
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
function emptyBox(symbol, title, details) {
  const box = document.createElement("div");
  box.className = "empty";
  box.innerHTML = icon(symbol, 34) + "<strong></strong><span></span>";
  box.querySelector("strong").textContent = title;
  box.querySelector("span").textContent = details;
  return box;
}

// Anmeldung. Bis der Server zustimmt, bleibt das Dashboard verborgen und fragt nichts ab.
// Nur zu Texten, die der Betreiber hinterlegt hat.
function showLegal() {
  const all = [
    ["imprint", "/impressum", "Impressum"],
    ["privacy", "/datenschutz", "Datenschutz"],
  ].filter(([key]) => me?.legal?.[key]);
  for (const place of document.querySelectorAll(".legalLinks")) {
    place.hidden = !all.length;
    place.replaceChildren(
      ...all.map(([, path, name]) => {
        const link = document.createElement("a");
        Object.assign(link, { href: path, textContent: name, target: "_blank", rel: "noopener" });
        return link;
      }),
    );
  }
}
const gate = $("#gateForm");
const login = $("#login");
const passwordForm = $("#passwordForm");
function unlock(session) {
  me = session;
  const link = ticket();
  if (location.pathname !== "/") history.replaceState(null, "", "/" + location.hash);
  // Der Link ist verbraucht.
  if (link) history.replaceState(null, "", "#home");
  for (const item of document.querySelectorAll(".manage-link")) item.hidden = !canManage();
  showFresh(me.newer);
  document.body.classList.toggle("noCreate", !canCreate());
  document.body.classList.toggle("guest", !!me.guest);
  if (me.guest) {
    const button = $("#account");
    button.innerHTML = icon("arrow", 18) + "Abmelden";
    button.setAttribute("aria-label", "Abmelden");
    button.title = "Angemeldet als " + me.name + " über Discord";
  }
  $("#gate").hidden = true;
  gate.reset();
  document.body.classList.remove("locked");
  if (!location.hash && !me.guest && lookOf().start === "board") history.replaceState(null, "", "#board");
  navigate();
  monitor();
  requestAnimationFrame(() => buildPage());
  if (link?.kind === "mail") confirmAddress(link.token);
}
const gates = {
  must: {
    title: "Konto absichern",
    text: "Ein Passwort allein reicht hier nicht. Richte einmal einen Passkey oder die Zwei-Faktor-Anmeldung ein, danach geht es weiter.",
    button: "App mit Codes einrichten",
  },
  short: {
    title: "Längeres Passwort nötig",
    text: "Die Regeln für Passwörter wurden verschärft, deines ist dafür zu kurz. Lege einmal ein neues fest, danach geht es weiter.",
    button: "Festlegen und weiter",
  },
  login: { title: "Anmelden", button: "Anmelden", path: "/login" },
  first: {
    title: "Erstes Konto anlegen",
    text: "Es bekommt alle Rechte als Admin. Weitere Leute lädst du danach unter „Verwaltung“ ein.",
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
function open(session) {
  if (!session.must && !session.short) return unlock(session);
  me = session;
  showGate(session.must ? "must" : "short");
}
function askCode(on) {
  const { name, password, code } = gate.elements;
  $("#gateCode").hidden = $("#gateBack").hidden = !on;
  $("#gateName").hidden = password.closest("label").hidden = $("#gateHelp").hidden = on;
  $("#gateKey").hidden = on || !canPasskey(me);
  $("#gateGuest").hidden = on || !me?.discord;
  code.required = on;
  code.value = "";
  $("#gateText").textContent = on
    ? "Öffne deine Authenticator-App und gib den sechsstelligen Code ein. Ohne Handy geht auch ein Ersatzcode."
    : "";
  (on ? code : name).focus();
}
function showGate(kind, token, note) {
  const { title, text = note || "", button: caption, path } = gates[kind];
  const { name, password, repeat, code, old } = gate.elements;
  const must = kind === "must",
    short = kind === "short",
    fresh = kind !== "login" && !must,
    away = kind === "away",
    least = me?.length || 12;
  $("#gateTitle").textContent = title;
  $("#gateText").textContent =
    text +
    (fresh && !away ? ` Das Passwort braucht mindestens ${least} Zeichen, am besten mehrere Wörter hintereinander.` : "");
  $("#gateOld").hidden = !short;
  old.required = short;
  // Sonst stünde das Passwort der Anmeldung noch als neues da.
  old.value = password.value = repeat.value = "";
  password.previousSibling.data = short ? "Neues Passwort" : "Passwort";
  $("#gateName").hidden = away || must || short || kind === "reset";
  name.required = !$("#gateName").hidden;
  $("#gateRepeat").hidden = !fresh || away;
  $("#gateHelp").hidden = fresh || must;
  $("#gateForgot").hidden = !me?.mail;
  $("#gateCode").hidden = true;
  code.required = false;
  $("#gateBack").hidden = !must && !short;
  $("#gateBack").textContent = must || short ? "Abmelden" : "Zurück";
  $("#gateBack").onclick = () => (must || short ? leave("/logout") : askCode(false));
  repeat.required = fresh && !away;
  password.minLength = fresh ? least : 0;
  password.autocomplete = fresh ? "new-password" : "current-password";
  password.closest("label").hidden = away || must;
  password.required = !password.closest("label").hidden;
  const button = gate.querySelector("[type=submit]"),
    key = $("#gateKey"),
    error = gate.querySelector(".err");
  button.hidden = away;
  button.textContent = caption;
  key.hidden = fresh || !canPasskey(me);
  $("#gateGuest").hidden = kind !== "login" || !me?.discord;
  key.lastChild.textContent = must ? "Passkey anlegen" : "Mit Passkey anmelden";
  key.onclick = async () => {
    error.textContent = "";
    if (must) return openSecond("key");
    key.disabled = true;
    try {
      await api("/passkey/enter", "POST", await usePasskey(await api("/passkey/start", "POST")));
      open(await api("/session"));
    } catch (e) {
      error.textContent = e.message;
    } finally {
      key.disabled = false;
    }
  };
  gate.onsubmit = async (e) => {
    e.preventDefault();
    error.textContent = "";
    if (must) return openSecond("on");
    if (fresh && password.value !== repeat.value) {
      error.textContent = "Die beiden Passwörter sind nicht gleich.";
      return;
    }
    if (short) {
      button.disabled = true;
      try {
        await api("/password", "PUT", { old: old.value, new: password.value });
        open(await api("/session"));
      } catch (e) {
        error.textContent = e.message;
      } finally {
        button.disabled = false;
      }
      return;
    }
    const data = { password: password.value };
    if (kind !== "reset") data.name = name.value;
    if (token) data.token = token;
    const asked = !$("#gateCode").hidden;
    if (asked) data.code = code.value;
    button.disabled = true;
    try {
      const answer = await api(path, "POST", data);
      if (answer?.second) return askCode(true);
      const session = await api("/session");
      if (session.signed_in) return open(session);
      // Nach einem neuen Passwort verlangt das Konto noch seinen Code.
      history.replaceState(null, "", "#home");
      gate.reset();
      me = session;
      showGate("login", null, "Dein neues Passwort gilt. Melde dich jetzt damit an.");
    } catch (e) {
      error.textContent = e.message;
      if (kind === "login") (asked ? code : password).select();
    } finally {
      button.disabled = false;
    }
  };
  document.body.classList.remove("boot");
  $("#gate").hidden = false;
  if (!away) (must ? (key.hidden ? button : key) : short ? old : kind === "reset" ? password : name).focus();
}
$("#gateForgot button").onclick = async (event) => {
  const button = event.target,
    { name } = gate.elements;
  if (!name.reportValidity()) return;
  button.disabled = true;
  try {
    await api("/forgot", "POST", { name: name.value });
    $("#gateForgot p").textContent =
      "Gibt es dieses Konto und eine bestätigte Adresse dazu, ist der Link unterwegs. Er gilt 30 Minuten. Schau auch im Spam-Ordner nach.";
    button.hidden = true;
  } catch (e) {
    gate.querySelector(".err").textContent = e.message;
    button.disabled = false;
  }
};
$("#gateGuest button").onclick = async (event) => {
  const button = event.currentTarget;
  button.disabled = true;
  try {
    location.href = (await api("/discord/start", "POST")).url;
  } catch (e) {
    gate.querySelector(".err").textContent = e.message;
    button.disabled = false;
  }
};
// Discord schickt den Browser mit einem Code zurück. Er gilt einmal und steht danach nicht mehr in der Adresse.
async function returnFromDiscord() {
  const query = new URLSearchParams(location.search),
    [code, state] = [query.get("code"), query.get("state")];
  if (!state) return;
  history.replaceState(null, "", "/#home");
  if (!code) return "Du hast die Anmeldung bei Discord abgebrochen.";
  try {
    await api("/discord/enter", "POST", { code, state }, 60000);
  } catch (e) {
    return e.message;
  }
}
let returned;
async function enter() {
  try {
    returned ??= (await returnFromDiscord()) || "";
    const state = await api("/session");
    const link = ticket();
    me = state;
    showLegal();
    if (link && link.kind !== "mail") showGate(link.kind, link.token);
    else if (state.signed_in) open(state);
    else if (link) showGate("login", null, "Melde dich an, um deine E-Mail-Adresse zu bestätigen.");
    else showGate(state.accounts ? "login" : state.local ? "first" : "away", null, returned);
  } catch (e) {
    $("#gate").hidden = false;
    $("#gateText").textContent = e.message + " Neuer Versuch in wenigen Sekunden.";
    for (const el of gate.querySelectorAll("label, button, details")) el.hidden = true;
    setTimeout(enter, 3000);
  }
}
async function leave(path) {
  try {
    await api(path, "POST");
    location.reload();
  } catch (e) {
    (login.open ? login : gate).querySelector(".err").textContent = e.message;
  }
}

// Fragt nach, ob noch dieselbe Person am Gerät sitzt. Mehrere Anfragen teilen sich eine Frage.
let proving;
function proveSelf() {
  proving ||= new Promise((done) => {
    const dialog = $("#proof"),
      form = $("#proofForm"),
      error = form.querySelector(".err"),
      submit = form.querySelector("[type=submit]"),
      key = $("#proofKey"),
      { user, password, code } = form.elements;
    let ok = false;
    form.reset();
    user.value = me?.name || "";
    error.textContent = "";
    $("#proofText").textContent =
      "Diese Änderung betrifft Konten oder Zugänge. Bestätige sie kurz, danach fragt das Dashboard 10 Minuten lang nicht mehr.";
    password.closest("label").hidden = false;
    $("#proofCode").hidden = true;
    code.required = false;
    key.hidden = true;
    if (canPasskey(me))
      api("/passkeys").then(
        (all) => (key.hidden = !all.length || !$("#proofCode").hidden),
        () => {},
      );
    async function run(action) {
      error.textContent = "";
      submit.disabled = key.disabled = true;
      try {
        await action();
      } catch (e) {
        error.textContent = e.message;
      } finally {
        submit.disabled = key.disabled = false;
      }
    }
    key.onclick = () =>
      run(async () => {
        await api("/confirm/passkey", "POST", await usePasskey(await api("/confirm/passkey")));
        ok = true;
        dialog.close();
      });
    form.onsubmit = (event) => {
      event.preventDefault();
      run(async () => {
        const data = { password: password.value };
        if (code.required) data.code = code.value;
        const answer = await fetchProof(data);
        if (answer === 202) {
          code.required = true;
          $("#proofCode").hidden = false;
          key.hidden = true;
          code.focus();
          return;
        }
        ok = true;
        dialog.close();
      });
    };
    dialog.onclose = () => {
      form.reset();
      done(ok);
    };
    dialog.showModal();
  }).finally(() => (proving = null));
  return proving;
}
// Hier zählt der Status: 202 heißt, dass noch der Code fehlt.
async function fetchProof(data) {
  let response;
  try {
    response = await fetch("/api/confirm", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(data),
      signal: AbortSignal.timeout(22000),
    });
  } catch {
    throw Error("Keine Antwort vom Server. Bitte prüfe die Verbindung.");
  }
  expired(response);
  if (!response.ok) throw Error((await response.json()).error);
  return response.status;
}

// Eigenes Konto
const accountError = $("#login .err");
function showOwn() {
  $("#ownName").value = $("#loginTitle").textContent = me.name;
  $("#ownFace").textContent = me.name.slice(0, 1).toUpperCase();
  $("#ownRole").textContent = me.admin ? "Admin" : me.bots ? "Bis zu " + countOf(me.bots, "eigener Bot", "eigene Bots") : "Sieht freigegebene Bots";
}
const accountParts = {
  self: showOwn,
  look: showLook,
  outside: showOutside,
  safety() {
    passwordForm.reset();
    passwordForm.elements.password.minLength = me.length;
    $("#passwordHint").textContent =
      `Mindestens ${me.length} Zeichen. Mehrere Wörter hintereinander sind gut zu merken und schwer zu erraten.`;
    passwordForm.elements.user.value = me.name;
    showKeys();
    showSecond();
  },
  seats: showSeats,
  contact: showContact,
  logins: () => showLogins(),
};
const chooseAccount = tabsOf(login, (name) => {
  accountError.textContent = "";
  $(".accountMain").scrollTop = 0;
  accountParts[name]();
});
$("#account").onclick = () => {
  if (me.guest) return leave("/logout");
  showOwn();
  chooseAccount("self");
  login.showModal();
};
$("#ownData").onclick = () =>
  own(async () => {
    const data = JSON.stringify(await api("/me"), null, 2);
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([data], { type: "application/json" }));
    link.download = "meine-daten.json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 10000);
  });
$("#ownEnd").onclick = () =>
  ask(
    "Dein Konto löschen?",
    "Du wirst überall abgemeldet und kannst dich nicht mehr anmelden. Bots, die nur dir gehören, verwalten danach die Admins. Das lässt sich nicht rückgängig machen.",
    "Konto löschen",
    () =>
      own(async () => {
        await api("/me", "DELETE");
        location.reload();
      }),
  );
// Führt eine Änderung am eigenen Konto aus und zeigt Fehler im Fenster.
async function own(action, done, again) {
  accountError.textContent = "";
  try {
    await action();
    if (done) message(done);
  } catch (e) {
    accountError.textContent = e.message;
  }
  if (again) await again();
}
async function showKeys() {
  const state = $("#keyState"),
    list = $("#keyList");
  $("#addKey").hidden = !canPasskey(me);
  let all;
  try {
    all = await api("/passkeys");
  } catch (e) {
    state.textContent = e.message;
    return;
  }
  state.textContent = canPasskey(me)
    ? "Damit meldest du dich mit Fingerabdruck, Gesicht oder PIN an. Ein Passkey lässt sich nicht erraten und nicht auf falschen Seiten eingeben."
    : "Passkeys gehen über deine eigene Domain mit HTTPS oder auf dem Gerät selbst unter http://localhost:9090.";
  $("#safeKeys").textContent = all.length ? all.length + " eingerichtet" : "Keine";
  $("#safeKeys").className = all.length ? "good" : "";
  list.replaceChildren(
    ...all.map((key) =>
      personRow(
        "key",
        key.name,
        [key.place, "seit " + dateOf(key.created), key.used ? "zuletzt " + momentOf(key.used) : "noch nicht benutzt"],
        [
          [
            "Entfernen",
            () =>
              ask(
                "Passkey „" + key.name + "“ entfernen?",
                "Damit kann sich dann niemand mehr anmelden. Lösche ihn danach auch auf dem Gerät.",
                "Entfernen",
                () => own(() => api("/passkeys/" + key.id, "DELETE"), "Passkey entfernt.", accountParts.safety),
              ),
            "trash",
          ],
        ],
      ),
    ),
  );
}
$("#addKey").onclick = () => openSecond("key");
async function showSeats() {
  let all;
  try {
    all = await api("/seats");
  } catch (e) {
    accountError.textContent = e.message;
    return;
  }
  $("#seatList").replaceChildren(
    ...all.map((seat) =>
      personRow(
        /iPhone|Android|iPad/.test(seat.device) ? "phone" : "server",
        seat.device,
        [
          seat.own && "Dieses Gerät",
          seat.latest && "IP-Adresse " + seat.latest,
          "angemeldet " + momentOf(seat.created) + (seat.address && seat.address !== seat.latest ? " von " + seat.address : ""),
          !seat.own && "zuletzt " + momentOf(seat.seen),
        ],
        seat.own ? [] : [["Abmelden", () => own(() => api("/seats/" + seat.id, "DELETE"), "Gerät abgemeldet.", showSeats)]],
      ),
    ),
  );
}

// Aufbau der Seite: wie kräftig, wie lange und womit sie beginnt. Gilt nur für das eigene Konto.
const lookForm = $("#lookForm");
// Ein Feld namens „length“ gäbe hier nur die Zahl der Felder.
function readLook() {
  const { strength, pace, start } = lookForm.elements;
  return { strength: Number(strength.value), length: Number(pace.value), start: start.value };
}
function describeLook() {
  const { strength, length } = readLook();
  $("#lookStrength").textContent = strength ? strength + " %" : "Aus";
  $("#lookLength").textContent = (length / 10).toLocaleString("de-DE", { minimumFractionDigits: 1 }) + " s";
  lookForm.elements.pace.disabled = !strength;
  $("#lookShow").disabled = !strength || calm.matches;
}
function showLook() {
  const look = lookOf(),
    { strength, pace, start } = lookForm.elements;
  strength.value = look.strength;
  pace.value = look.length;
  start.value = look.start;
  $("#lookCalm").hidden = !calm.matches;
  describeLook();
  showTheme();
}
function showTheme() {
  for (const el of $("#lookTheme").children) el.setAttribute("aria-pressed", el.dataset.themeChoice === document.documentElement.dataset.theme);
}
for (const el of $("#lookTheme").children)
  el.onclick = () => {
    if (el.dataset.themeChoice !== document.documentElement.dataset.theme) $("#theme").click();
    showTheme();
  };
function saveLook(look) {
  return own(async () => {
    await saveTaste("look", look);
    setEffect(lookOf());
  });
}
lookForm.oninput = describeLook;
lookForm.onchange = () => saveLook(readLook());
lookForm.onsubmit = (event) => event.preventDefault();
$("#lookUsual").onclick = async () => {
  await saveLook(usualLook);
  showLook();
};
// Das Fenster macht kurz Platz, sonst sähe man vom Aufbau nichts.
$("#lookShow").onclick = async () => {
  await saveLook(readLook());
  login.close();
  buildPage(() => {
    if (document.querySelector("dialog[open]")) return;
    chooseAccount("look");
    login.showModal();
    $("#lookShow").focus();
  });
};

// Das Dashboard als App. Der Browser meldet sich, wenn er es installieren kann.
let installer = null;
const asApp = matchMedia("(display-mode: standalone)");
function showApp() {
  const apple = /iPhone|iPad/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
  $("#appInstall").hidden = !installer;
  $("#appNote").textContent =
    asApp.matches || navigator.standalone
      ? "Du benutzt gerade die App."
      : installer
        ? "Mit eigenem Symbol und eigenem Fenster, auf dem Handy und am Computer."
        : !isSecureContext
          ? "Dafür muss das Dashboard über HTTPS laufen."
          : apple
            ? "Tippe in Safari auf „Teilen“ und dann auf „Zum Home-Bildschirm“."
            : "Wähle im Menü deines Browsers „Installieren“ oder „Zum Startbildschirm hinzufügen“. Nicht jeder Browser kann das.";
}
addEventListener("beforeinstallprompt", (event) => {
  event.preventDefault();
  installer = event;
  showApp();
});
addEventListener("appinstalled", () => {
  installer = null;
  showApp();
  message("Die App ist installiert.");
});
asApp.addEventListener("change", showApp);
$("#appInstall").onclick = async () => {
  const asked = installer;
  // Jede Anfrage geht nur einmal. Lehnt jemand ab, meldet sich der Browser später wieder.
  installer = null;
  await asked?.prompt();
  showApp();
};
showApp();

// Was Besucher ohne Anmeldung sehen, gezeigt in einem abgeschotteten Rahmen.
const outside = $("#outside");
const isLocal = (host) => ["127.0.0.1", "localhost", "[::1]"].includes(host);
async function showOutside() {
  const list = $("#outsideList");
  let all;
  try {
    all = await api("/outside");
  } catch (e) {
    accountError.textContent = e.message;
    return;
  }
  // Die Statusseite auf dem Server ist von einem anderen Gerät aus nur mit eigener Adresse zu erreichen.
  const reachable = !all.local || isLocal(location.hostname);
  $("#outsideNote").textContent = !reachable
    ? "Die Statusseite hat noch keine eigene Adresse. Von hier aus ist sie deshalb nicht zu erreichen, das geht nur auf dem Server selbst."
    : all.local
      ? "Noch ist das nur auf diesem Gerät zu sehen. Mit einer eigenen Adresse für die Statusseite steht es im Internet."
      : all.front
        ? "Das alles kann jeder im Internet sehen, auch ohne Konto. Unter " + all.status + "/ landest du im Dashboard, solange du angemeldet bist. Besucher sehen dort die Bots."
        : "Das alles kann jeder im Internet sehen, auch ohne Konto.";
  const page = (symbol, title, details, url) => {
    // Das Dashboard lässt sich nirgends einbetten, auch nicht in sich selbst.
    const frame = all.front ? [] : [["Ansehen", () => openOutside(title, url)]];
    return personRow(symbol, title, [details], reachable ? [...frame, ["In neuem Tab öffnen", () => openTab(url), "arrow"]] : []);
  };
  const inside = all.inside && !all.local;
  list.replaceChildren(
    page("pulse", "Statusseite", all.bots.length ? countOf(all.bots.length, "Bot", "Bots") + " öffentlich" : "Noch steht kein Bot darauf", all.status + "/"),
    ...all.bots.map((bot) => page("bot", bot.name, "Eigene Statusseite", all.bot + bot.id)),
    ...all.feeds.map((feed) => {
      const buttons = [["Ansehen", () => openFeed(feed)]];
      buttons.push(["Adresse kopieren", () => copyAddress(all.home + feed.path), "all"]);
      // Feeds gibt es nur an der eigenen Adresse der Statusseite.
      return personRow("feeds", feed.title, [inside ? "RSS-Feed, geht nur auf dem Server selbst" : "RSS-Feed"], buttons);
    }),
    ...(all.imprint ? [page("rules", "Impressum", "Öffentliche Seite", all.status + "/impressum")] : []),
    ...(all.privacy ? [page("privacy", "Datenschutz", "Öffentliche Seite", all.status + "/datenschutz")] : []),
  );
}
const openTab = (url) => window.open(url, "_blank", "noopener,noreferrer");
function openOutside(title, url) {
  const frame = document.createElement("iframe");
  frame.title = title + ", so wie Besucher sie sehen";
  frame.setAttribute("sandbox", "allow-scripts allow-same-origin allow-popups");
  frame.referrerPolicy = "no-referrer";
  frame.src = url;
  $("#outsideTitle").textContent = title;
  $("#outsideAddress").textContent = url;
  $("#outsideView").replaceChildren(frame);
  $("#outsideSize").hidden = false;
  outside.showModal();
  fitOutside();
}
// Einen Feed zeigen Browser nur als Quelltext, deshalb liest ihn das Dashboard vor.
async function openFeed(feed) {
  let found;
  try {
    found = await api("/outside/feeds/" + feed.id);
  } catch (e) {
    accountError.textContent = e.message;
    return;
  }
  $("#outsideTitle").textContent = found.title;
  $("#outsideAddress").textContent = "So zeigt ein Feed-Leser die Beiträge.";
  $("#outsideView").replaceChildren(feedList(found.posts));
  $("#outsideSize").hidden = true;
  outside.showModal();
}
function feedList(posts) {
  const box = document.createElement("div");
  box.className = "posts";
  box.append(
    ...posts.map((post) => {
      const item = document.createElement("article"),
        title = document.createElement(post.link ? "a" : "strong"),
        time = document.createElement("time"),
        text = document.createElement("p");
      title.textContent = post.title;
      // Der Server lässt nur http und https zu.
      if (post.link) Object.assign(title, { href: post.link, target: "_blank", rel: "noopener noreferrer" });
      time.textContent = momentOf(post.at);
      text.textContent = post.text;
      item.append(title, time, text);
      return item;
    }),
  );
  if (!posts.length) box.textContent = "Noch kein Beitrag.";
  return box;
}
async function copyAddress(text) {
  try {
    await navigator.clipboard.writeText(text);
    message("Adresse kopiert.");
  } catch {
    message("Kopieren ging nicht. Die Adresse ist: " + text);
  }
}
for (const button of document.querySelectorAll("#outsideSize button"))
  button.onclick = () => {
    outside.dataset.size = button.dataset.size;
    fitOutside();
    for (const other of document.querySelectorAll("#outsideSize button")) other.setAttribute("aria-pressed", other === button);
  };
// Passt ein Gerät nicht ins Fenster, wird es verkleinert gezeigt, die Seite sieht trotzdem seine echte Breite.
const outsideSizes = { phone: [390, 844], tablet: [820, 1180] };
function fitOutside() {
  const view = $("#outsideView"),
    frame = view.querySelector("iframe"),
    size = outsideSizes[outside.dataset.size];
  if (!frame) return;
  if (!size) return Object.assign(frame.style, { width: "", height: "", transform: "", margin: "" });
  const room = [view.clientWidth - 32, view.clientHeight - 32],
    k = Math.min(1, room[0] / size[0], room[1] / size[1]);
  Object.assign(frame.style, { width: size[0] + "px", height: size[1] + "px", transform: `scale(${k})` });
  frame.style.margin = `0 ${size[0] * (k - 1)}px ${size[1] * (k - 1)}px 0`;
}
new ResizeObserver(fitOutside).observe($("#outsideView"));
outside.onclose = () => $("#outsideView").replaceChildren();

const contactForm = $("#contactForm");
async function showContact() {
  let state;
  try {
    state = await api("/contact");
  } catch (e) {
    accountError.textContent = e.message;
    return;
  }
  const { mail, pending, alerts, possible } = state;
  $("#contactState").textContent = !possible
    ? "Dieses Dashboard kann noch keine Mails verschicken. Ein Admin richtet das unter „Verwaltung“ ein."
    : pending
      ? "Wir haben einen Link an " + pending + " geschickt. Öffne ihn, damit die Adresse gilt."
      : mail
        ? "Hierhin gehen Warnungen, wenn sich an deinem Konto etwas ändert, und Links für ein neues Passwort."
        : "Mit einer Adresse bekommst du Warnungen, wenn sich an deinem Konto etwas ändert, und kannst ein vergessenes Passwort selbst ersetzen.";
  contactForm.elements.mail.value = pending || mail || "";
  contactForm.querySelector(".nameLine").hidden = !possible;
  $("#contactAlerts").checked = alerts;
  $("#contactAlerts").closest("label").hidden = !mail || !possible;
  $("#contactOff").hidden = !mail && !pending;
}
contactForm.onsubmit = async (event) => {
  event.preventDefault();
  const button = contactForm.querySelector("[type=submit]");
  button.disabled = true;
  await own(
    () => api("/contact", "PUT", { mail: contactForm.elements.mail.value.trim() }),
    "Wir schicken dir einen Link zum Bestätigen.",
    showContact,
  );
  button.disabled = false;
};
$("#contactAlerts").onchange = (event) =>
  own(() => api("/contact/alerts", "PUT", { on: event.target.checked }), "Gespeichert.", showContact);
$("#contactOff").onclick = () =>
  ask(
    "E-Mail-Adresse entfernen?",
    "Du bekommst dann keine Warnungen mehr und kannst ein vergessenes Passwort nicht selbst ersetzen.",
    "Entfernen",
    () => own(() => api("/contact", "DELETE"), "Adresse entfernt.", showContact),
  );
async function confirmAddress(token) {
  try {
    await api("/contact/confirm", "POST", { token });
    message("Deine E-Mail-Adresse ist bestätigt.");
  } catch (e) {
    message(e.message);
  }
}

// Zwei-Faktor-Anmeldung und Passkeys einrichten
const secondForm = $("#secondForm");
const secondApi = (path, method, data) => api("/second" + path, method, data);
async function showSecond() {
  const buttons = $("#secondButtons");
  buttons.replaceChildren();
  $("#secondState").textContent = "";
  let state;
  try {
    state = await secondApi("");
  } catch (e) {
    $("#secondState").textContent = e.message;
    return;
  }
  $("#safeSecond").textContent = state.active ? "Eingeschaltet" : "Aus";
  $("#safeSecond").className = state.active ? "good" : "";
  $("#secondState").textContent = state.active
    ? "Eingeschaltet. Du hast noch " + countOf(state.spares, "Ersatzcode", "Ersatzcodes") + "."
    : "Zum Passwort brauchst du dann zusätzlich einen Code von deinem Handy. Ein erratenes oder gestohlenes Passwort reicht damit nicht mehr.";
  const all = state.active
    ? [["Neue Ersatzcodes", "spares"], ...(state.required ? [] : [["Ausschalten", "off"]])]
    : [["Einrichten", "on"]];
  for (const [caption, mode] of all) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "outline";
    button.textContent = caption;
    button.onclick = () => openSecond(mode);
    buttons.append(button);
  }
}
const secondModes = {
  key: ["Passkey hinzufügen", "Dein Gerät fragt gleich nach Fingerabdruck, Gesicht oder PIN. Der Name hilft dir, den Passkey später wiederzuerkennen.", "Weiter"],
  on: ["Zwei-Faktor einrichten", "Du brauchst eine Authenticator-App auf deinem Handy, zum Beispiel Aegis, Google Authenticator oder die Passwörter-App vom iPhone.", "Weiter"],
  off: ["Zwei-Faktor ausschalten", "Danach reicht zum Anmelden wieder das Passwort allein. Der Code kommt aus deiner App oder ist ein Ersatzcode.", "Ausschalten"],
  spares: ["Neue Ersatzcodes", "Die bisherigen gelten danach nicht mehr. Der Code kommt aus deiner App oder ist ein Ersatzcode.", "Erstellen"],
};
// Zeigt genau die Teile, die ein Schritt braucht.
function secondStep(text, caption, { name, password, setup, code, spares }) {
  $("#secondText").textContent = text;
  secondForm.querySelector("[type=submit]").textContent = caption;
  $("#secondName").hidden = !name;
  secondForm.elements.name.required = !!name;
  $("#secondPassword").hidden = !password;
  secondForm.elements.password.required = !!password;
  $("#secondSetup").hidden = !setup;
  $("#secondCode").hidden = !code;
  secondForm.elements.code.required = !!code;
  $("#spares").hidden = $("#copySpares").hidden = !spares;
  secondForm.querySelector(".outline.close").hidden = !!spares;
}
function openSecond(mode) {
  const { user, name, password, code } = secondForm.elements;
  const error = secondForm.querySelector(".err");
  const button = secondForm.querySelector("[type=submit]");
  const [title, text, caption] = secondModes[mode];
  const isKey = mode === "key";
  let step = "password";
  secondForm.reset();
  error.textContent = "";
  $("#secondTitle").textContent = title;
  user.value = me?.name || "";
  name.value = isKey ? deviceName() : "";
  secondStep(text, caption, { name: isKey, password: !isKey, code: !isKey && mode !== "on" });
  function showSpares(list) {
    step = "done";
    $("#spares").replaceChildren(
      ...list.map((spare) => {
        const item = document.createElement("code");
        item.textContent = spare;
        return item;
      }),
    );
    secondStep(
      "Bewahre diese Ersatzcodes gut auf, am besten nicht nur auf dem Handy. Jeder gilt einmal, falls dein Gerät weg ist. Sie werden nicht wieder angezeigt.",
      "Ich habe sie gespeichert",
      { spares: true },
    );
  }
  secondForm.onsubmit = async (event) => {
    event.preventDefault();
    if (step === "done") return $("#second").close();
    error.textContent = "";
    button.disabled = true;
    try {
      if (isKey) {
        const { spares } = await makePasskey(name.value);
        if (spares.length) return showSpares(spares);
        $("#second").close();
        message("Passkey angelegt. Du kannst dich jetzt damit anmelden.");
      } else if (mode === "on" && step === "password") {
        const setup = await secondApi("", "POST", { password: password.value });
        $("#secondSetup path").setAttribute("d", setup.qr);
        $("#secondKey").textContent = setup.secret;
        $("#secondOpen").href = setup.uri;
        step = "code";
        secondStep("Scanne diesen Code mit deiner App. Sie zeigt dann sechs Ziffern, die alle 30 Sekunden wechseln. Gib sie hier ein.", "Einschalten", { setup: true, code: true });
        code.focus();
      } else if (mode === "on") {
        const { spares } = await secondApi("", "PUT", { code: code.value });
        if (spares.length) return showSpares(spares);
        $("#second").close();
        message("Zwei-Faktor-Anmeldung eingeschaltet.");
      } else {
        const answer = await secondApi("/" + mode, "POST", { password: password.value, code: code.value });
        if (answer) return showSpares(answer.spares);
        $("#second").close();
        message("Zwei-Faktor-Anmeldung ausgeschaltet.");
      }
    } catch (e) {
      error.textContent = e.message;
      if (!isKey && (step === "code" || mode !== "on")) code.select();
    } finally {
      button.disabled = false;
    }
  };
  $("#second").showModal();
}
$("#copySpares").onclick = async () => {
  const all = [...$("#spares").children].map((item) => item.textContent).join("\n");
  try {
    await navigator.clipboard.writeText(all);
    message("Ersatzcodes kopiert.");
  } catch {
    secondForm.querySelector(".err").textContent = "Kopieren ging nicht. Markiere die Codes und kopiere sie mit Strg+C.";
  }
};
$("#second").onclose = () => {
  $("#spares").replaceChildren();
  $("#secondKey").textContent = "";
  $("#secondSetup path").removeAttribute("d");
  $("#secondOpen").removeAttribute("href");
  secondForm.reset();
  if (document.body.classList.contains("locked")) enter();
  else if (login.open) accountParts.safety();
};
$("#ownName").onkeydown = (event) => {
  if (event.key !== "Enter") return;
  event.preventDefault();
  $("#saveName").click();
};
$("#saveName").onclick = () => {
  const name = $("#ownName").value.trim();
  own(async () => {
    await api("/name", "PUT", { name });
    me.name = name;
    showOwn();
  }, "Du meldest dich ab jetzt mit „" + name + "“ an.");
};
$("#signOut").onclick = () => leave("/logout");
$("#signOutAll").onclick = () => leave("/logout-all");
passwordForm.onsubmit = async (e) => {
  e.preventDefault();
  const { old, password, repeat } = passwordForm.elements;
  const button = passwordForm.querySelector(".primary");
  accountError.textContent = "";
  if (password.value !== repeat.value) {
    accountError.textContent = "Die beiden neuen Passwörter sind nicht gleich.";
    return;
  }
  button.disabled = true;
  await own(async () => {
    await api("/password", "PUT", { old: old.value, new: password.value });
    login.close();
    message("Passwort geändert, andere Geräte sind abgemeldet. Prüfe unter „Anmeldung“ auch deine Passkeys.");
  });
  button.disabled = false;
};

// Jedes Feld steht mit seiner Erklärung zusammen, damit die Spalten nichts auseinanderreißen.
for (const label of document.querySelectorAll("#people form > label, #doorForm .when label:not(.check)")) {
  const box = document.createElement("div");
  box.className = "field";
  label.before(box);
  let next = label.nextElementSibling ?? box.nextElementSibling;
  box.append(label);
  while ((next = box.nextElementSibling)?.tagName === "SMALL") box.append(next);
}

// Verwaltung. Was jemand nicht darf, zeigt die Seite gar nicht erst, geprüft wird auf dem Server.
const people = $("#people");
const adminError = people.querySelector(".err");
let users = [],
  groups = [],
  // Besitz und Freigaben je Konto. Der Server schickt nur, was dieses Konto sehen darf.
  userShares = {},
  secondForAll = false,
  ownId,
  mailReady = false,
  adminTab = "";
const adminParts = {
  accounts: { allowed: () => me.users, load: loadUsers },
  groups: { allowed: () => me.users, load: loadUsers },
  invites: { allowed: () => me.users, load: loadUsers },
  rules: { allowed: () => me.admin, load: loadUsers },
  mailer: { allowed: () => me.admin, load: loadMailer },
  discord: { allowed: () => me.admin, load: loadDiscord },
  door: { allowed: () => me.admin, load: loadDoor },
  offsite: { allowed: () => me.admin, load: loadOffsite },
  feeds: { allowed: () => me.admin, load: loadFeeds },
  legal: { allowed: () => me.admin, load: loadLegal },
  watchers: { allowed: () => me.admin, load: loadWatchers },
  safety: { allowed: () => me.admin, load: loadSafety },
  entries: { allowed: () => me.history, load: loadHistory },
};
async function reloadAdmin() {
  try {
    await adminParts[adminTab].load();
    adminError.textContent = "";
  } catch (e) {
    adminError.textContent = e.message;
  }
}
const chooseAdmin = tabsOf(people, (name) => {
  adminTab = name;
  reloadAdmin();
});
function openAdmin() {
  for (const button of people.querySelectorAll("[role=tab]")) button.hidden = !adminParts[button.dataset.tab].allowed();
  for (const button of people.querySelectorAll("#addGroup")) button.hidden = !me.admin;
  const first = Object.keys(adminParts).find((name) => adminParts[name].allowed());
  chooseAdmin(adminTab && adminParts[adminTab].allowed() ? adminTab : first);
}
async function act(action, done) {
  try {
    await action();
    if (done) message(done);
  } catch (e) {
    message(e.message);
  }
  await reloadAdmin();
}
async function loadUsers() {
  const data = await api("/users");
  users = data.users;
  groups = data.groups;
  userShares = data.shares || {};
  secondForAll = !!data.limits.second;
  ownId = data.me;
  mailReady = data.mail;
  person.elements.bots.max = me.admin ? data.most_bots : me.bots;
  $("#groupForm").elements.bots.max = data.most_bots;
  const filter = $("#userFilter"),
    chosen = filter.value;
  filter.replaceChildren(
    new Option("Alle Konten", ""),
    new Option("Admins", "admin"),
    new Option("Gesperrt", "off"),
    new Option("Ohne zweiten Faktor", "weak"),
    ...groups.map((group) => new Option("Gruppe " + group.name, group.id)),
  );
  filter.value = chosen;
  if (filter.selectedIndex < 0) filter.value = "";
  drawUsers();
  drawGroups();
  drawInvites(data.invites);
  if (adminTab === "rules") {
    const { second, idle, inactive, leaked, least: fewest, load } = $("#rulesForm").elements;
    fewest.value = data.limits.length;
    load.checked = data.limits.load;
    second.checked = data.limits.second;
    leaked.checked = data.limits.leaked;
    idle.value = data.limits.idle;
    inactive.value = data.limits.inactive;
  }
}
const groupNames = (ids) => groups.filter((group) => ids.includes(group.id)).map((group) => group.name);
const isOver = (user) => !!user.expires && user.expires * 1000 <= Date.now();
$("#userQuery").oninput = drawUsers;
$("#userFilter").onchange = drawUsers;
function drawUsers() {
  const wanted = $("#userQuery").value.toLowerCase().trim(),
    filter = $("#userFilter").value;
  const fits = {
    "": () => true,
    admin: (user) => user.admin,
    off: (user) => user.disabled || isOver(user),
    weak: (user) => !user.second,
  };
  const found = users.filter(
    (user) =>
      (fits[filter] || (() => user.groups.includes(filter)))(user) &&
      (user.name + " " + (user.mail || "")).toLowerCase().includes(wanted),
  );
  $("#userCount").textContent = found.length === users.length ? countOf(users.length, "Konto", "Konten") : `${found.length} von ${users.length} Konten`;
  $("#userList").replaceChildren(...portion("users", found, 100, userRow, drawUsers));
  if (!found.length) $("#userList").replaceChildren(emptyBox("search", "Keine Treffer", "Ändere den Suchbegriff oder den Filter."));
}
// Eine Gruppe zum Verwalten vergeben nur Admins, fremde Gruppen auch.
function mayGive(id) {
  const own = users.find((other) => other.id === ownId)?.groups || [];
  return me.admin || (own.includes(id) && !groups.find((group) => group.id === id)?.users);
}
function userRow(user) {
  const own = user.id === ownId;
  const details = [
    own && "Du",
    user.disabled && "Gesperrt",
    user.expires && (isOver(user) ? "Abgelaufen am " : "Läuft ab am ") + dateOf(user.expires),
    user.locked && "Wartet auf ein neues Passwort",
    user.admin ? "Admin" : groupNames(user.groups).join(", ") || "Ohne Gruppe",
    user.admin
      ? user.own && countOf(user.own, "eigener Bot", "eigene Bots")
      : (user.own || user.bots) && `${user.own} von ${user.bots} eigenen Bots`,
    user.shared && countOf(user.shared, "Freigabe", "Freigaben"),
    user.second ? "Zweiter Faktor an" : "Nur Passwort",
    user.mail,
    user.seen && "zuletzt " + dateOf(user.seen),
  ];
  const buttons = [];
  if (me.admin || (!own && !user.admin && user.groups.every(mayGive))) buttons.push(["Bearbeiten", () => editPerson(user)]);
  buttons.push(["Wirksame Rechte", () => showAccess(user), "shield"]);
  if (me.admin && !own) buttons.push(["Konto löschen", () => removeUser(user), "trash"]);
  const row = personRow("user", user.name, details, buttons);
  row.classList.toggle("off", user.disabled || isOver(user));
  return row;
}
function drawInvites(all) {
  const rows = all.map((invite) =>
    personRow(
      "mail",
      invite.mail || (invite.admin ? "Einladung als Admin" : "Einladung"),
      [
        invite.mail && invite.admin && "als Admin",
        groupNames(invite.groups).join(", "),
        !invite.admin && countOf(invite.bots, "eigener Bot", "eigene Bots"),
        "gilt bis " + momentOf(invite.expires),
        invite.uses > 1 && "noch " + invite.uses + " Plätze",
        invite.lasts && "Konto bleibt " + countOf(invite.lasts / 86400, "Tag", "Tage"),
        invite.by && "von " + invite.by,
      ],
      [["Zurückziehen", () => act(() => api("/invites/" + invite.id, "DELETE"), "Einladung zurückgezogen.")]],
    ),
  );
  if (!rows.length) rows.push(emptyBox("mail", "Keine offenen Einladungen", "Wer eine annimmt, erscheint unter „Konten“."));
  $("#inviteList").replaceChildren(...rows);
}
async function loadHistory() {
  const entries = await api("/history");
  $("#history").replaceChildren(
    ...entries.map((entry) => {
      const line = document.createElement("div"),
        stamp = document.createElement("time"),
        who = document.createElement("strong"),
        what = document.createElement("span"),
        source = document.createElement("small");
      stamp.textContent = momentOf(entry.at);
      who.textContent = entry.who;
      what.textContent = [entry.bot, entry.what].filter(Boolean).join(" · ");
      source.textContent = entry.source && "von " + entry.source;
      line.append(stamp, who, what, source);
      return line;
    }),
  );
  if (!entries.length) $("#history").replaceChildren(emptyBox("logs", "Noch keine Änderungen", "Sobald jemand etwas an Bots oder Konten ändert, steht es hier."));
}

// Ein Wert, den der Server nur einmal verrät.
function showLink({ title, text, name = "Link", value, hint, local }) {
  $("#linkTitle").textContent = title;
  $("#linkText").textContent = text;
  $("#linkName").textContent = name;
  $("#linkValue").value = value;
  $("#linkHint").textContent = hint || "Er wird nicht wieder angezeigt. Wer ihn hat, kann ihn benutzen.";
  $("#linkLocal").hidden = !local;
  $("#link").showModal();
  $("#linkValue").select();
}
$("#link").onclose = () => ($("#linkValue").value = "");
async function copy(input) {
  input.select();
  try {
    await navigator.clipboard.writeText(input.value);
    message("Kopiert.");
  } catch {
    message("Kopieren ging nicht. Der Text ist markiert, kopiere ihn mit Strg+C.");
  }
}
$("#copyLink").onclick = () => copy($("#linkValue"));

function renewPassword(user) {
  ask(
    "Neues Passwort für " + user.name + "?",
    "Das bisherige Passwort und alle Passkeys gelten dann sofort nicht mehr und alle Geräte dieses Kontos werden abgemeldet.",
    "Link erstellen",
    () =>
      act(async () => {
        const { link, local } = await api("/users/" + user.id + "/password", "POST");
        $("#person").close();
        showLink({
          title: "Link für " + user.name,
          text: "Schicke diesen Link an " + user.name + ". Er gilt 24 Stunden.",
          value: link,
          local,
        });
      }),
  );
}
function dropSecond(user) {
  ask(
    "Zweiten Faktor von " + user.name + " entfernen?",
    "Das hilft, wenn Gerät und Ersatzcodes weg sind, und löscht auch alle Passkeys. Vergewissere dich vorher, dass wirklich " +
      user.name +
      " danach fragt. Bis zum neuen Einrichten reicht dort das Passwort allein.",
    "Entfernen",
    () =>
      act(async () => {
        await api("/users/" + user.id + "/second", "DELETE");
        $("#person").close();
      }, "Zweiter Faktor entfernt."),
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
    () => act(() => api("/users/" + user.id, "DELETE"), "Konto gelöscht."),
  );
}

// Was ein Konto wirklich darf, mit den Gruppen und jedem Bot. `chosen` ist die Auswahl im Formular.
function accessFor(user, chosen) {
  const { admin, limit, ids, disabled, expires } = chosen || { admin: user.admin, limit: user.bots, ids: user.groups, disabled: user.disabled, expires: user.expires },
    shares = (user && userShares[user.id]) || {},
    mine = users.find((other) => other.id === ownId)?.groups || [];
  const access = accessOf({
    admin,
    limit,
    shares,
    groups: groups.filter((group) => ids.includes(group.id)),
    known: (group) => me.admin || mine.includes(group.id),
  });
  const special = admin || access.users || access.history;
  const blocks = [
    disabled && "Das Konto ist gesperrt. Nichts davon geht, bis es jemand entsperrt.",
    expires && expires * 1000 <= Date.now() && "Das Konto ist abgelaufen. Nichts davon geht, bis es jemand verlängert.",
    user?.locked && "Das Konto wartet auf ein neues Passwort. Bis dahin kann sich niemand damit anmelden.",
    user &&
      !user.second &&
      (secondForAll || special) &&
      "Der zweite Faktor fehlt. " + (secondForAll ? "Bis er eingerichtet ist, geht nichts davon." : "Von außen geht nichts davon, bis er eingerichtet ist."),
  ].filter(Boolean);
  // Ein Admin darf ohnehin alles, dann fehlt in der Ansicht nichts.
  const hidden = user && !admin ? user.own + user.shared - Object.keys(shares).length : 0;
  return { short: accessShort(access, hidden), list: accessList(access, { nameOf: nameOfBot, own: user?.own, hidden, blocks }) };
}
const accessDialog = make("dialog"),
  accessTitle = make("h2");
accessDialog.id = "access";
accessTitle.id = "accessTitle";
accessDialog.setAttribute("aria-labelledby", accessTitle.id);
document.body.append(accessDialog);
function showAccess(user) {
  const close = button("x", "", () => accessDialog.close(), "icon close");
  close.setAttribute("aria-label", "Schließen");
  accessTitle.textContent = "Rechte von " + user.name;
  accessDialog.replaceChildren(
    make("div", "heading", accessTitle, close),
    make("p", "", "Das gilt gerade, zusammengerechnet aus Rolle, Gruppen und Freigaben."),
    accessFor(user).list,
  );
  accessDialog.showModal();
  accessDialog.scrollTop = 0;
}

const person = $("#personForm");
// Dieselbe Ansicht im Formular. Sie folgt der Auswahl schon vor dem Speichern.
const personAccess = make("details", "accessBox");
person.querySelector(".err").before(personAccess);
let personUser;
function drawAccess() {
  const { role, bots, expires, disabled } = person.elements,
    admin = role.value === "admin",
    same = expires.value === dayOf(personUser?.expires);
  const { short, list } = accessFor(personUser, {
    admin,
    limit: Number(bots.value) || 0,
    ids: admin ? [] : new FormData(person).getAll("group"),
    disabled: !!personUser && disabled.checked,
    expires: !personUser || !expires.value ? null : same ? personUser.expires : Math.floor(new Date(expires.value + "T23:59:59") / 1000),
  });
  personAccess.replaceChildren(make("summary", "", personUser ? "Wirksame Rechte mit dieser Auswahl" : "Was die Person damit darf", make("small", "", short)), list);
}
for (const kind of ["input", "change"]) person.addEventListener(kind, drawAccess);
function showRole() {
  const admin = person.elements.role.value === "admin";
  $("#roleHint").textContent = admin
    ? "Sieht und verwaltet alle Bots, Tokens und Konten. Gib das nur Leuten, denen du ganz vertraust."
    : "Sieht nur eigene und freigegebene Bots.";
  $("#personRights").hidden = admin;
}
person.elements.role.onchange = showRole;
// Der Tag, an dem ein Konto zuletzt gilt, in der Zeitzone des Browsers.
function dayOf(at) {
  if (!at) return "";
  const day = new Date(at * 1000);
  day.setMinutes(day.getMinutes() - day.getTimezoneOffset());
  return day.toISOString().slice(0, 10);
}
// Ohne Konto: neue Einladung.
function editPerson(user) {
  const { role, bots, hours, uses, days, mail, expires, disabled } = person.elements;
  person.reset();
  $("#personTitle").textContent = user ? user.name : "Jemanden einladen";
  $("#personText").textContent = user
    ? "Die Änderung gilt sofort. Bereits angelegte Bots bleiben."
    : "Name und Passwort wählt die Person selbst.";
  person.querySelector(".err").textContent = "";
  $("#personInvite").hidden = !!user;
  $("#personState").hidden = !user;
  $("#personMail").hidden = !mailReady;
  uses.required = !user;
  const offered = groups.filter((group) => mayGive(group.id));
  $("#personGroups").hidden = !offered.length;
  $("#personGroups div").replaceChildren(
    ...offered.map((group) => {
      const label = tick("group", group.name, !!user?.groups.includes(group.id), group.id);
      if (group.note) label.title = group.note;
      return label;
    }),
  );
  role.closest("label").hidden = !me.admin;
  role.value = user?.admin ? "admin" : "user";
  bots.value = user ? (user.admin ? 0 : user.bots) : Math.min(1, bots.max);
  hours.value = "168";
  uses.value = 1;
  expires.value = dayOf(user?.expires);
  expires.min = dayOf(Date.now() / 1000);
  if (user && isOver(user)) expires.min = expires.value;
  disabled.checked = !!user?.disabled;
  const more = [];
  if (user && me.admin && user.id !== ownId) {
    more.push(["Neues Passwort", () => renewPassword(user)]);
    if (user.second) more.push(["Zweiten Faktor entfernen", () => dropSecond(user)]);
  }
  $("#personMore").replaceChildren(
    ...more.map(([caption, action]) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "outline";
      button.textContent = caption;
      button.onclick = action;
      return button;
    }),
  );
  const button = person.querySelector("[type=submit]");
  const caption = () => (button.textContent = user ? "Speichern" : mail.value ? "Einladung schicken" : "Link erstellen");
  mail.oninput = caption;
  caption();
  showRole();
  personUser = user;
  personAccess.open = false;
  drawAccess();
  person.onsubmit = async (event) => {
    event.preventDefault();
    const admin = role.value === "admin";
    const data = { admin, bots: admin ? 0 : Number(bots.value), groups: admin ? [] : new FormData(person).getAll("group") };
    if (user) {
      data.disabled = disabled.checked;
      const same = expires.value === dayOf(user.expires);
      data.expires = !expires.value ? null : same ? user.expires : Math.floor(new Date(expires.value + "T23:59:59") / 1000);
    } else {
      data.hours = Number(hours.value);
      data.uses = Number(uses.value);
      data.days = Number(days.value) || null;
      data.mail = mail.value.trim() || null;
    }
    button.disabled = true;
    try {
      const answer = await (user ? api("/users/" + user.id, "PUT", data) : api("/invites", "POST", data, 60000));
      $("#person").close();
      if (user) message("Gespeichert.");
      else if (answer.mailed) message("Die Einladung ist unterwegs an " + data.mail + ".");
      else
        showLink({
          title: "Einladung",
          text: "Schicke diesen Link weiter. Er gilt bis " + momentOf(Date.now() / 1000 + data.hours * 3600) + ".",
          value: answer.link,
          local: answer.local,
          hint: (data.uses > 1 ? "Er gilt für " + data.uses + " Leute" : "Er gilt einmal") + " und wird nicht wieder angezeigt. Wer ihn hat, kann ihn benutzen.",
        });
      await reloadAdmin();
    } catch (e) {
      person.querySelector(".err").textContent = e.message;
    } finally {
      button.disabled = false;
    }
  };
  $("#person").showModal();
  $("#person").scrollTop = 0;
}
for (const button of document.querySelectorAll(".invite")) button.onclick = () => editPerson();

// Gruppen
const groupForm = $("#groupForm");
const groupPlans = [
  ["Zuschauer", { note: "Sehen alle Bots, ändern nichts.", all: "view" }],
  ["Betreuer", { note: "Starten, stoppen und einstellen aller Bots.", all: "edit" }],
  ["Bot-Bauer", { note: "Legen eigene Bots an.", bots: 5 }],
  ["Benutzerverwaltung", { note: "Laden Leute ein und verwalten Konten.", users: true, history: true }],
];
const nameOfBot = (id) => bots.find((bot) => bot.id === id)?.name || "Gelöschter Bot";
function drawGroups() {
  const rows = groups.map((group) => {
    const { "*": all, ...some } = group.rights,
      single = Object.keys(some).length;
    return personRow(
      "welcome",
      group.name,
      [
        group.note,
        countOf(group.members, "Mitglied", "Mitglieder"),
        all && "Alle Bots: " + levels[all],
        single && countOf(single, "einzelner Bot", "einzelne Bots"),
        group.bots && countOf(group.bots, "eigener Bot", "eigene Bots"),
        group.users && "verwaltet Konten",
        group.history && "sieht den Verlauf",
      ],
      me.admin
        ? [
            ["Bearbeiten", () => editGroup(group)],
            [
              "Gruppe löschen",
              () =>
                ask(
                  "Gruppe „" + group.name + "“ löschen?",
                  "Die Mitglieder behalten ihr Konto, verlieren aber sofort die Rechte aus dieser Gruppe.",
                  "Löschen",
                  () => act(() => api("/groups/" + group.id, "DELETE"), "Gruppe gelöscht."),
                ),
              "trash",
            ],
          ]
        : [],
    );
  });
  if (!rows.length) rows.push(emptyBox("welcome", "Noch keine Gruppen", "Mit einer Gruppe gibst du mehreren Leuten auf einmal dieselben Rechte."));
  $("#groupList").replaceChildren(...rows);
}
function editGroup(group) {
  const { name, note, all, bots: most, users: manages, history: sees } = groupForm.elements;
  const error = groupForm.querySelector(".err");
  let rights = {};
  const options = () => [new Option(levels.view, "view"), new Option(levels.edit, "edit")];
  function drawRights() {
    $("#groupRights").replaceChildren(
      ...Object.entries(rights).map(([bot, level]) => {
        const line = document.createElement("div"),
          title = document.createElement("strong"),
          select = document.createElement("select"),
          remove = document.createElement("button");
        line.className = "line";
        title.textContent = nameOfBot(bot);
        select.append(...options());
        select.value = level;
        select.setAttribute("aria-label", "Recht für " + title.textContent);
        select.onchange = () => (rights[bot] = select.value);
        remove.type = "button";
        remove.className = "icon";
        remove.innerHTML = icon("trash", 17);
        remove.setAttribute("aria-label", title.textContent + " entfernen");
        remove.onclick = () => {
          delete rights[bot];
          drawRights();
        };
        line.append(title, select, remove);
        return line;
      }),
    );
    const left = bots.filter((bot) => !(bot.id in rights));
    $("#groupBot").replaceChildren(...left.map((bot) => new Option(bot.name, bot.id)));
    $("#groupBot").closest(".line").hidden = !left.length;
  }
  function fill(values) {
    const { "*": every = "", ...some } = values.rights || {};
    name.value = values.name || "";
    note.value = values.note || "";
    all.value = values.all || every;
    most.value = values.bots || 0;
    manages.checked = !!values.users;
    sees.checked = !!values.history;
    rights = { ...some };
    drawRights();
  }
  all.replaceChildren(new Option("Kein Zugriff", ""), ...options());
  error.textContent = "";
  $("#groupTitle").textContent = group ? "Gruppe bearbeiten" : "Neue Gruppe";
  $("#groupPlans").hidden = !!group;
  $("#groupPlans").replaceChildren(
    ...groupPlans.map(([title, values]) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "outline";
      button.textContent = title;
      button.onclick = () => fill({ name: title, ...values });
      return button;
    }),
  );
  fill(group || {});
  $("#groupAdd").onclick = () => {
    rights[$("#groupBot").value] = "view";
    drawRights();
  };
  groupForm.onsubmit = async (event) => {
    event.preventDefault();
    const button = groupForm.querySelector("[type=submit]");
    const data = {
      name: name.value.trim(),
      note: note.value.trim(),
      bots: Number(most.value),
      users: manages.checked,
      history: sees.checked,
      rights: { ...rights, ...(all.value && { "*": all.value }) },
    };
    // Freigaben für inzwischen gelöschte Bots fallen dabei weg.
    for (const bot of Object.keys(data.rights)) if (bot !== "*" && !bots.some((b) => b.id === bot)) delete data.rights[bot];
    button.disabled = true;
    error.textContent = "";
    try {
      await (group ? api("/groups/" + group.id, "PUT", data) : api("/groups", "POST", data));
      $("#group").close();
      message("Gruppe gespeichert.");
      await reloadAdmin();
    } catch (e) {
      error.textContent = e.message;
    } finally {
      button.disabled = false;
    }
  };
  $("#group").showModal();
  $("#group").scrollTop = 0;
}
$("#addGroup").onclick = () => editGroup();

// Regeln, Mailserver und Schlüssel für die Überwachung
$("#rulesForm").onsubmit = (event) => {
  event.preventDefault();
  const { second, idle, inactive, leaked, least: fewest, load } = event.target.elements;
  const data = {
    second: second.checked,
    idle: Number(idle.value),
    inactive: Number(inactive.value),
    leaked: leaked.checked,
    length: Number(fewest.value),
    load: load.checked,
  };
  act(async () => {
    await api("/limits", "PUT", data);
    me.length = data.length;
  }, "Gespeichert.");
};

// Eigene RSS-Feeds. Die Beiträge schreibt ein Admin, Störungen kommen auf Wunsch von selbst dazu.
const feedForm = $("#feedForm"),
  postForm = $("#postForm");
let feeds = [],
  feedStart = "",
  openFeedId = "",
  feedId,
  postId;
function drawFeeds(data) {
  feeds = data.feeds;
  feedStart = data.start;
  $("#feedNote").textContent = data.local
    ? "Noch sind die Feeds nur auf dem Server selbst abrufbar. Sobald die Statusseite eine eigene Adresse hat, kann sie jeder abonnieren."
    : "Wer die Adresse kennt, kann einen Feed abonnieren, auch wenn er nicht auf der Statusseite steht.";
  const list = $("#feedList");
  if (!feeds.length) {
    list.replaceChildren(emptyBox("feeds", "Noch kein Feed", "Lege einen an, zum Beispiel für Neuigkeiten oder Störungen."));
    return;
  }
  list.replaceChildren(
    ...feeds.map((feed) => {
      const box = document.createElement("div"),
        address = feedStart + feed.slug + ".xml";
      box.className = "feedBox";
      const row = personRow(
        "feeds",
        feed.title,
        [
          countOf(feed.posts.length, "Beitrag", "Beiträge"),
          feed.incidents && "mit Störungen und Ausfällen",
          feed.shown ? "auf der Statusseite" : "nicht verlinkt",
        ],
        [
          ["Beitrag schreiben", () => editPost(feed)],
          ["Adresse kopieren", () => copyAddress(address), "all"],
          ["Bearbeiten", () => editFeed(feed), "sliders"],
          [
            "Löschen",
            () =>
              ask(
                "Feed „" + feed.title + "“ löschen?",
                "Alle Beiträge darin sind dann weg, und wer ihn abonniert hat, bekommt nichts Neues mehr.",
                "Löschen",
                () => act(() => api("/feeds/" + feed.id, "DELETE"), "Feed gelöscht."),
              ),
            "trash",
          ],
        ],
      );
      const link = document.createElement("code");
      link.textContent = address;
      row.querySelector(".info").append(link);
      box.append(row);
      if (feed.posts.length) {
        const posts = document.createElement("details"),
          caption = document.createElement("summary");
        caption.textContent = "Beiträge";
        posts.open = openFeedId === feed.id;
        posts.ontoggle = () => {
          if (posts.open) openFeedId = feed.id;
          else if (openFeedId === feed.id) openFeedId = "";
        };
        posts.append(
          caption,
          ...feed.posts.map((post) =>
            personRow("logs", post.title, [momentOf(post.at)], [
              ["Bearbeiten", () => editPost(feed, post), "sliders"],
              [
                "Löschen",
                () =>
                  ask("Beitrag „" + post.title + "“ löschen?", "Wer ihn schon geladen hat, sieht ihn weiter.", "Löschen", () =>
                    act(() => api("/feeds/" + feed.id + "/posts/" + post.id, "DELETE"), "Beitrag gelöscht."),
                  ),
                "trash",
              ],
            ]),
          ),
        );
        box.append(posts);
      }
      return box;
    }),
  );
}
async function loadFeeds() {
  drawFeeds(await api("/feeds"));
}
function editFeed(feed) {
  feedId = feed?.id;
  feedForm.reset();
  feedForm.querySelector(".err").textContent = "";
  $("#feedTitle").textContent = feed ? "Feed bearbeiten" : "Neuer Feed";
  const { title, slug, about, link, shown, incidents } = feedForm.elements;
  title.value = feed?.title || "";
  slug.value = feed?.slug || "";
  about.value = feed?.about || "";
  link.value = feed?.link || "";
  shown.checked = feed?.shown ?? true;
  incidents.checked = feed?.incidents ?? false;
  slug.dataset.own = feed ? "1" : "";
  showSlug();
  $("#feed").showModal();
}
const showSlug = () => ($("#feedAddress").textContent = feedStart + (feedForm.elements.slug.value || "name") + ".xml");
// Aus dem Titel wird ein Vorschlag für die Adresse, bis jemand sie selbst ändert.
feedForm.elements.title.oninput = (event) => {
  const { slug } = feedForm.elements;
  if (slug.dataset.own) return;
  const letters = { ä: "ae", ö: "oe", ü: "ue", ß: "ss" };
  slug.value = event.target.value
    .toLowerCase()
    .replace(/[äöüß]/g, (letter) => letters[letter])
    .replace(/[^a-z0-9]+/g, "-")
    .slice(0, 40)
    .replace(/^-+|-+$/g, "");
  showSlug();
};
feedForm.elements.slug.oninput = (event) => {
  event.target.dataset.own = "1";
  showSlug();
};
async function sendForm(form, action, done) {
  const button = form.querySelector("[type=submit]"),
    error = form.querySelector(".err");
  error.textContent = "";
  button.disabled = true;
  try {
    drawFeeds(await action());
    form.closest("dialog").close();
    message(done);
  } catch (e) {
    error.textContent = e.message;
  } finally {
    button.disabled = false;
  }
}
feedForm.onsubmit = (event) => {
  event.preventDefault();
  const { title, slug, about, link, shown, incidents } = feedForm.elements;
  const data = {
    title: title.value,
    slug: slug.value,
    about: about.value,
    link: link.value,
    shown: shown.checked,
    incidents: incidents.checked,
  };
  sendForm(feedForm, () => api("/feeds" + (feedId ? "/" + feedId : ""), feedId ? "PUT" : "POST", data), "Feed gespeichert.");
};
$("#newFeed").onclick = () => editFeed();
function editPost(feed, post) {
  feedId = feed.id;
  postId = post?.id;
  postForm.reset();
  postForm.querySelector(".err").textContent = "";
  $("#postTitle").textContent = post ? "Beitrag bearbeiten" : "Beitrag für „" + feed.title + "“";
  for (const key of ["title", "text", "link"]) postForm.elements[key].value = post?.[key] || "";
  $("#post").showModal();
}
postForm.onsubmit = (event) => {
  event.preventDefault();
  const { title, text, link } = postForm.elements;
  const path = "/feeds/" + feedId + "/posts" + (postId ? "/" + postId : "");
  openFeedId = feedId;
  sendForm(
    postForm,
    () => api(path, postId ? "PUT" : "POST", { title: title.value, text: text.value, link: link.value }),
    postId ? "Beitrag gespeichert." : "Beitrag veröffentlicht.",
  );
};
const mailerForm = $("#mailerForm");
const mailPorts = { tls: 465, starttls: 587, none: 25 };
mailerForm.elements.security.onchange = (event) => (mailerForm.elements.port.value = mailPorts[event.target.value]);
async function loadMailer() {
  const [saved, contact] = await Promise.all([api("/mailer"), api("/contact")]);
  const { host, port, security, user, password, sender, to } = mailerForm.elements;
  mailerForm.reset();
  $("#mailerState").textContent = saved
    ? "Eingerichtet. Mails gehen über " + saved.host + " hinaus."
    : "Noch nicht eingerichtet, es geht keine Mail hinaus.";
  $("#mailerOff").hidden = !saved;
  password.placeholder = saved?.password ? "Unverändert" : "";
  to.value = contact.mail || "";
  if (!saved) return;
  host.value = saved.host;
  port.value = saved.port;
  security.value = saved.security;
  user.value = saved.user;
  sender.value = saved.sender;
}
mailerForm.onsubmit = async (event) => {
  event.preventDefault();
  const { host, port, security, user, password, sender, to } = mailerForm.elements;
  const button = mailerForm.querySelector("[type=submit]"),
    caption = button.textContent;
  const data = {
    host: host.value.trim(),
    port: Number(port.value),
    security: security.value,
    user: user.value.trim(),
    sender: sender.value.trim(),
    to: to.value.trim(),
  };
  // Ohne Benutzername meldet sich das Dashboard nicht an. Leer heißt sonst: das gespeicherte behalten.
  if (password.value) data.password = password.value;
  button.disabled = true;
  button.textContent = "Schickt den Testbrief …";
  adminError.textContent = "";
  try {
    await api("/mailer", "PUT", data, 90000);
    message("Gespeichert. Der Testbrief ist unterwegs an " + data.to + ".");
    await loadMailer();
  } catch (e) {
    adminError.textContent = e.message;
    adminError.scrollIntoView({ block: "center" });
  } finally {
    button.disabled = false;
    button.textContent = caption;
  }
};
$("#mailerOff").onclick = () =>
  ask(
    "Mailserver entfernen?",
    "Danach verschickt das Dashboard keine Einladungen, Links und Warnungen mehr. Die Adressen der Konten bleiben.",
    "Entfernen",
    () => act(() => api("/mailer", "DELETE"), "Mailserver entfernt."),
  );
// Anmeldung mit Discord für alle, die einen Server verwalten
const discordForm = $("#discordForm");
async function loadDiscord() {
  const { application, redirect } = await api("/discord");
  const { client, secret, second } = discordForm.elements;
  discordForm.reset();
  $("#discordHome").textContent = redirect;
  $("#discordState").textContent = application
    ? "Eingeschaltet. Auf der Anmeldeseite steht „Mit Discord anmelden“."
    : "Noch nicht eingerichtet.";
  $("#discordOff").hidden = !application;
  secret.placeholder = application ? "Unverändert" : "";
  secret.required = !application;
  if (!application) return;
  client.value = application.client;
  second.checked = application.second;
}
discordForm.onsubmit = async (event) => {
  event.preventDefault();
  const { client, secret, second } = discordForm.elements,
    button = discordForm.querySelector("[type=submit]");
  const data = { client: client.value.trim(), second: second.checked };
  if (secret.value) data.secret = secret.value;
  button.disabled = true;
  adminError.textContent = "";
  try {
    await api("/discord", "PUT", data, 60000);
    message("Gespeichert. Gib jetzt unter „Freigeben“ die Bots dafür frei.");
    await loadDiscord();
  } catch (e) {
    adminError.textContent = e.message;
  } finally {
    button.disabled = false;
  }
};
$("#discordOff").onclick = () =>
  ask(
    "Anmeldung mit Discord ausschalten?",
    "Alle, die mit ihrem Discord-Konto angemeldet sind, werden sofort abgemeldet. Die Einstellungen ihrer Server bleiben.",
    "Ausschalten",
    () => act(() => api("/discord", "DELETE"), "Anmeldung mit Discord ausgeschaltet."),
  );
// Zugang von außen und Zertifikat
const doorForm = $("#doorForm");
function showDoorMode() {
  const mode = doorForm.elements.mode.value;
  for (const part of doorForm.querySelectorAll(".when")) part.hidden = !part.dataset.for.split(" ").includes(mode);
  doorForm.elements.address.required = mode !== "off";
}
function drawDoor(saved) {
  const { mode, address, status, port, redirect, strict } = doorForm.elements,
    state = $("#doorState"),
    box = $("#doorCertificate"),
    found = saved.certificate;
  doorForm.reset();
  mode.value = saved.mode;
  address.value = saved.address;
  status.value = saved.status;
  port.value = saved.port;
  redirect.checked = saved.redirect;
  strict.checked = saved.strict;
  address.disabled = saved.fixed;
  status.disabled = saved.fixed_status;
  doorForm.querySelector("[value=off]").disabled = saved.fixed;
  $("#doorFiles").hidden = saved.files;
  $("#doorForget").hidden = !found || saved.files;
  const link = make("a", "", "https://" + saved.address);
  link.href = "https://" + saved.address;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  state.className = "doorState " + (saved.problem ? "bad" : saved.mode === "off" ? "" : "good");
  state.replaceChildren(
    ...(saved.problem
      ? ["Der Zugang geht gerade nicht: " + saved.problem]
      : saved.mode === "off"
        ? ["Das Dashboard ist nur auf diesem Server erreichbar."]
        : ["Eingeschaltet unter ", link, saved.fixed ? ". Die Adresse steht in der Konfiguration des Servers." : "."]),
  );
  box.hidden = !found;
  if (found) {
    const days = Math.floor((found.until - Date.now() / 1000) / 86400),
      facts = make("dl");
    for (const [name, value] of [
      ["Gültig bis", new Date(found.until * 1000).toLocaleDateString("de-DE", { dateStyle: "long" })],
      ["Noch", days < 1 ? "weniger als einen Tag" : days === 1 ? "1 Tag" : days + " Tage"],
      ["Herkunft", saved.files ? "Dateien auf dem Server" : "Hier hochgeladen"],
      ["SHA-256", found.print],
    ])
      facts.append(make("dt", "", name), make("dd", name === "SHA-256" ? "print" : "", value));
    const notes = [
      days < 14 && "Es läuft bald ab. Lade rechtzeitig ein neues hoch, der Wechsel geht ohne Neustart.",
      found.own && "Es ist selbst ausgestellt. Browser warnen Besucher davor.",
      found.lonely && "Vermutlich fehlt das Zwischenzertifikat. Manche Geräte trauen der Seite dann nicht. Nimm die Datei mit der ganzen Kette.",
    ].filter(Boolean);
    box.classList.toggle("warn", notes.length > 0);
    box.replaceChildren(make("b", "", "Zertifikat"), facts, ...notes.map((text) => make("p", "", text)));
  }
  showDoorMode();
}
async function loadDoor() {
  drawDoor(await api("/door"));
}
doorForm.addEventListener("change", (event) => event.target.name === "mode" && showDoorMode());
doorForm.onsubmit = async (event) => {
  event.preventDefault();
  const { mode, address, status, port, redirect, strict, chain, key } = doorForm.elements,
    button = doorForm.querySelector("[type=submit]");
  adminError.textContent = "";
  button.disabled = true;
  try {
    const data = {
      mode: mode.value,
      address: address.value.trim(),
      status: status.value.trim(),
      port: Number(port.value) || 443,
      redirect: redirect.checked,
      strict: strict.checked,
    };
    if (data.mode === "own")
      for (const [name, field] of [["chain", chain], ["key", key]]) {
        const file = field.files[0];
        if (!file) continue;
        if (file.size > 65536) throw new Error("„" + file.name + "“ ist zu groß für ein Zertifikat.");
        data[name] = await file.text();
      }
    drawDoor(await api("/door", "PUT", data));
    message(data.mode === "off" ? "Der Zugang von außen ist aus." : "Gespeichert.");
  } catch (e) {
    adminError.textContent = e.message;
    adminError.scrollIntoView({ block: "center" });
  } finally {
    button.disabled = false;
  }
};
$("#doorForget").onclick = () =>
  ask(
    "Zertifikat löschen?",
    "Zertifikat und Schlüssel verschwinden von diesem Server. Läuft der Zugang darüber, ist das Dashboard danach nur noch auf dem Server selbst erreichbar.",
    "Löschen",
    () => act(() => api("/door", "DELETE"), "Zertifikat gelöscht."),
  );
// Verschlüsselte Sicherung an einem zweiten Ort
const offsiteForm = $("#offsiteForm");
async function loadOffsite() {
  const saved = await api("/offsite");
  const { url, user, password } = offsiteForm.elements;
  offsiteForm.reset();
  $("#offsiteState").textContent = !saved.on
    ? "Noch nicht eingerichtet, die Sicherungen liegen nur auf diesem Server." +
      (saved.folder ? " Der Ordner auf dem Server ist schon festgelegt, die Adresse kann leer bleiben." : "")
    : (saved.done ? "Eingerichtet. Zuletzt gesichert " + momentOf(saved.done) + "." : "Eingerichtet.") +
      (saved.error ? " Der letzte Versuch ging schief: " + saved.error : "");
  $("#offsiteOff").hidden = $("#offsiteNow").hidden = !saved.on;
  password.placeholder = saved.password ? "Unverändert" : "";
  url.required = !saved.folder;
  url.value = saved.url;
  user.value = saved.user;
}
offsiteForm.onsubmit = async (event) => {
  event.preventDefault();
  const { url, user, password } = offsiteForm.elements,
    button = offsiteForm.querySelector("[type=submit]"),
    caption = button.textContent;
  const data = { url: url.value.trim(), user: user.value.trim() };
  if (password.value) data.password = password.value;
  button.disabled = true;
  button.textContent = "Sichert zur Probe …";
  adminError.textContent = "";
  try {
    const { key } = await api("/offsite", "PUT", data, 600000);
    message("Gespeichert. Die erste Sicherung liegt am zweiten Ort.");
    if (key)
      showLink({
        title: "Schlüssel für die Sicherung",
        text: "Schreib ihn auf oder leg ihn in deinen Passwortmanager, nicht auf diesen Server. Ohne ihn lässt sich keine Sicherung zurückholen.",
        name: "Wiederherstellungsschlüssel",
        value: key,
        hint: "Er wird nicht wieder angezeigt. Wer ihn und eine Sicherung hat, kann alles darin lesen.",
      });
    await loadOffsite();
  } catch (e) {
    adminError.textContent = e.message;
    adminError.scrollIntoView({ block: "center" });
  } finally {
    button.disabled = false;
    button.textContent = caption;
  }
};
$("#offsiteNow").onclick = async (event) => {
  const button = event.target;
  button.disabled = true;
  await act(() => api("/offsite/run", "POST", undefined, 600000), "Gesichert.");
  button.disabled = false;
};
$("#offsiteOff").onclick = () =>
  ask(
    "Sicherung am zweiten Ort ausschalten?",
    "Die Dateien, die schon dort liegen, bleiben. Richtest du die Sicherung später neu ein, bekommst du einen neuen Schlüssel.",
    "Ausschalten",
    () => act(() => api("/offsite", "DELETE"), "Sicherung am zweiten Ort ausgeschaltet."),
  );
// Impressum und Datenschutzerklärung
const legalForm = $("#legalForm");
async function loadLegal() {
  const texts = await api("/legal");
  legalForm.elements.imprint.value = texts.imprint;
  legalForm.elements.privacy.value = texts.privacy;
  $("#legalDraft").open = !texts.imprint && !texts.privacy;
}
legalForm.onsubmit = async (event) => {
  event.preventDefault();
  const button = legalForm.querySelector("[type=submit]");
  const { imprint, privacy } = legalForm.elements;
  button.disabled = true;
  adminError.textContent = "";
  try {
    await api("/legal", "PUT", { imprint: imprint.value, privacy: privacy.value });
    me.legal = { imprint: !!imprint.value.trim(), privacy: !!privacy.value.trim() };
    showLegal();
    message("Gespeichert.");
  } catch (e) {
    adminError.textContent = e.message;
    adminError.scrollIntoView({ block: "center" });
  } finally {
    button.disabled = false;
  }
};
$("#makeDraft").onclick = () => {
  const { imprint, privacy } = legalForm.elements;
  const make = async () => {
    adminError.textContent = "";
    try {
      const texts = await api("/legal/draft", "POST", {
        name: $("#draftOwner").value,
        address: $("#draftAddress").value,
        mail: $("#draftMail").value,
        phone: $("#draftPhone").value,
        host: $("#draftHost").value,
      });
      imprint.value = texts.imprint;
      privacy.value = texts.privacy;
      $("#legalDraft").open = false;
      message("Entwurf eingesetzt. Lies ihn durch und speichere ihn dann.");
    } catch (e) {
      adminError.textContent = e.message;
      adminError.scrollIntoView({ block: "center" });
    }
  };
  if (!imprint.value.trim() && !privacy.value.trim()) return make();
  ask("Texte durch den Entwurf ersetzen?", "Was gerade in den beiden Feldern steht, geht dabei verloren.", "Ersetzen", make);
};
// Version & Updates: was hier läuft, was sich geändert hat und wie man aktualisiert.
function showFresh(version) {
  me.newer = version;
  const link = $("#versionLink"),
    mark = link.querySelector(".fresh");
  link.hidden = !!me.guest;
  link.querySelector("span").textContent = "Version " + me.version;
  link.title = version ? "Version " + version + " ist erschienen" : "Version " + me.version;
  mark.hidden = !version;
}
const writtenDay = (day) => day.split("-").reverse().join(".");
const releases = "https://github.com/Der-Felix/Discord-Bot-Management-Interface/releases";
function changeList(items) {
  return make(
    "ul",
    "changeList",
    ...items.map((item) => {
      const [, text] = item.match(/^Sicherheit: (.+)$/) || [];
      if (!text) return make("li", "", item);
      return make("li", "", make("b", "", "Sicherheit"), " " + text[0].toUpperCase() + text.slice(1));
    }),
  );
}
// Die Schritte passen zu der Art, wie das Programm hier läuft.
function updateSteps({ setup, file, latest }) {
  const get = releases + "/download/v" + latest + "/",
    code = (...lines) => {
      const text = lines.join("\n");
      return make("div", "command", make("pre", "", text), button("rules", "Kopieren", () => copyText(text)));
    },
    steps = {
      docker: [
        ["Führe das auf dem Server im Ordner mit der Datei „compose.yaml“ aus:", code("docker compose pull", "docker compose up --detach")],
        ["Lade danach diese Seite neu."],
      ],
      service: [
        [
          "Führe das auf dem Server aus. Es lädt die neue Version, prüft ihre Prüfsumme und tauscht sie aus:",
          code(
            "curl -fLO " + get + file,
            "curl -fLO " + get + "SHA256SUMS",
            "sha256sum --check --ignore-missing SHA256SUMS && tar -xzf " + file + " && sudo discord-bmi/install.sh",
          ),
        ],
        ["Lade danach diese Seite neu."],
      ],
    }[setup] || [
      ["Lade die Datei „" + file + "“ herunter und entpacke sie."],
      ["Beende das Programm. Deine Bots sind so lange offline."],
      ["Ersetze das alte Programm im selben Ordner durch das neue und starte es wieder."],
    ];
  return make("ol", "updateSteps", ...steps.map((parts) => make("li", "", ...parts)));
}
function outLink(text, href, kind = "outline") {
  return Object.assign(make("a", kind, text), { href, target: "_blank", rel: "noopener noreferrer" });
}
let versionRun = 0;
async function showVersion() {
  const run = ++versionRun,
    error = $("#versionPage .err");
  let all;
  try {
    all = await api("/version");
    error.textContent = "";
  } catch (e) {
    if (run === versionRun) error.textContent = e.message;
    return;
  }
  if (run !== versionRun) return;
  const { own, release, changes } = all,
    newer = release?.link ? release.latest : null;
  if (release) showFresh(release.on ? newer : null);
  const state = make("div", "versionNow" + (newer ? " newer" : ""));
  state.innerHTML = icon(newer ? "arrow" : "check", 22);
  state.append(
    make(
      "div",
      "",
      make("h3", "", newer ? "Version " + newer + " ist da" : "Version " + own),
      make(
        "p",
        "",
        newer
          ? "Hier läuft " + own + (release.day ? ", die neue ist vom " + writtenDay(release.day) : "") + "."
          : !release
            ? "Diese Version läuft hier." + (me.admin ? "" : " Um Updates kümmert sich ein Admin.")
            : release.checked
              ? "Du bist auf dem neuesten Stand. Zuletzt nachgesehen: " + momentOf(release.checked) + "."
              : "Noch nicht nachgesehen, ob es eine neuere gibt.",
      ),
    ),
  );
  const parts = [state];
  if (release) {
    const look = button("search", "Jetzt nachsehen", async () => {
      look.disabled = true;
      try {
        await api("/safety", "POST", undefined, 30000);
        message("Nachgesehen.");
      } catch (e) {
        message(e.message);
      }
      showVersion();
    });
    state.append(look);
    const daily = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch", checked: release.on });
    daily.onchange = async () => {
      try {
        await api("/safety", "PUT", { on: daily.checked });
        message(daily.checked ? "Der Server sieht jeden Tag nach." : "Der Server sieht nicht mehr nach.");
      } catch (e) {
        message(e.message);
      }
      showVersion();
    };
    state.append(
      make(
        "label",
        "daily",
        daily,
        make(
          "span",
          "",
          "Jeden Tag nach einer neuen Version sehen",
          make("small", "", "Der Server fragt dafür GitHub. GitHub sieht dabei nur seine IP-Adresse. Installiert wird nichts von selbst."),
        ),
      ),
    );
  }
  if (newer) {
    const news = release.news.length
      ? release.news.flatMap(({ version, items }) => [...(release.news.length > 1 ? [make("h4", "", "Version " + version)] : []), changeList(items)])
      : [make("p", "hint", "Die Änderungen ließen sich nicht laden. Du findest sie auf GitHub.")];
    parts.push(
      make(
        "div",
        "versionPair",
        panel("Das ist neu", outLink("Auf GitHub ansehen ↗", release.link), make("div", "publicPart", ...news)),
        panel(
          "So aktualisierst du",
          null,
          make(
            "div",
            "publicPart",
            updateSteps(release),
            make("p", "hint", "Bots, Konten und Einstellungen bleiben erhalten. Baut die neue Version die Datenbank um, legt sie vorher selbst eine Kopie an."),
          ),
        ),
      ),
    );
  }
  parts.push(
    panel(
      "Bisherige Versionen",
      outLink("Alle Downloads ↗", releases),
      make(
        "div",
        "versionList",
        ...changes.map(({ version, day, items }, n) => {
          const head = make("summary", "", make("strong", "", version));
          if (version === own) head.append(make("span", "chip", "läuft hier"));
          head.append(make("small", "", [day && writtenDay(day), countOf(items.length, "Änderung", "Änderungen")].filter(Boolean).join(" · ")));
          const box = make("details", "foldable", head, changeList(items));
          box.open = !n && !newer;
          return box;
        }),
      ),
    ),
  );
  $("#versionBody").replaceChildren(...parts);
}
// System: was vor dem Betrieb im Internet noch fehlt.
const safetyHelp = {
  door: "HTTPS öffnen",
  accounts: "Konten öffnen",
  offsite: "Sicherung öffnen",
  mailer: "E-Mail öffnen",
  legal: "Rechtliches öffnen",
  discord: "Discord öffnen",
  entries: "Verlauf öffnen",
};
async function loadSafety() {
  // Zeigt seine Fehler selbst, der Sicherheitscheck wartet nicht darauf.
  loadCenter();
  const { release, checks } = await api("/safety", "GET", undefined, 60000);
  const newer = release?.link ? release.latest : null;
  if (release) showFresh(release.on ? newer : null);
  $("#releaseTitle").textContent = newer ? "Version " + newer + " ist erschienen" : "Version " + me.version;
  $("#releaseText").textContent = newer ? "Hier läuft " + me.version + "." : release?.checked ? "Es ist keine neuere bekannt. Zuletzt nachgesehen: " + momentOf(release.checked) + "." : "";
  const open = checks.filter((check) => check.state !== "good").length;
  $("#safetyList").replaceChildren(
    make("p", "result", !open ? "Alles in Ordnung." : countOf(open, "Punkt ist", "Punkte sind") + " noch offen."),
    ...checks.map((check) => {
      const row = finding({ ...check, help: null }, {});
      const label = safetyHelp[check.help];
      if (label) row.append(button("", label, () => chooseAdmin(check.help)));
      return row;
    }),
  );
}
async function loadWatchers() {
  const all = await api("/watchers");
  const rows = all.map((watcher) =>
    personRow(
      "pulse",
      watcher.name,
      ["seit " + dateOf(watcher.created), watcher.used ? "zuletzt abgefragt " + momentOf(watcher.used) : "noch nicht benutzt"],
      [
        [
          "Schlüssel löschen",
          () =>
            ask(
              "Schlüssel „" + watcher.name + "“ löschen?",
              "Checkmk bekommt damit ab sofort keine Daten mehr.",
              "Löschen",
              () => act(() => api("/watchers/" + watcher.id, "DELETE"), "Schlüssel gelöscht."),
            ),
          "trash",
        ],
      ],
    ),
  );
  if (!rows.length) rows.push(emptyBox("pulse", "Noch keine Überwachung", "Lege einen Schlüssel an und trag ihn auf dem überwachten Gerät ein."));
  $("#watcherList").replaceChildren(...rows);
}
$("#addWatcher").onclick = () =>
  act(async () => {
    const { length } = $("#watcherList").querySelectorAll(".row");
    const { token } = await api("/watchers", "POST", { name: "Checkmk" + (length ? " " + (length + 1) : "") });
    showLink({
      title: "Schlüssel für Checkmk",
      text: "Trag ihn in die Datei discord_bmi.cfg ein: unter Linux in /etc/check_mk, unter Windows in C:\\ProgramData\\checkmk\\agent\\config.",
      name: "Schlüssel",
      value: token,
      hint: "Er wird nicht wieder angezeigt. Damit lässt sich nur der Zustand der Bots lesen.",
    });
  });
enter();
