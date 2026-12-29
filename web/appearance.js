"use strict";
// Darstellung: Farbpalette, Akzentfarbe und Dichte, dazu die Leiste unten auf dem Handy und Hilfen
// für Tastatur und Vorleseprogramme. Alles bleibt in dieser Funktion, sie läuft einmal beim Laden.
function initAppearance() {
  if ($("#dock")) return;
  const theme = window.bmiTheme,
    root = document.documentElement,
    body = document.body,
    phone = matchMedia("(max-width: 680px)");
  const watch = (el, options, action) => new MutationObserver(action).observe(el, options);
  Object.assign(icons, {
    oled: "M7 2h10v20H7z M10.5 5h3 M12 11v5M9.5 13.5h5",
    snow: "M12 2v20M3.3 7l17.4 10M20.7 7 3.3 17M9 3.5l3 3 3-3M9 20.5l3-3 3 3",
    alert: "M12 3 2 20h20z M12 10v4 M12 17h.01",
  });

  // Akzentfarbe und Dichte gehören zum Konto, gespeichert im Browser.
  let owner = null,
    look = {};
  const placeOf = (profile) => theme.lookKey + "." + profile;
  function readLook(profile) {
    try {
      const { accent, density } = JSON.parse(theme.read(placeOf(profile))) || {};
      return {
        ...(/^#[0-9a-f]{6}$/.test(accent) && { accent }),
        ...(density === "compact" && { density }),
      };
    } catch {
      return {};
    }
  }
  function show(next) {
    look = next;
    theme.paint(look);
    markLook();
  }
  function saveLook(change) {
    const next = { ...look, ...change };
    for (const key of Object.keys(next)) if (!next[key]) delete next[key];
    const text = Object.keys(next).length ? JSON.stringify(next) : null;
    if (owner !== null) {
      theme.keep(placeOf(owner), text);
      // Eine Kopie für den nächsten Seitenaufbau, bevor das Konto bekannt ist.
      theme.keep(theme.lookKey, text);
    }
    show(next);
  }
  // Nach dem Anmelden gilt das Aussehen des Kontos, auf der Anmeldeseite und für Gäste das übliche.
  function followAccount() {
    const inside = !body.classList.contains("locked") && !!me && !me.guest;
    if (inside) {
      if (owner === me.profile) return;
      owner = me.profile;
      show(readLook(owner));
      theme.keep(theme.lookKey, Object.keys(look).length ? JSON.stringify(look) : null);
    } else if (!$("#gate").hidden || me?.guest) {
      owner = null;
      theme.keep(theme.lookKey, null);
      if (Object.keys(look).length || "accent" in root.dataset || "density" in root.dataset) show({});
    }
  }
  watch(body, { attributeFilter: ["class"] }, followAccount);
  watch($("#gate"), { attributeFilter: ["hidden"] }, followAccount);
  watch($("#loginTitle"), { childList: true }, followAccount);
  addEventListener("storage", (event) => {
    if (owner !== null && (event.key === placeOf(owner) || event.key === null)) show(readLook(owner));
  });

  // Farben: zwei weitere Paletten neben Hell und Dunkel
  const themes = $("#lookTheme");
  for (const [key, symbol, name] of [["amoled", "oled", "AMOLED"], ["nord", "snow", "Nord"]]) {
    const choice = button(symbol, name, null);
    choice.dataset.themeChoice = key;
    themes.append(choice);
  }
  function markThemes() {
    for (const el of themes.children) {
      const on = String(el.dataset.themeChoice === theme.choice());
      if (el.getAttribute("aria-pressed") !== on) el.setAttribute("aria-pressed", on);
    }
  }
  // Vor den Knöpfen selbst, denn account.js kennt dort nur Hell und Dunkel.
  themes.addEventListener(
    "click",
    (event) => {
      const choice = event.target.closest("[data-theme-choice]");
      if (!choice) return;
      event.stopPropagation();
      theme.choose(choice.dataset.themeChoice);
    },
    true,
  );
  watch(themes, { subtree: true, attributeFilter: ["aria-pressed"] }, markThemes);
  function followTheme() {
    markThemes();
    $('meta[name="theme-color"]').content = getComputedStyle(root).getPropertyValue("--bg").trim();
  }
  document.addEventListener("bmi:theme", followTheme);

  // Akzentfarbe
  const tints = [
    ["", "Standard"],
    ["#0f9fb8", "Türkis"],
    ["#1a9a6e", "Grün"],
    ["#d39a16", "Gelb"],
    ["#e67e22", "Orange"],
    ["#d6455d", "Rot"],
    ["#d6459b", "Pink"],
    ["#8b63d6", "Violett"],
  ];
  const own = Object.assign(document.createElement("input"), { type: "color", value: "#2469ce" }),
    accents = make("div", "accents"),
    densities = make("div", "choiceRow");
  for (const [colour, name] of tints) {
    const key = button("", "", () => saveLook({ accent: colour }), "accentKey");
    key.dataset.accent = colour;
    if (colour) key.style.setProperty("--tint", colour);
    key.title = name;
    key.setAttribute("aria-label", name);
    accents.append(key);
  }
  own.addEventListener("input", () => saveLook({ accent: own.value }));
  for (const [key, name] of [["", "Komfortabel"], ["compact", "Kompakt"]]) {
    const choice = button("", name, () => saveLook({ density: key }));
    choice.dataset.density = key;
    densities.append(choice);
  }
  for (const [group, name] of [[accents, "Akzentfarbe"], [densities, "Abstände"]]) {
    group.setAttribute("role", "group");
    group.setAttribute("aria-label", name);
  }
  function markLook() {
    for (const el of accents.children) el.setAttribute("aria-pressed", el.dataset.accent === (look.accent || ""));
    for (const el of densities.children) el.setAttribute("aria-pressed", el.dataset.density === (look.density || ""));
    if (own.value !== (look.accent || "#2469ce")) own.value = look.accent || "#2469ce";
  }
  const place = "Gilt für dein Konto in diesem Browser.",
    panes = [
      make("section", "pane", make("h4", "", "Akzentfarbe"), make("p", "", place), accents, make("label", "accentOwn", own, "Eigene Farbe")),
      make("section", "pane", make("h4", "", "Abstände"), make("p", "", "Kompakt zeigt mehr auf einmal. " + place), densities),
    ];
  for (const pane of panes)
    // Das Formular ringsum schickt jede Änderung an den Server, diese hier bleiben im Browser.
    for (const kind of ["input", "change"]) pane.addEventListener(kind, (event) => event.stopPropagation());
  themes.closest(".pane").after(...panes);

  // Leiste unten auf dem Handy
  const dock = make("nav");
  dock.id = "dock";
  dock.setAttribute("aria-label", "Schnellzugriff");
  const dockKey = (el, symbol, name) => {
    el.innerHTML = icon(symbol, 20);
    el.append(make("span", "", name));
    dock.append(el);
    return el;
  };
  const dockLink = (hash, symbol, name) => {
    const link = make("a");
    link.href = hash;
    link.onclick = (event) => {
      event.preventDefault();
      if (location.hash !== hash) history.pushState(null, "", hash);
      navigate();
    };
    dockKey(link, symbol, name);
  };
  const dockButton = (symbol, name, action) => dockKey(button("", "", action, ""), symbol, name);
  dockLink("#home", "home", "Übersicht");
  dockLink("#bots", "box", "Bots");
  dockButton("search", "Suche", () => window.openBmiSearch()).dataset.bmiSearch = "";
  dockLink("#log", "pulse", "Aktivität");
  const more = dockButton("more", "Mehr", () => openRail(true));
  more.classList.add("dockMore");
  more.setAttribute("aria-controls", "rail");
  more.setAttribute("aria-expanded", "false");
  $("main > .bar").after(dock);
  // Die erste Navigation kann schon vor dem Einfügen der Leiste gelaufen sein.
  const active = $("#rail nav [aria-current=page]");
  for (const link of dock.querySelectorAll("a")) {
    if (active && link.hash === active.hash) {
      link.classList.add("selected");
      link.setAttribute("aria-current", "page");
    }
  }
  // Der Menüknopf oben fehlt auf dem Handy, deshalb kehrt der Fokus hierher zurück.
  let railOpen = false;
  watch(body, { attributeFilter: ["class"] }, () => {
    const open = body.classList.contains("railOpen");
    if (open === railOpen) return;
    railOpen = open;
    more.setAttribute("aria-expanded", open);
    if (!open && phone.matches && !document.querySelector("dialog[open]")) more.focus({ preventScroll: true });
  });
  // Was in der Kopfzeile keinen Platz mehr hat, steht im Menü.
  const railTool = (symbol, name, target, stay) =>
    button(
      symbol,
      name,
      () => {
        if (!stay) openRail(false);
        $(target).click();
      },
      "railTool",
    );
  $(".railFoot").prepend(railTool("sun", "Hell oder dunkel", "#theme", true), railTool("help", "Hilfe", "#help"));

  // Fenster auf dem Handy nach unten ziehen. Es schließt wie über den Knopf, mit derselben Rückfrage.
  document.addEventListener(
    "touchstart",
    (event) => {
      const box = phone.matches && event.touches.length === 1 && event.target.closest?.("dialog[open]");
      if (!box || box.scrollTop > 0 || event.target.closest("button, a, input, select, textarea, label, .sheet")) return;
      const from = event.touches[0].clientY;
      if (from - box.getBoundingClientRect().top > 64) return;
      const stop = new AbortController();
      let way = 0;
      const move = (next) => {
        way = Math.max(0, next.touches[0].clientY - from);
        if (way && next.cancelable) next.preventDefault();
        box.classList.toggle("pulled", way > 0);
        box.style.translate = way ? "0 " + way + "px" : "";
      };
      const end = (last) => {
        stop.abort();
        box.classList.remove("pulled");
        box.style.translate = "";
        if (last.type !== "touchend" || way <= 110) return;
        const shut = box.querySelector(".close");
        if (shut) shut.click();
        // Ohne einen solchen Knopf gilt dasselbe wie für Escape.
        else if (box.dispatchEvent(new Event("cancel", { cancelable: true }))) box.close();
      };
      box.addEventListener("touchmove", move, { passive: false, signal: stop.signal });
      for (const name of ["touchend", "touchcancel"]) box.addEventListener(name, end, { signal: stop.signal });
    },
    { passive: true },
  );

  // Listen, die ihren Inhalt vom Server bekommen, zeigen bis dahin Platzhalter.
  for (const name of ["list", "userList", "groupList", "inviteList", "feedList", "watcherList", "history", "seatList", "safetyList", "activityList", "publicBody", "versionBody"])
    document.getElementById(name)?.classList.add("loads");

  // Meldungen liegen sonst hinter einem offenen Fenster.
  const toast = $("#toast");
  if (toast.showPopover) {
    toast.popover = "manual";
    watch(toast, { attributeFilter: ["hidden"], childList: true }, () => {
      if (toast.matches(":popover-open")) toast.hidePopover();
      if (!toast.hidden) toast.showPopover();
    });
  }

  // Namen für Fenster, die noch keinen haben
  for (const [id, more] of [["guide"], ["remove", "p"]]) {
    const box = document.getElementById(id),
      title = box.querySelector("h2");
    title.id ||= id + "Title";
    box.setAttribute("aria-labelledby", title.id);
    if (!more) continue;
    const text = box.querySelector(more);
    text.id ||= id + "Text";
    box.setAttribute("aria-describedby", text.id);
    box.setAttribute("role", "alertdialog");
    const mark = make("div", "askMark");
    mark.innerHTML = icon("alert", 22);
    box.prepend(mark);
  }

  // Mit der Tastatur an der Navigation vorbei. Ein Link würde den # der Seite ändern.
  const wrap = $("main > .wrap");
  wrap.addEventListener("blur", () => wrap.removeAttribute("tabindex"));
  body.prepend(
    button("", "Zum Inhalt springen", () => {
      wrap.tabIndex = -1;
      wrap.focus();
    }, "skip"),
  );
  // Vorleseprogramme erfahren, welche Seite jetzt offen ist.
  const heading = $("#pageName"),
    voice = make("p", "quiet");
  voice.setAttribute("role", "status");
  body.append(voice);
  let page = heading.textContent;
  watch(heading, { childList: true }, () => {
    if (heading.textContent === page || body.classList.contains("locked")) return;
    page = voice.textContent = heading.textContent;
  });

  followTheme();
  markLook();
  followAccount();
}
