// Die Glocke: was neu ist, was dagegen hilft und wie es dem System geht.
// Gelesen wird nur, was das Konto ohnehin sehen darf. Läuft nach board.js, alles steckt in einer Funktion.
"use strict";

function initNotices() {
  if ($("#bell")) return;
  Object.assign(icons, { bell: "M5 17h14l-2-3v-4a5 5 0 0 0-10 0v4z M10 20.5h4 M12 5V3" });

  const MINUTE = 60000,
    DAY = 86400000,
    // Neue Meldungen verrät schon die Bot-Liste. Nur zur Sicherheit wird ab und zu trotzdem gefragt.
    REST = 5 * MINUTE,
    PAUSE = 15000,
    CHECKS = 6 * 60 * MINUTE,
    SHOWN = 40,
    MOST_BOTS = 40,
    // Dazu steht schon etwas Genaueres in der Liste.
    QUIET = ["Bot startet", "Bot angehalten"];

  const bell = make("button", "icon"),
    count = make("b", "bellCount"),
    // Für Vorleseprogramme: nur, wenn etwas dazukommt.
    spoken = make("span", "bellSpoken");
  Object.assign(bell, { type: "button", id: "bell", title: "Benachrichtigungen", hidden: true });
  bell.setAttribute("aria-haspopup", "dialog");
  bell.setAttribute("aria-label", "Benachrichtigungen");
  bell.innerHTML = icon("bell", 18);
  count.hidden = true;
  count.setAttribute("aria-hidden", "true");
  bell.append(count);
  spoken.setAttribute("role", "status");
  $(".bar .right").prepend(bell, spoken);

  // Alles hier gehört zu einem Konto und verschwindet mit der Abmeldung.
  let owner, turn, notes, safety, load, failed, seenBots, signature, lastNotes, nextNotes, nextChecks, busy, checking, read, unread, timer;
  // Das Fenster entsteht beim ersten Öffnen.
  let dialog, parts, choose, part, shown, viewed, drawn, only, most, opened, checkedBot, results;
  function reset() {
    clearInterval(timer);
    turn = (turn || 0) + 1;
    owner = null;
    notes = { trouble: [], events: [], program: [] };
    safety = load = seenBots = null;
    failed = signature = drawn = only = "";
    lastNotes = nextNotes = nextChecks = unread = 0;
    busy = checking = viewed = false;
    read = { at: 0, marks: new Set() };
    shown = [];
    most = SHOWN;
    opened = new Set();
    checkedBot = "";
    results = null;
    if (dialog?.open) dialog.close();
    parts?.news.replaceChildren();
    parts?.health.replaceChildren();
    bell.hidden = true;
    spoken.textContent = "";
  }

  // Was gelesen ist, merkt sich der Browser: ein Zeitpunkt und Prüfzahlen, keine Texte und keine Namen.
  function digest(text) {
    let sum = 0x811c9dc5;
    for (const letter of text) sum = Math.imul(sum ^ letter.codePointAt(0), 0x01000193);
    return (sum >>> 0).toString(36);
  }
  const place = () => "bmi.notices." + owner;
  function recall() {
    try {
      const { at, marks } = JSON.parse(localStorage.getItem(place()));
      if (Number.isFinite(at) && Array.isArray(marks)) return { at, marks: new Set(marks) };
    } catch {
      // Ohne Speicher gilt es nur bis zum nächsten Laden.
    }
    // Beim ersten Mal ist nicht gleich die ganze letzte Woche neu.
    return { at: Date.now() - DAY, marks: new Set() };
  }
  function keep() {
    try {
      localStorage.setItem(place(), JSON.stringify({ at: read.at, marks: [...read.marks].slice(-60) }));
    } catch {
      // Siehe oben.
    }
  }
  addEventListener("storage", (event) => {
    if (!owner || event.key !== place()) return;
    read = recall();
    renew();
  });

  // Rechte
  const botBy = (id) => bots.find((bot) => bot.id === id),
    logsOf = (bot) => !!bot && !me.guest && may(bot, "edit"),
    isRunning = (bot) => !["stopped", "error"].includes(bot.status),
    adminMay = (name) => !me.guest && !!adminParts[name].allowed();

  // Daten holen. Bei verborgenem Tab passiert nichts.
  const account = () => (me?.signed_in && !document.body.classList.contains("locked") ? me.profile : null);
  function sync() {
    const now = account();
    if (now === owner) return;
    reset();
    owner = now;
    if (!now) return;
    read = recall();
    // Sonst rutscht der Anfang mit jedem Laden weiter.
    keep();
    bell.hidden = false;
    timer = setInterval(tick, 5000);
    renew();
    tick();
  }
  function tick() {
    sync();
    if (!owner || document.hidden || !connected) return;
    const now = Date.now();
    if (bots !== seenBots) {
      seenBots = bots;
      const next = JSON.stringify(bots.map((bot) => [bot.id, bot.name, bot.level, bot.status, bot.error, bot.pulse?.trouble]));
      if (next !== signature) {
        signature = next;
        nextNotes = Math.min(nextNotes, lastNotes + PAUSE);
        renew();
      }
    }
    if (!busy && now >= nextNotes) loadNotes();
    if (me.admin && !checking && now >= nextChecks) loadChecks();
  }
  async function loadNotes() {
    const mine = turn,
      ask = (path, wanted) => (wanted ? request(path, "GET", undefined, "/api") : []),
      logs = !me.guest && (me.admin || bots.some(logsOf)),
      // Fehlt die Auskunft einmal, bleibt der letzte Stand.
      logins = loadLogins().catch(() => {});
    busy = true;
    lastNotes = Date.now();
    nextNotes = lastNotes + REST;
    const [trouble, activity, program] = await Promise.allSettled([ask("/trouble", logs), ask("/activity", logs), ask("/log", me.admin)]);
    await logins;
    if (mine !== turn) return;
    busy = false;
    if (trouble.value) notes.trouble = trouble.value;
    if (activity.value) notes.events = activity.value.filter((entry) => entry.level === "info" && !entry.area && !QUIET.includes(entry.text));
    if (program.value) notes.program = program.value.filter((entry) => ["warn", "error"].includes(entry.level));
    const bad = [trouble, activity, program].find((answer) => answer.reason);
    failed = bad ? bad.reason.message : "";
    if (bad) nextNotes = lastNotes + MINUTE;
    renew();
  }
  // Die Prüfung des Servers, nur für Admins. Sie sagt auch, ob es eine neue Version gibt.
  async function loadChecks() {
    const mine = turn;
    checking = true;
    nextChecks = Date.now() + CHECKS;
    try {
      const next = await request("/safety", "GET", undefined, "/api", 60000);
      if (mine !== turn) return;
      safety = next;
      if (next.release) showFresh(next.release.on && next.release.link ? next.release.latest : null);
    } catch {
      if (mine !== turn) return;
      nextChecks = Date.now() + 10 * MINUTE;
    }
    checking = false;
    renew();
  }

  // Sprünge und Handgriffe. `who` sagt, wer es sonst kann. Fehlt der Eintrag, passt er gerade nicht.
  function go(hash) {
    if (location.hash !== hash) history.pushState(null, "", hash);
    navigate();
  }
  function handle(key, bot, entry = {}) {
    // Zwischen Anzeige und Klick kann sich der Bot geändert haben.
    const fresh = (action) => () => {
        const now = botBy(bot.id);
        if (now) action(now);
        else message("Diesen Bot siehst du nicht mehr.");
      },
      edits = logsOf(bot),
      owns = edits && may(bot, "owner"),
      admin = (name, caption) => ({
        may: adminMay(name),
        who: "ein Admin",
        symbol: "shield",
        caption,
        run() {
          adminTab = name;
          go("#users");
        },
      });
    const forBot = {
      token: () => ({ may: owns, who: "der Besitzer des Bots", symbol: "key", caption: "Token ändern", run: fresh(editToken) }),
      ai: () => ({ may: owns, who: "der Besitzer des Bots", symbol: "key", caption: "Schlüssel hinterlegen", run: fresh(editKey) }),
      portal: () => ({
        may: owns,
        who: "der Besitzer des Bots",
        symbol: "globe",
        caption: "Developer Portal öffnen",
        stay: true,
        run: () => window.open("https://discord.com/developers/applications", "_blank", "noopener,noreferrer"),
      }),
      start: () => bot.has_token && !isRunning(bot) && { may: edits, who: "jemand, der den Bot verwaltet", symbol: "play", caption: "Starten", stay: true, run: fresh((now) => change(now.id, "start")) },
      restart: () => bot.has_token && isRunning(bot) && { may: edits, who: "jemand, der den Bot verwaltet", symbol: "play", caption: "Neu starten", stay: true, run: fresh(restart) },
      check: () => bot.has_token && { may: edits, who: "jemand, der den Bot verwaltet", symbol: "shield", caption: "Bot prüfen", stay: true, run: fresh((now) => checkBot(now.id)) },
      invite: () => ({ may: edits, who: "jemand, der den Bot verwaltet", symbol: "server", caption: "Bot neu einladen", stay: true, run: fresh(inviteBot) }),
      map: () => !me.guest && { may: true, symbol: "network", caption: "Zur Bot-Map", run: fresh((now) => showMap(now.id)) },
      modules: () => ({ may: edits, who: "jemand, der den Bot verwaltet", symbol: "sliders", caption: "Module wählen", run: fresh((now) => openWizard(null, now)) }),
      uptime: () => !me.guest && { may: true, symbol: "pulse", caption: "Warnungen des Bots", run: fresh(openUptime) },
      settings: () =>
        presets[entry.area] && {
          may: mayAdjust(bot),
          who: "jemand, der den Bot verwaltet",
          symbol: "sliders",
          caption: "Einstellungen: " + presets[entry.area][0],
          run: fresh((now) => {
            // Das Fenster zeigt zuerst den Server, um den es geht.
            const first = now.servers.find((server) => server.id === entry.server),
              servers = first ? [first, ...now.servers.filter((server) => server !== first)] : now.servers;
            openModule({ ...now, servers }, entry.area);
          }),
        },
      log: () => edits && { may: true, symbol: "logs", caption: "Warnungen im Protokoll", run: () => openBmiWarnings(bot.id) },
    };
    if (forBot[key]) return bot ? forBot[key]() : null;
    return {
      cookies: () => ({ may: mayOpenMusicSources(), who: "ein Bot-Besitzer", symbol: "youtube", caption: "Musikquellen und Cookies", run: () => openMusicSources(bot?.id || activeId) }),
      logins: () => ({ may: true, symbol: "youtube", caption: "Anmeldungen öffnen", run: openLogins }),
      health: () => ({ may: true, symbol: "gauge", caption: "Diagnose ansehen", stay: true, run: () => choose("health") }),
      version: () => !me.guest && { may: true, symbol: "download", caption: "Zum Update", run: () => go("#version") },
      activity: () => !me.guest && { may: true, symbol: "pulse", caption: "Aktivität öffnen", run: () => go("#log") },
      reload: () => ({ may: true, symbol: "arrow", caption: "Seite neu laden", run: () => location.reload() }),
      door: () => admin("door", "HTTPS öffnen"),
      accounts: () => admin("accounts", "Konten öffnen"),
      offsite: () => admin("offsite", "Sicherung öffnen"),
      mailer: () => admin("mailer", "E-Mail öffnen"),
      legal: () => admin("legal", "Rechtliches öffnen"),
      discord: () => admin("discord", "Discord öffnen"),
      entries: () => admin("entries", "Verlauf öffnen"),
      safety: () => admin("safety", "System öffnen"),
    }[key]();
  }
  function actionRow(keys, bot, entry) {
    const all = [...new Set(keys)].map((key) => handle(key, bot, entry)).filter(Boolean),
      row = make("div", "noticeTools"),
      first = all[0];
    for (const { symbol, caption, run, stay } of all.filter((one) => one.may))
      row.append(
        button(symbol, caption, () => {
          if (!stay) dialog.close();
          run();
        }),
      );
    // Fehlt das Recht für den wichtigsten Schritt, soll niemand vergeblich suchen.
    return [first && !first.may && make("p", "noticeWho", "Das kann nur " + first.who + "."), row.children.length && row].filter(Boolean);
  }

  // Was hinter einer Meldung steckt. Die erste passende Regel gilt: [Muster, Grund, Schritte, Handgriffe].
  const WAIT = ["Warte ein paar Minuten, der Bot versucht es von selbst wieder.", "Bleibt es dabei, sieh auf discordstatus.com nach, ob Discord gestört ist, und prüfe die Internetverbindung des Servers."];
  const botHelp = [
    [/lehnt das Token ab|Token nicht lesbar/i, "Der Bot kann sich nicht bei Discord anmelden. Meist wurde sein Token im Developer Portal neu erzeugt.", ["Öffne im Developer Portal deine Anwendung und erzeuge unter „Bot“ ein neues Token.", "Hinterlege es hier und starte den Bot."], ["token", "portal"]],
    [/\bIntents?\b/i, "Discord gibt dem Bot bestimmte Daten erst frei, wenn du es im Developer Portal erlaubst.", ["Öffne dort deine Anwendung und dann „Bot“.", "Schalte unter „Privileged Gateway Intents“ die genannten Intents ein und speichere.", "Starte den Bot neu."], ["portal", "restart", "start", "check"]],
    [/API-Schlüssel|KI-Chat: Fehler 40[13]/i, "Der KI-Chat hat keinen gültigen API-Schlüssel.", ["Erzeuge beim Anbieter einen neuen Schlüssel.", "Hinterlege ihn hier. Er gilt sofort."], ["ai"]],
    [/Guthaben|KI-Chat: Fehler 402/i, "Das Konto beim Anbieter des KI-Chats ist leer.", ["Lade dort Guthaben auf.", "Mit „Fragen je Mitglied und Tag“ und einem kleineren Modell hältst du die Kosten niedrig."], ["settings"]],
    [/KI-Chat: Fehler/i, "Der Anbieter des KI-Chats hat die Anfrage nicht beantwortet, oft wegen Überlastung.", ["Versuche es in ein paar Minuten noch einmal.", "Passiert es ständig, wähle in den Einstellungen ein anderes Modell."], ["settings"]],
    [/Sign in|not a bot|cookies|Anmeldung (verlangt|nötig|nicht mehr an)|confirm your age/i, "Die Seite gibt den Titel nur angemeldeten Nutzern.", ["Hinterlege unter „Musikquellen“ Cookies eines eigenen Kontos für diese Seite.", "Sind schon welche da, sind sie vermutlich abgelaufen. Lade neue hoch."], ["cookies"]],
    [/yt-dlp.*(private video|video unavailable|not available|removed|copyright)|Video ist privat/i, "Der Titel ist privat, gelöscht oder in diesem Land gesperrt. Am Bot liegt es nicht.", ["Nimm einen anderen Link zum selben Titel."], []],
    [/yt-dlp.*(unsupported url|is not a valid url)/i, "Von dieser Seite kann der Bot nichts laden.", ["Nimm einen Link von einer anderen Seite oder lade die Datei mit /upload hoch."], []],
    [/yt-dlp/i, "Der Bot konnte den Titel nicht laden. Oft hat die Seite etwas geändert, und yt-dlp ist dafür zu alt.", ["Versuche es mit einem anderen Titel. Geht der, liegt es nur an diesem Link.", "Geht keiner, sieh in der Diagnose nach, wie alt yt-dlp ist, und bring es auf den neuesten Stand."], ["health", "cookies"]],
    [/FFmpeg/i, "Ohne FFmpeg kann der Bot keinen Ton abspielen.", ["Installiere FFmpeg auf dem Server oder lege es neben das Programm. Im Docker-Image ist es schon dabei."], ["check", "health"]],
    [/Code 50001\b|sieht diesen Kanal nicht/i, "Der Bot sieht den Kanal nicht, in dem er etwas tun soll.", ["Öffne in Discord die Einstellungen des Kanals und gib der Rolle des Bots „Kanal ansehen“.", "Oder wähle hier einen anderen Kanal."], ["settings", "check"]],
    [/Code 50013\b|fehlt .*Recht|Rolle steht zu weit unten/i, "Dem Bot fehlt auf dem Server ein Recht, oder seine Rolle steht unter der, die er ändern soll.", ["„Bot prüfen“ nennt das fehlende Recht.", "Ergänze es in Discord bei der Rolle des Bots oder lade ihn neu ein.", "Vergibt er Rollen, zieh seine Rolle in den Servereinstellungen darüber."], ["check", "invite", "settings"]],
    [/Code 100(03|11)\b|(Kanal|Rolle) gibt es nicht mehr|(Kanal|Rolle) wurde gelöscht/i, "Ein eingestellter Kanal oder eine Rolle wurde in Discord gelöscht.", ["Öffne die Einstellungen, wähle etwas Neues und speichere."], ["settings", "check"]],
    [/Code 10008\b|Nachricht wurde inzwischen gelöscht/i, "Die Nachricht gab es schon nicht mehr, als der Bot sie ändern wollte.", ["Meist musst du nichts tun. War es ein Panel oder eine Rollen-Nachricht, sende sie neu."], ["settings"]],
    [/Code 300(05|13)\b/i, "Der Server hat bei Discord die Obergrenze für Rollen oder Kanäle erreicht.", ["Lösche in Discord, was niemand mehr braucht."], ["settings"]],
    [/Code 50007\b|keine Direktnachrichten/i, "Das Mitglied nimmt keine Direktnachrichten an. Das kann nur es selbst ändern.", ["Du musst nichts tun."], []],
    [/Code 10062\b|nicht schnell genug/i, "Der Bot hat für eine Antwort länger als drei Sekunden gebraucht. Einzeln ist das harmlos.", ["Häuft es sich, ist der Server oft ausgelastet. Das zeigt die Diagnose."], ["health", "restart"]],
    [/Code 40060\b|läuft er zweimal/i, "Der Bot läuft vermutlich zweimal mit demselben Token.", ["Beende das zweite Programm, zum Beispiel eine alte Installation auf einem anderen Rechner.", "Findest du es nicht, erzeuge ein neues Token. Das alte gilt dann nicht mehr."], ["token", "portal"]],
    [/Code 50035\b|nimmt den Inhalt so nicht an/i, "Discord lehnt den Inhalt ab, zum Beispiel wegen einer falschen Bildadresse oder eines zu langen Textes.", ["Prüfe Text, Bilder und Links in den Einstellungen."], ["settings"]],
    [/Warnung nicht zugestellt/i, "Discord hat die Warnung zu einem Ausfall nicht angenommen. Meist wurde der Webhook gelöscht.", ["Lege in Discord einen neuen Webhook an und trag ihn bei den Warnungen des Bots ein."], ["uptime"]],
    [/zu vielen Servern/i, "Der Bot ist gewachsen und braucht mehrere Verbindungen zu Discord.", ["Starte den Bot neu."], ["start", "restart"]],
    [/antwortet mit 429\b/i, "Der Bot hat Discord zu viele Anfragen geschickt und muss kurz warten.", ["Meist musst du nichts tun.", "Häuft es sich, stelle Automatisches seltener ein, etwa Zähler oder geplante Nachrichten."], ["settings"]],
    [/nicht erreichbar|antwortet (gerade )?nicht|antwortet mit 5\d\d|Gateway|unterbrochen|Verbindungen zu Discord/i, "Die Verbindung zu Discord ist gestört.", WAIT, ["check", "restart"]],
    [/startet gerade neu/i, "Das Programm startet den Teil neu, in dem der Bot läuft.", ["Warte einen Moment, der Bot kommt von selbst zurück."], []],
    [/Interner Fehler/i, "Im Programm ist etwas schiefgegangen.", ["Starte den Bot neu.", "Passiert es wieder, sieh nach, ob es eine neuere Version gibt."], ["start", "restart", "version"]],
  ];
  const programHelp = [
    [/zweiten Ort/i, "Die Kopie außerhalb des Servers ist nicht angekommen.", ["Prüfe Adresse, Name, Passwort und den freien Platz am Ziel.", "Starte danach dort eine Sicherung zur Probe."], ["offsite"]],
    [/Mailserver|Nachricht ging nicht hinaus/i, "Das Programm konnte keine E-Mail verschicken.", ["Prüfe Server, Port, Name und Passwort. Beim Speichern geht eine Testmail hinaus."], ["mailer"]],
    [/Zertifikat|HTTPS/i, "Der Zugang von außen braucht deine Hilfe.", ["Prüfe Adresse, Port und Zertifikat. Läuft das Zertifikat bald ab, lade ein neues hoch."], ["door"]],
    [/Anmeldung mit Discord|Zugangstoken/i, "Die Anmeldung mit Discord ist nicht vollständig eingerichtet oder Discord antwortet nicht.", ["Trag das Secret der Anwendung neu ein."], ["discord"]],
    [/YouTube nimmt/i, "Meist hat der Browser die Cookies erneuert, dann gelten die alten nicht mehr.", ["Exportiere sie mit dem Musik-Assistenten noch einmal und ersetze die Datei."], ["logins", "cookies"]],
    [/Cookies/i, "Die Cookies für Musik lassen sich nicht verwenden.", ["Lade sie neu hoch. Prüfe auch, ob das Programm in den Musikordner schreiben darf."], ["cookies"]],
    [/falschem Passwort/i, "Jemand hat sich mit einem falschen Passwort angemeldet. Einzeln ist das meist ein Tippfehler.", ["Häuft es sich, sollte jedes Konto einen zweiten Faktor haben."], ["entries", "accounts"]],
    [/Passkey .*kopiert/i, "Ein Passkey wurde möglicherweise kopiert. Nimm das ernst.", ["Bitte die Person, den Passkey zu löschen, einen neuen anzulegen und unbekannte Geräte abzumelden."], ["accounts", "entries"]],
    [/Schlüsseldatei|Verschlüsselung|Zwei-Faktor-Anmeldung/i, "Das Programm kommt nicht richtig an seinen geheimen Schlüssel.", ["Prüfe, ob die Schlüsseldatei noch da ist und nur das Konto des Programms sie lesen darf.", "Lösche sie nicht. Ohne sie sind die gespeicherten Token verloren."], ["safety"]],
    [/Sicherung|Kopie|Datenbank|gespeichert|speichern|unlesbar/i, "Das Programm konnte Daten nicht richtig lesen oder speichern.", ["Prüfe, ob auf dem Laufwerk Platz ist und das Programm in seinen Ordner schreiben darf.", "Hebe die Sicherungen auf, bis alles wieder läuft."], ["health", "safety"]],
    [/Statusseite|nicht verfügbar/i, "Ein Port ist schon belegt.", ["Beende das andere Programm auf diesem Port. Oft ist es eine zweite Kopie dieses Programms.", "Starte dieses danach neu."], ["safety"]],
    [/Prozess \d/i, "Ein Teil des Programms wurde neu gestartet. Die Bots darin waren kurz offline.", ["Häuft es sich, prüfe Arbeitsspeicher und Auslastung."], ["health"]],
  ];
  function helpFor(text, bot, area) {
    const [, why, steps, keys] = (bot ? botHelp : programHelp).find(([pattern]) => pattern.test(text)) || [];
    if (why) return { why, steps, keys };
    if (!bot) return { why: "Diese Meldung kommt vom Programm selbst, nicht von einem Bot.", steps: ["Die Diagnose zeigt, ob gerade etwas fehlt."], keys: ["health", "safety"] };
    if (area === "feeds") return { why: "Ein Abo ließ sich nicht abrufen oder nicht melden.", steps: ["Prüfe, ob es die Quelle noch gibt und ob der Kanal stimmt."], keys: ["settings", "check"] };
    return {
      why: presets[area] ? "Das Modul „" + presets[area][0] + "“ konnte etwas nicht ausführen." : "Beim Bot ist etwas schiefgegangen.",
      steps: ["„Bot prüfen“ zeigt fehlende Rechte und kaputte Einstellungen.", ...(presets[area] ? ["Stimmen Kanal und Rolle in den Einstellungen noch?"] : [])],
      keys: ["check", "settings"],
    };
  }
  // Zu den Titeln aus dem Sicherheitscheck.
  const safetySteps = {
    "Zugang von außen": ["Prüfe Adresse und Port. Belegt ein anderes Programm den Port, beende es oder nimm einen anderen."],
    Zertifikat: ["Besorge ein neues Zertifikat und lade es unter „HTTPS“ hoch."],
    "Zweiter Faktor": ["Bitte die genannten Leute, in ihrem Konto unter „Anmeldung“ einen Passkey oder die Authenticator-App einzurichten."],
    "Sicherung auf dem Server": ["Prüfe den freien Platz und ob das Programm in seinen Ordner schreiben darf.", "Den genauen Grund nennt die Aktivität unter „Programm“."],
    "Sicherung an einem zweiten Ort": ["Richte unter „Sicherung“ einen anderen Speicherort ein oder prüfe dort die Zugangsdaten."],
    Datenbank: ["Hebe die Sicherungen auf und lösche nichts, bis alles wieder läuft.", "Prüfe das Laufwerk. Beschädigte Daten sind oft das erste Zeichen eines Defekts."],
    Speicherplatz: ["Räume auf dem Laufwerk mit der Datenbank auf oder vergrößere es."],
    "Warnungen per Mail": ["Trag unter „E-Mail“ deinen Mailserver ein."],
    "Impressum und Datenschutz": ["Hinterlege beide Texte unter „Rechtliches“. Ein Entwurf entsteht dort aus wenigen Angaben."],
    "Anmeldung mit Discord": ["Verlange unter „Discord“ die Zwei-Faktor-Anmeldung."],
    "Falsche Passwörter": ["Sieh im Verlauf nach, woher die Versuche kommen.", "Sorge dafür, dass jedes Konto einen zweiten Faktor hat."],
    "Rechte des Programms": ["Starte das Programm mit einem eigenen Konto ohne besondere Rechte."],
    "Werkzeuge für Musik": ["Im Docker-Image stecken aktuelle Werkzeuge, hol dir dafür das neueste. Sonst tausche die Programme auf dem Server aus."],
  };
  const safetyKeys = ({ title, help }) =>
    [handleKeys.has(help) && help, title === "Sicherung auf dem Server" && "activity", title === "Version" && "version"].filter(Boolean);
  const handleKeys = new Set(["door", "accounts", "offsite", "mailer", "legal", "discord", "entries"]);

  // Meldungen. Mit `at` gilt der Zeitpunkt als gelesen, ohne läuft die Sache noch und zählt einmal.
  function collect() {
    const all = [];
    if (!owner) return all;
    if (me.newer) all.push({ key: "update:" + me.newer, kind: "update", symbol: "download", title: "Version " + me.newer + " ist erschienen", about: "Hier läuft " + me.version, keys: ["version"] });
    const own = safety?.release?.own;
    if (own && own !== me.version)
      all.push({ key: "reload:" + own, kind: "update", symbol: "download", title: "Das Programm läuft jetzt mit Version " + own, about: "Diese Seite ist noch die alte", keys: ["reload"] });
    for (const check of safety?.checks || [])
      if (check.state === "bad")
        all.push({
          key: "check:" + check.title,
          kind: "warning",
          level: "error",
          title: check.title,
          about: "System",
          help: { why: check.text, steps: safetySteps[check.title] || [], keys: [...safetyKeys(check), "health"] },
        });
    const rejected = (bad, title, about, keys, bot) => ({
      kind: "warning",
      level: "warn",
      title,
      about,
      bot,
      help: { why: loginState({ bad }).text + " Meist hat der Browser sie erneuert. Manche Videos laden deshalb nicht mehr.", steps: ["Exportiere die Cookies mit dem Musik-Assistenten noch einmal.", "Ersetze damit die alte Datei. Sie gilt sofort."], keys },
    });
    for (const { id, name, bad } of loginStore.logins)
      if (bad) all.push({ key: "login:" + id + ":" + bad.since, ...rejected(bad, "YouTube-Anmeldung „" + name + "“ gilt nicht mehr", "Dein Konto", ["logins"]) });
    for (const { bot: id, server, login, bad } of loginStore.places) {
      if (!bad || login) continue;
      const bot = botBy(id);
      if (id && !bot) continue;
      all.push({ key: "place:" + id + "/" + server + ":" + bad.since, ...rejected(bad, "YouTube-Anmeldung " + (bot ? "von " + bot.name : "für alle Bots") + " gilt nicht mehr", server ? serverName(bot, server) : "Musik", ["cookies"], bot) });
    }
    for (const bot of bots) {
      // Wer das Protokoll lesen darf, sieht dort denselben Fehler mit Uhrzeit.
      if (bot.status !== "error" || logsOf(bot)) continue;
      all.push({
        key: "bot:" + bot.id + ":" + (bot.error || ""),
        kind: "warning",
        level: "error",
        title: bot.name + " ist angehalten",
        about: bot.error || "Der Bot reagiert gerade nicht",
        bot,
        help: { why: "Der Bot kommt nicht von selbst zurück.", steps: ["Sag jemandem Bescheid, der den Bot verwaltet."], keys: [] },
      });
    }
    const timed = [];
    for (const entry of notes.trouble) {
      const bot = botBy(entry.bot);
      if (logsOf(bot)) timed.push({ key: "t:" + entry.bot + ":" + entry.id, kind: "warning", level: entry.level, at: entry.at, title: entry.text, bot, entry });
    }
    if (me.admin)
      for (const entry of notes.program) timed.push({ key: "p:" + entry.id, kind: "warning", level: entry.level, at: entry.at, title: entry.text, entry });
    for (const entry of notes.events) {
      const bot = botBy(entry.bot);
      if (logsOf(bot)) timed.push({ key: "e:" + entry.bot + ":" + entry.id, kind: "event", symbol: "pulse", at: entry.at, title: entry.text, bot, entry });
    }
    return [...all, ...timed.sort((a, b) => b.at - a.at)];
  }
  const isNew = (item) => (item.at ? item.at > read.at : !read.marks.has(digest(item.key)));
  function renew() {
    const items = collect(),
      before = unread;
    unread = items.filter(isNew).length;
    count.hidden = !unread;
    count.textContent = unread > 99 ? "99+" : unread;
    bell.classList.toggle("urgent", items.some((item) => item.level === "error" && isNew(item)));
    bell.setAttribute("aria-label", "Benachrichtigungen" + (unread ? ", " + unread + " ungelesen" : ""));
    if (unread > before && !dialog?.open) spoken.textContent = countOf(unread, "ungelesene Benachrichtigung", "ungelesene Benachrichtigungen");
    if (dialog?.open) draw();
  }
  function markRead() {
    read.at = Math.max(read.at, ...shown.filter((item) => item.at).map((item) => item.at));
    const open = shown.filter((item) => !item.at).map((item) => digest(item.key));
    // Was sich erledigt hat, darf sich später wieder melden. Vor der ersten Prüfung ist das noch offen.
    read.marks = new Set(me.admin && !safety ? [...read.marks, ...open] : open);
    keep();
  }

  // Fenster
  function build() {
    dialog = make("dialog");
    dialog.id = "notices";
    dialog.setAttribute("aria-labelledby", "noticesTitle");
    const title = make("h2", "", "Benachrichtigungen"),
      close = make("button", "icon"),
      tabs = make("div", "tabs");
    title.id = "noticesTitle";
    Object.assign(close, { type: "button", title: "Schließen" });
    close.setAttribute("aria-label", "Schließen");
    close.innerHTML = icon("x", 18);
    close.onclick = () => dialog.close();
    tabs.setAttribute("role", "tablist");
    tabs.setAttribute("aria-label", "Bereich");
    parts = {};
    for (const [key, name] of [["news", "Meldungen"], ["health", "Diagnose"]]) {
      const tab = make("button", "", name),
        body = make("section", "noticePart");
      tab.type = "button";
      tab.id = "notices-" + key;
      tab.dataset.tab = body.dataset.part = key;
      tab.setAttribute("role", "tab");
      body.setAttribute("role", "tabpanel");
      body.setAttribute("aria-labelledby", tab.id);
      tabs.append(tab);
      parts[key] = body;
    }
    dialog.append(make("div", "heading", title, close), tabs, parts.news, parts.health);
    document.body.append(dialog);
    choose = tabsOf(dialog, (key) => {
      part = key;
      drawn = "";
      if (key === "health") loadHealth();
      draw();
    });
    dialog.onclose = () => {
      // Das Ereignis kommt verspätet, das Fenster kann schon wieder offen sein.
      if (!owner || dialog.open) return;
      if (viewed) markRead();
      viewed = false;
      opened.clear();
      renew();
    };
    // Ein Klick daneben schließt wie Escape.
    dialog.onclick = (event) => {
      if (event.target !== dialog) return;
      const box = dialog.getBoundingClientRect();
      if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) dialog.close();
    };
  }
  function show(key) {
    if (!owner) return;
    if (!dialog) build();
    only = "";
    most = SHOWN;
    if (!dialog.open) dialog.showModal();
    choose(key);
    dialog.querySelector("[aria-selected=true]").focus({ preventScroll: true });
    if (!busy && Date.now() - lastNotes > PAUSE) loadNotes();
  }
  bell.onclick = () => show("news");

  // Zeichnet nur neu, wenn sich etwas geändert hat. Fokus und aufgeklappte Einträge bleiben.
  function draw() {
    const root = parts[part],
      build = part === "news" ? newsPart : healthPart,
      { state, make: fill } = build(),
      next = part + JSON.stringify(state);
    if (next === drawn || (drawn && root.contains(getSelection().anchorNode) && getSelection().toString())) return;
    drawn = next;
    const usable = "button, summary, select",
      at = [...root.querySelectorAll(usable)].indexOf(document.activeElement),
      name = at >= 0 && document.activeElement.dataset.key;
    root.replaceChildren(...fill());
    if (at < 0) return;
    const all = [...root.querySelectorAll(usable)];
    (all.find((el) => name && el.dataset.key === name) || all[Math.min(at, all.length - 1)])?.focus({ preventScroll: true });
  }
  function redraw() {
    drawn = "";
    draw();
  }

  function newsPart() {
    const items = collect();
    shown = items;
    viewed = true;
    return {
      state: [only, most, failed, connected, me.guest, lastNotes > 0, items.map((item) => [item.key, item.title, item.about, isNew(item), item.bot?.name, item.bot?.level, item.bot?.status])],
      make: () => fillNews(items),
    };
  }
  function fillNews(items) {
    const bar = make("div", "noticeBar"),
      kinds = [["", "Alle"], ["warning", "Warnungen"], ["update", "Updates"], ["event", "Ereignisse"]];
    for (const [key, name] of kinds) {
      const { length } = items.filter((item) => !key || item.kind === key),
        chip = button("", name, () => ((only = key), (most = SHOWN), draw()), "noticeChip");
      chip.append(make("b", "", String(length)));
      chip.dataset.key = "kind:" + key;
      chip.setAttribute("aria-pressed", only === key);
      bar.append(chip);
    }
    if (items.some(isNew)) bar.append(button("check", "Alle gelesen", () => (markRead(), renew()), "text"));
    const list = make("div", "noticeList"),
      found = items.filter((item) => !only || item.kind === only);
    let group = "";
    for (const item of found.slice(0, most)) {
      const name = item.at ? dayName(item.at) : "Jetzt offen";
      if (name !== group) list.append(make("h3", "", (group = name)));
      list.append(noticeRow(item));
    }
    if (!found.length) {
      const waiting = !lastNotes || (busy && !items.length);
      list.append(emptyBox("bell", waiting ? "Wird geladen …" : "Nichts zu melden", waiting ? "" : me.guest ? "Hier steht, wenn ein Bot auf deinen Servern ausfällt." : "Warnungen und Ereignisse der letzten 7 Tage erscheinen hier, bei Bots, die du verwaltest."));
    }
    if (found.length > most) list.append(button("", "Weitere anzeigen", () => ((most += SHOWN), draw()), "outline more"));
    const trouble = !connected ? "Keine Verbindung zum Server. Du siehst den letzten Stand." : failed && "Nicht alles ließ sich laden: " + failed;
    return [bar, ...(trouble ? [make("p", "noticeFail", trouble)] : []), list];
  }
  function dayName(at) {
    const day = (time) => new Date(time).toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long" }),
      name = day(at);
    return name === day(Date.now()) ? "Heute" : name === day(Date.now() - DAY) ? "Gestern" : name;
  }
  function noticeRow(item) {
    const { key, kind, level, title, about, at, bot, entry } = item,
      fresh = isNew(item),
      symbol = make("span", "noticeSymbol"),
      small = make("small", "", [about, bot && at && bot.name, !bot && entry && "Programm", entry?.area && areaNames(entry.area), entry?.server && bot && serverName(bot, entry.server), entry?.times > 1 && entry.times + "-mal"].filter(Boolean).join(" · ")),
      text = make("span", "noticeText", make("strong", "", title), small);
    symbol.innerHTML = icon(item.symbol || (level === "error" ? "x" : "help"), 17);
    if (at) {
      const time = make("time", "", ago(at));
      time.dateTime = new Date(at).toISOString();
      time.title = new Date(at).toLocaleString("de-DE");
      small.prepend(time, small.textContent ? " · " : "");
    }
    if (kind === "warning") small.prepend(make("b", "", logLevels[level] || "Warnung"), " · ");
    if (fresh) text.prepend(make("span", "bellSpoken", "Neu: "));
    const look = "notice " + (level || kind) + (fresh ? " fresh" : "");
    // Zu Ereignissen gibt es nichts zu erklären.
    if (kind !== "warning") {
      const row = make("article", look, symbol, text);
      if (item.keys) row.append(...actionRow(item.keys, bot));
      else if (bot) row.append(jump(bot));
      return row;
    }
    const box = make("details", look),
      line = make("summary", "", symbol, text),
      mark = make("span", "noticeMark");
    mark.innerHTML = icon("down", 16);
    line.append(mark);
    line.dataset.key = key;
    box.append(line);
    const fill = () => {
      if (!box.open || box.children.length > 1) return;
      const { why, steps, keys } = item.help || helpFor(entry.text, bot, entry.area);
      box.append(make("div", "noticeHelp", ...helpParts(why, steps, [...keys, ...(entry ? [bot ? "log" : "activity"] : [])], bot, entry)));
    };
    box.open = opened.has(key);
    fill();
    box.ontoggle = () => {
      if (box.open) opened.add(key);
      else opened.delete(key);
      fill();
    };
    return box;
  }
  function jump(bot) {
    const open = button("arrow", "", () => {
      dialog.close();
      if (botBy(bot.id)) selectBot(bot.id);
      else message("Diesen Bot siehst du nicht mehr.");
    }, "icon");
    open.title = "Zum Bot";
    open.setAttribute("aria-label", "Zum Bot " + bot.name);
    return open;
  }
  function helpParts(why, steps, keys, bot, entry) {
    const all = [why && make("p", "", why)];
    if (steps.length === 1) all.push(make("p", "", make("b", "", "Was hilft: "), steps[0]));
    else if (steps.length) all.push(make("b", "", "Was hilft"), make("ol", "", ...steps.map((step) => make("li", "", step))));
    return [...all.filter(Boolean), ...actionRow(keys, bot, entry)];
  }

  // Diagnose: alles, was dieses Konto über das System wissen darf, das Dringendste oben.
  async function loadHealth(again) {
    const mine = turn;
    if (me.admin && !checking && (again || !safety)) loadChecks();
    if (again && !busy) loadNotes();
    if (!me.load) return;
    try {
      const next = await request("/system", "GET", undefined, "/api");
      if (mine === turn) load = next;
    } catch {
      if (mine === turn) load = null;
    }
    if (mine === turn && dialog.open) draw();
  }
  const average = (values) => (values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : null);
  function diagnose() {
    const found = [],
      add = (state, title, text, more = {}) => found.push({ state, title, text, steps: [], keys: [], ...more });
    if (!connected) add("bad", "Verbindung zum Dashboard", "Der Server antwortet nicht. Alles hier ist der letzte bekannte Stand.", { steps: ["Prüfe deine Internetverbindung.", "Läuft das Programm auf dem Server noch?"] });
    else add("good", "Verbindung zum Dashboard", "Der Server antwortet.");
    for (const check of safety?.checks || [])
      add(check.state, check.title, check.text, check.state === "good" ? {} : { steps: safetySteps[check.title] || [], keys: safetyKeys(check) });
    if (load) {
      // Ein kurzer Ausschlag ist kein Problem, deshalb der Durchschnitt der letzten fünf Minuten.
      const span = Math.max(1, Math.round(300 / (load.history.every || 5))),
        levels = [
          ["Prozessor", average(load.history.cpu.slice(-span)) ?? load.cpu, "Im Durchschnitt der letzten fünf Minuten", ["Sieh auf dem Server nach, welches Programm so viel braucht.", "Musik, Bilder und viele Bots zugleich brauchen am meisten."]],
          ["Arbeitsspeicher", share(load.memory), "Gerade belegt", ["Beende auf dem Server, was du nicht brauchst, oder gib ihm mehr Arbeitsspeicher."]],
          // Für Admins steht der Platz schon oben.
          ...(safety ? [] : [["Festplatte", share(load.disk), "Gerade belegt", ["Räume auf dem Laufwerk auf oder sag einem Admin Bescheid."]]]),
        ];
      for (const [name, value, about, steps] of levels) {
        if (value == null) continue;
        const state = value >= 95 ? "bad" : value >= 85 ? "note" : "good";
        add(state, name, about + ": " + percentText(value) + ".", state === "good" ? {} : { steps });
      }
    }
    const extra = [];
    for (const bot of bots) extra.push(...botFindings(bot));
    const order = ["bad", "note"];
    extra.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
    found.push(...extra.slice(0, MOST_BOTS));
    if (extra.length > MOST_BOTS) add("note", "Weitere Bots", "Bei den Bots fällt noch mehr auf: " + (extra.length - MOST_BOTS) + " Punkte. Behebe zuerst die oberen.");
    const wanted = bots.filter((bot) => bot.has_token),
      online = wanted.filter((bot) => bot.status === "online").length,
      stopped = wanted.filter((bot) => bot.status === "stopped").length;
    if (wanted.length) add("good", "Bots", online + " von " + wanted.length + " online" + (stopped ? ", " + stopped + " gestoppt" : "") + ".");
    return found;
  }
  function botFindings(bot) {
    const all = [],
      edits = logsOf(bot),
      add = (state, text, more) => all.push({ state, title: bot.name, text, bot, steps: [], keys: [], ...more });
    if (!bot.has_token) {
      if (edits) add("note", "Es ist noch kein Token hinterlegt, der Bot kann nicht starten.", { keys: ["token", "portal"] });
      return all;
    }
    if (bot.error || bot.status === "error") {
      const text = bot.error || "Der Bot ist angehalten.",
        { why, steps, keys } = edits && bot.error ? helpFor(text, bot, "") : { steps: ["Sag jemandem Bescheid, der den Bot verwaltet."], keys: [] };
      add(bot.status === "error" ? "bad" : "note", text, { why, steps, keys: edits ? [...keys, ...(bot.status === "error" ? ["start"] : []), "log"] : [] });
    } else if (bot.status === "reconnecting") add("note", "Der Bot verbindet sich gerade neu mit Discord.", { steps: edits ? WAIT : [], keys: edits ? ["log"] : [] });
    if (bot.status === "online" && !me.guest) {
      const gone = bot.servers.filter((server) => !server.available).length;
      if (bot.guilds === 0) add("note", "Der Bot ist online, aber auf keinem Server.", { steps: ["Lade ihn auf deinen Discord-Server ein."], keys: ["invite"] });
      else if (gone) add("note", "Discord meldet " + countOf(gone, "Server", "Server") + " des Bots als nicht erreichbar.", { steps: ["Das ist oft eine Störung bei Discord und vergeht von selbst."], keys: ["map"] });
      if (bot.pulse?.latency > 400) add("note", "Discord antwortet langsam, gerade in " + bot.pulse.latency + " ms.", { steps: ["Meist liegt es an Discord oder an der Leitung des Servers.", "Bleibt es so, starte den Bot neu."], keys: ["restart"] });
    }
    if (!edits) return all;
    if (!bot.modules.length) add("note", "Es ist kein Modul aktiv, der Bot hat keine Befehle.", { keys: ["modules"] });
    if (bot.modules.includes("ai") && !bot.has_ai_key) add("note", "Der KI-Chat ist an, aber es fehlt der API-Schlüssel.", { keys: ["ai"] });
    // Was sich an einem Tag ständig wiederholt, ist kein Zufall mehr.
    const often = notes.trouble.filter((entry) => entry.bot === bot.id && entry.times >= 5 && entry.at > Date.now() - DAY && entry.text !== bot.error).slice(0, 3);
    for (const entry of often) {
      const { why, steps, keys } = helpFor(entry.text, bot, entry.area);
      add("note", entry.times + "-mal dieselbe Meldung: " + entry.text, { why, steps, keys: [...keys, "log"], entry });
    }
    return all;
  }
  function healthPart() {
    const found = diagnose();
    return {
      state: [checking, checkedBot, results, found.map(({ state, title, text, bot }) => [state, title, text, bot?.id, bot?.level, bot?.status]), bots.map((bot) => [bot.id, bot.name, bot.level, bot.has_token])],
      make: () => fillHealth(found),
    };
  }
  function findingRow({ state, title, text, why, steps, keys, bot, entry }) {
    const row = make("div", "finding " + state),
      box = make("div", "", make("strong", "", title), make("p", "", text));
    row.innerHTML = icon({ good: "check", note: "help", bad: "x" }[state] || "help", 17);
    if (state !== "good") box.append(...helpParts(why, steps, keys, bot, entry));
    row.append(box);
    return row;
  }
  function fillHealth(found) {
    const of = (state) => found.filter((one) => one.state === state),
      [bad, note, good] = ["bad", "note", "good"].map(of),
      again = button("pulse", checking ? "Prüft …" : "Neu prüfen", () => (loadHealth(true), redraw()));
    again.disabled = checking;
    const summary = make("p", "noticeSum", bad.length ? countOf(bad.length, "Problem", "Probleme") + (note.length ? " und " + countOf(note.length, "Hinweis", "Hinweise") : "") : note.length ? "Es läuft. " + countOf(note.length, "Hinweis", "Hinweise") + " für dich." : "Alles in Ordnung.");
    summary.setAttribute("role", "status");
    const all = [make("div", "noticeBar", summary, again)];
    for (const [title, group] of [["Das solltest du beheben", bad], ["Hinweise", note]]) if (group.length) all.push(make("h3", "", title), make("div", "noticeFindings", ...group.map(findingRow)));
    const fine = make("details", "noticeFine", make("summary", "", "In Ordnung (" + good.length + ")"), make("div", "noticeFindings", ...good.map(findingRow)));
    fine.firstChild.dataset.key = "fine";
    fine.open = opened.has("fine");
    fine.ontoggle = () => opened[fine.open ? "add" : "delete"]("fine");
    all.push(fine);
    if (!me.admin && !me.guest) all.push(make("p", "hint", "Zugang, Sicherungen und Updates prüft ein Admin."));
    // Versionen, Speicher und der Bericht zum Weitergeben stehen in der Verwaltung.
    if (me.admin) all.push(...actionRow(["safety"]));

    // „Bot prüfen“ fragt Discord und läuft deshalb nur auf Knopfdruck.
    const possible = bots.filter((bot) => bot.has_token && logsOf(bot));
    if (!possible.length) return all;
    if (!possible.some((bot) => bot.id === checkedBot)) checkedBot = (possible.find((bot) => bot.error) || possible[0]).id;
    const pick = document.createElement("select"),
      out = make("div", "noticeFindings"),
      run = button("shield", results?.running ? "Prüft …" : "Bot prüfen", () => checkBot(pick.value), "primary");
    pick.append(...possible.map((bot) => new Option(bot.name, bot.id)));
    pick.value = checkedBot;
    pick.setAttribute("aria-label", "Bot");
    pick.dataset.key = "pick";
    pick.onchange = () => {
      checkedBot = pick.value;
      results = null;
      draw();
    };
    run.dataset.key = "run";
    run.disabled = pick.disabled = !!results?.running;
    out.setAttribute("role", "status");
    if (results?.running) out.append(make("p", "hint", "Der Bot fragt Discord ab. Das dauert ein paar Sekunden …"));
    else if (results?.error) out.append(make("p", "err", results.error));
    else if (results) {
      const keys = { map: ["invite", "map"], portal: ["portal", "restart"] };
      const bot = botBy(checkedBot);
      out.append(...results.found.map((one) => findingRow({ ...one, bot, steps: [], keys: one.help ? keys[one.help] || (["token", "ai", "start", "restart"].includes(one.help) ? [one.help] : []) : [] })));
    }
    const box = make("section", "noticeCheck", make("h3", "", "Einen Bot genau prüfen"), make("p", "hint", "Prüft Token, Verbindung, Rechte und Befehle auf jedem Server."), make("div", "noticeBar", pick, run), out);
    all.push(box);
    return all;
  }
  async function checkBot(id) {
    if (results?.running) return;
    const mine = turn,
      order = ["bad", "note", "good"];
    checkedBot = id;
    results = { running: true };
    if (part === "health") redraw();
    else choose("health");
    parts.health.querySelector(".noticeCheck")?.scrollIntoView({ block: "nearest" });
    let next;
    try {
      const found = await request("/" + id + "/check", "POST", undefined, "/api/bots", 60000);
      next = { found: found.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state)) };
    } catch (e) {
      next = { error: e.message };
    }
    if (mine !== turn) return;
    results = next;
    if (!dialog.open || part !== "health") return;
    redraw();
    parts.health.querySelector(".noticeCheck")?.scrollIntoView({ block: "nearest" });
  }

  reset();
  // Die Anmeldung kommt erst später und nimmt dann die Klasse „locked“ weg.
  new MutationObserver(sync).observe(document.body, { attributes: true, attributeFilter: ["class"] });
  document.addEventListener("visibilitychange", () => document.hidden || tick());
  sync();
}
