"use strict";
// Geführte Einrichtung: vom Developer Portal bis zur Sicherung, ein Schritt nach dem anderen.
// Was erledigt ist, liest jeder Schritt am Bot selbst ab. Deshalb lässt sich die Einrichtung
// jederzeit schließen und später fortsetzen, ohne dass sie sich etwas merken muss.
// Nach außen gibt es initSetup(), openBmiSetup(), renewSetup() und mayBmiSetup().
const { initSetup, openBmiSetup, renewSetup, mayBmiSetup } = (() => {
  const portal = "https://discord.com/developers/applications";
  // Wie NEED_MEMBERS und NEED_CONTENT in src/discord/mod.rs, ein Test vergleicht beide.
  const memberModules = ["welcome", "protection", "logs", "stats", "temproles"];
  const contentModules = ["custom", "logs", "voice", "games", "ai", "modmail", "channels", "bump"];
  // Wie NAMES in src/discord/setup.rs, ein Test vergleicht beide.
  const rightNames = [
    [10, "Kanäle ansehen"],
    [11, "Nachrichten senden"],
    [14, "Links einbetten"],
    [15, "Dateien anhängen"],
    [16, "Nachrichtenverlauf anzeigen"],
    [18, "Externe Emojis verwenden"],
    [38, "Nachrichten in Threads senden"],
    [35, "Öffentliche Threads erstellen"],
    [34, "Threads verwalten"],
    [28, "Rollen verwalten"],
    [4, "Kanäle verwalten"],
    [5, "Server verwalten"],
    [7, "Audit-Log einsehen"],
    [1, "Mitglieder kicken"],
    [2, "Mitglieder bannen"],
    [40, "Mitglieder moderieren"],
    [13, "Nachrichten verwalten"],
    [27, "Nicknames verwalten"],
    [6, "Reaktionen hinzufügen"],
    [49, "Umfragen erstellen"],
    [20, "Verbinden"],
    [21, "Sprechen"],
    [24, "Mitglieder verschieben"],
  ];
  const portalFinding = "Freigaben im Developer Portal";

  let dialog,
    parts,
    botId = "",
    at = 0,
    drawn = "",
    // Der Token wird gerade ersetzt, obwohl schon einer da ist.
    renewing = false,
    // Antwort von „Bot prüfen“ je Bot, samt dem Stand, für den sie gilt.
    checks = new Map(),
    // Zahl der Befehle beim Öffnen des Funktionstests. Kommt einer dazu, hat der Bot geantwortet.
    counted = new Map(),
    safety = null,
    before = null;
  const openHelp = new Set();

  const current = () => bots.find((bot) => bot.id === botId);
  const editable = () => bots.filter((bot) => may(bot, "edit"));
  const mayBmiSetup = () => !!me && !me.guest && (!!canCreate() || editable().length > 0);
  const busyBot = (bot) => pending.has(bot.id);
  const isRunning = (bot) => !["error", "stopped"].includes(bot.status);
  const namesOf = (keys) => keys.map((key) => presets[key][0]).join(", ");
  const intentsOf = (bot) =>
    [
      ["Server Members Intent", memberModules],
      ["Message Content Intent", contentModules],
    ]
      .map(([name, all]) => ({ name, modules: bot.modules.filter((key) => all.includes(key)) }))
      .filter(({ modules }) => modules.length);
  const rightsOf = (bot) => {
    const wanted = new Set([...baseRights, ...bot.modules.flatMap((key) => rights[key] || [])]);
    return rightNames.filter(([bit]) => wanted.has(bit)).map(([, name]) => name);
  };
  // Eine Prüfung gilt nur, solange sich am Bot nichts Wesentliches geändert hat.
  const checkKey = (bot) => JSON.stringify([bot.modules, bot.status, bot.error, bot.servers.map((server) => [server.id, server.available])]);
  const checkOf = (bot) => {
    const last = checks.get(bot.id);
    return last && (last.running || last.key === checkKey(bot)) ? last : null;
  };
  // Für die Freigaben zählen nur die Module. Ein neuer Server ändert an ihnen nichts.
  const portalCheck = (bot) => {
    const last = checks.get(bot.id);
    return last && (last.running || last.modules === bot.modules.join()) ? last : null;
  };
  const heard = (bot) => counted.has(bot.id) && (bot.pulse?.commands ?? 0) > counted.get(bot.id);

  // Bausteine
  function line(state, title, text, ...tools) {
    const row = make("div", "finding " + state);
    row.innerHTML = icon({ good: "check", bad: "x" }[state] || "help", 17);
    row.append(make("div", "", make("strong", "", title), ...(text ? [make("p", "", text)] : [])), ...tools.filter(Boolean));
    return row;
  }
  // Der Name hält den Fokus, wenn der Schritt neu gezeichnet wird.
  function tool(symbol, text, action, kind) {
    const el = button(symbol, text, action, kind);
    el.dataset.name = text;
    return el;
  }
  function away(text, href, kind) {
    const el = outLink(text, href, kind);
    el.dataset.name = text;
    return el;
  }
  const steps = (...all) => make("ol", "", ...all.map((text) => make("li", "", ...[text].flat())));
  const jump = (text, id) => tool("arrow", text, () => go(id));

  // Die Schritte. `state`: done, open oder admin (nicht deine Aufgabe).
  // `key`: Ändert sich das, wird der Inhalt neu gezeichnet.
  const plan = [
    {
      id: "portal",
      name: "Developer Portal",
      text: "Jeder Bot braucht eine eigene Anwendung bei Discord. Sie ist kostenlos und in zwei Minuten angelegt.",
      state: (bot) => (bot?.has_token ? "done" : "open"),
      key: (bot) => [bot?.has_token],
      build(bot) {
        if (!bot) return [createForm()];
        if (bot.has_token) return [line("good", "Anwendung ist angelegt", "Für diesen Bot ist schon ein Token hinterlegt."), away("Developer Portal öffnen ↗", portalOf(bot))];
        return [
          steps(
            "Öffne das Developer Portal und melde dich mit deinem Discord-Konto an.",
            ["Klicke oben rechts auf ", make("b", "", "New Application"), ", vergib einen Namen und bestätige."],
            ["Öffne links ", make("b", "", "Bot"), " und klicke auf ", make("b", "", "Reset Token"), "."],
            "Kopiere den Token. Discord zeigt ihn nur dieses eine Mal. Im nächsten Schritt fügst du ihn ein.",
          ),
          away("Developer Portal öffnen ↗", portal, "primary"),
        ];
      },
      help: [
        "Du hast schon eine Anwendung? Dann öffne sie und erzeuge unter „Bot“ mit „Reset Token“ einen neuen Token. Der alte gilt danach nicht mehr.",
        "Discord fragt beim Token oft nach deinem Passwort oder einem Code. Das ist richtig so.",
        "Gib den Token niemandem. Wer ihn hat, steuert deinen Bot.",
      ],
    },
    {
      id: "connect",
      name: "Bot verbinden",
      text: "Mit dem Token meldet sich dein Bot bei Discord an.",
      state: (bot) => (bot?.has_token && bot.status === "online" ? "done" : "open"),
      key: (bot) => [bot.has_token, bot.status, bot.error, bot.username, renewing, busyBot(bot)],
      build: connectPart,
      help: [
        "Discord lehnt den Token ab? Erzeuge im Developer Portal unter „Bot“ einen neuen und kopiere ihn vollständig.",
        "Es ist nicht das „Client Secret“ und nicht der „Public Key“, sondern der Token von der Seite „Bot“.",
        "Bleibt es bei „Verbindet“, erreicht der Server Discord nicht. Prüfe seine Internetverbindung.",
      ],
    },
    {
      id: "modules",
      name: "Module",
      text: "Module bestimmen, was der Bot kann. Du kannst sie jederzeit ändern.",
      state: (bot) => (bot?.modules.length ? "done" : "open"),
      key: (bot) => [bot.modules, busyBot(bot)],
      build: modulesPart,
      help: [
        "Nimm erst einmal wenig. Jedes Modul bringt eigene Befehle und oft auch weitere Rechte mit.",
        "Module gelten auf allen Servern des Bots. Kanäle, Rollen und Texte stellst du danach je Server ein.",
        "Beim Ändern verbindet sich ein laufender Bot kurz neu.",
      ],
    },
    {
      id: "rights",
      name: "Rechte",
      text: "Manche Module brauchen eine Freigabe im Developer Portal, dazu kommen Rechte auf dem Server.",
      state(bot) {
        if (!bot?.modules.length) return "open";
        if (!intentsOf(bot).length) return "done";
        return portalCheck(bot)?.found?.some((one) => one.title === portalFinding && one.state === "good") ? "done" : "open";
      },
      key: (bot) => [bot.modules, bot.error, bot.status, bot.has_token, bot.application_id, busyBot(bot), portalCheck(bot)],
      build: rightsPart,
      help: [
        "Die Schalter stehen im Developer Portal unter „Bot“ bei „Privileged Gateway Intents“. Vergiss dort „Save Changes“ nicht.",
        "Ab 100 Servern verlangt Discord für diese Freigaben eine Prüfung des Bots.",
        "Der Bot braucht kein „Administrator“. Gib ihm nur, was seine Module brauchen.",
      ],
    },
    {
      id: "invite",
      name: "Einladung",
      text: "Hol den Bot auf deinen Discord-Server.",
      state: (bot) => (bot && (bot.status === "online" ? bot.servers.some((server) => server.available) : bot.servers.length) ? "done" : "open"),
      key: (bot) => [bot.application_id, bot.modules, bot.status, bot.servers],
      build: invitePart,
      help: [
        "Dein Server steht nicht in der Auswahl? Du brauchst dort das Recht „Server verwalten“.",
        "Verwaltet jemand anderes den Server, schick dieser Person den Link.",
        "Kamen später Module dazu, öffne den Link noch einmal. Der Bot bleibt auf dem Server und bekommt die neuen Rechte.",
        "Der Bot kann nur Rollen vergeben, die in der Liste unter seiner eigenen stehen. Zieh seine Rolle in den Servereinstellungen nach oben.",
      ],
    },
    {
      id: "test",
      name: "Funktionstest",
      text: "Prüfe, ob alles zusammenpasst, und probiere den Bot in Discord aus.",
      state(bot) {
        const found = bot?.status === "online" && checkOf(bot)?.found;
        return found?.length && !found.some((one) => one.state === "bad") && heard(bot) && bot.servers.some((server) => server.available) ? "done" : "open";
      },
      key: (bot) => [bot.has_token, bot.status, bot.servers.length, busyBot(bot), checkOf(bot), heard(bot)],
      build: testPart,
      help: [
        "Die Befehle fehlen in der Auswahl? Lade Discord mit Strg+R neu. Neue Befehle brauchen manchmal einen Moment.",
        "Der Bot antwortet in einem Kanal nicht? Dann fehlt ihm dort „Kanal ansehen“ oder „Nachrichten senden“.",
        "Mehr dazu steht auf der Seite des Bots unter „Protokoll“.",
      ],
    },
    {
      id: "backup",
      name: "Sicherung",
      text: "Damit Bots, Einstellungen und Konten nicht verloren gehen.",
      state: () => (!me.admin ? "admin" : safety?.found?.some((one) => one.title === "Sicherung auf dem Server" && one.state === "good") ? "done" : "open"),
      key: (bot) => [safety, plan.map((step) => step.state(bot))],
      build: backupPart,
      help: [
        "Bewahre den Schlüssel der verschlüsselten Kopie in deinem Passwortmanager auf, nicht auf diesem Server.",
        "Rollen und Kanäle eines Discord-Servers gehören nicht dazu. Dafür gibt es das Modul „Backup“ mit /backup create.",
      ],
    },
  ];
  const portalOf = (bot) => (/^\d+$/.test(bot.application_id || "") ? portal + "/" + bot.application_id + "/bot" : portal);

  // Schritt 1: ohne Bot erst der Entwurf
  function createForm() {
    if (!canCreate()) return line("note", "Du darfst keinen eigenen Bot anlegen", "Wähle oben einen Bot aus oder frag einen Admin.");
    const name = Object.assign(make("input"), { name: "name", required: true, maxLength: 64, autocomplete: "off", placeholder: "z. B. Nova" }),
      send = make("button", "primary", "Anlegen und weiter"),
      error = make("p", "err"),
      form = make("form", "", make("label", "", "Wie soll der Bot hier heißen?", name), make("small", "", "Der Name gilt nur im Dashboard. Wie der Bot in Discord heißt, änderst du später unter „Profil & Status“."), error, send);
    error.setAttribute("role", "alert");
    form.onsubmit = (event) => {
      event.preventDefault();
      submit(form, error, async () => {
        const made = await request("", "POST", { name: name.value.trim() });
        await refresh();
        activeId = botId = made.id;
        render();
        draw(true);
      });
    };
    return form;
  }
  // Sperrt ein Formular, solange der Server antwortet, und zeigt danach, was nicht ging.
  async function submit(form, error, action) {
    const fields = [...form.querySelectorAll("input,button")];
    error.textContent = "";
    fields.forEach((el) => (el.disabled = true));
    try {
      await action();
    } catch (e) {
      error.textContent = e.message;
    } finally {
      fields.forEach((el) => (el.disabled = false));
      if (error.textContent && form.isConnected) form.querySelector("input")?.focus();
    }
  }

  // Schritt 2: Token hinterlegen und starten
  function connectPart(bot) {
    const owns = may(bot, "owner");
    if (!bot.has_token || (renewing && owns && !isRunning(bot))) return [owns ? tokenForm(bot) : line("note", "Es fehlt noch der Token", "Ihn hinterlegt, wem der Bot gehört.")];
    const start = tool("play", "Starten", () => change(bot.id, "start"), "primary"),
      renew = owns && tool("key", "Token ändern", () => ((renewing = true), draw(true)));
    start.disabled = busyBot(bot);
    if (bot.status === "online") return [line("good", (bot.username || bot.name) + " ist online", bot.error || "Discord hat den Token angenommen.")];
    if (isRunning(bot) || busyBot(bot)) return [skeleton("Der Bot verbindet sich mit Discord …", 1)];
    if (bot.status === "error") return [line("bad", "Das hat nicht geklappt", bot.error || "Der Bot konnte sich nicht verbinden."), make("div", "setupTools", start, ...(renew ? [renew] : []))];
    return [line("note", "Der Token ist hinterlegt", "Starte den Bot, damit er sich bei Discord anmeldet."), make("div", "setupTools", start, ...(renew ? [renew] : []))];
  }
  function tokenForm(bot) {
    const token = Object.assign(make("input"), { name: "token", type: "password", required: true, autocomplete: "off", spellcheck: false, placeholder: "Discord Bot-Token" }),
      error = make("p", "err"),
      send = make("button", "primary", "Speichern und verbinden"),
      form = make(
        "form",
        "",
        make("label", "", "Bot-Token", token),
        make("small", "", "Er wird verschlüsselt auf dem Rechner gespeichert, auf dem das Programm läuft, und nie wieder angezeigt."),
        line("note", "Schon benutzte Anwendung?", "Beim Verbinden ersetzt der Bot alle bisherigen globalen Slash-Befehle dieser Anwendung."),
      );
    if (bot.has_token) {
      form.append(line("bad", "Token eines anderen Bots?", "Dann löscht das die bisherige Serverliste, Playlists, Reaktionsrollen, Begrüßungen und Gewinnspiele endgültig. Name, Module und Regeln bleiben."));
      const confirm = Object.assign(make("input"), { type: "checkbox", required: true });
      form.append(make("label", "check", confirm, "Ich habe die Anwendung geprüft und möchte den Token ersetzen."));
    }
    error.setAttribute("role", "alert");
    const tools = make("div", "setupTools", send);
    if (bot.has_token) tools.append(tool("", "Abbrechen", () => ((renewing = false), draw(true)), "outline"));
    form.append(error, tools);
    form.onsubmit = (event) => {
      event.preventDefault();
      submit(form, error, async () => {
        await request("/" + bot.id + "/token", "PUT", { token: token.value.trim() });
        token.value = "";
        renewing = false;
        await change(bot.id, "start");
        draw();
      });
    };
    return form;
  }

  // Schritt 3: ein Paket oder einzelne Module
  function modulesPart(bot) {
    const fits = (pack) => pack.modules.length === bot.modules.length && pack.modules.every((key) => bot.modules.includes(key)),
      group = make("fieldset", "choices setupPacks", make("legend", "", "Fertiges Paket")),
      gone = make("p", "hint"),
      save = tool("check", "Paket übernehmen", () => choose(), "primary"),
      single = tool("sliders", "Einzeln auswählen", () => openWizard(null, bot));
    let chosen = packs.find(fits);
    gone.setAttribute("role", "status");
    const show = () => {
      const dropped = chosen ? bot.modules.filter((key) => !chosen.modules.includes(key)) : [];
      gone.textContent = dropped.length ? "Wird abgeschaltet: " + namesOf(dropped) + ". Die Einstellungen dazu bleiben gespeichert." : "";
      save.disabled = !chosen || fits(chosen) || busyBot(bot);
    };
    for (const pack of packs) {
      const box = Object.assign(make("input"), { type: "radio", name: "setupPack", value: pack.key, checked: pack === chosen, disabled: busyBot(bot) });
      box.dataset.name = pack.key;
      box.onchange = () => {
        chosen = pack;
        show();
      };
      group.append(make("label", "", box, make("span", "", make("b", "", pack.name), make("small", "", pack.text + " · " + pack.modules.length + " Module"))));
    }
    async function choose() {
      if (!chosen || busyBot(bot)) return;
      const { modules, name } = chosen;
      pending.add(bot.id);
      render();
      try {
        // Den neuesten Stand nehmen, falls jemand anderes gerade etwas geändert hat.
        const now = (await request()).find((other) => other.id === bot.id);
        if (!now) throw Error("Diesen Bot gibt es nicht mehr.");
        await request("/" + bot.id, "PUT", { name: now.name, modules: moduleKeys.filter((key) => modules.includes(key)), rules: now.rules });
        message("Paket „" + name + "“ ist an.");
      } catch (e) {
        message(e.message);
      } finally {
        pending.delete(bot.id);
        await refresh();
        render();
      }
    }
    single.disabled = busyBot(bot);
    show();
    const now = bot.modules.length
      ? line("good", bot.modules.length === 1 ? "1 Modul ist an" : bot.modules.length + " Module sind an", bot.modules.length > 12 ? namesOf(bot.modules.slice(0, 12)) + " und " + (bot.modules.length - 12) + " weitere" : namesOf(bot.modules))
      : line("note", "Noch ist kein Modul an", "Ohne Module hat der Bot nur /menu, /help, /setup und /privacy.");
    return [now, group, gone, make("div", "setupTools", save, single)];
  }

  // Schritt 4: Intents und Rechte
  function rightsPart(bot) {
    if (!bot.modules.length) return [line("note", "Wähle zuerst Module", "Welche Rechte der Bot braucht, hängt von ihnen ab."), jump("Zu den Modulen", "modules")];
    const all = [],
      wanted = intentsOf(bot),
      check = portalCheck(bot),
      result = check?.found?.find((one) => one.title === portalFinding);
    all.push(make("h4", "", portalFinding));
    if (!wanted.length) all.push(line("good", "Nichts zu tun", "Deine Module kommen ohne besondere Freigaben aus."));
    else {
      all.push(
        make("p", "hint", "Schalte im Developer Portal unter „Bot“ ein und speichere dort:"),
        make("ul", "setupIntents", ...wanted.map(({ name, modules }) => make("li", "", make("b", "", name), make("small", "", "Für " + namesOf(modules))))),
      );
      const test = tool("shield", check?.running ? "Prüft …" : "Freigaben prüfen", () => runCheck(bot), "primary");
      test.disabled = !!check?.running || !bot.has_token;
      all.push(make("div", "setupTools", away("Developer Portal öffnen ↗", portalOf(bot)), test));
      if (check?.running) all.push(skeleton("Der Bot fragt Discord ab. Das dauert ein paar Sekunden …", 1));
      else if (check?.error) all.push(line("bad", "Die Prüfung ging nicht", check.error));
      else if (result) all.push(line(result.state, result.state === "good" ? "Freigaben sind da" : "Freigaben fehlen noch", result.text));
      else if (check?.found) all.push(...check.found.filter((one) => one.state === "bad").map((one) => resultLine(one, bot)));
      // Der laufende Bot bekommt neue Freigaben erst nach einem Neustart.
      if (result?.state === "good" && bot.error?.includes("Intent")) {
        const again = tool("bolt", "Neu starten", () => restart(bot));
        again.disabled = busyBot(bot);
        all.push(line("note", "Einmal neu starten", "Der Bot läuft noch ohne die neuen Freigaben.", again));
      }
      if (!bot.has_token) all.push(make("p", "hint", "Prüfen geht, sobald ein Token hinterlegt ist."));
    }
    const names = rightsOf(bot);
    all.push(
      make("h4", "", "Rechte auf dem Server"),
      make("p", "hint", "Der Einladungslink im nächsten Schritt fragt genau diese " + names.length + " Rechte an. Du bestätigst sie bei Discord."),
      make("ul", "setupRights", ...names.map((name) => make("li", "", name))),
    );
    return all;
  }
  async function runCheck(bot) {
    if (checks.get(bot.id)?.running) return;
    checks.set(bot.id, { running: true });
    draw();
    let next;
    try {
      const order = ["bad", "note", "good"],
        found = await request("/" + bot.id + "/check", "POST", undefined, "/api/bots", 60000);
      next = { found: found.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state)) };
    } catch (e) {
      next = { error: e.message };
    }
    const now = bots.find((other) => other.id === bot.id);
    if (now) checks.set(bot.id, { ...next, key: checkKey(now), modules: now.modules.join() });
    else checks.delete(bot.id);
    draw();
  }

  // Schritt 5: Einladung
  function invitePart(bot) {
    if (!/^\d+$/.test(bot.application_id || "")) return [line("note", "Verbinde den Bot zuerst", "Den Einladungslink gibt es, sobald sich der Bot einmal bei Discord angemeldet hat."), jump("Zum Verbinden", "connect")];
    const link = inviteLink(bot),
      online = bot.status === "online",
      all = [
        steps("Öffne die Einladung und wähle deinen Discord-Server aus.", "Lass die Rechte angekreuzt und bestätige."),
        make("div", "setupTools", away("Bot einladen ↗", link, "primary"), tool("all", "Link kopieren", () => copyText(link))),
      ];
    if (!bot.modules.length) all.unshift(line("note", "Noch ist kein Modul an", "Wähle sie vorher aus, dann fragt der Link gleich die richtigen Rechte an.", jump("Zu den Modulen", "modules")));
    if (bot.servers.length) {
      all.push(make("h4", "", "Auf diesen Servern ist der Bot"));
      const rows = bot.servers.slice(0, 8).map((server) => {
        const live = online && server.available;
        return line(live ? "good" : "note", server.name || server.id, live ? "Verbunden" : online ? "Discord meldet den Server gerade als nicht erreichbar." : "Zuletzt bekannt, der Bot läuft gerade nicht.");
      });
      all.push(make("div", "", ...rows));
      if (bot.servers.length > 8) all.push(make("p", "hint", "und " + (bot.servers.length - 8) + " weitere"));
    } else if (online) all.push(skeleton("Warte auf die Einladung. Dein Server erscheint hier von selbst …", 1));
    else all.push(line("note", "Der Bot läuft gerade nicht", "Einladen geht trotzdem. Den Server siehst du hier, sobald der Bot läuft.", jump("Zum Verbinden", "connect")));
    return all;
  }

  // Schritt 6: Funktionstest
  function resultLine({ state, title, text, help }, bot) {
    const owns = may(bot, "owner"),
      action = {
        token: owns && jump("Zum Token", "connect"),
        portal: jump("Zu den Freigaben", "rights"),
        map: jump("Zur Einladung", "invite"),
        ai: owns && tool("key", "Schlüssel hinterlegen", () => editKey(bot)),
        start: tool("play", "Starten", () => change(bot.id, "start")),
        restart: tool("bolt", "Neu starten", () => restart(bot)),
      }[help];
    if (action && ["start", "restart"].includes(help)) action.disabled = busyBot(bot);
    return line(state, title, text, action);
  }
  function testPart(bot) {
    if (!bot.has_token) return [line("note", "Verbinde den Bot zuerst", "Ohne Token gibt es noch nichts zu prüfen."), jump("Zum Verbinden", "connect")];
    const check = checkOf(bot),
      run = tool("shield", check?.running ? "Prüft …" : check ? "Noch einmal prüfen" : "Bot prüfen", () => runCheck(bot), check?.found ? "outline" : "primary"),
      all = [make("h4", "", "Automatisch prüfen"), make("p", "hint", "Fragt Discord nach Token, Verbindung, Freigaben, Befehlen und den Rechten auf jedem Server."), make("div", "setupTools", run)];
    run.disabled = !!check?.running;
    if (check?.running) all.push(skeleton("Der Bot fragt Discord ab. Das dauert ein paar Sekunden …", 2));
    else if (check?.error) all.push(line("bad", "Die Prüfung ging nicht", check.error));
    else if (check) {
      const bad = check.found.filter((one) => one.state === "bad").length,
        notes = check.found.filter((one) => one.state === "note").length;
      all.push(
        make("p", "setupResult", bad ? (bad === 1 ? "Eine Sache" : bad + " Dinge") + " musst du noch beheben." : notes ? "Der Bot funktioniert. Es gibt noch " + (notes === 1 ? "einen Hinweis." : notes + " Hinweise.") : "Alles in Ordnung."),
        make("div", "", ...check.found.map((one) => resultLine(one, bot))),
      );
    }
    all.push(make("h4", "", "In Discord ausprobieren"));
    if (bot.status !== "online" || !bot.servers.some((server) => server.available)) all.push(line("note", "Dafür muss der Bot online und mit einem Server verbunden sein", "", bot.status === "online" ? jump("Zur Einladung", "invite") : jump("Zum Verbinden", "connect")));
    else {
      all.push(make("p", "hint", "Schreib in einen Textkanal deines Servers ", make("code", "", "/menu"), " und drück Enter. Der Bot zeigt dann seine Bereiche."));
      all.push(heard(bot) ? line("good", "Befehl angekommen", "Seit Testbeginn ist ein Befehl eingegangen. Prüfe in Discord, ob du die erwartete Antwort erhalten hast.") : line("note", "Noch kein Befehl angekommen", "Sobald jemand einen Befehl benutzt, siehst du es hier."));
    }
    return all;
  }

  // Schritt 7: Sicherung und was noch offen ist
  function backupPart(bot) {
    const all = [];
    if (!me.admin) all.push(line("note", "Darum kümmert sich ein Admin", "Sicherungen gelten für das ganze Programm mit allen Bots."));
    else if (!safety || safety.running) all.push(skeleton("Die Sicherungen werden geprüft …", 2));
    else if (safety.error) all.push(line("bad", "Der Stand ließ sich nicht laden", safety.error, tool("", "Noch einmal", () => loadSafetyState(), "outline")));
    else {
      const open = () => {
        dialog.close();
        adminTab = "offsite";
        if (location.hash !== "#users") history.pushState(null, "", "#users");
        navigate();
      };
      all.push(...safety.found.map((one) => line(one.state, one.title, one.text, one.help === "offsite" && tool("shield", one.state === "note" ? "Einrichten" : "Ansehen", open))));
      all.push(make("p", "hint", "Auf dem Server entsteht jeden Tag von selbst eine Kopie, die letzten 14 bleiben. Eine zweite an einem anderen Ort hilft, wenn der Server selbst ausfällt."));
    }
    const left = plan.filter((step) => step.id !== "backup" && step.state(bot) === "open");
    all.push(make("h4", "", left.length ? "Das ist noch offen" : "Geschafft"));
    if (left.length) all.push(make("div", "", ...left.map((step) => line("note", step.name, step.id === "rights" || step.id === "test" ? "Noch nicht geprüft oder noch nicht in Ordnung." : step.text, jump("Öffnen", step.id)))));
    else all.push(line("good", bot.name + " ist eingerichtet", "Als Nächstes stellst du unter „Module“ Kanäle, Rollen und Texte für deinen Server ein. In Discord geht das auch mit /setup."));
    return all;
  }
  async function loadSafetyState() {
    if (!me.admin || safety?.running) return;
    safety = { running: true };
    draw();
    try {
      const { checks: all } = await request("/safety", "GET", undefined, "/api", 60000);
      safety = { found: all.filter((one) => one.title.startsWith("Sicherung")) };
    } catch (e) {
      safety = { error: e.message };
    }
    draw();
  }

  // Fenster
  function build() {
    dialog = make("dialog");
    dialog.id = "setupGuide";
    dialog.setAttribute("aria-labelledby", "setupGuideTitle");
    const title = make("h2", "", "Geführte Einrichtung"),
      shut = button("x", "", () => dialog.close(), "icon close"),
      pick = make("select"),
      track = make("ol", "setupTrack"),
      say = make("p", "quiet"),
      count = make("p", "hint"),
      name = make("h3"),
      text = make("p", "hint"),
      body = make("div", "setupBody"),
      help = make("details", "setupHelp", make("summary", "", "Klappt etwas nicht?"), make("ul")),
      back = button("", "Zurück", () => go(plan[at - 1].id)),
      next = button("", "Weiter", () => (at === plan.length - 1 ? finish() : go(plan[at + 1].id)), "primary");
    title.id = "setupGuideTitle";
    name.tabIndex = -1;
    name.id = "setupStepName";
    shut.setAttribute("aria-label", "Schließen");
    say.setAttribute("role", "status");
    track.setAttribute("aria-label", "Schritte");
    pick.setAttribute("aria-label", "Bot, der eingerichtet wird");
    pick.onchange = () => {
      botId = pick.value;
      enter();
    };
    help.ontoggle = () => openHelp[help.open ? "add" : "delete"](plan[at].id);
    plan.forEach((step, n) => {
      const key = button("", "", () => go(step.id), "setupStep");
      key.append(make("span", "setupMark", String(n + 1)), make("span", "setupName", step.name), make("span", "quiet"));
      // Die Nummer ist nur Schmuck, die Liste zählt selbst.
      key.children[0].setAttribute("aria-hidden", "true");
      track.append(make("li", "", key));
    });
    const main = make("section", "setupMain", name, text, body, help);
    main.setAttribute("aria-labelledby", name.id);
    dialog.append(make("div", "heading", title, shut), make("div", "setupHead", pick, count), make("div", "setupGrid", track, main), say, make("div", "actions", back, next));
    dialog.addEventListener("close", () => {
      renewing = false;
      drawn = "";
      // Ein angefangener Token bleibt nicht im Fenster stehen.
      parts.body.replaceChildren();
    });
    document.body.append(dialog);
    parts = { pick, track, say, count, name, text, body, help, back, next };
  }
  function finish() {
    const bot = current();
    dialog.close();
    if (bot) selectBot(bot.id);
  }
  // Beim Öffnen und nach einem Wechsel geht es dort weiter, wo noch etwas fehlt.
  function enter() {
    const bot = current(),
      open = bot ? plan.findIndex((step) => step.state(bot) === "open") : 0;
    before = null;
    go(plan[open < 0 ? plan.length - 1 : open].id);
  }
  function go(id) {
    const bot = current();
    at = plan.findIndex((step) => step.id === id);
    renewing = false;
    if (id === "test" && bot && !counted.has(bot.id)) counted.set(bot.id, bot.pulse?.commands ?? 0);
    if (id === "backup" && !safety?.found) loadSafetyState();
    drawn = "";
    draw(true);
    dialog.scrollTop = 0;
  }
  function draw(fresh) {
    if (!dialog?.open) return;
    const bot = current();
    if (botId && !bot) {
      // Der Bot wurde inzwischen gelöscht oder die Freigabe ist weg.
      botId = "";
      at = 0;
      drawn = "";
    }
    const { pick, track, say, count, name, text, body, help, back, next } = parts,
      own = editable(),
      list = JSON.stringify([own.map((one) => [one.id, one.name]), !!canCreate()]);
    if (pick.dataset.list !== list) {
      pick.dataset.list = list;
      pick.replaceChildren(...(canCreate() || !own.length ? [new Option("Neuer Bot", "")] : []), ...own.map((one) => new Option(one.name, one.id)));
    }
    pick.value = botId;
    pick.hidden = !own.length;
    const states = plan.map((step) => (bot ? step.state(bot) : "open")),
      mine = states.filter((state) => state !== "admin"),
      done = mine.filter((state) => state === "done").length,
      step = plan[at];
    count.textContent = done + " von " + mine.length + " erledigt";
    [...track.children].forEach((item, n) => {
      const key = item.firstChild,
        [mark, , note] = key.children;
      key.className = "setupStep " + states[n];
      key.disabled = !bot && n > 0;
      if (n === at) key.setAttribute("aria-current", "step");
      else key.removeAttribute("aria-current");
      mark.innerHTML = states[n] === "done" ? icon("check", 13) : String(n + 1);
      note.textContent = { done: ", erledigt", open: ", offen", admin: ", Aufgabe eines Admins" }[states[n]];
    });
    // Wer nicht hinsieht, erfährt so, dass ein Schritt inzwischen erledigt ist.
    if (before) {
      const news = plan.filter((_, n) => states[n] === "done" && before[n] !== "done").map((one) => one.name + " erledigt.");
      if (news.length) say.textContent = news.join(" ");
    }
    before = states;
    back.hidden = !at;
    next.lastChild.textContent = at === plan.length - 1 ? "Fertig" : step.id === "portal" || states[at] === "done" ? "Weiter" : "Später erledigen";
    next.className = states[at] === "done" || step.id === "portal" || at === plan.length - 1 ? "primary" : "outline";
    next.parentElement.hidden = !bot;

    // Der Inhalt bleibt stehen, solange sich an ihm nichts ändert. Sonst wäre eine Eingabe weg.
    const key = JSON.stringify([botId, at, bot ? step.key(bot) : "new"]);
    if (key === drawn) return;
    const held = body.contains(document.activeElement) && (document.activeElement.dataset.name || " ");
    drawn = key;
    name.textContent = step.name;
    text.textContent = step.text;
    body.replaceChildren(...step.build(bot));
    help.querySelector("ul").replaceChildren(...step.help.map((one) => make("li", "", one)));
    help.open = openHelp.has(step.id);
    if (fresh) {
      const field = body.querySelector("form input");
      (field || name).focus({ preventScroll: true });
    } else if (held) {
      const same = [...body.querySelectorAll("[data-name]")].find((el) => el.dataset.name === held && !el.disabled);
      (same || name).focus({ preventScroll: true });
    }
  }
  function openBmiSetup(bot) {
    if (!mayBmiSetup()) return message("Du darfst noch keinen Bot einrichten.");
    if (!dialog) build();
    botId = bot && may(bot, "edit") ? bot.id : "";
    // Der Stand der Sicherungen kann sich seit dem letzten Mal geändert haben.
    if (!safety?.running) safety = null;
    counted = new Map();
    if (!dialog.open) dialog.showModal();
    enter();
  }
  // Die Übersicht bekommt frische Daten, der offene Schritt auch.
  const renewSetup = () => draw();

  function initSetup() {
    const key = button("check", "Geführte Einrichtung", () => {
      const bot = bots.find((one) => one.id === activeId);
      $("#guide").close();
      openBmiSetup(bot && may(bot, "edit") ? bot : editable()[0]);
    }, "primary");
    ($("#guide .jumpGuide") || $("#guide .heading")).prepend(key);
    new MutationObserver(() => (key.hidden = !mayBmiSetup())).observe($("#guide"), { attributes: true, attributeFilter: ["open"] });
  }
  return { initSetup, openBmiSetup, renewSetup, mayBmiSetup };
})();
