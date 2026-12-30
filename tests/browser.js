async (step, width, version) => {
  const find = (selector) => document.querySelector(selector);
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  // Prüft die Farbpaare nach Anwendung aller Stylesheets, einschließlich eigener Akzente.
  function checkThemes() {
    const ctx = document.createElement("canvas").getContext("2d", {willReadFrequently: true});
    const theme = window.bmiTheme;
    const original = theme.choice();
    const css = getComputedStyle(document.documentElement);
    function luminance(color) {
      ctx.fillStyle = color === "white" ? color : css.getPropertyValue("--" + color);
      ctx.fillRect(0, 0, 1, 1);
      const [r, g, b] = Array.from(ctx.getImageData(0, 0, 1, 1).data, (channel) => {
        const c = channel / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    }
    const problems = [];
    for (const mode of ["dark", "light", "amoled", "nord"]) {
      theme.choose(mode);
      for (const accent of ["", "#ffffff", "#000000", "#777777", "#ffcc00", "#0066ff"]) {
        theme.paint({accent});
        for (const [front, back] of [["ink","bg"], ["muted","panel"], ["sub","panel"], ["accent","panel"], ["white","fill"]]) {
          const a = luminance(front), b = luminance(back);
          const ratio = (Math.max(a,b) + 0.05) / (Math.min(a,b) + 0.05);
          if (ratio < 4.5) problems.push([mode,accent,front,back,ratio.toFixed(2)]);
        }
      }
    }
    theme.paint({});
    theme.choose(original);
    if (problems.length) throw Error(JSON.stringify(problems));
  }
  async function until(check, label) {
    for (let n = 0; n < 100; ++n) {
      if (check()) return;
      await pause(50);
    }
    throw Error(label + " " + find("#gateForm .err")?.textContent);
  }
  async function fits(label) {
    await document.fonts.ready;
    await pause(150);
    const root = document.documentElement;
    if (innerWidth !== width || root.scrollWidth > root.clientWidth + 1)
      throw Error(label + " Breite " + root.clientWidth + "/" + root.scrollWidth + " statt " + width);
  }
  if (step === "login") {
    const first = width === 390;
    await until(() => !find("#gate").hidden && find("#gateRepeat").hidden !== first, "Anmeldeformular");
    await fits("Anmeldung");
    const form = find("#gateForm");
    form.elements.name.value = "BrowserTest";
    form.elements.password.value = "Lokaler-Test-2026!Quarz";
    if (first) form.elements.repeat.value = form.elements.password.value;
    form.requestSubmit();
    await until(() => find("#gate").hidden && find("#home").childElementCount, "Dashboard");
    await fits("Übersicht");
    await until(() => !document.body.classList.contains("boot"), "Seitenaufbau");
    const blank = [...document.querySelectorAll("[data-icon]")].filter((item) => !icons[item.dataset.icon] || item.querySelector('svg.ico path[d="undefined"]'));
    if (blank.length) throw Error("Symbol fehlt: " + blank.map((item) => item.dataset.icon).join(", "));
  } else if (step === "navigation") {
    if (width === 390) {
      find('#rail a[href="#bots"]').click();
      find("#another").click();
      await until(() => find("#draft").open, "Bot erstellen");
      const draft = find("#draftForm");
      draft.elements.name.value = "Testbot";
      draft.requestSubmit();
      await until(() => !find("#draft").open, "Entwurf speichern");
      await until(() => find("#setupGuide")?.open, "Einrichtung für Entwurf");
      find("#setupGuide .close").click();
    }
    const response = await fetch("/api/bots");
    const bots = await response.json();
    if (!response.ok || bots.length !== 1 || bots[0].name !== "Testbot" || bots[0].has_token !== false ||
        bots[0].level !== "owner" || bots[0].status !== "stopped" || typeof bots[0].id !== "string")
      throw Error("Entwurf nach Anmeldung");
    for (const hash of ["board","bots","map","modules","log","public","users","version","home"]) {
      const link = find('#rail a[href="#' + hash + '"][data-icon]');
      link.click();
      await until(() => link.getAttribute("aria-current") === "page", hash);
      await fits(hash);
      if (hash === "home") {
        // Ein Entwurf hat noch keinen Discord-Namen. Er muss neben dem Status auf einer Linie stehen.
        const tag = find(".botTag"), state = find(".botMeta .status");
        tag.textContent = "Testbot#1234";
        const [left, right] = [state, tag].map((item) => item.getBoundingClientRect());
        if (Math.abs(left.top + left.height / 2 - right.top - right.height / 2) > 1 || right.left < left.right)
          throw Error("Status und Discord-Name verrutscht");
        tag.textContent = "";
        const access = [...document.querySelectorAll(".quickRow")].find((item) => item.textContent.includes("YouTube-Anmeldung"));
        if (!access?.getClientRects().length) throw Error("YouTube-Anmeldung fehlt beim Bot");
        access.click();
        const dialog = find("#sources");
        await until(() => dialog.open && !find("#cookieFile").disabled, "Musikquellen");
        if (find("#cookieBot").value !== bots[0].id || !find("#musicAccessScope").innerText.includes("Testbot") ||
            !find("#musicAccessState").innerText.includes("Keine Anmeldung") || !find("#accessHelp").open)
          throw Error("Falscher Anmeldebereich");
        find("#accessUpload summary").click();
        find("#musicAddon summary").click();
        const browser = find("#addonBrowser");
        for (const option of browser.options) {
          browser.value = option.value;
          browser.dispatchEvent(new Event("change"));
          if (!find("#addonSteps").innerText.includes(option.value === "firefox" ? "about:debugging" : option.value + "://extensions"))
            throw Error("Installationshilfe " + option.value);
        }
        if (width === 390) {
          const click = HTMLAnchorElement.prototype.click;
          const create = URL.createObjectURL;
          let archive;
          try {
            URL.createObjectURL = (blob) => {
              if (blob.type === "application/zip") archive = blob;
              return create.call(URL, blob);
            };
            HTMLAnchorElement.prototype.click = function () {
              if (this.download !== "musik-assistent.zip") throw Error("ZIP-Dateiname");
            };
            find("#addonDownload").click();
            await until(() => archive, "Erweiterung erstellen");
            const bytes = new DataView(await archive.arrayBuffer());
            const files = new Map();
            for (let at = 0; bytes.getUint32(at, true) === 0x04034b50;) {
              const size = bytes.getUint32(at + 18, true);
              const start = at + 30 + bytes.getUint16(at + 26, true);
              const name = new TextDecoder().decode(bytes.buffer.slice(at + 30, start));
              files.set(name, bytes.buffer.slice(start, start + size));
              at = start + size;
            }
            const read = (name) => new TextDecoder().decode(files.get(name));
            const addon = JSON.parse(read("manifest.json"));
            if (addon.version !== version) throw Error("Abweichende Erweiterungsversion " + addon.version);
            if (JSON.stringify([addon.permissions, addon.host_permissions]) !== '[["cookies"],["*://*.youtube.com/*"]]' || !read("popup.html").includes(location.origin + "/anmelden#music-cookies") ||
                !read("popup.html").includes(location.origin + "/anmelden#music-upload") ||
                !read("Anleitung.txt").includes("brave://extensions") || !files.has("popup.js")) throw Error("Erweiterung unvollständig");
            window.testPopup = {html: read("popup.html"), script: read("popup.js")};
            for (const size of [16, 24, 32, 48, 128]) {
              const image = await createImageBitmap(new Blob([files.get(addon.action.default_icon[size])], {type:"image/png"}));
              if (image.width !== size || image.height !== size) throw Error("Symbolgröße");
              image.close();
            }
          } finally {
            HTMLAnchorElement.prototype.click = click;
            URL.createObjectURL = create;
          }
        }
        await fits("YouTube-Anmeldung");
        if (dialog.scrollWidth > dialog.clientWidth + 1) throw Error("Musikquellen zu breit");
        find("#cookieBot").value = "";
        find("#cookieBot").dispatchEvent(new Event("change"));
        await until(() => !find("#cookieFile").disabled && find("#musicAccessScope").innerText.includes("Global"), "Globaler Bereich");
        dialog.close();
        await pause(100);
        location.hash = "#music-upload";
        const file = find("#cookieFile");
        await until(() => dialog.open && !file.disabled && find("#accessUpload").open, "Upload über Erweiterung");
        if (find("#cookieBot").options.length !== 1 || find("#cookieBot").value !== bots[0].id ||
            !find("#musicFolders").hidden || !find("#musicAddon").hidden) throw Error("Falscher Uploadbereich");
        const choose = (content) => {
          const transfer = new DataTransfer();
          transfer.items.add(new File([content], "cookies.txt"));
          file.files = transfer.files;
          file.dispatchEvent(new Event("change"));
        };
        choose("ungültig");
        await until(() => find("#fileCheck").textContent.includes("Zeile 1"), "Dateiprüfung");
        if (find("#remove").open) throw Error("Ungültige Datei akzeptiert");
        find("#cookieName").value = "musik@example.org";
        choose(".example.org\tTRUE\t/\tTRUE\t0\ttest\tfiktiv");
        await until(() => find("#remove").open, "Upload bestätigen");
        if (!find("#remove p").textContent.includes("Testbot") || !find("#remove p").textContent.includes("musik@example.org") || find("#remove p").textContent.includes("fiktiv"))
          throw Error("Bestätigung");
        find("#confirm").click();
        await until(() => find("#musicAccessState").textContent.includes("Verschlüsselt gespeichert"), "Verschlüsselter Testupload");
        // Ohne YouTube-Anmeldung in der Datei fragt die Prüfung niemanden im Internet.
        await until(() => find("#musicAccessHealth").textContent.includes("keine Anmeldung bei YouTube"), "Prüfung nach dem Upload");
        const login = find("#cookieLogin"), made = login.value;
        if (!made || !login.selectedOptions[0].text.includes("musik@example.org")) throw Error("Anmeldung nicht im Konto");
        await fits("Zugewiesene Anmeldung");
        find("#cookieRemove").click();
        find("#confirm").click();
        await until(() => find("#musicAccessState").textContent.includes("Keine Anmeldung"), "Testdatei entfernen");
        if (login.value) throw Error("Zuweisung bleibt stehen");
        login.value = made;
        login.dispatchEvent(new Event("change"));
        await until(() => !login.disabled && login.value === made && find("#musicAccessState").textContent.includes("musik@example.org"), "Anmeldung auswählen");
        dialog.close();
        await pause(100);
        // Dieselbe Anmeldung im eigenen Konto: Zuweisung wegnehmen, umbenennen, abgelaufen zeigen, löschen.
        openLogins();
        const cards = () => [...document.querySelectorAll(".loginCard")];
        const tool = (text) => [...cards()[0].querySelectorAll("button")].find((item) => item.textContent === text);
        await until(() => cards().length === 1 && cards()[0].textContent.includes("Gilt für Testbot"), "Anmeldung im Konto");
        tool("Zuweisen").click();
        const place = () => [...cards()[0].querySelectorAll(".loginPlaces .check")].find((item) => item.textContent.startsWith("Testbot"))?.querySelector("input");
        if (!place()?.checked) throw Error("Zuweisung fehlt im Konto");
        await fits("YouTube im Konto");
        if (find(".accountMain").scrollWidth > find(".accountMain").clientWidth + 1) throw Error("Konto zu breit");
        place().click();
        await until(() => cards()[0]?.textContent.includes("Noch keinem Bot"), "Zuweisung wegnehmen");
        cards()[0].querySelector(".nameLine input").value = "Neuer Name";
        tool("Ändern").click();
        await until(() => cards()[0]?.querySelector(".loginHead strong").textContent === "Neuer Name", "Umbenennen");
        const known = loginStore;
        loginStore = { logins: [], places: [{ bot: bots[0].id, server: null, bad: { since: 1893456000, why: "expired" } }] };
        const row = shortcutsPanel(bots[0]).querySelector(".trouble");
        loginStore = known;
        if (!row?.textContent.includes("nicht mehr an")) throw Error("Warnung beim Bot fehlt");
        tool("Löschen").click();
        find("#confirm").click();
        await until(() => !cards().length && find("#loginList").textContent.includes("Noch keine"), "Anmeldung löschen");
        find("#login").close();
      }
      if (hash === "users") {
        find('#people [data-tab="safety"]').click();
        await until(() => !find("#safety").hidden && find("#center").textContent.includes("FFmpeg"), "Systemcenter");
        await fits("Systemcenter");
        const report = await (await fetch("/api/center/report")).json();
        if (report.report !== "discord-bmi" || JSON.stringify(report).includes("Testbot"))
          throw Error("Diagnosebericht");
      }
    }
    find("#help").click();
    const setup = [...document.querySelectorAll("#guide button")].find((item) => item.textContent.includes("Geführte Einrichtung"));
    setup.click();
    await until(() => find("#setupGuide")?.open, "Einrichtung");
    const steps = document.querySelectorAll("#setupGuide .setupStep");
    if (steps.length !== 7) throw Error("Einrichtung unvollständig");
    for (const item of steps) {
      item.click();
      await until(() => item.getAttribute("aria-current") === "step", item.textContent);
      await fits(item.textContent);
      const dialog = find("#setupGuide");
      if (dialog.scrollWidth > dialog.clientWidth + 1) throw Error("Dialog zu breit " + item.textContent);
    }
    find("#setupGuide").close();
    // Ein lokaler Zustand ohne Audio oder Netz. Die Favoriten verwenden die echte Konto-API.
    const player = find("#player");
    const now = {
      title: "Testtitel", length: 60, seconds: 5, paused: false,
      source: {site: "YouTube", login: "server"}, link: "https://www.youtube.com/watch?v=test1234567",
    };
    const sample = {
      now, channel: "1", channels: [{id:"1",name:"Testkanal",listeners:1}],
      recent: [{number:1,title:now.title,link:now.link}], playlists: [{name:"Testliste",titles:1}],
      queue: [], waiting: 0, reconnecting: true, repeat: "aus", autoplay: false,
      levels: ["aus"], effects: ["aus"], bass: "aus", treble: "aus", effect: "aus",
      volume: 70, max_volume: 100,
    };
    player.showModal();
    showPlayer(sample);
    if (!find("#playerSource").textContent.includes("dieses Servers") || find("#playerBack").hidden)
      throw Error("Musikquelle oder Verbindungsstatus fehlt");
    const star = find("#playerStar");
    if (star.getAttribute("aria-pressed") !== String(width !== 390)) throw Error("Favoriten nach Anmeldung");
    if (width !== 820) {
      star.click();
      await until(() => star.getAttribute("aria-pressed") === String(width === 390), "Favorit ändern");
    }
    for (const id of ["playerRecent","playerLists","playerStars"]) find("#" + id).open = true;
    await fits("Player");
    if (player.scrollWidth > player.clientWidth + 1) throw Error("Musikfenster zu breit");
    showPlayer({...sample, now:null, reconnecting:false});
    if (!find("#playerSource").hidden || !find("#playerBack").hidden || !star.hidden) throw Error("Veraltete Musikanzeige");
    player.close();
    document.dispatchEvent(new KeyboardEvent("keydown", {key:"k",ctrlKey:true,bubbles:true}));
    await until(() => document.activeElement === find("#jumpInput"), "Suche per Tastatur");
    find("#jump").close();
    find("#account").click();
    find('#login [data-tab="look"]').click();
    await until(() => !find("#lookForm").hidden && find("#appNote").textContent, "Installation");
    if (width === 1440) checkThemes();
    const manifest = await (await fetch(find('link[rel="manifest"]').href)).json();
    if (manifest.display !== "standalone" || manifest.start_url !== "/") throw Error("Manifest");
    for (const shortcut of manifest.shortcuts) {
      const url = new URL(shortcut.url, location.href);
      if (url.origin !== location.origin || url.pathname !== "/" || !find('#rail a[href="' + url.hash + '"]'))
        throw Error(shortcut.url);
    }
    for (const icon of manifest.icons) {
      const image = new Image();
      image.src = icon.src;
      await image.decode();
      if (image.width + "x" + image.height !== icon.sizes) throw Error(icon.src);
    }
  } else if (step === "export") {
    // Den Export mit erfundenen Cookies ohne echte Erweiterung ausführen.
    // Die Seite verbietet eval. DevTools darf es nur, bevor zum ersten Mal gewartet wird.
    const run = new Function("document", "chrome", "browser", window.testPopup.script);
    const create = URL.createObjectURL, click = HTMLAnchorElement.prototype.click;
    const popup = new DOMParser().parseFromString(window.testPopup.html, "text/html");
    const cookie = (name, more) => ({ name, value: "fiktiv", domain: ".youtube.com", path: "/", secure: true, ...more });
    let jar = [cookie("PREF")], allowed = false, asked, exported, exports = 0;
    const chrome = {
      permissions: { request: async () => allowed },
      tabs: { query: async () => [{ id: 7 }] },
      cookies: {
        getAllCookieStores: async () => [{ id: "0", tabIds: [1] }, { id: "1", tabIds: [7] }],
        getAll: async (query) => ((asked = query), jar),
      },
    };
    URL.createObjectURL = (blob) => ((exported = blob), create.call(URL, blob));
    HTMLAnchorElement.prototype.click = function () {
      if (this.download !== "cookies.txt") throw Error("Name der Anmeldedatei");
      exports++;
    };
    run(popup, chrome);
    const attempt = async (text) => {
      popup.querySelector("#export").click();
      await until(() => popup.querySelector("#exported").textContent.includes(text), text);
    };
    await attempt("Ohne Zugriff");
    allowed = true;
    await attempt("nicht auf YouTube angemeldet");
    if (exports) throw Error("Export ohne Anmeldung");
    jar = [
      cookie("LOGIN_INFO", { httpOnly: true, expirationDate: 1893456000.75 }),
      cookie("SAPISID"),
      cookie("SID", { secure: false }),
      cookie("eigen", { domain: "www.youtube.com", hostOnly: true, path: "/x" }),
      cookie("kaputt", { value: "a\tb" }),
    ];
    await attempt("cookies.txt exportiert");
    const text = await exported.text();
    if (exports !== 1 || asked.domain !== "youtube.com" || asked.storeId !== "1" || text !== [
      "# Netscape HTTP Cookie File",
      "#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000\tLOGIN_INFO\tfiktiv",
      ".youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tfiktiv",
      ".youtube.com\tTRUE\t/\tFALSE\t0\tSID\tfiktiv",
      "www.youtube.com\tFALSE\t/x\tTRUE\t0\teigen\tfiktiv",
      "",
    ].join("\n")) throw Error("Export der Anmeldung");
    const flaw = await checkMusicFile(new File([exported], "cookies.txt"));
    if (flaw) throw Error("Export vom Dashboard abgelehnt: " + flaw);
    URL.createObjectURL = create;
    HTMLAnchorElement.prototype.click = click;
  } else if (step === "logout") {
    find("#signOut").click();
  } else {
    await until(() => !find("#gate").hidden && find("#gateRepeat").hidden, "Abmeldung");
    if ((await fetch("/api/bots")).status !== 401) throw Error("Sitzung nach Abmeldung");
  }
  return true;
}
