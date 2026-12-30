// Frühere Einstellungen ansehen und zurückholen, kopieren und bei mehreren Bots zugleich ändern.
// Geschrieben wird immer erst nach einer Vorschau. Außer initConfigs ist hier nichts von außen sichtbar.
"use strict";

function initConfigs() {
  if ($("#configs")) return;
  Object.assign(icons, { past: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0 M12 6v6l4 2" });
  const reasons = {
      found: "Stand beim Programmstart",
      new: "Bot angelegt",
      edit: "Geändert",
      restore: "Wiederhergestellt",
      copy: "Von einem anderen Bot kopiert",
      shared: "Mit anderen Bots geändert",
    },
    outcomes = {
      done: "Übernommen",
      same: "War schon so",
      unsaved: "Gilt, aber nicht gespeichert",
      conflict: "Inzwischen geändert",
      forbidden: "Kein Recht",
      missing: "Nicht gefunden",
      invalid: "Abgelehnt",
      failed: "Nicht erreichbar",
      unclear: "Unklar",
      skipped: "Nicht versucht",
    },
    // Hier lohnt ein zweiter Versuch mit einer neuen Vorschau.
    open = ["conflict", "failed", "unclear", "skipped"],
    // Der Server nimmt 100 je Anfrage. Beim Schreiben kleinere Schritte, damit man sieht, wie weit es ist.
    LOOK = 100,
    WRITE = 8,
    targets = new Set(),
    wishes = new Map();
  // Bleibt stehen, wenn man aus der Vorschau zurückkommt.
  const parts = { modules: true, rules: true, name: false },
    text = { replace: false, rules: "" };
  let tab = "history",
    chosen = "",
    revisions = [],
    run = 0,
    busy = false;

  const dialog = make("dialog"),
    title = make("h2", "", "Bot-Einstellungen"),
    shut = button("x", "", () => dialog.close(), "icon"),
    strip = make("div", "tabs"),
    page = make("div", "configPage"),
    error = make("p", "err"),
    state = make("p", "hint");
  dialog.id = "configs";
  title.id = "configsTitle";
  dialog.setAttribute("aria-labelledby", title.id);
  shut.setAttribute("aria-label", "Schließen");
  error.setAttribute("role", "alert");
  state.setAttribute("role", "status");
  strip.setAttribute("role", "tablist");
  strip.setAttribute("aria-label", "Bot-Einstellungen");
  const pages = { history: ["Verlauf", historyPage], copy: ["Kopieren", copyPage], shared: ["Mehrere ändern", sharedPage] };
  for (const [key, [name]] of Object.entries(pages)) {
    const el = button("", name, () => {}, "");
    el.setAttribute("role", "tab");
    el.dataset.tab = key;
    strip.append(el);
  }
  dialog.append(make("div", "heading", title, shut), strip, state, error, page);
  document.body.append(dialog);
  // Ein Hinweis gilt nur, bis jemand etwas ändert.
  page.addEventListener("input", () => (error.textContent = ""));
  page.addEventListener("change", () => (error.textContent = ""));
  dialog.oncancel = (event) => busy && event.preventDefault();
  dialog.onclose = () => {
    // Die Meldung kommt verspätet, inzwischen kann das Fenster wieder offen sein.
    if (dialog.open) return;
    run++;
    page.replaceChildren();
  };
  const choose = tabsOf(dialog, (key) => {
    tab = key;
    show();
  });

  const editable = () => bots.filter((bot) => may(bot, "edit"));
  const nameOf = (key) => presets[key]?.[0] || key;
  const amount = (n, one, many) => n + " " + (n === 1 ? one : many);
  const say = (text, bad = "") => {
    state.textContent = text;
    error.textContent = bad;
  };
  function start(id, key = "history") {
    const own = editable();
    if (!own.length) return message("Du darfst noch keinen Bot einstellen.");
    chosen = own.some((bot) => bot.id === id) ? id : own.some((bot) => bot.id === activeId) ? activeId : own[0].id;
    targets.clear();
    wishes.clear();
    Object.assign(parts, { modules: true, rules: true, name: false });
    Object.assign(text, { replace: false, rules: "" });
    dialog.showModal();
    choose(key);
  }
  function show() {
    run++;
    say("");
    strip.hidden = false;
    title.textContent = "Bot-Einstellungen";
    page.replaceChildren();
    pages[tab][1]();
    dialog.scrollTop = 0;
  }
  function botSelect(caption, done) {
    const select = make("select");
    for (const bot of editable()) select.append(new Option(bot.name, bot.id, false, bot.id === chosen));
    chosen = select.value;
    select.onchange = () => {
      chosen = select.value;
      done();
    };
    return make("label", "configField", caption, select);
  }
  function check(text, on, done, note) {
    const box = Object.assign(make("input"), { type: "checkbox", checked: on });
    box.onchange = () => done(box.checked);
    const words = make("span", "", text);
    if (note) words.append(make("small", "", note));
    return make("label", "check", box, words);
  }

  // Unterschiede zwischen zwei Fassungen
  function changedLines(before, after) {
    // Ein leerer Text hat keine Zeile, sonst stünde dort ein einsames Minus.
    let a = before ? before.split("\n") : [],
      b = after ? after.split("\n") : [],
      from = 0;
    while (from < a.length && from < b.length && a[from] === b[from]) from++;
    let end = 0;
    while (end < a.length - from && end < b.length - from && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
    const head = a.slice(0, from).map((text) => [" ", text]),
      tail = a.slice(a.length - end).map((text) => [" ", text]);
    a = a.slice(from, a.length - end);
    b = b.slice(from, b.length - end);
    const middle = [];
    // Bei sehr vielen Zeilen genügt alt gegen neu, sonst hängt der Browser.
    if (a.length * b.length > 400000) middle.push(...a.map((text) => ["-", text]), ...b.map((text) => ["+", text]));
    else {
      const best = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
      for (let i = a.length - 1; i >= 0; i--)
        for (let j = b.length - 1; j >= 0; j--) best[i][j] = a[i] === b[j] ? best[i + 1][j + 1] + 1 : Math.max(best[i + 1][j], best[i][j + 1]);
      let i = 0,
        j = 0;
      while (i < a.length || j < b.length) {
        if (i < a.length && j < b.length && a[i] === b[j]) middle.push([" ", a[i++], j++]);
        else if (j >= b.length || (i < a.length && best[i + 1][j] >= best[i][j + 1])) middle.push(["-", a[i++]]);
        else middle.push(["+", b[j++]]);
      }
    }
    return [...head, ...middle, ...tail];
  }
  const same = (a, b) => a.name === b.name && a.rules === b.rules && a.modules.join() === b.modules.join();
  function difference(before, after) {
    const box = make("div", "configDiff"),
      part = (name, ...content) => box.append(make("div", "", make("h4", "", name), ...content));
    if (before.name !== after.name) part("Name", make("p", "", make("del", "", before.name), " → ", make("ins", "", after.name)));
    const added = after.modules.filter((key) => !before.modules.includes(key)),
      gone = before.modules.filter((key) => !after.modules.includes(key));
    if (added.length || gone.length)
      part(
        "Module",
        make("p", "configChips", ...added.map((key) => make("ins", "", "+ " + nameOf(key))), ...gone.map((key) => make("del", "", "− " + nameOf(key)))),
      );
    if (before.rules !== after.rules) {
      const lines = make("div", "configLines");
      for (const [kind, text] of changedLines(before.rules, after.rules))
        if (kind !== " " || text) lines.append(make(kind === "+" ? "ins" : kind === "-" ? "del" : "span", "", { "+": "+ ", "-": "− ", " ": "  " }[kind] + text));
      part("Regeln", lines);
    }
    if (!box.children.length) box.append(make("p", "hint", "Kein Unterschied."));
    return box;
  }
  const inShort = (before, after) => {
    const count = (a, b) => a.filter((key) => !b.includes(key)).length,
      added = count(after.modules, before.modules),
      gone = count(before.modules, after.modules);
    return [
      before.name !== after.name && "Name: " + after.name,
      added && amount(added, "Modul an", "Module an"),
      gone && amount(gone, "Modul aus", "Module aus"),
      before.rules !== after.rules && "Regeln geändert",
    ]
      .filter(Boolean)
      .join(" · ");
  };

  // Verlauf
  async function historyPage() {
    const list = make("div", "configList"),
      mine = ++run;
    page.replaceChildren(botSelect("Bot", historyPage), list);
    list.append(skeleton("Verlauf wird geladen …"));
    say("");
    try {
      const found = await request("/" + chosen + "/configs");
      if (mine !== run) return;
      list.replaceChildren();
      revisions = found.revisions;
      say("Hier stehen die letzten " + found.most + " Fassungen von Name, Modulen und Regeln. Token, Schlüssel und Einstellungen einzelner Server gehören nicht dazu.");
    } catch (e) {
      if (mine !== run) return;
      list.replaceChildren();
      say("", e.message);
      return;
    }
    revisions.forEach((own, at) => {
      const before = revisions[at + 1],
        now = at === 0,
        info = make("div", "info", make("strong", "", reasons[own.why] || "Geändert"), make("p", "", [momentOf(own.at), before && inShort(before, own)].filter(Boolean).join(" · "))),
        row = make("article", "row", info);
      row.insertAdjacentHTML("afterbegin", icon("past", 22));
      if (now) row.append(make("span", "configNow", "Aktuell"));
      if (revisions.length > 1) row.append(button("", "Vergleichen", () => comparePage(now ? revisions[1] : own, revisions[0])));
      if (!now) row.append(button("", "Wiederherstellen", () => restore(own)));
      list.append(row);
    });
    if (revisions.length === 1) list.append(make("p", "hint", "Ab der nächsten Änderung kannst du hier vergleichen und zurückholen."));
  }
  function restore({ name, modules, rules }) {
    look([chosen], { name, modules, rules }, "restore");
  }
  function comparePage(left, right) {
    run++;
    say("");
    strip.hidden = true;
    title.textContent = "Fassungen vergleichen";
    const result = make("div"),
      side = (caption, value, done) => {
        const select = make("select");
        for (const [at, own] of revisions.entries())
          select.append(new Option(momentOf(own.at) + " · " + (at ? reasons[own.why] || "Geändert" : "Aktuell"), own.number, false, own === value));
        select.onchange = () => {
          done(revisions.find((own) => String(own.number) === select.value));
          draw();
        };
        return make("label", "configField", caption, select);
      },
      back = button("", "Wiederherstellen", () => restore(left), "primary"),
      draw = () => {
        result.replaceChildren(difference(left, right));
        back.hidden = same(left, revisions[0]);
      };
    page.replaceChildren(
      make("div", "configPair", side("Von", left, (own) => (left = own)), side("Nach", right, (own) => (right = own))),
      result,
      make("div", "actions", button("", "Zurück", show), back),
    );
    back.title = "Holt die Fassung unter „Von“ zurück";
    draw();
    back.focus();
  }

  // Auswahl der Bots, die sich ändern
  function targetBox(without) {
    const search = Object.assign(make("input"), { type: "search", placeholder: "Bot suchen …" }),
      find = make("label", "search"),
      list = make("div", "configTargets"),
      count = make("span", "hint"),
      hits = () => editable().filter((bot) => bot.id !== without() && [bot.name, bot.username].join(" ").toLowerCase().includes(search.value.toLowerCase().trim())),
      tell = () => (count.textContent = targets.size + " ausgewählt"),
      draw = () => {
        targets.delete(without());
        const all = hits();
        list.replaceChildren(
          ...portion("configTargets", all, 100, (bot) =>
            check(bot.name, targets.has(bot.id), (on) => (on ? targets.add(bot.id) : targets.delete(bot.id), tell()), [labels[bot.status], amount(bot.modules.length, "Modul", "Module")].join(" · ")), draw),
        );
        if (!all.length) list.append(make("p", "hint", "Hier gibt es keinen weiteren Bot, den du einstellen darfst."));
        tell();
      };
    search.setAttribute("aria-label", "Bots durchsuchen");
    find.innerHTML = icon("search", 18);
    find.append(search);
    search.oninput = draw;
    const box = make(
      "section",
      "configPart",
      make("h3", "", "Welche Bots?"),
      make(
        "div",
        "configBar",
        find,
        button("", "Alle", () => (hits().forEach((bot) => targets.add(bot.id)), draw())),
        button("", "Keine", () => (targets.clear(), draw())),
        count,
      ),
      list,
    );
    draw();
    return { box, draw };
  }
  const previewLine = (action) => make("div", "actions", button("arrow", "Vorschau ansehen", action, "primary"));

  function copyPage() {
    const goal = targetBox(() => chosen);
    say("Übernimmt, was bei einem Bot eingestellt ist, für andere. Token, Schlüssel und Einstellungen einzelner Server bleiben, wo sie sind.");
    page.replaceChildren(
      botSelect("Kopieren von", goal.draw),
      make(
        "section",
        "configPart",
        make("h3", "", "Was kopieren?"),
        check("Module", parts.modules, (on) => (parts.modules = on), "Danach sind genau dieselben an, alle anderen aus."),
        check("Regeln", parts.rules, (on) => (parts.rules = on), "Der Text ersetzt den vorhandenen."),
        check("Name", parts.name, (on) => (parts.name = on), "Der Name hier im Dashboard. Danach heißen die Bots gleich."),
      ),
      goal.box,
      previewLine(async () => {
        const mine = run;
        say("Einen Moment …");
        await refresh();
        if (mine !== run) return;
        const from = bots.find((bot) => bot.id === chosen),
          keys = Object.keys(parts).filter((key) => parts[key]);
        if (!from) return say("", "Diesen Bot gibt es nicht mehr.");
        if (!keys.length) return say("", "Wähle aus, was du kopieren willst.");
        look([...targets], Object.fromEntries(keys.map((key) => [key, from[key]])), "copy");
      }),
    );
  }

  function sharedPage() {
    const goal = targetBox(() => ""),
      list = make("div", "moduleRows"),
      rules = Object.assign(make("textarea"), { rows: 6, maxLength: 4000, hidden: !text.replace, value: text.rules, placeholder: "Leer lassen, um die Regeln zu entfernen" });
    rules.oninput = () => (text.rules = rules.value);
    rules.setAttribute("aria-label", "Neue Regeln");
    say("Was du hier nicht anfasst, bleibt bei jedem Bot, wie es ist.");
    for (const area of myAreas()) {
      const box = areaBox(area),
        body = make("div", "configModules"),
        tell = () => {
          const count = area.modules.filter((key) => wishes.has(key)).length;
          box.querySelector(".areaCount").textContent = count ? count + " geändert" : "";
        };
      for (const key of area.modules) {
        const select = make("select");
        for (const [value, text] of [
          ["", "Unverändert"],
          ["add", "Einschalten"],
          ["remove", "Ausschalten"],
        ])
          select.append(new Option(text, value, false, value === (wishes.get(key) || "")));
        select.onchange = () => {
          select.value ? wishes.set(key, select.value) : wishes.delete(key);
          tell();
        };
        body.append(make("label", "", make("span", "", nameOf(key)), select));
      }
      tell();
      box.append(body);
      list.append(box);
    }
    page.replaceChildren(
      make("section", "configPart", make("h3", "", "Module"), list),
      make(
        "section",
        "configPart",
        make("h3", "", "Regeln"),
        check("Regeln bei allen ersetzen", text.replace, (on) => {
          text.replace = on;
          rules.hidden = !on;
          if (on) rules.focus();
        }),
        rules,
      ),
      goal.box,
      previewLine(() => {
        const of = (kind) => [...wishes].filter(([, wish]) => wish === kind).map(([key]) => key),
          change = { add: of("add"), remove: of("remove") };
        if (text.replace) change.rules = rules.value;
        if (!wishes.size && !text.replace) return say("", "Wähle zuerst aus, was sich ändern soll.");
        look([...targets], change, "shared");
      }),
    );
  }

  // Vorschau und Schreiben
  const pieces = (all, size) => Array.from({ length: Math.ceil(all.length / size) }, (_, at) => all.slice(at * size, (at + 1) * size));
  async function look(ids, change, why) {
    if (!ids.length) return say("", "Wähle mindestens einen Bot aus.");
    const mine = ++run,
      rows = [];
    say("Vorschau wird erstellt …");
    try {
      for (const some of pieces(ids, LOOK)) {
        const found = await request("/preview", "POST", { bots: some, change }, "/api/configs");
        if (mine !== run) return;
        rows.push(...found.bots);
      }
    } catch (e) {
      if (mine === run) say("", e.message);
      return;
    }
    const ready = rows.filter((row) => row.state === "ready"),
      equal = rows.filter((row) => row.state === "same"),
      refused = rows.filter((row) => !["ready", "same"].includes(row.state)),
      again = ready.filter((row) => row.reconnect).length,
      off = ready.some((row) => row.before.modules.some((key) => !row.after.modules.includes(key)));
    strip.hidden = true;
    title.textContent = "Vorschau";
    say(
      [
        ready.length ? amount(ready.length, "Bot wird", "Bots werden") + " geändert." : "Es gibt nichts zu ändern.",
        equal.length && amount(equal.length, "Bot ist", "Bots sind") + " schon so eingestellt.",
        refused.length && "Bei " + amount(refused.length, "Bot", "Bots") + " geht es nicht.",
        ready.length && "Noch ist nichts geschrieben.",
      ]
        .filter(Boolean)
        .join(" "),
    );
    const notes = make("ul", "configNotes");
    if (again) notes.append(make("li", "", amount(again, "laufender Bot verbindet", "laufende Bots verbinden") + " sich kurz neu. Musik endet dort."));
    if (off) notes.append(make("li", "", "Befehle ausgeschalteter Module verschwinden auf allen Servern des Bots. Die Einstellungen dazu bleiben gespeichert."));
    const send = button("check", ready.length === 1 ? "Für diesen Bot übernehmen" : "Für " + ready.length + " Bots übernehmen", () => write(ready, change, why), "primary");
    send.hidden = !ready.length;
    const cards = [...ready, ...refused, ...equal],
      list = make("div", "configList", ...cards.slice(0, 50).map(previewCard));
    if (cards.length > 50) {
      const more = button("", "Weitere " + (cards.length - 50) + " anzeigen", () => more.replaceWith(...cards.slice(50).map(previewCard)), "outline more");
      list.append(more);
    }
    page.replaceChildren(...(notes.children.length ? [notes] : []), list, make("div", "actions", button("", "Zurück", show), send));
    dialog.scrollTop = 0;
    (send.hidden ? page.querySelector(".actions button") : send).focus({ preventScroll: true });
  }
  function previewCard(row) {
    const head = make("div", "configHead", make("strong", "", row.name || "Unbekannter Bot")),
      card = make("article", "configCard", head);
    if (row.error) {
      head.append(make("span", "configState bad", outcomes[row.state] || "Geht nicht"));
      card.append(make("p", "err", row.error));
      return card;
    }
    head.append(make("span", "status " + row.status, labels[row.status]));
    if (row.state === "same") {
      card.append(make("p", "hint", "Ist schon so eingestellt."));
      return card;
    }
    const names = row.servers.map((server) => server.name),
      unnamed = Math.max(0, (row.guilds || 0) - names.length),
      places = make("details", "configServers", make("summary", "", "Betrifft " + amount(names.length + unnamed, "Server", "Server")));
    places.firstChild.insertAdjacentHTML("beforeend", icon("chevron", 14));
    places.open = names.length <= 6;
    places.append(make("p", "", [...names, unnamed && amount(unnamed, "weiterer ohne Namen", "weitere ohne Namen")].filter(Boolean).join(", ")));
    card.append(
      difference(row.before, row.after),
      names.length + unnamed ? places : make("p", "hint", "Auf welchen Servern der Bot ist, zeigt sich erst, wenn er verbunden ist. Die Änderung gilt auf allen."),
    );
    if (row.reconnect) card.append(make("p", "hint", "Verbindet sich dabei kurz neu."));
    return card;
  }
  async function write(rows, change, why) {
    const results = [],
      controls = [shut, ...page.querySelectorAll("button")];
    busy = true;
    controls.forEach((el) => (el.disabled = true));
    rows.forEach((row) => pending.add(row.id));
    const names = new Map(rows.map((row) => [row.id, row.name])),
      all = pieces(rows, WRITE);
    let lost = "";
    for (const some of all) {
      say(results.length + " von " + rows.length + " erledigt …");
      const put = (kind, text) => results.push(...some.map(({ id }) => ({ id, state: kind, error: text })));
      if (lost) {
        put("skipped", "Die Verbindung brach vorher ab.");
        continue;
      }
      try {
        const order = { bots: some.map(({ id, tag }) => ({ id, tag })), change, why };
        results.push(...(await request("/apply", "POST", order, "/api/configs", 90000)).results);
      } catch (e) {
        // Vielleicht kam die Änderung noch an, das zeigt erst eine neue Vorschau.
        lost = e.message;
        put("unclear", e.message);
      }
    }
    rows.forEach((row) => pending.delete(row.id));
    busy = false;
    shut.disabled = false;
    for (const row of results) if (row.state === "done") log((row.name || names.get(row.id)) + " · Einstellungen übernommen");
    await refresh();
    render();
    // Dort stünde sonst noch der alte Stand.
    if (wizard.open && rows.some((row) => row.id === editing?.id)) wizard.close();
    finish(results, names, change, why);
  }
  function finish(results, names, change, why) {
    const count = (kinds) => results.filter((row) => kinds.includes(row.state)),
      good = count(["done", "same"]),
      left = count(open);
    run++;
    title.textContent = "Ergebnis";
    say(
      good.length === results.length
        ? "Alles übernommen."
        : good.length + " von " + results.length + " übernommen. Bei den anderen steht, woran es lag.",
    );
    const cards = [...results].sort((a, b) => good.includes(a) - good.includes(b)).map((row) => {
      const fine = good.includes(row),
        card = make(
          "article",
          "configCard",
          make("div", "configHead", make("strong", "", row.name || names.get(row.id) || "Unbekannter Bot"), make("span", "configState " + (fine ? "good" : "bad"), outcomes[row.state] || row.state)),
        );
      if (row.error) card.append(make("p", "err", row.error));
      else if (row.reconnect) card.append(make("p", "hint", "Verbindet sich gerade neu."));
      return card;
    });
    const done = button("", "Fertig", () => dialog.close(), left.length ? "outline" : "primary"),
      retry = button("", "Neue Vorschau für " + amount(left.length, "Bot", "Bots"), () => look(left.map((row) => row.id), change, why), "primary");
    retry.hidden = !left.length;
    page.replaceChildren(make("div", "configList", ...cards), make("div", "actions", done, retry));
    dialog.scrollTop = 0;
    (left.length ? retry : done).focus({ preventScroll: true });
  }

  // Zugänge: über der Liste aller Bots und beim Verwalten eines Bots
  const entry = button("past", "Verlauf & Kopieren", () => start());
  entry.id = "openConfigs";
  $("#another").before(entry);
  const reveal = () => (entry.hidden = !!me?.guest || !editable().length);
  new MutationObserver(reveal).observe($("#list"), { childList: true });
  reveal();
  const own = button("past", "Verlauf", () => {
    if (!editing) return;
    const id = editing.id;
    leaveEditor(wizard, () => {
      wizard.close();
      start(id);
    });
  });
  own.classList.add("configOwn");
  wizard.querySelector(".heading .close").before(own);
}
