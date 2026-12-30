"use strict";
// Schnellsuche, Angeheftetes, Tastenkürzel und Einführung. Nach außen gibt es nur initNavigate()
// und window.openBmiSearch(). Was jemand nicht darf, taucht hier nicht auf, geprüft wird auf dem Server.
function initNavigate() {
  if (window.openBmiSearch) return;
  const MOST_PINS = 20;
  const apple = /Mac|iPhone|iPad/.test(navigator.userAgent);
  const mainKey = apple ? "⌘" : "Strg";
  icons.jumpStar = "M12 3l2.8 5.8 6.2.9-4.5 4.4 1.1 6.3-5.6-3-5.6 3 1.1-6.3L3 9.7l6.2-.9z";

  // Das Konto kann erst später da sein. Bis zur Anmeldung ist hier alles leer und aus.
  let session = null,
    place = "",
    record = blank();
  function blank() {
    return { pins: [], tour: false, keys: true };
  }
  const ready = () => !!me?.signed_in && !document.body.classList.contains("locked");
  function load(at) {
    try {
      const saved = JSON.parse(localStorage.getItem(at)) || {};
      const pins = Array.isArray(saved.pins) ? saved.pins.filter((key) => typeof key === "string" && /^(bot|server|page|do)\/[^\s]{1,200}$/.test(key)) : [];
      return { pins: [...new Set(pins)].slice(0, MOST_PINS), tour: saved.tour === true, keys: saved.keys !== false };
    } catch {
      return blank();
    }
  }
  function store() {
    try {
      const { pins, tour, keys } = record;
      if (!pins.length && !tour && keys) localStorage.removeItem(place);
      else localStorage.setItem(place, JSON.stringify({ pins, tour, keys }));
    } catch {
      // Ohne Speicher gilt es nur bis zum nächsten Laden.
    }
  }
  function sync() {
    if (!ready()) {
      session = null;
      place = "";
      record = blank();
      return false;
    }
    const now = "bmi.jump." + me.profile;
    if (session === me && place === now) return true;
    session = me;
    place = now;
    record = load(now);
    return true;
  }

  // Was sich finden lässt
  const botAt = (id) => bots.find((bot) => bot.id === id);
  const isRunning = (bot) => !["stopped", "error"].includes(bot.status);
  const isLive = (bot, server) => bot.status === "online" && bot.servers.some((s) => s.available && (!server || s.id === server));
  const acts = (bot, server) => mayAdjust(bot) && bot.has_token && bot.servers.length > 0 && (!server || isLive(bot, server));
  const go = (hash) => {
    if (location.hash !== hash) history.pushState(null, "", hash);
    navigate();
  };
  const openTab = (bot, tab) => {
    botTab = tab;
    selectBot(bot.id);
  };
  const builds = (bot) => mayAdjust(bot) && bot.modules.includes("custom");
  const edits = (bot) => may(bot, "edit");
  const owns = (bot) => may(bot, "owner");
  // `main` zeigt die Suche auch ohne eigenes Suchwort, `server` geht auch für einen einzelnen Server.
  const features = [
    { id: "player", symbol: "music", title: "Musik steuern", words: "player wiedergabe lautstärke warteschlange titel lied song pause überspringen skip radio youtube spotify", main: true, server: true, when: (bot, server) => mayAdjust(bot) && bot.modules.includes("music") && isLive(bot, server), run: (bot, server) => openPlayer(bot, server) },
    { id: "actions", symbol: "bolt", title: "Aktionen", words: "auslösen alle befehle ausführen", main: true, server: true, when: acts, run: (bot, server) => openActions(bot, server) },
    { id: "start", symbol: "play", title: "Starten", words: "bot einschalten anschalten hochfahren", main: true, when: (bot) => edits(bot) && bot.has_token && !isRunning(bot), run: (bot) => change(bot.id, "start") },
    {
      id: "stop",
      symbol: "stop",
      title: "Stoppen",
      words: "bot ausschalten anhalten beenden",
      main: true,
      when: (bot) => edits(bot) && bot.has_token && isRunning(bot),
      run: (bot) => ask("Bot stoppen?", "„" + bot.name + "“ geht auf allen Servern offline, bis ihn jemand wieder startet.", "Stoppen", () => change(bot.id, "stop")),
    },
    { id: "wizard", symbol: "sliders", title: "Verwalten", words: "name ändern umbenennen module auswählen einschalten ausschalten regeln rechte", main: true, when: edits, run: (bot) => openWizard(null, bot) },
    { id: "modules", symbol: "grid", title: "Alle Module", words: "funktionen einstellungen einstellen", main: true, when: () => true, run: (bot) => openTab(bot, "modules") },
    { id: "log", symbol: "logs", title: "Protokoll", words: "fehler warnungen log ereignisse prüfen", main: true, when: edits, run: (bot) => openTab(bot, "log") },
    { id: "persona", symbol: "user", title: "Profil & Status", words: "avatar bild banner name aktivität spitzname", when: edits, run: (bot) => openPersona(bot) },
    { id: "share", symbol: "welcome", title: "Freigeben", words: "teilen zugriff rechte personen konten", when: owns, run: (bot) => openShare(bot) },
    { id: "uptime", symbol: "pulse", title: "Verfügbarkeit", words: "ausfälle uptime störung warnung webhook", when: () => !me.guest, run: (bot) => openUptime(bot) },
    { id: "privacy", symbol: "shield", title: "Datenschutz", words: "löschfristen dsgvo daten mitglied auskunft", when: mayAdjust, run: (bot) => openSettings(bot, "privacy") },
    { id: "map", symbol: "network", title: "Auf der Bot-Map zeigen", words: "karte", when: () => !me.guest, run: (bot) => showMap(bot.id) },
    { id: "invite", symbol: "plus", title: "Auf einen Server einladen", words: "hinzufügen verbinden discord", when: (bot) => edits(bot) && bot.status === "online", run: (bot) => inviteBot(bot) },
    { id: "token", symbol: "key", title: "Token eintragen", words: "ändern hinzufügen einrichten", when: (bot) => owns(bot) && !isRunning(bot), run: (bot) => editToken(bot) },
    { id: "aikey", symbol: "key", title: "API-Schlüssel für den KI-Chat", words: "claude ai", when: (bot) => owns(bot) && bot.modules.includes("ai"), run: (bot) => editKey(bot) },
    { id: "sounds", symbol: "music", title: "Soundboard", words: "sounds hochladen geräusche musik", when: (bot) => edits(bot) && bot.modules.includes("music"), run: (bot) => openSounds(bot) },
    { id: "build-commands", symbol: "custom", title: "Eigene Befehle bauen", words: "baukasten slash", when: builds, run: (bot) => openBuilder(bot, "commands") },
    { id: "build-replies", symbol: "mail", title: "Automatische Antworten", words: "baukasten reagieren wörter", when: builds, run: (bot) => openBuilder(bot, "replies") },
    { id: "build-flows", symbol: "arrow", title: "Abläufe", words: "baukasten automatik wenn dann", when: builds, run: (bot) => openBuilder(bot, "flows") },
    { id: "build-planned", symbol: "events", title: "Geplante Nachrichten", words: "baukasten zeitplan uhrzeit", when: builds, run: (bot) => openBuilder(bot, "planned") },
    ...quickActions.map(([key, title, module]) => ({
      id: "act-" + key,
      symbol: symbolOf(actionSymbols[key] || module || "user"),
      title,
      words: "aktion " + key.replace(/-/g, " "),
      server: true,
      when: (bot, server) => acts(bot, server) && (!module || bot.modules.includes(module)),
      run: (bot, server) => openActions(bot, server, key),
    })),
    ...moduleKeys.map((key) => ({
      id: "mod-" + key,
      symbol: icons[key] ? key : "box",
      title: presets[key][0],
      words: "modul einstellungen einstellen " + (commands[key] || ""),
      text: presets[key][1] + " " + (settingForms[key]?.intro || ""),
      module: key,
      server: true,
      when: (bot, server) => !server || (mayAdjust(bot) && bot.modules.includes(key) && adjustable.includes(key)),
      run(bot, server) {
        openModule(bot, key);
        if (!server || !settingsDialog.open || settingsServer.value === server) return;
        settingsServer.value = server;
        loadSettings();
      },
    })),
  ];
  const featureAt = new Map(features.map((feature) => [feature.id, feature]));

  const member = () => !me.guest;
  const pages = [
    ["home", "home", "Übersicht", "start startseite mein bot", () => true, () => go("#home")],
    ["board", "gauge", "Dashboard", "kacheln auslastung", member, () => go("#board")],
    ["bots", "box", "Alle Bots", "liste instanzen", () => true, () => go("#bots")],
    ["map", "network", "Bot-Map", "karte server", member, () => showMap("")],
    ["modules", "grid", "Module", "pakete funktionen", member, () => go("#modules")],
    ["log", "pulse", "Aktivität", "protokoll ereignisse fehler log", member, () => go("#log")],
    ["notices", "bell", "Benachrichtigungen", "diagnose meldungen warnungen fehlerhilfe", () => !!$("#bell:not([hidden])"), () => $("#bell").click()],
    ["metrics", "chart", "Messwerte", "statistik vergleich auslastung diagramme latenz cpu ram befehle", member, () => openMetrics()],
    ["configs", "past", "Verlauf & Kopieren", "konfiguration wiederherstellen vergleichen mehrere bots", () => member() && bots.some((bot) => may(bot, "edit")), () => $("#openConfigs").click()],
    ["public", "globe", "Statusseite", "öffentlich startseite besucher", member, () => go("#public")],
    ["users", "shield", "Verwaltung", "admin", canManage, () => go("#users")],
    ["version", "download", "Version & Updates", "update neu änderungen", member, () => go("#version")],
    ["create", "plus", "Bot erstellen", "neu anlegen hinzufügen", () => !!canCreate(), () => newDraft()],
    ["setup", "check", "Geführte Einrichtung", "einrichten schritt für schritt developer portal token verbinden intents rechte einladen einladung link module funktionstest prüfen sicherung", mayBmiSetup, () => openBmiSetup(botAt(activeId))],
    ["sources", "youtube", "YouTube-Anmeldung & Musikquellen", "youtube cookies adressen musik", mayOpenMusicSources, () => openMusicSources(activeId)],
    ["theme", "sun", "Hell oder dunkel", "farben modus dark light theme", () => true, () => $("#theme").click()],
    ["guide", "help", "Erste Schritte", "hilfe anleitung befehle", () => true, () => $("#guide").showModal()],
    ["keys", "key", "Tastenkürzel", "hilfe tastatur shortcuts", () => true, showKeys],
    ["tour", "play", "Einführung starten", "hilfe rundgang tour", () => true, startTour],
    ...[
      ["self", "user", "Mein Konto", "profil name daten löschen abmelden logout"],
      ["safety", "shield", "Passwort & Anmeldung", "passkey zwei faktor 2fa sicherheit"],
      ["seats", "phone", "Meine Geräte", "sitzungen abmelden logout"],
      ["contact", "mail", "Meine E-Mail-Adresse", "mail benachrichtigung warnung"],
      ["logins", "youtube", "Meine YouTube-Anmeldungen", "cookies youtube zuweisen testen musik"],
      ["look", "sliders", "Darstellung", "farben hell dunkel effekt startseite app installieren"],
      ["outside", "server", "Von außen gesehen", "vorschau statusseite feed"],
    ].map(([key, symbol, title, words]) => ["own-" + key, symbol, title, "konto einstellungen " + words, member, () => openOwn(key)]),
    ...[
      ["accounts", "user", "Konten", "benutzer personen leute"],
      ["groups", "welcome", "Gruppen", "rechte rollen"],
      ["invites", "mail", "Einladungen", "einladen link"],
      ["rules", "shield", "Sicherheit", "passwort regeln zwei faktor"],
      ["mailer", "mail", "E-Mail", "mailserver smtp"],
      ["discord", "bot", "Discord", "anmeldung oauth gäste"],
      ["door", "globe", "HTTPS", "domain zertifikat zugang internet port"],
      ["offsite", "download", "Sicherung", "backup webdav nextcloud"],
      ["feeds", "feeds", "Feeds", "rss"],
      ["legal", "rules", "Rechtliches", "impressum datenschutz"],
      ["watchers", "pulse", "Überwachung", "schlüssel monitoring checkmk"],
      ["safety", "check", "System", "prüfung zustand systemcenter wartung datenbank speicher ffmpeg yt-dlp diagnosebericht"],
      ["entries", "logs", "Verlauf", "änderungen wer"],
    ].map(([key, symbol, title, words]) => [
      "admin-" + key,
      symbol,
      "Verwaltung: " + title,
      "admin einstellungen " + words,
      () => canManage() && !!adminParts[key]?.allowed(),
      () => {
        adminTab = key;
        go("#users");
      },
    ]),
  ].map(([id, symbol, title, words, when, run]) => ({ id, symbol: icons[symbol] ? symbol : "box", title, words, when, run }));
  const pageAt = new Map(pages.map((page) => [page.id, page]));
  function openOwn(tab) {
    showOwn();
    chooseAccount(tab);
    if (!login.open) login.showModal();
  }

  const stateOf = (bot) => (bot.has_token ? labels[bot.status] : "Entwurf");
  const entryOfBot = (bot) => ({
    key: "bot/" + bot.id,
    symbol: "bot",
    title: bot.name,
    note: [stateOf(bot), bot.username].filter(Boolean).join(" · "),
    state: bot.status,
    run: () => selectBot(bot.id),
  });
  function serverMap() {
    const all = new Map();
    for (const bot of bots)
      for (const server of bot.servers) {
        if (!all.has(server.id)) all.set(server.id, { id: server.id, name: server.name || server.id, bots: [] });
        all.get(server.id).bots.push(bot);
      }
    return all;
  }
  const entryOfServer = (server) => ({
    key: "server/" + server.id,
    symbol: "server",
    title: server.name,
    note: "Server · " + server.bots.slice(0, 3).map((bot) => bot.name).join(", ") + (server.bots.length > 3 ? " und " + (server.bots.length - 3) + " weitere" : ""),
    run: () => (me.guest ? selectBot(server.bots[0].id) : showMap("", server.id)),
  });
  function entryOfFeature(feature, bot, server) {
    const off = feature.module && !bot.modules.includes(feature.module),
      at = server && bot.servers.find((s) => s.id === server);
    return {
      key: "do/" + bot.id + "/" + feature.id + (server ? "/" + server : ""),
      symbol: feature.symbol,
      title: feature.title,
      owner: bot.name,
      note: [bot.name, at && (at.name || at.id), feature.module && (off ? "Modul ist aus" : "Modul")].filter(Boolean).join(" · "),
      run() {
        if (pending.has(bot.id)) return message("„" + bot.name + "“ wird gerade geändert. Versuch es gleich noch einmal.");
        feature.run(bot, server);
      },
    };
  }
  const entryOfPage = (page) => ({ key: "page/" + page.id, symbol: page.symbol, title: page.title, note: "", run: page.run });
  // Aus dem gespeicherten Schlüssel wird wieder ein Eintrag, mit den Daten und Rechten von jetzt.
  function resolve(key) {
    const [kind, id, what, server] = key.split("/");
    if (kind === "page") {
      const page = pageAt.get(id);
      return page?.when() ? entryOfPage(page) : null;
    }
    if (kind === "server") {
      const found = serverMap().get(id);
      return found ? entryOfServer(found) : null;
    }
    const bot = botAt(id);
    if (!bot) return null;
    if (kind === "bot") return entryOfBot(bot);
    const feature = featureAt.get(what);
    if (!feature || (server && (!feature.server || !bot.servers.some((s) => s.id === server)))) return null;
    return feature.when(bot, server) ? entryOfFeature(feature, bot, server) : null;
  }

  // Suchen. Umlaute, Akzente und Satzzeichen spielen keine Rolle.
  const cleaned = new Map();
  function clean(text) {
    let plain = cleaned.get(text);
    if (plain !== undefined) return plain;
    plain = text
      .normalize("NFC")
      .toLowerCase()
      .replace(/[äöüß]/g, (letter) => ({ ä: "ae", ö: "oe", ü: "ue", ß: "ss" })[letter])
      .normalize("NFD")
      .replace(/\p{M}+/gu, "")
      .replace(/[^\p{L}\p{N}]+/gu, " ")
      .trim();
    if (cleaned.size > 5000) cleaned.clear();
    cleaned.set(text, plain);
    return plain;
  }
  const wordsOf = (text) => (text ? clean(text).split(" ").filter(Boolean) : []);
  const fillers = new Set("auf bei der die das den dem fuer im in mit von zu zum zur am an und bitte oeffnen oeffne zeigen zeige".split(" "));
  // Zählt Tippfehler: falsche, fehlende, doppelte und vertauschte Buchstaben. Das Wort darf noch weitergehen.
  function slips(typed, word, whole) {
    const b = whole ? word : word.slice(0, typed.length + 1);
    let older = [],
      old = Array.from({ length: b.length + 1 }, (_, i) => i);
    for (let i = 1; i <= typed.length; i++) {
      const row = [i];
      for (let j = 1; j <= b.length; j++) {
        row[j] = Math.min(old[j] + 1, row[j - 1] + 1, old[j - 1] + (typed[i - 1] === b[j - 1] ? 0 : 1));
        if (i > 1 && j > 1 && typed[i - 1] === b[j - 2] && typed[i - 2] === b[j - 1]) row[j] = Math.min(row[j], older[j - 2] + 1);
      }
      older = old;
      old = row;
    }
    return whole ? old[b.length] : Math.min(...old.slice(Math.max(1, typed.length - 1)));
  }
  function isSlip(typed, word) {
    if (typed.length < 3 || /^\d+$/.test(typed)) return false;
    if (typed[0] !== word[0] && typed[0] !== word[1] && typed[1] !== word[0]) return false;
    if (typed.length === 3) return word.length < 5 && slips(typed, word, true) < 2;
    return slips(typed, word, false) <= (typed.length < 8 ? 1 : 2);
  }
  // Wie gut ein Suchwort passt: 0 gar nicht, 100 genau. `slip` heißt, nur mit Tippfehler.
  function hit(typed, { title, words, text }) {
    let best = 0;
    for (const [weight, all] of [[1, wordsOf(title)], [0.6, wordsOf(words)], [0.3, wordsOf(text)]])
      for (const word of all) {
        let score = 0;
        if (word === typed) score = 100;
        else if (word.startsWith(typed)) score = weight < 0.5 && typed.length < 3 ? 0 : 70 + (20 * typed.length) / word.length;
        else if (typed.length > 2 && weight > 0.5 && word.includes(typed)) score = 45;
        best = Math.max(best, score * weight);
      }
    if (best) return { score: best, slip: false };
    for (const [score, all] of [[38, wordsOf(title)], [22, wordsOf(words)]]) if (all.some((word) => isSlip(typed, word))) return { score, slip: true };
    return { score: 0, slip: false };
  }
  // Für jedes Suchwort zählt die Stelle, die am besten passt. Fehlt eines ganz, ist es kein Treffer.
  function join(...marks) {
    let score = 0,
      slip = false;
    for (let i = 0; i < marks[0].length; i++) {
      const best = marks.map((all) => all[i]).reduce((a, b) => (b.score > a.score ? b : a));
      if (!best.score) return null;
      score += best.score;
      slip ||= best.slip;
    }
    return { score: score / marks[0].length, slip };
  }
  // Der Bot, um den es auf der Seite gerade geht.
  function here() {
    if (!$("#home").hidden) return botAt(activeId);
    if (!$("#maps").hidden) return botAt(selectedBot);
  }
  const groupNames = { pins: "Angeheftet", here: "", bots: "Bots", servers: "Server", actions: "Aktionen", modules: "Module", pages: "Seiten & Einstellungen" };
  const groupSizes = { bots: 6, servers: 5, actions: 8, modules: 6, pages: 6 };
  const mainOf = (bot) => features.filter((feature) => feature.main && feature.when(bot)).map((feature) => entryOfFeature(feature, bot));

  function suggestions() {
    const bot = here() || (bots.length === 1 ? bots[0] : null),
      pins = record.pins.map(resolve).filter(Boolean),
      known = new Set(record.pins),
      rest = (all) => all.filter((entry) => !known.has(entry.key));
    return [
      [groupNames.pins, pins],
      [bot ? "Mit " + bot.name : "", bot ? rest(mainOf(bot)).map((entry) => ({ ...entry, note: "" })) : []],
      [groupNames.bots, rest(bots.filter((other) => other !== bot).slice(0, 5).map(entryOfBot))],
      [groupNames.pages, rest(pages.slice(0, 10).filter((page) => page.when()).map(entryOfPage))],
    ].filter(([, all]) => all.length);
  }
  function search(query) {
    let typed = [...new Set(wordsOf(query))].slice(0, 6);
    const telling = typed.filter((word) => !fillers.has(word));
    if (telling.length) typed = telling;
    const found = [],
      current = here(),
      pinned = new Set(record.pins),
      add = (group, key, match, bonus, build) => found.push({ group, key, slip: match.slip, score: match.score + bonus + (pinned.has(key) ? 6 : 0), build });
    // Ein Name nur aus Emojis oder Zeichen: dann zählt er so, wie er dasteht.
    if (!typed.length) {
      const raw = query.trim().toLowerCase(),
        match = { score: 50, slip: false };
      for (const bot of bots) if (bot.name.toLowerCase().includes(raw)) add("bots", "bot/" + bot.id, match, 0, () => entryOfBot(bot));
      for (const server of serverMap().values()) if (server.name.toLowerCase().includes(raw)) add("servers", "server/" + server.id, match, 0, () => entryOfServer(server));
      return rank(found);
    }
    const marksOf = (thing) => typed.map((word) => hit(word, thing)),
      any = (marks) => marks.some((mark) => mark.score),
      // Eine Funktion steht nur dabei, wenn mindestens ein Wort sie meint und nicht den Bot oder Server.
      leads = (own, ...others) => own.some((mark, i) => mark.score && others.every((all) => mark.score >= all[i].score)),
      whole = typed.join(" "),
      full = (title) => (clean(title) === whole ? 30 : 0);
    const featureMarks = features.map((feature) => [feature, marksOf(feature)]).filter(([, marks]) => any(marks)),
      servers = serverMap(),
      serverMarks = new Map([...servers.values()].map((server) => [server.id, marksOf({ title: server.name })]));
    for (const page of pages) {
      const match = join(marksOf(page));
      if (match && page.when()) add("pages", "page/" + page.id, match, 2 + full(page.title), () => entryOfPage(page));
    }
    for (const server of servers.values()) {
      const match = join(serverMarks.get(server.id));
      if (match) add("servers", "server/" + server.id, match, 3 + full(server.name), () => entryOfServer(server));
    }
    for (const bot of bots) {
      const marks = marksOf({ title: bot.name, words: bot.username || "" }),
        match = join(marks),
        meant = any(marks),
        bonus = (bot === current ? 8 : 0) + (bot.status === "online" ? 2 : 0);
      if (match) add("bots", "bot/" + bot.id, match, bonus + 5 + full(bot.name), () => entryOfBot(bot));
      // Ein einzelner Buchstabe passt auf fast jede Funktion, das ginge sonst für alle Bots.
      if (!meant && bot !== current && whole.length < 2) continue;
      for (const [feature, own] of featureMarks) {
        const group = feature.module ? "modules" : "actions",
          extra = bonus + (feature.module ? (bot.modules.includes(feature.module) ? 0 : -15) : 4),
          both = join(marks, own);
        if (both && leads(own, marks) && feature.when(bot)) add(group, "do/" + bot.id + "/" + feature.id, both, extra, () => entryOfFeature(feature, bot));
        if (!feature.server) continue;
        for (const server of bot.servers) {
          const there = serverMarks.get(server.id);
          // Der Server steht nur dabei, wenn ihn jemand genannt hat.
          if (!there.some((mark, i) => mark.score > Math.max(marks[i].score, own[i].score))) continue;
          const all = join(marks, own, there);
          if (all && leads(own, marks, there) && feature.when(bot, server.id)) add(group, "do/" + bot.id + "/" + feature.id + "/" + server.id, all, extra + 2, () => entryOfFeature(feature, bot, server.id));
        }
      }
    }
    return rank(found);
  }
  function rank(found) {
    // Tippfehler zählen nur, wenn es nichts Genaues gibt.
    if (found.some((one) => !one.slip)) found = found.filter((one) => !one.slip);
    found.sort((a, b) => b.score - a.score);
    const groups = new Map(),
      known = new Set();
    for (const { group, key, build } of found) {
      if (!groups.has(group)) groups.set(group, []);
      const list = groups.get(group);
      if (list.length >= groupSizes[group] || known.has(key)) continue;
      known.add(key);
      list.push(build());
    }
    // Wer einen Bot oder Server beim Namen nennt, bekommt gleich dazu, was damit geht.
    const first = found[0];
    if (first && ["bots", "servers"].includes(first.group)) {
      const id = first.key.split("/")[1],
        offers =
          first.group === "bots"
            ? mainOf(botAt(id))
            : (serverMap().get(id)?.bots || []).flatMap((bot) => features.filter((feature) => feature.main && feature.server && feature.when(bot, id)).map((feature) => entryOfFeature(feature, bot, id)));
      const list = groups.get("actions") || [];
      for (const entry of offers) if (list.length < groupSizes.actions && !known.has(entry.key)) list.push(entry);
      if (list.length) groups.set("actions", list);
    }
    return [...groups].filter(([, all]) => all.length).map(([group, all]) => [groupNames[group], all]);
  }

  // Das Fenster der Suche
  const keyCap = (...caps) => make("span", "jumpCaps", ...caps.map((cap) => make("kbd", "", cap)));
  const plain = (symbol, label, action, kind) => {
    const el = button(symbol, "", action, kind);
    el.setAttribute("aria-label", label);
    return el;
  };
  const dialog = make("dialog"),
    input = make("input"),
    list = make("div"),
    none = make("p", "jumpNone"),
    say = make("p", "jumpSay");
  dialog.id = "jump";
  dialog.setAttribute("aria-label", "Schnellsuche");
  Object.assign(input, { id: "jumpInput", type: "text", maxLength: 100, autocomplete: "off", spellcheck: false, autocapitalize: "none", enterKeyHint: "go", placeholder: "Bot, Server, Modul oder Aktion …" });
  for (const [name, value] of Object.entries({ role: "combobox", "aria-label": "Alles durchsuchen", "aria-controls": "jumpList", "aria-haspopup": "grid", "aria-autocomplete": "list", "aria-expanded": "true" })) input.setAttribute(name, value);
  list.id = "jumpList";
  list.setAttribute("role", "grid");
  list.setAttribute("aria-label", "Treffer");
  say.setAttribute("role", "status");
  const top = make("div", "jumpTop");
  top.innerHTML = icon("search", 20);
  top.append(input, plain("x", "Suche schließen", () => dialog.close(), "icon"));
  dialog.append(
    top,
    list,
    none,
    make("div", "jumpFoot", say, make("span", "jumpTips", keyCap("↑", "↓"), "wählen", keyCap("Enter"), "öffnen", keyCap("Umschalt", "Enter"), "anheften")),
  );
  document.body.append(dialog);
  let rows = [],
    chosen = 0;

  function mark(at, byHand) {
    chosen = rows.length ? (at + rows.length) % rows.length : 0;
    rows.forEach(({ row }, n) => row.setAttribute("aria-selected", String(n === chosen)));
    const now = rows[chosen];
    if (!now) return input.removeAttribute("aria-activedescendant");
    input.setAttribute("aria-activedescendant", now.cell.id);
    if (byHand) now.row.scrollIntoView({ block: "nearest" });
  }
  function drawRow(entry) {
    const n = rows.length,
      pinned = record.pins.includes(entry.key),
      cell = make("div", "jumpGo"),
      text = make("span", "jumpText", make("strong", "", entry.title)),
      pin = plain("jumpStar", (pinned ? "Nicht mehr anheften: " : "Anheften: ") + [entry.title, entry.note || entry.owner].filter(Boolean).join(", "), null, "icon jumpPin"),
      side = make("div", "", pin),
      row = make("div", "jumpRow", cell, side);
    cell.id = "jumpCell" + n;
    cell.innerHTML = icon(entry.symbol, 18);
    if (entry.note) text.append(make("small", entry.state ? "status " + entry.state : "", entry.note));
    cell.append(text);
    row.setAttribute("role", "row");
    cell.setAttribute("role", "gridcell");
    side.setAttribute("role", "gridcell");
    pin.setAttribute("aria-pressed", String(pinned));
    pin.tabIndex = -1;
    // Das Suchfeld behält den Fokus, sonst klappt auf dem Handy die Tastatur zu.
    row.onmousedown = (event) => event.preventDefault();
    row.onmousemove = () => chosen !== n && mark(n);
    row.onclick = (event) => (event.target.closest(".jumpPin") ? togglePin(entry) : start(entry));
    rows.push({ row, cell, entry });
    return row;
  }
  function drawSearch(keep) {
    const query = input.value,
      before = keep && rows[chosen]?.entry.key,
      scroll = list.scrollTop,
      groups = query.trim() ? search(query) : suggestions();
    rows = [];
    list.replaceChildren(
      ...groups.map(([name, all], n) => {
        const box = make("div", "jumpGroup"),
          title = make("h3", "", name);
        title.id = "jumpGroup" + n;
        box.setAttribute("role", "rowgroup");
        box.setAttribute("aria-labelledby", title.id);
        title.setAttribute("role", "presentation");
        box.append(title, ...all.map(drawRow));
        return box;
      }),
    );
    list.hidden = !rows.length;
    none.hidden = !!rows.length;
    none.textContent = !connected && !bots.length ? "Deine Bots werden noch geladen." : "Dazu gibt es nichts. Versuch es mit dem Namen eines Bots, Servers oder Moduls.";
    input.setAttribute("aria-expanded", String(!!rows.length));
    mark(before ? Math.max(0, rows.findIndex(({ entry }) => entry.key === before)) : 0);
    list.scrollTop = keep ? scroll : 0;
  }
  function start(entry) {
    if (step()) return nextStep();
    if (dialog.open) dialog.close();
    // Seit dem Zeichnen kann sich etwas geändert haben, auch die Rechte.
    const fresh = sync() && resolve(entry.key);
    if (!fresh) return message("Das geht gerade nicht mehr.");
    openRail(false);
    fresh.run();
  }
  function openSearch(query = "") {
    if (!sync()) return false;
    if (dialog.open) {
      input.focus();
      return true;
    }
    // Über einem offenen Fenster ginge verloren, was dort gerade ausgefüllt wird.
    if (document.querySelector("dialog[open]")) return false;
    openRail(false);
    input.value = typeof query === "string" ? query.slice(0, 100) : "";
    say.textContent = "";
    dialog.showModal();
    drawSearch();
    fitSearch();
    input.focus();
    input.select();
    if (step()?.waits === "open") nextStep();
    return true;
  }
  // Auf dem Handy nimmt die Tastatur Platz weg, den der Browser nicht von selbst abzieht.
  function fitSearch() {
    if (dialog.open && window.visualViewport) dialog.style.setProperty("--jumpTall", Math.round(visualViewport.height) + "px");
  }
  window.visualViewport?.addEventListener("resize", fitSearch);
  input.oninput = () => {
    drawSearch();
    say.textContent = rows.length ? "" : "Keine Treffer.";
    if (step()?.waits === "type" && input.value.trim().length > 2 && rows.length) praise();
  };
  input.onkeydown = (event) => {
    if (event.isComposing) return;
    const to = { ArrowDown: chosen + 1, ArrowUp: chosen - 1, PageDown: Math.min(rows.length - 1, chosen + 6), PageUp: Math.max(0, chosen - 6) }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      return mark(to, true);
    }
    if (event.key !== "Enter") return;
    event.preventDefault();
    const entry = rows[chosen]?.entry;
    if (!entry || event.repeat) return;
    if (event.shiftKey) togglePin(entry);
    else start(entry);
  };
  dialog.addEventListener("click", (event) => event.target === dialog && dialog.close());
  dialog.addEventListener("close", () => {
    if (dialog.open) return;
    list.replaceChildren();
    rows = [];
    input.value = "";
    if (step()?.inside) showStep(steps.findIndex((one, n) => n > stepAt && !one.inside));
  });
  window.openBmiSearch = openSearch;

  // Angeheftetes steht über den eigenen Bots in der Seitenleiste.
  const pinBox = make("div", "", make("div", "sideLabel", make("span", "", "Angeheftet"))),
    pinList = make("div");
  pinBox.id = "jumpPins";
  pinBox.hidden = true;
  pinBox.append(pinList);
  $("#rail .botGroup").prepend(pinBox);
  function togglePin(entry) {
    if (!sync()) return;
    const on = !record.pins.includes(entry.key);
    if (on) {
      // Was es gerade nicht gibt, macht zuerst Platz.
      if (record.pins.length >= MOST_PINS) record.pins = record.pins.filter(resolve);
      if (record.pins.length >= MOST_PINS) return void (say.textContent = "Mehr als " + MOST_PINS + " Einträge lassen sich nicht anheften.");
      record.pins.push(entry.key);
    } else record.pins = record.pins.filter((key) => key !== entry.key);
    store();
    drawPins();
    say.textContent = "„" + entry.title + (entry.owner ? " · " + entry.owner : "") + (on ? "“ angeheftet." : "“ nicht mehr angeheftet.");
    if (dialog.open) drawSearch(true);
    if (step()?.waits === "pin") praise();
  }
  function drawPins() {
    if (connected) {
      // Zu Bots, die dieses Konto nicht mehr sieht, bleibt nichts gespeichert.
      const left = record.pins.filter((key) => !/^(bot|do)\//.test(key) || botAt(key.split("/")[1]));
      if (left.length < record.pins.length) {
        record.pins = left;
        store();
      }
    }
    const all = record.pins.map(resolve).filter(Boolean),
      at = Array.from(pinList.children).indexOf(document.activeElement);
    pinBox.hidden = !all.length;
    pinList.replaceChildren(
      ...all.map((entry) => {
        const text = entry.owner ? entry.owner + ": " + entry.title : entry.title,
          row = button(entry.symbol, "", () => start(entry), "shortcut" + (entry.state ? " " + entry.state : ""));
        row.append(make("span", "", text));
        if (entry.state) row.append(make("i"));
        row.title = entry.note && !entry.owner ? text + " · " + entry.note : text + (entry.note.split(" · ")[1] ? " · " + entry.note.split(" · ")[1] : "");
        return row;
      }),
    );
    if (at >= 0) pinList.children[Math.min(at, all.length - 1)]?.focus({ preventScroll: true });
  }

  // Knopf in der Leiste oben
  const opener = button("search", "", () => openSearch(), "");
  opener.id = "jumpOpen";
  opener.title = "Alles durchsuchen";
  opener.setAttribute("aria-label", "Suchen");
  opener.setAttribute("aria-keyshortcuts", apple ? "Meta+K" : "Control+K");
  opener.append(make("span", "", "Suchen"), keyCap(mainKey, "K"));
  $(".bar .right").prepend(opener);

  // Tastenkürzel
  const jumps = { h: "home", d: "board", b: "bots", k: "map", m: "modules", a: "log", s: "public", v: "users" };
  const help = make("dialog"),
    helpBody = make("div", "jumpHelp"),
    single = Object.assign(make("input", "switch"), { type: "checkbox" });
  help.id = "jumpKeys";
  help.setAttribute("aria-labelledby", "jumpKeysTitle");
  const helpTitle = make("h2", "", "Tastenkürzel");
  helpTitle.id = "jumpKeysTitle";
  help.append(
    make("div", "heading", helpTitle, plain("x", "Schließen", () => help.close(), "icon")),
    helpBody,
    make("label", "check", single, "Kürzel mit einzelnen Tasten verwenden"),
    make("small", "", "Schalte das aus, wenn du mit Sprachsteuerung arbeitest oder dich oft vertippst. " + mainKey + " + K geht immer."),
    make("div", "actions", button("play", "Einführung starten", () => (help.close(), startTour()))),
  );
  document.body.append(help);
  single.onchange = () => {
    if (!sync()) return;
    record.keys = single.checked;
    store();
    drawKeys();
  };
  function drawKeys() {
    single.checked = record.keys;
    const table = (title, off, all) => {
      const box = make("dl", off ? "jumpOff" : "");
      for (const [caps, text] of all) box.append(make("div", "", make("dt", "", keyCap(...caps)), make("dd", "", text)));
      return make("section", "", make("h3", "", title), box);
    };
    helpBody.replaceChildren(
      table("Suche", false, [
        [[mainKey, "K"], "Suche öffnen und schließen"],
        [["↑", "↓"], "Treffer wählen"],
        [["Enter"], "Treffer öffnen"],
        [["Umschalt", "Enter"], "Treffer anheften oder lösen"],
      ]),
      table("Überall", !record.keys, [
        [["/"], "Suche öffnen"],
        [["?"], "Diese Übersicht zeigen"],
        ...(bots.length > 1 ? [[["J"], "Nächster Bot"], [["K"], "Vorheriger Bot"]] : []),
        [["L"], "Seitenleiste auf- und zuklappen"],
      ]),
      table("Erst G, dann …", !record.keys, [
        ...Object.entries(jumps)
          .filter(([, id]) => pageAt.get(id).when())
          .map(([key, id]) => [["G", key.toUpperCase()], pageAt.get(id).title]),
        [["G", "1–9"], "Angeheftetes öffnen"],
      ]),
    );
  }
  function showKeys() {
    if (!sync() || document.querySelector("dialog[open]")) return;
    drawKeys();
    help.showModal();
  }
  help.addEventListener("click", (event) => event.target === help && help.close());

  let leading = 0;
  // J und K wechseln den Bot, auf jeder anderen Seite führen sie erst einmal zum gewählten.
  function turn(by) {
    if (!bots.length) return;
    const at = bots.findIndex((bot) => bot.id === activeId);
    selectBot(bots[$("#home").hidden ? Math.max(0, at) : (at + by + bots.length) % bots.length].id);
  }
  addEventListener("keydown", (event) => {
    if (event.defaultPrevented || event.isComposing || event.altKey || step()) return;
    const key = event.key.toLowerCase(),
      letter = /^[a-z]$/.test(key) || !/^Key[A-Z]$/.test(event.code) ? key : event.code.slice(3).toLowerCase();
    if (event.ctrlKey || event.metaKey) {
      // Am Mac löscht Ctrl+K in Textfeldern den Rest der Zeile.
      if (letter !== "k" || event.shiftKey || !(apple ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey) || !ready()) return;
      event.preventDefault();
      if (event.repeat) return;
      if (dialog.open) dialog.close();
      else openSearch();
      return;
    }
    if (event.repeat || !sync() || !record.keys || sheet || document.querySelector("dialog[open]")) return;
    if (event.target.closest?.("input, textarea, select, [contenteditable]")) return;
    const led = Date.now() - leading < 1500;
    leading = 0;
    let action;
    if (led) {
      const page = pageAt.get(jumps[letter]);
      if (page?.when()) action = page.run;
      else if (/^[1-9]$/.test(key)) {
        const entry = record.pins.map(resolve).filter(Boolean)[key - 1];
        if (entry) action = () => start(entry);
      }
    } else if (letter === "g" && !event.shiftKey) action = () => (leading = Date.now());
    else if (key === "/") action = () => openSearch();
    else if (key === "?") action = showKeys;
    else if (!event.shiftKey) action = { j: () => turn(1), k: () => turn(-1), l: () => $("#burger").click() }[letter];
    if (!action) return;
    event.preventDefault();
    action();
  });

  // In „Erste Schritte“ stehen Einführung und Kürzel gleich oben.
  $("#guide .heading").after(
    make(
      "div",
      "jumpGuide",
      button("play", "Einführung starten", () => ($("#guide").close(), startTour())),
      button("key", "Tastenkürzel", () => ($("#guide").close(), showKeys())),
      button("search", "Suchen", () => ($("#guide").close(), openSearch())),
    ),
  );

  // Einführung. Sie zeigt auf die echten Knöpfe und lässt sich jederzeit beenden.
  let steps = [],
    stepAt = -1,
    frame = 0;
  const step = () => steps[stepAt];
  const tour = make("div"),
    shield = make("div", "jumpShield"),
    ring = make("div", "jumpRing"),
    card = make("div", "jumpCard"),
    cardCount = make("small"),
    cardTitle = make("h3"),
    cardText = make("p"),
    cardGood = make("p", "jumpGood", "Genau so."),
    cardNext = button("", "Weiter", () => nextStep(true), "primary"),
    cardEnd = button("", "Beenden", () => endTour(), "text");
  tour.id = "jumpTour";
  tour.popover = "manual";
  cardTitle.id = "jumpCardTitle";
  cardText.id = "jumpCardText";
  card.setAttribute("role", "dialog");
  card.setAttribute("aria-labelledby", cardTitle.id);
  card.setAttribute("aria-describedby", cardText.id);
  cardText.setAttribute("aria-live", "polite");
  cardGood.setAttribute("role", "status");
  card.append(cardCount, cardTitle, cardText, cardGood, make("div", "actions", cardEnd, cardNext));
  tour.append(shield, ring, card);

  const seen = (el) => (el && el.getClientRects().length && getComputedStyle(el).visibility !== "hidden" ? el : null);
  function plan() {
    const bot = here() || bots[0],
      example = bot ? bot.name + (bot.modules.includes("music") ? " Musik" : " Module") : "Hilfe";
    return [
      {
        title: "Alles an einem Ort",
        text: "Die Suche findet Bots, Server, Module, Einstellungen und Aktionen. Öffne sie jetzt" + (drawer.matches ? "." : ", mit einem Klick oder mit " + mainKey + " + K."),
        target: () => seen(opener) || Array.from(document.querySelectorAll("[data-bmi-search]")).find(seen),
        waits: "open",
        next: () => openSearch(),
      },
      {
        title: "Tippe los",
        text: "Zum Beispiel „" + example + "“. Kleine Tippfehler sind kein Problem. Während der Einführung öffnet sich dabei nichts.",
        target: () => top,
        inside: true,
        waits: "type",
        focus: input,
        next() {
          if (!input.value.trim()) {
            input.value = example;
            drawSearch();
          }
          showStep(stepAt + 1);
        },
      },
      {
        title: "Anheften, was du oft brauchst",
        text: "Der Stern merkt sich Bots, Server und Aktionen. Das gilt nur für dein Konto in diesem Browser. Probier es aus oder geh weiter.",
        target: () => seen(rows[chosen]?.row.querySelector(".jumpPin")),
        inside: true,
        waits: "pin",
      },
      {
        title: "Deine Bots",
        text: drawer.matches ? "Im Menü stehen alle Seiten und deine Bots, darüber dein Angeheftetes." : "Hier wechselst du zwischen deinen Bots. Was du anheftest, steht darüber.",
        target: () => (drawer.matches ? seen($("#burger")) || seen($(".dockMore")) : seen($("#rail .botGroup"))),
      },
      ...(bot
        ? [
            {
              title: bot.name,
              text: me.guest
                ? "Auf dieser Seite stellst du den Bot für deine Server ein."
                : edits(bot)
                  ? "Auf dieser Seite startest du den Bot, löst Aktionen aus und stellst seine Module ein."
                  : "Auf dieser Seite siehst du, wie es dem Bot geht und was er kann.",
              enter: () => $("#home").hidden && selectBot(bot.id),
              target: () => seen($("#home .workspaceHeader")),
            },
          ]
        : canCreate()
          ? [{ title: "Dein erster Bot", text: "Hier startet die Einrichtung. Sie führt dich Schritt für Schritt bis zum ersten Befehl.", enter: () => go("#home"), target: () => seen($("#home .firstBot button")) }]
          : []),
      {
        title: "Das war’s",
        text: seen($("#help")) ? "Hilfe, Tastenkürzel und diese Einführung findest du jederzeit hier." : "Hilfe und diese Einführung findest du jederzeit im Menü.",
        // Auf dem Handy steht die Hilfe im Menü.
        target: () => seen($("#help")) || seen($(".dockMore")) || seen($("#burger")),
        last: true,
      },
    ];
  }
  function startTour() {
    if (!sync() || step() || document.querySelector("dialog[open]")) return;
    invite.remove();
    closeSheet();
    openRail(false);
    steps = plan();
    showStep(0);
    frame = requestAnimationFrame(follow);
  }
  function showStep(at) {
    stepAt = at;
    const now = step();
    if (!now) return endTour();
    if (now.inside && !dialog.open) openSearch();
    if (!now.inside && dialog.open) dialog.close();
    now.enter?.();
    // Im offenen Fenster wäre alles außerhalb gesperrt.
    const home = now.inside ? dialog : document.body;
    if (tour.parentElement !== home) home.append(tour);
    if (!tour.matches(":popover-open")) tour.showPopover();
    cardCount.textContent = at + 1 + " von " + steps.length;
    cardTitle.textContent = now.title;
    cardText.textContent = now.text;
    cardGood.hidden = true;
    cardNext.textContent = now.last ? "Fertig" : "Weiter";
    cardEnd.hidden = !!now.last;
    now.target()?.scrollIntoView({ block: "nearest" });
    aim();
    (now.focus || cardNext).focus({ preventScroll: true });
  }
  function nextStep(byButton) {
    const now = step();
    if (now?.last) return endTour();
    if (byButton && now?.next) return now.next();
    showStep(stepAt + 1);
  }
  function praise() {
    cardGood.hidden = false;
  }
  function endTour() {
    cancelAnimationFrame(frame);
    steps = [];
    stepAt = -1;
    tour.remove();
    if (dialog.open) dialog.close();
    if (!sync()) return;
    record.tour = true;
    store();
    seen(opener)?.focus({ preventScroll: true });
  }
  // Das Ziel kann sich bewegen oder neu gezeichnet werden, deshalb misst jedes Bild neu.
  function aim() {
    const now = step(),
      el = now.target(),
      wide = document.documentElement.clientWidth,
      tall = innerHeight,
      { offsetWidth: w, offsetHeight: h } = card;
    ring.hidden = !el;
    shield.classList.toggle("dim", !el);
    if (!el) {
      shield.style.clipPath = "";
      return Object.assign(card.style, { left: (wide - w) / 2 + "px", top: Math.max(12, (tall - h) / 2) + "px" });
    }
    const at = el.getBoundingClientRect(),
      x = Math.max(4, at.left - 6),
      y = Math.max(4, at.top - 6),
      right = Math.min(wide - 4, at.right + 6),
      bottom = Math.min(tall - 4, at.bottom + 6);
    Object.assign(ring.style, { left: x + "px", top: y + "px", width: right - x + "px", height: bottom - y + "px" });
    // Nur was jetzt dran ist, lässt sich anklicken.
    shield.style.clipPath = now.waits ? `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${x}px ${y}px, ${right}px ${y}px, ${right}px ${bottom}px, ${x}px ${bottom}px, ${x}px ${y}px)` : "";
    let left = Math.min(Math.max(12, (x + right) / 2 - w / 2), wide - w - 12),
      up = bottom + 12;
    if (up + h > tall - 12) up = y - h - 12;
    if (up < 12) {
      // Weder darunter noch darüber ist Platz.
      up = Math.max(12, Math.min(y, tall - h - 12));
      if (right + 12 + w <= wide - 12) left = right + 12;
      else up = tall - h - 12;
    }
    Object.assign(card.style, { left: left + "px", top: up + "px" });
  }
  function follow() {
    if (!step()) return;
    aim();
    frame = requestAnimationFrame(follow);
  }
  addEventListener(
    "keydown",
    (event) => {
      const now = step();
      if (!now) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        return endTour();
      }
      const search = event.key.toLowerCase() === "k" && (apple ? event.metaKey : event.ctrlKey);
      if (search) {
        event.preventDefault();
        event.stopPropagation();
        return now.waits === "open" ? void openSearch() : undefined;
      }
      if (event.key !== "Tab") return;
      // Der Fokus bleibt bei der Karte und dem, worauf sie zeigt.
      event.preventDefault();
      event.stopPropagation();
      const el = now.waits && now.target(),
        inner = el ? (el.matches("button, input") ? [el] : [...el.querySelectorAll("button, input")]) : [],
        all = [...inner, cardEnd, cardNext].filter(seen);
      all[(all.indexOf(document.activeElement) + (event.shiftKey ? -1 : 1) + all.length) % all.length]?.focus();
    },
    true,
  );

  // Ein Angebot am Anfang der Seite, bis jemand Ja oder Nein sagt. Es verdeckt nichts.
  const invite = make("section", "workspacePanel");
  invite.id = "jumpInvite";
  invite.setAttribute("aria-label", "Einführung");
  invite.append(
    make("div", "", make("strong", "", "Neu: Finde alles mit einer Suche"), make("small", "", "Eine kurze Einführung zeigt dir Suche, Favoriten und Hilfe. Sie dauert etwa eine Minute.")),
    button("play", "Zeig’s mir", () => startTour(), "primary"),
    button(
      "",
      "Nein danke",
      () => {
        invite.remove();
        if (!sync()) return;
        record.tour = true;
        store();
        opener.focus({ preventScroll: true });
      },
      "text",
    ),
  );

  // Anmelden, Abmelden, anderer Name und neue Daten
  let shown = null;
  function renew() {
    const on = sync();
    if (!on) {
      if (step()) endTour();
      for (const one of [dialog, help]) if (one.open) one.close();
      invite.remove();
      pinList.replaceChildren();
      pinBox.hidden = true;
      shown = null;
      return;
    }
    if (shown !== me) {
      shown = me;
      // Ein anderes Konto sieht nichts vom vorigen.
      if (step()) endTour();
      if (dialog.open) dialog.close();
      invite.remove();
      if (!record.tour) $(".wrap").prepend(invite);
    }
    drawPins();
    if (dialog.open) drawSearch(true);
    if (help.open) drawKeys();
  }
  new MutationObserver(() => ready() !== !!shown && renew()).observe(document.body, { attributes: true, attributeFilter: ["class"] });
  // Bei neuen Daten baut app.js diese Liste neu, nach einem neuen Namen den Titel des Kontos.
  const watcher = new MutationObserver(renew);
  for (const el of [$("#shortcuts"), $("#loginTitle")]) watcher.observe(el, { childList: true });
  addEventListener("storage", (event) => {
    if (!place || (event.key !== place && event.key !== null)) return;
    record = load(place);
    if (record.tour && !step()) invite.remove();
    renew();
  });
  renew();
}
