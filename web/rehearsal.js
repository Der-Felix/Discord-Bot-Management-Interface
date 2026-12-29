"use strict";
// Vorschauen, die nichts auslösen: ein Ablauf aus dem Baukasten zur Probe und die wirksamen
// Rechte eines Kontos. Beides rechnet nur im Browser, diese Datei schickt keine Anfragen.

// Platzhalter wie `Values::fill` in src/discord/custom/message.rs: ein Durchgang, Zufall
// darf ineinander stecken, Unbekanntes bleibt stehen.
function fillLike(template, values, depth = 5) {
  const closing = (text) => {
    let open = 0;
    for (let i = 0; i < text.length; i++) {
      if (text[i] === "{") open++;
      else if (text[i] === "}" && !--open) return i;
    }
    return -1;
  };
  const parts = (text) => {
    const all = [""];
    let open = 0;
    for (const letter of text) {
      if (letter === "{") open++;
      if (letter === "}") open--;
      if (letter === "|" && !open) all.push("");
      else all[all.length - 1] += letter;
    }
    return all;
  };
  const get = (inner) => {
    const random = inner.match(/^(?:zufall|random):([^]*)$/);
    if (random) {
      if (!depth) return null;
      const all = parts(random[1]);
      return fillLike(all[Math.floor(Math.random() * all.length)], values, depth - 1);
    }
    if (Object.hasOwn(values, inner)) return values[inner];
    const range = inner.match(/^(?:zahl|number):\s*(\d{1,10})\s*-\s*(\d{1,10})\s*$/);
    if (!range) return null;
    const [low, high] = [Number(range[1]), Number(range[2])];
    return low <= high && high < 2 ** 32 ? String(low + Math.floor(Math.random() * (high - low + 1))) : null;
  };
  let out = "",
    rest = template;
  for (let start; (start = rest.indexOf("{")) >= 0; ) {
    out += rest.slice(0, start);
    rest = rest.slice(start);
    const end = closing(rest),
      text = end < 0 ? null : get(rest.slice(1, end));
    out += text ?? "{";
    rest = rest.slice(text === null ? 1 : end + 1);
  }
  return out + rest;
}
function cutLike(text, max) {
  const all = Array.from(text);
  return all.length <= max ? text : all.slice(0, max - 1).join("") + "…";
}
// Ganzes Wort wie `contains_word` in src/discord/custom.rs.
function hasWord(text, word) {
  for (let i = text.indexOf(word); i >= 0; i = text.indexOf(word, i + word.length))
    if (!/[\p{Alphabetic}\p{N}]$/u.test(text.slice(0, i)) && !/^[\p{Alphabetic}\p{N}]/u.test(text.slice(i + word.length))) return true;
  return false;
}
const isEmoji = (text) => (text.startsWith("<") ? /^<a?:\w+:\d+>$/.test(text) : Array.from(text).length <= 12 && !/\p{Alphabetic}/u.test(text));
const isHttps = (text) => text.length <= 500 && /^https:\/\/[^\s/?#]+[^\s]*$/i.test(text);
const flowEmojis = (flow) => flow.emojis.split(/\s+/).filter(Boolean);
// Farbe, Fußzeile und Schaltflächen allein schickt der Bot nicht.
const hasDraft = (flow) => !!(flow.text.trim() || flow.title.trim() || flow.image);
const placeName = (id) => {
  const found = places.channels.find((channel) => channel.id === id);
  return found ? (found.kind === "text" ? "#" : "") + found.name : "#gelöschter-kanal";
};
const roleName = (id) => {
  const found = places.roles.find((role) => role.id === id);
  return "@" + (found ? found.name : "gelöschte-rolle");
};
const quoted = (text) => "„" + text + "“";

// Was der Server beim Speichern ablehnt, siehe `Flow::check` in src/discord/custom/flows.rs.
function flowFaults(flow) {
  const emojis = flowEmojis(flow),
    writes = hasDraft(flow),
    missing = (kind, id) => id && !places[kind].some((entry) => entry.id === id);
  const all = [
    [!flow.name, "Der Ablauf braucht einen Namen."],
    [["gained", "lost"].includes(flow.when) && !flow.role, "Wähle die Rolle, auf die es ankommt."],
    [missing("channels", flow.channel) || missing("channels", flow.to), "Ein gewählter Kanal ist gelöscht."],
    [[flow.role, flow.give, flow.take].some((id) => missing("roles", id)), "Eine gewählte Rolle ist gelöscht."],
    [
      [flow.give, flow.take].some((id) => places.roles.some((role) => role.id === id && !role.assignable)),
      "Eine der Rollen kann der Bot nicht vergeben.",
    ],
    [flow.give && flow.give === flow.take, "Dieselbe Rolle geben und wegnehmen geht nicht."],
    [emojis.length > 5, "Höchstens fünf Emojis."],
    [!emojis.every(isEmoji), "Bei den Emojis steht etwas, das keines ist."],
    [flow.image && !isHttps(flow.image), "Die Bildadresse muss mit https:// beginnen."],
    [flow.links.length > 5, "Höchstens fünf Schaltflächen."],
    [!flow.links.every((link) => link.label && isHttps(link.url)), "Jede Schaltfläche braucht eine Beschriftung und einen Link mit https://."],
    [writes && flow.when !== "message" && !flow.private && !flow.to, "Wähle, in welchen Kanal die Nachricht geht."],
    [!writes && !flow.give && !flow.take && !emojis.length && !flow.thread && !flow.delete, "Es fehlt noch, was passieren soll."],
    [flow.delete && !flow.channel && !flow.word, "Zum Löschen braucht es einen Kanal oder ein Wort."],
  ];
  return all.filter(([wrong]) => wrong).map(([, text]) => text);
}
// Jede Bedingung einzeln: [erfüllt, Name, Erklärung]. Die Reihenfolge ist die des Bots.
function flowChecks(flow, event) {
  const nameOf = (when) => moments.find(([, key]) => key === when)[0],
    all = [
      [!flow.off, "Eingeschaltet", flow.off ? "Der Ablauf ist ausgeschaltet." : "Der Ablauf ist an."],
      [!event.bot, "Mitglied", event.bot ? "Andere Bots lösen nie etwas aus." : event.name + " ist kein Bot."],
      [
        flow.when === event.when,
        "Auslöser",
        flow.when === event.when ? nameOf(event.when) + "." : `Wartet auf „${nameOf(flow.when)}“, im Beispiel: „${nameOf(event.when)}“.`,
      ],
    ];
  // Bei einem anderen Auslöser prüft der Bot den Rest nicht mehr.
  if (flow.when !== event.when) return all;
  if (["message", "voice"].includes(flow.when)) {
    const fits = !flow.channel || flow.channel === event.channel,
      here = event.channel ? placeName(event.channel) : "einem anderen Kanal";
    all.push([fits, "Kanal", !flow.channel ? "Jeder Kanal zählt." : fits ? "Es passiert in " + here + "." : `Gilt nur in ${placeName(flow.channel)}, im Beispiel passiert es in ${here}.`]);
  }
  if (["gained", "lost"].includes(flow.when)) {
    const fits = flow.role === event.role,
      wanted = flow.role ? roleName(flow.role) : "keine gewählte Rolle",
      given = event.role ? roleName(event.role) : "eine andere Rolle";
    all.push([fits, "Rolle", fits ? "Es geht um " + given + "." : `Wartet auf ${wanted}, im Beispiel ist es ${given}.`]);
  }
  if (flow.when === "message") {
    const { file, text } = event;
    if (flow.only === "files") all.push([file, "Art", file ? "Ein Bild oder eine Datei ist dabei." : "Es fehlt ein Bild oder eine Datei."]);
    if (flow.only === "text")
      all.push([
        !file && !!text,
        "Art",
        file ? "Ein Bild oder eine Datei ist dabei, gesucht ist reiner Text." : text ? "Reiner Text ohne Datei." : "Ohne Text und ohne Datei greift der Ablauf vorsichtshalber nicht.",
      ]);
    if (flow.word) {
      const fits = hasWord(text.toLowerCase(), flow.word.toLowerCase());
      all.push([fits, "Wort", fits ? quoted(flow.word) + " kommt vor." : quoted(flow.word) + " kommt nicht als ganzes Wort vor."]);
    }
  }
  if (flow.pause) {
    const length = pauses.find(([, seconds]) => seconds === flow.pause)?.[0] || flow.pause + " Sekunden";
    all.push([!event.resting, "Pause", event.resting ? `Für ${event.name} ruht der Ablauf noch, die Pause dauert ${length}.` : "Es läuft gerade keine Pause."]);
  }
  return all;
}
// Was danach passiert, in der Reihenfolge von `act` in src/discord/custom/flows.rs.
function flowSteps(flow, event) {
  const now = new Date(),
    zone = { timeZone: "Europe/Berlin" },
    here = event.channel ? placeName(event.channel) : "einem anderen Kanal";
  const values = {
    user: "@" + event.name,
    name: event.name,
    server: event.server,
    text: event.when === "message" ? event.text : "",
    // Beides gibt es nur bei Befehlen.
    mitglied: "…",
    anzahl: "0",
    mitglieder: "128",
    kanal: ["message", "voice"].includes(event.when) ? (event.channel ? placeName(event.channel) : "#anderer-kanal") : "…",
    datum: now.toLocaleDateString("de-DE", { ...zone, day: "2-digit", month: "2-digit", year: "numeric" }),
    uhrzeit: now.toLocaleTimeString("de-DE", { ...zone, hour: "2-digit", minute: "2-digit" }),
  };
  Object.assign(values, { member: values.mitglied, count: values.anzahl, members: values.mitglieder, channel: values.kanal, date: values.datum, time: values.uhrzeit });
  const steps = [],
    emojis = flowEmojis(flow);
  if (emojis.length) steps.push({ title: "Reagiert mit " + emojis.join(" "), text: flow.delete ? "Mit der Nachricht verschwinden auch die Reaktionen wieder." : "" });
  if (flow.thread) {
    const name = cutLike(fillLike(flow.thread, values), 100);
    steps.push(
      name.trim()
        ? { title: "Öffnet den Thread " + quoted(name), text: "Unter der Nachricht in " + here + "." }
        : { title: "Der Thread klappt nicht", text: "Sein Name wäre leer, das lehnt Discord ab.", bad: true },
    );
  }
  const quiet = "Das löst selbst keinen weiteren Ablauf aus.";
  if (flow.give) steps.push({ title: `Gibt ${event.name} die Rolle ${roleName(flow.give)}`, text: quiet });
  if (flow.take) steps.push({ title: `Nimmt ${event.name} die Rolle ${roleName(flow.take)}`, text: quiet });
  if (hasDraft(flow)) {
    const card = !!(flow.title || flow.colour || flow.image || flow.footer);
    const text = cutLike(fillLike(flow.text, values), 2000),
      target = flow.to || (event.when === "message" ? event.channel : ""),
      nowhere = event.when === "message" ? "denselben Kanal" : "einen Kanal, den du noch wählen musst";
    steps.push({
      title: flow.private ? `Schickt ${event.name} eine Direktnachricht` : "Schreibt in " + (target ? placeName(target) : nowhere),
      text: flow.private ? "Sie kommt nur an, wenn das Mitglied Direktnachrichten vom Server erlaubt." : "",
      message: {
        card,
        colour: flow.colour || "#5865f2",
        title: cutLike(fillLike(flow.title, values), 256),
        text: text.trim() || card ? text : "…",
        image: !!flow.image,
        footer: cutLike(fillLike(flow.footer, values), 2000),
        links: flow.links,
      },
    });
  } else if (flow.colour || flow.footer || flow.links.length)
    steps.push({ title: "Es geht keine Nachricht raus", text: "Farbe, Fußzeile und Schaltflächen allein reichen nicht. Schreib einen Text, eine Überschrift oder nimm ein Bild.", bad: true });
  if (flow.delete) steps.push({ title: "Löscht die Nachricht von " + event.name, text: "In " + here + ". Das lässt sich im Betrieb nicht zurücknehmen." });
  if (flow.pause) steps.push({ title: "Macht danach Pause", text: `Für ${event.name} ruht der Ablauf dann ${pauses.find(([, s]) => s === flow.pause)?.[0] || flow.pause + " Sekunden"}, für andere nicht.` });
  return steps;
}
// Was die Probe nicht wissen kann, der Bot im Betrieb aber braucht.
function flowNotes(flow) {
  const all = [flow.text, flow.title, flow.footer, flow.thread].join("\n"),
    notes = [];
  if (flow.when === "message" && (flow.word || flow.only !== "all" || all.includes("{text}")))
    notes.push("Damit der Bot Text und Dateien sieht, muss im Betrieb der „Message Content Intent“ an sein.");
  if (["join", "leave", "gained", "lost"].includes(flow.when)) notes.push("Dafür muss im Betrieb der „Server Members Intent“ an sein.");
  if (/\{(user|kanal|channel)\}/.test(flow.title + flow.footer + flow.thread))
    notes.push("In Überschrift, Fußzeile und Thread-Namen zeigt Discord Erwähnungen meist nur als Zeichenfolge. Nimm dort {name}.");
  if (/\{(zufall|random|zahl|number):/.test(all)) notes.push("Zufall wird bei jeder Probe neu gewürfelt.");
  return notes;
}
function rehearse(flow, event) {
  const checks = flowChecks(flow, event),
    fires = checks.every(([fits]) => fits);
  return { faults: flowFaults(flow), checks, fires, steps: fires ? flowSteps(flow, event) : [], notes: flowNotes(flow) };
}

function rehearsalLine(fits, title, text, ...more) {
  const mark = make("span", "rehearsalMark");
  mark.innerHTML = icon(fits ? "check" : "x", 15);
  // Nicht nur an der Farbe zu erkennen.
  mark.append(make("span", "rehearsalSaid", fits ? "Passt: " : "Passt nicht: "));
  return make("li", fits ? "" : "bad", mark, make("div", "", make("strong", "", title), ...(text ? [make("small", "", text)] : []), ...more));
}
function rehearsalMessage({ card, colour, title, text, image, footer, links }) {
  const body = make("div", card ? "embed" : "plain");
  if (card) body.style.borderColor = colour;
  if (title) body.append(make("strong", "", title));
  if (text) body.append(make("p", "", text));
  // Das echte Bild käme von einem fremden Server.
  if (image) body.append(make("div", "picture", "Bild"));
  if (footer) body.append(make("small", "", footer));
  const box = make("div", "preview", body);
  if (links.length) box.append(make("div", "chips", ...links.map((link) => make("span", "chip", link.label || "…"))));
  return box;
}
function rehearsalResult({ faults, checks, fires, steps, notes }) {
  const head = make("p", "rehearsalHead" + (fires ? " fires" : ""), fires ? "Der Ablauf würde loslaufen." : "Der Ablauf würde nicht loslaufen.");
  const all = [head];
  if (faults.length)
    all.push(make("div", "rehearsalFaults", make("strong", "", "So lässt er sich noch nicht speichern"), make("ul", "", ...faults.map((text) => make("li", "", text)))));
  all.push(make("h5", "", "Bedingungen"), make("ul", "rehearsalList", ...checks.map((check) => rehearsalLine(...check))));
  if (steps.length)
    all.push(
      make("h5", "", "Folgen, der Reihe nach"),
      make(
        "ol",
        "rehearsalList steps",
        ...steps.map((step) =>
          make("li", step.bad ? "bad" : "", make("div", "", make("strong", "", step.title), ...(step.text ? [make("small", "", step.text)] : []), ...(step.message ? [rehearsalMessage(step.message)] : []))),
        ),
      ),
    );
  if (notes.length) all.push(make("ul", "rehearsalNotes", ...notes.map((text) => make("li", "", text))));
  return all;
}
// Klappbarer Testmodus am Ende eines Ablaufs. `read` liefert den Ablauf, wie er gerade eingestellt ist.
function rehearsalBox(read) {
  const texts = places.channels.filter((channel) => channel.kind === "text");
  const when = choose("", moments, "message"),
    who = lineBox("", "Alex", 32),
    channel = pick("", "channel", "", "Ein anderer Kanal"),
    voice = pick("", "voice", "", "Ein anderer Sprachkanal"),
    role = pick("", "role", "", "Eine andere Rolle"),
    text = textBox("", "", 2000, 2),
    file = tick("", "Mit Bild oder Datei", false),
    bot = tick("", "Es ist ein anderer Bot", false),
    resting = tick("", "Hat den Ablauf gerade erst ausgelöst", false),
    result = make("div", "rehearsalResult"),
    // Was jemand selbst geändert hat, bleibt. Der Rest folgt dem Ablauf.
    touched = new Set();
  const inChannel = field("In welchem Kanal", channel),
    inVoice = field("In welchem Sprachkanal", voice),
    which = field("Um welche Rolle es geht", role),
    says = field("Was in der Nachricht steht", text);
  result.setAttribute("role", "status");
  let done = "";
  const event = () => ({
    when: when.value,
    name: who.value.trim() || "Alex",
    server: settingsServer.selectedOptions[0]?.textContent || "Server",
    channel: when.value === "message" ? channel.value : when.value === "voice" ? voice.value : "",
    role: ["gained", "lost"].includes(when.value) ? role.value : "",
    text: text.value,
    file: file.firstChild.checked,
    bot: bot.firstChild.checked,
    resting: resting.firstChild.checked,
  });
  const follow = () => {
    const flow = read(),
      set = (control, key, value) => {
        if (touched.has(control) || control[key] === value) return;
        control[key] = value;
        if (key === "value" && control.selectedIndex < 0) control.value = "";
      };
    set(when, "value", flow.when);
    set(channel, "value", (flow.when === "message" && flow.channel) || texts[0]?.id || "");
    set(voice, "value", (flow.when === "voice" && flow.channel) || voice.options[1]?.value || "");
    set(role, "value", flow.role || role.options[1]?.value || "");
    set(text, "value", flow.word ? "Hallo, " + flow.word + "!" : "Das ist ein Beispiel.");
    set(file.firstChild, "checked", flow.only === "files");
    const at = when.value;
    for (const el of [inChannel, says, file]) el.hidden = at !== "message";
    inVoice.hidden = at !== "voice";
    which.hidden = at !== "gained" && at !== "lost";
    resting.hidden = !flow.pause;
    if (resting.hidden) resting.firstChild.checked = false;
    if (done && done !== JSON.stringify([flow, event()])) {
      done = "";
      result.replaceChildren(make("p", "rehearsalHead", "Etwas hat sich geändert. Teste noch einmal."));
    }
  };
  const run = () => {
    follow();
    const flow = read(),
      sample = event();
    done = JSON.stringify([flow, sample]);
    const outcome = rehearse(flow, sample),
      others = Array.from(box.closest(".part").parentElement.children).filter((other) => !other.contains(box));
    if (flow.name && others.some((other) => other.value().name === flow.name)) outcome.faults.push("Einen anderen Ablauf mit diesem Namen gibt es schon.");
    result.replaceChildren(...rehearsalResult(outcome));
    result.scrollIntoView({ block: "nearest" });
  };
  const box = moreBox(
    "Testen, ohne etwas zu senden",
    false,
    make("p", "hint", "Spielt den Ablauf mit einem Beispiel in deinem Browser durch, auch vor dem Speichern. Der Bot tut dabei nichts."),
    field("Was im Beispiel passiert", when),
    field("Name des Mitglieds", who),
    inChannel,
    inVoice,
    which,
    says,
    file,
    bot,
    resting,
    make("div", "rehearsalRun", button("play", "Test starten", run)),
    result,
    make("p", "hint", "Geprüft wird nur dieser Ablauf. Ob der Bot in Discord die nötigen Rechte hat, zeigt „Bot prüfen“."),
  );
  box.classList.add("rehearsal");
  for (const kind of ["input", "change"])
    box.addEventListener(kind, ({ target }) => {
      touched.add(target);
      follow();
    });
  // Die Eingabetaste würde sonst alle Einstellungen speichern.
  box.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.isComposing || event.target.tagName !== "INPUT") return;
    event.preventDefault();
    run();
  });
  let card;
  box.addEventListener("toggle", () => {
    if (!box.open) return;
    follow();
    if (card) return;
    card = box.closest(".part");
    for (const kind of ["input", "change", "click"])
      card.addEventListener(kind, ({ target }) => box.open && !box.contains(target) && setTimeout(follow));
  });
  return box;
}

