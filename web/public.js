"use strict";
// Alles, was Besucher ohne Konto sehen: welche Bots öffentlich sind und womit die Adresse beginnt.
const fronts = {
  login: ["Anmeldung", "Besucher sehen nur das Feld zum Anmelden.", "key"],
  about: ["Nur der Name", "Besucher sehen, welches Programm hier läuft, und einen Knopf zum Anmelden. Mehr nicht.", "box"],
  bots: ["Öffentliche Bots", "Besucher sehen die Bots von dieser Seite und öffnen sie mit einem Klick.", "bot"],
};
let publicRun = 0,
  publicSeen = "";
const publicKey = () => connected + "|" + bots.map((bot) => bot.id + bot.name + bot.avatar).join("|");
// Die Bots kommen beim Laden etwas später an, und neue können jederzeit dazukommen.
function renewPublic() {
  if (!$("#publicPage").hidden && publicSeen !== publicKey()) showPublic();
}
async function showPublic() {
  publicSeen = publicKey();
  const run = ++publicRun,
    body = $("#publicBody"),
    error = $("#publicPage .err");
  error.textContent = "";
  let all, front;
  try {
    [all, front] = await Promise.all([api("/outside"), me.admin ? api("/front") : null]);
  } catch (e) {
    if (run === publicRun) error.textContent = e.message;
    return;
  }
  if (run !== publicRun) return;
  body.replaceChildren(publicLink(all), publicBots(all), ...(front ? [publicFront(front.front)] : []));
}
function publicLink(all) {
  const reachable = !all.local || isLocal(location.hostname),
    address = Object.assign(document.createElement("input"), { readOnly: true, value: all.status + "/" }),
    line = make("div", "line", address, button("all", "Kopieren", () => copy(address)));
  address.setAttribute("aria-label", "Adresse der Statusseite");
  // Das Dashboard lässt sich nirgends einbetten, auch nicht in sich selbst.
  if (all.front) line.append(button("arrow", "In neuem Tab öffnen", () => openTab(all.status + "/"), "primary"));
  else if (reachable) line.append(button("arrow", "Ansehen", () => openOutside("Statusseite", all.status + "/"), "primary"));
  return panel(
    "Adresse",
    null,
    make(
      "div",
      "publicPart",
      line,
      make(
        "p",
        "hint",
        all.local
          ? "Diese Adresse geht nur auf dem Gerät, auf dem das Programm läuft." +
              (me.admin
                ? " Hat das Dashboard schon eine eigene Domain, stell unten die Startseite auf „Öffentliche Bots“. Eine eigene Adresse trägst du unter „Verwaltung“ → „HTTPS“ ein."
                : "")
          : all.front
            ? "Diese Seite kann jeder im Internet öffnen, auch ohne Konto. Wer angemeldet ist, landet dort im Dashboard. Wie Besucher sie sehen, zeigt dir ein privates Fenster."
            : "Diese Seite kann jeder im Internet öffnen, auch ohne Konto.",
      ),
    ),
  );
}
function publicBots(all) {
  const shown = new Set(all.bots.map((bot) => bot.id)),
    list = make("div", "publicList");
  for (const bot of bots) {
    const owns = may(bot, "owner"),
      on = shown.has(bot.id),
      box = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch", checked: on, disabled: !owns }),
      face = make("span", "publicFace"),
      row = make("div", "publicRow");
    box.setAttribute("aria-label", bot.name + " öffentlich zeigen");
    box.onchange = async () => {
      box.disabled = true;
      try {
        await request("/" + bot.id + "/uptime/public", "PUT", { shown: box.checked });
        message(bot.name + (box.checked ? " steht jetzt auf der Statusseite." : " steht nicht mehr auf der Statusseite."));
      } catch (e) {
        message(e.message);
      }
      showPublic();
    };
    face.innerHTML = icon("bot", 22);
    if (bot.avatar) showPicture(face, bot.avatar, 22);
    row.append(
      make("label", "", box, face, make("span", "", make("strong", "", bot.name), make("small", "", !owns ? "Das entscheidet, wem der Bot gehört" : on ? "Für alle sichtbar" : "Nicht öffentlich"))),
    );
    if (on && owns) row.append(button("sliders", "Was Besucher sehen", () => openUptime(bot)));
    list.append(row);
  }
  if (!bots.length) list.append(connected === undefined ? skeleton("Bots werden geladen …") : make("p", "hint", connected ? "Noch gibt es keinen Bot." : "Keine Verbindung zum Server."));
  return panel("Welche Bots stehen darauf?", null, list);
}
function publicFront(now) {
  const list = make("div", "fronts");
  list.setAttribute("role", "radiogroup");
  list.setAttribute("aria-label", "Startseite");
  for (const [key, [name, text, symbol]] of Object.entries(fronts)) {
    const box = Object.assign(document.createElement("input"), { type: "radio", name: "front", value: key, checked: key === now });
    box.onchange = async () => {
      try {
        await api("/front", "PUT", { front: key });
        message("Startseite geändert: " + name);
      } catch (e) {
        message(e.message);
      }
      showPublic();
    };
    const face = make("span", "publicFace");
    face.innerHTML = icon(symbol, 22);
    list.append(make("label", "front", box, face, make("strong", "", name), make("small", "", text)));
  }
  return panel(
    "Startseite",
    null,
    make(
      "div",
      "publicPart",
      make("p", "hint", "Was Besucher sehen, wenn sie die Adresse dieses Dashboards öffnen. Wer angemeldet ist, landet immer direkt im Dashboard. Die Anmeldung bleibt unter " + location.host + "/anmelden."),
      list,
    ),
  );
}
$("#uptime").addEventListener("close", () => $("#publicPage").hidden || showPublic());
