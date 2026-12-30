// Messwerte und Statistiken: Verlauf, meistgenutzte Befehle, Zeiten und Bots im Vergleich.
"use strict";

// Nur diese beiden Namen teilt sich die Datei mit den anderen.
// `initMetrics()` baut Fenster und Knöpfe einmal auf, `openMetrics(bot)` öffnet sie auch von anderswo.
const { initMetrics, openMetrics } = (() => {
  const SPANS = [
    ["1h", "1 Stunde", "in der letzten Stunde"],
    ["6h", "6 Stunden", "in den letzten 6 Stunden"],
    ["24h", "24 Stunden", "in den letzten 24 Stunden"],
    ["7d", "7 Tage", "in den letzten 7 Tagen"],
    ["30d", "30 Tage", "in den letzten 30 Tagen"],
  ];
  const DAYS = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
  const AGAIN = 60000,
    SVG = "http://www.w3.org/2000/svg",
    TALL = 168,
    LEFT = 46,
    BOTTOM = 22,
    TOP = 8;
  const whole = new Intl.NumberFormat("de-DE"),
    fine = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 1 });

  let dialog,
    parts,
    span = "24h",
    chosen = "",
    // Zählt mit, damit eine späte Antwort keine neuere überschreibt.
    turn = 0,
    timer,
    report,
    order = ["commands", -1],
    most = 50;

  const count = (value) => whole.format(value);
  const share = (value) => fine.format(value) + " %";
  const lasts = (value) => (value < 1000 ? whole.format(value) + " ms" : fine.format(value / 1000) + " s");
  const orNone = (value, format) => (value == null ? "–" : format(value));
  const nameOf = (command) => (command === "own" ? "Eigene Befehle und Sounds" : command || "Übrige");
  const average = (values) => {
    const known = values.filter((value) => value != null);
    return known.length ? known.reduce((sum, value) => sum + value, 0) / known.length : null;
  };
  const clockOf = (at) => new Date(at * 1000).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
  const dayOf = (at) => new Date(at * 1000).toLocaleDateString("de-DE", { weekday: "short", day: "numeric", month: "numeric" });

  function draw(tag, kind, values) {
    const shape = document.createElementNS(SVG, tag);
    if (kind) shape.setAttribute("class", kind);
    for (const [key, value] of Object.entries(values || {})) shape.setAttribute(key, value);
    return shape;
  }
  // Welche Zeit ein Punkt umfasst.
  function momentAt(n) {
    const at = report.from + n * report.step,
      end = Math.min(at + report.step, report.until);
    const time = report.step <= 60 ? clockOf(at) : clockOf(at) + " bis " + clockOf(end);
    return dayOf(at) + ", " + time + " Uhr" + (at + report.step > report.until ? ", läuft noch" : "");
  }

  // Die Tafel am Zeiger muss im Fenster liegen, sonst verdeckt es sie.
  function tell(x, y, value, note, aloud) {
    const { tip, voice } = parts;
    tip.replaceChildren(make("strong", "", value), make("span", "", note));
    tip.hidden = false;
    const { width, height } = tip.getBoundingClientRect();
    tip.style.left = Math.max(8, Math.min(innerWidth - width - 8, x - width / 2)) + "px";
    tip.style.top = (y - height - 12 < 8 ? y + 16 : y - height - 12) + "px";
    if (aloud) voice.textContent = value + ", " + note;
  }
  const hush = () => (parts.tip.hidden = true);

  // Runde Obergrenze, deren Hälfte auch noch eine glatte Zahl ist.
  function roof(value, least) {
    const high = Math.max(value, least),
      unit = 10 ** Math.floor(Math.log10(high));
    return [1, 2, 4, 6, 8, 10].map((n) => n * unit).find((n) => n >= high - 1e-9);
  }
  // Stellen auf der Zeitachse, an vollen Stunden oder Tagen in der Zeit des Browsers.
  function ticks(room) {
    const length = report.step * report.commands.length,
      end = report.from + length,
      at = new Date(report.from * 1000),
      daily = length > 2 * 86400,
      minutes = { "1h": 15, "6h": 60, "24h": 240 }[span],
      all = [];
    if (daily) at.setHours(0, 0, 0, 0);
    else at.setHours(length > 7200 ? 0 : at.getHours(), 0, 0, 0);
    while (at.getTime() / 1000 < end) {
      const now = at.getTime() / 1000,
        place = ((now - report.from) / length) * room;
      if (place >= 18 && place <= room - 18) all.push([place, daily ? dayOf(now).replace(/^\S+ /, "") : clockOf(now)]);
      if (daily) at.setDate(at.getDate() + 1);
      else at.setMinutes(at.getMinutes() + minutes);
    }
    const every = Math.max(1, Math.ceil(all.length / Math.max(1, Math.floor(room / 62))));
    return all.filter((_, n) => n % every === 0);
  }
  function more(title, fill) {
    const box = make("div", "mxTable"),
      root = make("details", "mxMore", make("summary", "", "Als Tabelle"), box);
    box.tabIndex = 0;
    box.setAttribute("role", "region");
    box.setAttribute("aria-label", title + " als Tabelle");
    root.renew = () => root.open && box.replaceChildren(fill());
    root.ontoggle = root.renew;
    return root;
  }
  function table(head, rows) {
    const line = (cells, kind) =>
      make("tr", "", ...cells.map((cell, n) => {
        const el = make(kind || n === 0 ? "th" : "td", "", cell);
        if (kind || n === 0) el.scope = kind || "row";
        return el;
      }));
    return make("table", "", make("thead", "", line(head, "col")), make("tbody", "", ...rows.map((row) => line(row))));
  }

  // Ein Verlauf. `series`: [Name, Farbe]. `bars`: Säulen statt Linien.
  function chart(title, { series, bars, format, least, ceiling = Infinity, hint }) {
    const svg = draw("svg"),
      plot = make("div", "mxPlot", svg),
      empty = make("p", "hint mxEmpty", "Für diese Zeit gibt es keine Messwerte."),
      root = make("section", "mxCard", make("h3", "", title));
    let values = [],
      details = [],
      at = -1,
      aloud = false;
    if (series.length > 1)
      root.append(
        make("div", "mxLegend", ...series.map(([name, tone]) => make("span", "", make("i", tone), name))),
      );
    const list = more(title, () =>
      table(
        ["Zeit", ...series.map(([name]) => name)],
        values[0]
          .map((_, n) => [momentAt(n), ...values.map((one, m) => orNone(one[n], (value) => read(value, m, n)))])
          .filter((_, n) => values.some((one) => one[n] != null))
          .reverse(),
      ),
    );
    plot.tabIndex = 0;
    plot.setAttribute("role", "img");
    root.append(plot, empty);
    if (hint) root.append(make("p", "hint", hint));
    root.append(list);
    const read = (value, m, n) => (details[m]?.[n] == null ? format(value) : format(value) + " (" + sizeText(details[m][n]) + ")");

    function paint() {
      const width = plot.clientWidth;
      if (!width || !values.length) return;
      const wide = Math.max(1, width - LEFT),
        tall = TALL - TOP - BOTTOM,
        points = values[0].length,
        slot = wide / points,
        known = values.flat().filter((value) => value != null),
        high = Math.min(ceiling, roof(Math.max(0, ...known), least)),
        x = (n) => LEFT + (n + 0.5) * slot,
        y = (value) => TOP + tall - (Math.min(value, high) / high) * tall,
        shapes = [];
      svg.setAttribute("viewBox", `0 0 ${width} ${TALL}`);
      svg.setAttribute("height", TALL);
      for (const level of [0, high / 2, high]) {
        shapes.push(draw("line", "mxGrid", { x1: LEFT, x2: width, y1: y(level), y2: y(level) }));
        const label = draw("text", "mxAxis", { x: LEFT - 7, y: y(level) + 4, "text-anchor": "end" });
        label.textContent = format(level);
        shapes.push(label);
      }
      for (const [place, text] of ticks(wide)) {
        const label = draw("text", "mxAxis", { x: LEFT + place, y: TALL - 5, "text-anchor": "middle" });
        label.textContent = text;
        shapes.push(label);
      }
      if (bars) {
        const thick = Math.min(24, Math.max(1, slot - Math.min(2, slot / 4)));
        values[0].forEach((value, n) => {
          if (!value) return;
          const top = y(value),
            round = Math.min(4, thick / 2, TOP + tall - top),
            left = x(n) - thick / 2;
          const path = `M${left},${TOP + tall}V${top + round}q0,${-round} ${round},${-round}h${thick - 2 * round}q${round},0 ${round},${round}V${TOP + tall}Z`;
          shapes.push(draw("path", "mxColumn" + (n === at ? " on" : ""), { d: path }));
        });
      }
      const marks = [];
      if (!bars)
        values.forEach((one, m) => {
          const tone = series[m][1];
          let line = "";
          one.forEach((value, n) => {
            if (value == null) return;
            const before = n > 0 && one[n - 1] != null;
            line += `${before ? "L" : "M"}${x(n).toFixed(1)},${y(value).toFixed(1)}`;
            // Ein einzelner Wert zwischen zwei Lücken ergäbe keine Linie.
            if (!before && one[n + 1] == null) marks.push(draw("circle", "mxSpot " + tone, { cx: x(n), cy: y(value), r: 2 }));
          });
          shapes.push(draw("path", "mxLine " + tone, { d: line }));
        });
      if (at >= 0 && !bars) {
        shapes.push(draw("line", "mxCross", { x1: x(at), x2: x(at), y1: TOP, y2: TOP + tall }));
        values.forEach((one, m) => {
          if (one[at] != null) marks.push(draw("circle", "mxDot " + series[m][1], { cx: x(at), cy: y(one[at]), r: 5 }));
        });
      }
      svg.replaceChildren(...shapes, ...marks);
      if (at < 0) return;
      const found = values.map((one, m) => {
        const text = one[at] == null ? "keine Messung" : read(one[at], m, at);
        return series.length > 1 ? series[m][0] + ": " + text : text;
      });
      const box = plot.getBoundingClientRect(),
        top = Math.min(...values.map((one) => (one[at] == null ? TOP + tall / 2 : y(one[at]))));
      tell(box.left + x(at), box.top + top, found.join(" · "), momentAt(at), aloud);
    }
    function point(n, byKey) {
      if (!values.length || plot.hidden) return;
      at = Math.max(0, Math.min(values[0].length - 1, n));
      aloud = byKey;
      paint();
      aloud = false;
    }
    function leave() {
      if (at < 0) return;
      at = -1;
      hush();
      paint();
    }
    plot.onpointermove = plot.onpointerdown = (event) => {
      const box = plot.getBoundingClientRect(),
        n = Math.floor(((event.clientX - box.left - LEFT) / (box.width - LEFT)) * (values[0]?.length || 1));
      if (n !== at) point(n);
    };
    plot.onpointerleave = plot.onblur = leave;
    plot.onfocus = () => plot.matches(":focus-visible") && point(Infinity, true);
    plot.onkeydown = (event) => {
      const last = (values[0]?.length || 1) - 1,
        from = at < 0 ? last : at,
        next = { ArrowLeft: from - 1, ArrowRight: from + 1, PageUp: from - 10, PageDown: from + 10, Home: 0, End: last }[event.key];
      if (next === undefined) return;
      event.preventDefault();
      point(next, true);
    };
    root.leave = leave;
    root.resize = () => {
      at = -1;
      paint();
    };
    root.show = (all, extra = []) => {
      values = all;
      details = extra;
      // Zeigt jemand gerade auf einen Punkt, bleibt die Tafel mit den neuen Zahlen stehen.
      if (at >= values[0].length) at = -1;
      const known = values.map((one) => one.filter((value) => value != null)),
        none = known.every((one) => !one.length);
      plot.hidden = list.hidden = none;
      empty.hidden = !none;
      const texts = known.map((one, m) => {
        const name = series.length > 1 ? series[m][0] + " " : "";
        return one.length ? `${name}zwischen ${format(Math.min(...one))} und ${format(Math.max(...one))}` : name + "ohne Messung";
      });
      plot.setAttribute("aria-label", `${title}, Verlauf ${wordsOf()}: ${texts.join(", ")}. Mit den Pfeiltasten liest du einzelne Werte.`);
      list.renew();
      paint();
    };
    return root;
  }
  const wordsOf = () => SPANS.find(([key]) => key === span)[2];

  // Wochentage und Stunden. Je kräftiger ein Feld, desto mehr Befehle.
  function heat() {
    const grid = make("div", "mxHeat"),
      note = make("p", "hint"),
      peak = make("p", "mxPeak"),
      cells = [],
      root = make("section", "mxCard mxWide", make("h3", "", "Aktivität nach Wochentag und Uhrzeit"), peak, grid);
    let hours,
      at = -1;
    const list = more("Aktivität nach Wochentag und Uhrzeit", () =>
      table(
        ["Uhrzeit", ...DAYS.map((day) => day.slice(0, 2))],
        Array.from({ length: 24 }, (_, hour) => [hour + " Uhr", ...hours.map((day) => count(day[hour]))]),
      ),
    );
    grid.tabIndex = 0;
    grid.setAttribute("role", "img");
    DAYS.forEach((day, n) => {
      grid.append(make("span", "mxDay", day.slice(0, 2)));
      for (let hour = 0; hour < 24; hour++) {
        const cell = make("i");
        cell.dataset.at = n * 24 + hour;
        cells.push(cell);
        grid.append(cell);
      }
    });
    grid.append(make("span"));
    for (const hour of [0, 6, 12, 18]) grid.append(make("span", "mxHour", hour + " Uhr"));
    const scale = make("div", "mxScale", "wenig", ...[0, 0.25, 0.5, 0.75, 1].map((level) => tint(make("i"), level)), "viel");
    root.append(make("div", "mxFoot", note, scale), list);

    function tint(cell, level) {
      cell.style.setProperty("--level", (level ? 15 + level * 85 : 0) + "%");
      return cell;
    }
    function leave() {
      cells[at]?.classList.remove("on");
      at = -1;
      hush();
    }
    function point(n, byKey) {
      if (!hours) return;
      cells[at]?.classList.remove("on");
      at = n;
      cells[at].classList.add("on");
      const box = cells[at].getBoundingClientRect(),
        day = Math.floor(at / 24),
        hour = at % 24,
        value = hours[day][hour];
      tell(box.left + box.width / 2, box.top, countOf(value, "Befehl", "Befehle"), `${DAYS[day]}, ${hour} bis ${hour + 1} Uhr`, byKey);
    }
    grid.onpointermove = grid.onpointerdown = (event) => {
      const n = event.target.dataset?.at;
      if (n === undefined) leave();
      else if (+n !== at) point(+n);
    };
    grid.onpointerleave = grid.onblur = leave;
    grid.onfocus = () => grid.matches(":focus-visible") && point(0, true);
    grid.onkeydown = (event) => {
      const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -24, ArrowDown: 24 }[event.key];
      if (!step) return;
      event.preventDefault();
      const next = at < 0 ? 0 : at + step;
      if (next >= 0 && next < cells.length) point(next, true);
    };
    root.leave = leave;
    root.show = (activity) => {
      hours = activity.hours;
      const all = hours.flat(),
        high = Math.max(...all),
        best = all.indexOf(high);
      all.forEach((value, n) => tint(cells[n], high ? value / high : 0));
      peak.textContent = high
        ? `Am meisten los war ${DAYS[Math.floor(best / 24)]} von ${best % 24} bis ${(best % 24) + 1} Uhr: ${countOf(high, "Befehl", "Befehle")}.`
        : "In dieser Zeit hat niemand Befehle benutzt.";
      note.textContent = `Befehle der letzten ${activity.days} Tage, Uhrzeit in Deutschland.`;
      grid.setAttribute("aria-label", peak.textContent + " Mit den Pfeiltasten liest du einzelne Stunden.");
      list.renew();
    };
    return root;
  }

  function topList() {
    const list = make("ol", "mxTop"),
      note = make("p", "hint"),
      root = make("section", "mxCard", make("h3", "", "Meistgenutzte Befehle"), list, note);
    root.show = ({ top, hidden, bots: seen }) => {
      const high = top[0]?.uses || 1;
      list.replaceChildren(
        ...top.map(({ name, uses, failed, took }) => {
          const bar = make("i");
          bar.style.width = (uses / high) * 100 + "%";
          const facts = "im Schnitt " + lasts(took) + (failed ? ", " + count(failed) + " fehlgeschlagen" : "");
          return make("li", "", make("strong", "", nameOf(name)), make("b", "", count(uses)), make("span", "mxTrack", bar), make("small", "", facts));
        }),
      );
      list.hidden = !top.length;
      note.textContent = hidden
        ? seen.length === 1
          ? "Welche Befehle es sind, siehst du nur mit dem Recht „Verwalten“."
          : "Bots, die du nur ansehen darfst, fehlen in dieser Liste."
        : top.length
          ? "Selbst angelegte Befehle zählen zusammen, ihre Namen speichert die Statistik nicht."
          : "In dieser Zeit hat niemand Befehle benutzt.";
    };
    return root;
  }

  const COLUMNS = [
    ["name", "Bot"],
    ["commands", "Befehle", count],
    ["failed", "Fehler", count],
    ["took", "Dauer", lasts],
    ["latency", "Laufzeit", lasts],
  ];
  function compare() {
    const body = make("tbody"),
      head = make("tr"),
      rest = button("", "", () => {
        most += 50;
        root.show(report);
      }),
      box = make("div", "mxCompare", make("table", "", make("thead", "", head), body)),
      root = make(
        "section",
        "mxCard mxWide",
        make("h3", "", "Bots im Vergleich"),
        box,
        rest,
        make("p", "hint", "Dauer: So lange braucht ein Befehl im Schnitt. Laufzeit: der Weg zu Discord und zurück. Fehler: Discord hat die Antwort abgelehnt."),
      );
    for (const [key, name] of COLUMNS) {
      const cell = make("th"),
        sort = button("", name, () => {
          order = [key, order[0] === key ? -order[1] : key === "name" ? 1 : -1];
          root.show(report);
        }, "mxSort");
      cell.scope = "col";
      cell.dataset.key = key;
      cell.append(sort);
      head.append(cell);
    }
    root.show = ({ bots: all }) => {
      root.hidden = !!chosen || all.length < 2;
      if (root.hidden) return;
      const [key, way] = order,
        high = Math.max(1, ...all.map((bot) => bot.commands)),
        held = body.contains(document.activeElement) && document.activeElement.dataset.id;
      for (const cell of head.children) {
        if (cell.dataset.key === key) cell.setAttribute("aria-sort", way > 0 ? "ascending" : "descending");
        else cell.removeAttribute("aria-sort");
      }
      const sorted = [...all].sort((a, b) => {
        if (key === "name") return way * a.name.localeCompare(b.name, "de");
        // Ohne Messung immer ans Ende.
        if (a[key] == null || b[key] == null) return (a[key] == null) - (b[key] == null);
        return way * (a[key] - b[key]) || a.name.localeCompare(b.name, "de");
      });
      body.replaceChildren(
        ...sorted.slice(0, most).map((bot) => {
          const link = button("", bot.name, () => choose(bot.id), "mxBot"),
            name = make("th", "", link),
            bar = make("i");
          link.dataset.id = bot.id;
          link.title = "Nur " + bot.name + " ansehen";
          name.scope = "row";
          bar.style.width = (bot.commands / high) * 100 + "%";
          const cells = COLUMNS.slice(1).map(([field, , format]) => make("td", "", orNone(bot[field], format)));
          cells[0].append(make("span", "mxTrack", bar));
          return make("tr", "", name, ...cells);
        }),
      );
      rest.hidden = sorted.length <= most;
      rest.textContent = `Weitere ${Math.min(50, sorted.length - most)} von ${sorted.length} anzeigen`;
      if (held) [...body.querySelectorAll("button")].find((link) => link.dataset.id === held)?.focus({ preventScroll: true });
    };
    return root;
  }

  function choose(id) {
    chosen = id;
    parts.select.value = id;
    parts.select.focus({ preventScroll: true });
    dialog.scrollTo({ top: 0 });
    load();
  }
  function fillBots() {
    const known = bots.some((bot) => bot.id === chosen);
    if (!known) chosen = "";
    parts.select.replaceChildren(
      new Option("Alle Bots", ""),
      ...[...bots].sort((a, b) => a.name.localeCompare(b.name, "de")).map((bot) => new Option(bot.name, bot.id)),
    );
    parts.select.value = chosen;
  }

  function show() {
    const { totals, server, since } = report,
      { state, content, figures } = parts;
    content.hidden = since == null;
    state.textContent =
      since == null
        ? "Noch keine Messwerte. Die ersten erscheinen etwa eine Minute nach dem Start des Programms."
        : since > report.from
          ? "Gemessen wird seit " + dayOf(since) + ", " + clockOf(since) + " Uhr."
          : "";
    state.hidden = !state.textContent;
    if (since == null) return;
    const figure = (name, value, note) => make("div", "", make("dt", "", name), make("dd", "", value), make("dd", "hint", note));
    const memory = server && average(server.memory),
      cpu = server && average(server.cpu);
    figures.replaceChildren(
      figure("Befehle", count(totals.commands), totals.failed ? count(totals.failed) + " fehlgeschlagen" : totals.commands ? "alle ohne Fehler" : "keine benutzt"),
      figure("Laufzeit zu Discord", orNone(totals.latency, lasts), totals.latency_peak == null ? "nicht verbunden" : "höchstens " + lasts(totals.latency_peak)),
      ...(server
        ? [
            figure("Prozessor", orNone(cpu, share), server.cpu_peak == null ? "nicht gemessen" : "höchstens " + share(server.cpu_peak)),
            figure("Arbeitsspeicher", orNone(memory, sizeText), server.total ? "von " + sizeText(server.total) : "nicht gemessen"),
          ]
        : []),
    );
    parts.commands.show([report.commands]);
    parts.latency.show([report.latency]);
    parts.cpu.hidden = parts.memory.hidden = !server;
    if (server) {
      const part = (values) => values.map((value) => (value == null || !server.total ? null : (value / server.total) * 100));
      parts.cpu.show([server.cpu, server.program_cpu]);
      parts.memory.show([part(server.memory), part(server.program_memory)], [server.memory, server.program_memory]);
    }
    parts.top.show(report);
    parts.heat.show(report.activity);
    parts.compare.show(report);
  }

  async function load() {
    const own = ++turn,
      path = chosen ? "/bots/" + encodeURIComponent(chosen) + "/metrics/" : "/metrics/";
    clearTimeout(timer);
    dialog.classList.add("mxBusy");
    parts.error.textContent = "";
    try {
      const found = await request(path + span, "GET", undefined, "/api");
      if (own !== turn) return;
      report = found;
      show();
    } catch (e) {
      if (own !== turn) return;
      parts.error.textContent = e.message;
      // Alte Zahlen unter einer neuen Auswahl wären falsch.
      if (report?.asked !== path + span) parts.content.hidden = true;
      parts.state.hidden = true;
    }
    if (report) report.asked ??= path + span;
    dialog.classList.remove("mxBusy");
    if (dialog.open) timer = setTimeout(again, AGAIN);
  }
  // Im Hintergrund fragt niemand nach. Beim Zurückkommen gleich wieder.
  function again() {
    if (!dialog.open) return;
    if (document.hidden) timer = setTimeout(again, AGAIN);
    else load();
  }

  function build() {
    const close = button("x", "", () => dialog.close(), "icon close"),
      title = make("h2", "", "Messwerte"),
      spans = make("fieldset", "mxSpans", make("legend", "", "Zeitraum")),
      select = make("select"),
      picker = make("label", "filter", select),
      wide = { format: share, least: 10, ceiling: 100, series: [["Ganzer Server", "one"], ["Dieses Programm", "two"]] };
    close.setAttribute("aria-label", "Schließen");
    title.id = "metricsTitle";
    select.setAttribute("aria-label", "Bot");
    picker.insertAdjacentHTML("beforeend", icon("down", 16));
    for (const [key, name] of SPANS) {
      const input = make("input");
      Object.assign(input, { type: "radio", name: "metricsSpan", value: key, checked: key === span });
      input.onchange = () => {
        span = key;
        load();
      };
      spans.append(make("label", "", input, make("span", "", name)));
    }
    select.onchange = () => {
      chosen = select.value;
      load();
    };
    parts = {
      select,
      state: make("p", "hint"),
      error: make("p", "err"),
      figures: make("dl", "mxFigures"),
      commands: chart("Befehle", { bars: true, format: count, least: 2, series: [["Befehle", "one"]] }),
      latency: chart("Laufzeit zu Discord", { format: lasts, least: 40, series: [["Laufzeit", "one"]] }),
      cpu: chart("Prozessor", wide),
      memory: chart("Arbeitsspeicher", { ...wide, hint: "Alle Bots teilen sich ein Programm, deshalb gibt es Prozessor und Speicher nicht je Bot." }),
      top: topList(),
      heat: heat(),
      compare: compare(),
      tip: make("div", "tip"),
      voice: make("div", "mxVoice"),
    };
    parts.tip.hidden = true;
    parts.voice.setAttribute("aria-live", "polite");
    parts.state.setAttribute("role", "status");
    parts.error.setAttribute("role", "alert");
    const { figures, commands, latency, cpu, memory, top, heat: week, compare: all } = parts;
    parts.content = make("div", "mxContent", figures, make("div", "mxCards", commands, top, latency, cpu, memory, week, all));
    parts.content.hidden = true;
    dialog = make(
      "dialog",
      "",
      make("div", "heading", title, close),
      make("div", "mxBar", spans, picker),
      parts.state,
      parts.error,
      parts.content,
      parts.voice,
      parts.tip,
    );
    dialog.id = "metrics";
    dialog.setAttribute("aria-labelledby", title.id);
    dialog.addEventListener("scroll", hush, { passive: true, capture: true });
    dialog.addEventListener("close", () => {
      turn++;
      clearTimeout(timer);
      dialog.classList.remove("mxBusy");
      hush();
    });
    document.body.append(dialog);
    const charts = [commands, latency, cpu, memory];
    let width = 0;
    new ResizeObserver(() => {
      if (!report || width === parts.content.clientWidth) return;
      width = parts.content.clientWidth;
      hush();
      charts.forEach((one) => one.resize());
    }).observe(parts.content);
  }

  // `bot`: gleich nur dieser Bot, sonst alle zusammen.
  function openMetrics(bot) {
    if (!dialog) initMetrics();
    if (me?.guest || dialog.open) return;
    chosen = bot?.id || "";
    fillBots();
    report = undefined;
    parts.content.hidden = true;
    parts.state.hidden = false;
    parts.state.replaceChildren(skeleton("Messwerte werden geladen …", 4));
    dialog.showModal();
    dialog.scrollTo({ top: 0 });
    load();
  }

  function initMetrics() {
    if (dialog) return;
    icons.chart ??= "M3 3v18h18M8 17v-6M13 17V6M18 17v-3";
    build();
    // In der Leiste steht es bei jeder Ansicht. Von der Übersicht aus geht es gleich um den gewählten Bot.
    const link = make("a", "mxOpen", make("span", "", "Messwerte"));
    link.href = "#metrics";
    link.setAttribute("role", "button");
    link.setAttribute("aria-haspopup", "dialog");
    link.insertAdjacentHTML("afterbegin", icon("chart", 18));
    link.onclick = (event) => {
      event.preventDefault();
      openRail(false);
      openMetrics($("#home").hidden ? undefined : bots.find((bot) => bot.id === activeId));
    };
    link.onkeydown = (event) => {
      if (event.key === " ") link.onclick(event);
    };
    $('nav a[href="#log"]')?.after(link);
    $("#instances .heading .tools")?.prepend(button("chart", "Vergleichen", () => openMetrics(), "outline mxOpen"));
  }
  return { initMetrics, openMetrics };
})();