// Wirksame Rechte eines Kontos, wie `level` in src/auth/accounts.rs und `find` in
// src/auth/sessions.rs sie bestimmen: Es zählt immer die höchste Stufe.
const levelMeans = {
  view: "Status und Einstellungen sehen",
  edit: "ansehen, starten, stoppen und einstellen, Protokoll lesen",
  owner: "alles, auch Token, Schlüssel, Freigaben und Löschen",
};
// `shares` sind Besitz und Freigaben, `known` sagt, ob der Betrachter die Rechte einer Gruppe sehen darf.
function accessOf({ admin, limit, groups, shares, known }) {
  const order = Object.keys(levels),
    higher = (a, b) => (order.indexOf(a) >= order.indexOf(b) ? a : b),
    best = (sources) => sources.map(([level]) => level).reduce(higher, undefined);
  if (admin) return { all: { level: "owner", sources: [["owner", "Admin"]] }, single: [], limit: null, users: true, history: true, unseen: [] };
  const seen = groups.filter(known),
    from = (bot) => seen.filter((group) => group.rights[bot]).map((group) => [group.rights[bot], "Gruppe " + quoted(group.name)]),
    every = from("*");
  const ids = new Set([...Object.keys(shares), ...seen.flatMap((group) => Object.keys(group.rights))]);
  ids.delete("*");
  return {
    all: every.length ? { level: best(every), sources: every } : null,
    single: Array.from(ids, (id) => {
      const own = shares[id] ? [[shares[id], shares[id] === "owner" ? "eigener Bot" : "direkte Freigabe"]] : [],
        sources = [...own, ...from(id), ...every];
      return { id, level: best(sources), sources };
    }),
    limit: Math.max(limit, ...groups.map((group) => group.bots)),
    users: groups.some((group) => group.users),
    history: groups.some((group) => group.history),
    unseen: groups.filter((group) => !known(group)).map((group) => group.name),
  };
}
function accessShort(access, hidden) {
  const single = access.single.length,
    gaps = !!(hidden || access.unseen.length);
  return [
    access.all && "Alle Bots: " + levels[access.all.level],
    single && countOf(single, "einzelner Bot", "einzelne Bots"),
    !access.all && !single && !gaps && "Sieht noch keinen Bot",
    access.users && "Konten",
    access.history && "Verlauf",
    gaps && "für dich nicht vollständig sichtbar",
  ]
    .filter(Boolean)
    .join(" · ");
}
// `blocks` sind Gründe, aus denen gerade nichts davon geht. `hidden` zählt Freigaben, die der Betrachter nicht sieht.
function accessList(access, { nameOf, own = 0, hidden = 0, blocks = [] }) {
  const line = (title, level, sources) => {
    const several = new Set(sources.map(([kind]) => kind)).size > 1;
    return make(
      "li",
      "",
      make("div", "", make("strong", "", title), make("small", "", "Durch: " + sources.map(([kind, name]) => name + (several ? " (" + levels[kind] + ")" : "")).join(", "))),
      make("span", "accessLevel " + level, levels[level]),
    );
  };
  const box = make("div", "access"),
    used = new Set([access.all, ...access.single].filter(Boolean).map(({ level }) => level));
  for (const text of blocks) box.append(make("p", "accessBlock", text));
  const rows = access.single
    .map((entry) => ({ ...entry, name: nameOf(entry.id) }))
    .sort((a, b) => a.name.localeCompare(b.name, "de"))
    .map((entry) => line(entry.name, entry.level, entry.sources));
  if (access.all) rows.unshift(line("Alle Bots, auch künftige", access.all.level, access.all.sources));
  box.append(make("h3", "", "Bots"));
  box.append(rows.length ? make("ul", "accessRows", ...rows) : make("p", "hint", hidden || access.unseen.length ? "Keine, die du sehen darfst." : "Sieht keinen Bot."));
  if (used.size)
    box.append(make("dl", "accessMeans", ...Object.keys(levels).filter((level) => used.has(level)).flatMap((level) => [make("dt", "", levels[level]), make("dd", "", levelMeans[level])])));
  const more = [
    access.limit === null
      ? "Legt beliebig viele eigene Bots an."
      : access.limit
        ? `Darf ${countOf(access.limit, "eigenen Bot", "eigene Bots")} haben${own ? ", hat " + own : ""}.`
        : "Darf keine eigenen Bots anlegen.",
    access.limit === null
      ? "Verwaltet alle Konten, Gruppen und Regeln."
      : access.users
        ? "Lädt Leute ein und verwaltet Konten, aber nur im Rahmen der eigenen Rechte."
        : "Verwaltet keine Konten.",
    access.history ? "Sieht den Verlauf." : "Sieht den Verlauf nicht.",
  ];
  box.append(make("h3", "", "Außerdem"), make("ul", "accessMore", ...more.map((text) => make("li", "", text))));
  const gaps = [];
  if (hidden) gaps.push("Dazu " + (hidden === 1 ? "kommt 1 Zugriff" : `kommen ${hidden} Zugriffe`) + " auf Bots, die dir nicht gehören. Welche, sehen nur deren Besitzer und Admins.");
  if (access.unseen.length) gaps.push("Welche Bots " + access.unseen.map(quoted).join(", ") + " öffnet, sehen nur Mitglieder dieser Gruppe und Admins.");
  if (gaps.length) box.append(make("p", "hint", "Nicht vollständig, einzelne Stufen können höher sein. " + gaps.join(" ")));
  return box;
}
