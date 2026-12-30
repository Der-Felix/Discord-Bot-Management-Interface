"use strict";
// Ein Ladezustand für das ganze Dashboard und die Hilfe zur Seite, die gerade offen ist.

// Ein Satz und ruhige Platzhalter, bis der Inhalt vom Server da ist. Vorleseprogramme bekommen
// den Satz, die Balken sind nur Schmuck.
function skeleton(text, rows = 3) {
  const box = make("div", "skeleton", make("p", "", text));
  for (let n = 0; n < rows; n++) {
    const bar = make("i");
    bar.setAttribute("aria-hidden", "true");
    box.append(bar);
  }
  return box;
}

const soundsLoading = skeleton("Sounds werden geladen …", 2);
const playerLoading = skeleton("Wiedergabe wird geladen …", 2);
soundsLoading.hidden = playerLoading.hidden = true;
$("#soundList").before(soundsLoading);
$("#playerFields").before(playerLoading);

// Hilfe zur Seite. `points` sind kurze Sätze, `keys` führen direkt weiter: [Symbol, Name, Aktion].
function pageHelp() {
  const view = location.hash || "#home",
    bot = bots.find((one) => one.id === activeId),
    edits = !!bot && may(bot, "edit");
  const pages = {
    "#board": () => ({
      title: "Dashboard",
      points: [
        "Hier stellst du dir Kacheln zusammen: Auslastung, Bots, Protokolle, Notizen, Links und Feeds.",
        "Ziehe Kacheln an eine andere Stelle oder an ihrem Rand größer. Ein Anker hält sie fest.",
        "Dashboards gehören nur zu deinem Konto.",
      ],
    }),
    "#bots": () => ({
      title: "Alle Bots",
      points: [
        "Suche nach Name oder Modul und filtere nach dem Zustand.",
        "„Verwalten“ ändert Name, Module und Regeln. Ein Klick auf den Namen öffnet die Seite des Bots.",
        ...(canCreate() ? ["„Entwurf“ heißt: Es fehlt noch der Token."] : []),
      ],
      keys: canCreate() ? [["plus", "Neuen Bot einrichten", () => openBmiSetup()]] : [],
    }),
    "#map": () => ({
      title: "Bot-Map",
      points: [
        "Links stehen Bots oder Module, rechts die Discord-Server. Eine Linie heißt: Der Bot ist dort.",
        "Ein Klick zeigt Details, ein Doppelklick öffnet. Zieh die Fläche zum Verschieben und zoome mit dem Rad oder zwei Fingern.",
        "Mit der Tastatur: Tab wählt ein Symbol, Eingabe zeigt es und öffnet es beim zweiten Mal. Pfeiltasten verschieben es, + und − zoomen, 0 zeigt alles, Esc hebt die Auswahl auf.",
      ],
    }),
    "#modules": () => ({
      title: "Module",
      points: [
        "Wähle ein Paket oder ein einzelnes Modul und danach den Bot, der es bekommen soll.",
        "Ein Modul gilt auf allen Servern des Bots. Kanäle, Rollen und Texte stellst du je Server ein.",
        "Neue Module brauchen oft weitere Rechte. Lade den Bot dann über denselben Link noch einmal ein.",
      ],
      keys: edits ? [["grid", "Module von " + bot.name, () => ((botTab = "modules"), selectBot(bot.id))]] : [],
    }),
    "#log": () => ({
      title: "Aktivität",
      points: [
        "Hier steht, was bei allen Bots passiert ist, die du verwalten darfst. Einträge bleiben bis zu 7 Tage.",
        "Siehst du zu wenig? Hebe die Filter auf oder wähle einen längeren Zeitraum.",
        "Ein Klick auf einen Balken zeigt nur diesen Zeitraum. Noch ein Klick hebt das auf.",
      ],
      keys: [["x", "Filter aufheben", () => $("#activityReset").click()]],
    }),
    "#public": () => ({
      title: "Statusseite",
      points: [
        "Besucher ohne Konto sehen nur die Bots, die du hier einschaltest.",
        "Was von einem Bot zu sehen ist, legst du unter „Was Besucher sehen“ fest.",
        "Der Schalter gehört dem Besitzer des Bots.",
      ],
    }),
    "#version": () => ({
      title: "Version & Updates",
      points: ["Hier siehst du, welche Version läuft und was sich geändert hat.", "Das Programm installiert nichts von selbst. Bots, Konten und Einstellungen bleiben bei einem Update erhalten."],
    }),
    "#users": adminHelp,
    "#home": () => homeHelp(bot, edits),
  };
  const known = me?.guest && view !== "#bots" ? "#home" : view;
  return (Object.hasOwn(pages, known) ? pages[known] : pages["#home"])();
}
function homeHelp(bot, edits) {
  if (!bot)
    return {
      title: "Übersicht",
      points: canCreate()
        ? ["Hier siehst du deine Bots, sobald du einen angelegt hast. Die Einrichtung führt dich vom Developer Portal bis zum ersten Befehl."]
        : ["Sobald dir jemand Zugriff auf einen Bot gibt, erscheint er hier."],
    };
  if (botTab === "modules")
    return {
      title: "Module von " + bot.name,
      points: [
        "„Einstellen“ öffnet das Formular für einen deiner Server, „Anleitung“ erklärt die Befehle.",
        ...(edits ? ["Ist ein Modul aus, schaltest du es über „Einrichten“ ein. Der Bot verbindet sich dabei kurz neu."] : []),
        "Mit „Anordnen“ bringst du die Liste in deine Reihenfolge. Das gilt nur für dich.",
      ].slice(0, me?.guest ? 1 : 3),
    };
  if (botTab === "log")
    return {
      title: "Protokoll von " + bot.name,
      points: [
        "„Bot prüfen“ fragt Discord nach Token, Freigaben, Befehlen und Rechten und sagt, was hilft.",
        "„Ausführlich aufzeichnen“ schreibt 30 Minuten lang auch Einzelheiten mit.",
        "Nachrichten und Namen von Mitgliedern stehen nicht im Protokoll.",
      ],
    };
  return {
    title: bot.name,
    points: [
      ...(edits ? ["Oben startest und stoppst du den Bot. Fehlt noch etwas, steht es unter „Einrichtung“."] : []),
      ...(mayAdjust(bot) ? ["„Aktionen“ löst sofort etwas auf einem Server aus, zum Beispiel eine Nachricht oder eine Umfrage."] : ["Du kannst diesen Bot ansehen, aber nicht ändern."]),
      ...(edits ? ["Unter „Mehr zum Bot“ änderst du Name, Bild und Status."] : []),
    ],
  };
}
function adminHelp() {
  const about = {
    accounts: ["Jedes Konto sieht nur eigene und freigegebene Bots, Admins sehen alles.", "Mit „Einladen“ erstellst du einen Link für ein neues Konto."],
    groups: ["Eine Gruppe gibt allen Mitgliedern dieselben Rechte. Wer in mehreren ist, hat die Rechte aus allen."],
    invites: ["Jede Einladung läuft von selbst ab. Du kannst sie vorher zurückziehen."],
    rules: ["Diese Regeln gelten für alle Konten.", "Admins, die über das Internet kommen, brauchen immer einen zweiten Faktor."],
    mailer: ["Der Mailserver verschickt Einladungen, Links für neue Passwörter und Warnungen.", "Gespeichert wird erst, wenn der Testbrief angenommen wurde."],
    discord: ["Damit melden sich Leute an, die einen Discord-Server verwalten, und stellen nur dort den Bot ein.", "Den Bot öffnest du dafür zusätzlich unter „Freigeben“."],
    door: ["Hier machst du das Dashboard von außen erreichbar.", "Richte vorher für jeden Admin einen Passkey oder die Zwei-Faktor-Anmeldung ein."],
    offsite: ["Auf dem Server entsteht jeden Tag von selbst eine Kopie. Hier kommt eine verschlüsselte an einem zweiten Ort dazu.", "Den Schlüssel siehst du nur einmal. Ohne ihn lässt sich nichts zurückholen."],
    feeds: ["Eigene RSS-Feeds, zum Beispiel für Neuigkeiten. Jeder mit der Adresse kann sie lesen."],
    legal: ["Impressum und Datenschutzerklärung stehen auf der Anmeldeseite, der Statusseite und bei /privacy."],
    watchers: ["Mit einem Schlüssel liest Checkmk den Zustand der Bots, sonst nichts."],
    safety: ["Der Sicherheitscheck zeigt, was vor dem Betrieb im Internet noch fehlt."],
    entries: ["Hier steht, wer zuletzt was geändert hat. Einträge bleiben ein Jahr."],
  };
  const name = people.querySelector('[role="tab"][aria-selected="true"]')?.textContent;
  return { title: name ? "Verwaltung: " + name : "Verwaltung", points: about[adminTab] || ["Hier verwaltest du Konten, Rechte und das Programm."] };
}
// „Erste Schritte“ beginnt mit dem, was zur offenen Seite gehört.
function initStates() {
  const guide = $("#guide"),
    here = make("section");
  here.id = "guideHere";
  here.setAttribute("aria-labelledby", "guideHereTitle");
  guide.querySelector(".heading").after(here);
  new MutationObserver(() => {
    if (!guide.open) return;
    const { title, points, keys = [] } = pageHelp(),
      name = make("h3", "", "Auf dieser Seite: " + title);
    name.id = "guideHereTitle";
    here.replaceChildren(name, make("ul", "", ...points.map((text) => make("li", "", text))));
    if (keys.length)
      here.append(
        make(
          "div",
          "setupTools",
          ...keys.map(([symbol, caption, action]) =>
            button(symbol, caption, () => {
              guide.close();
              action();
            }),
          ),
        ),
      );
  }).observe(guide, { attributes: true, attributeFilter: ["open"] });
}
