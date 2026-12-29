"use strict";
// Eigene Bedienelemente. Die echten Felder bleiben im Formular und behalten Wert, Prüfung und
// Tastatur, nur was der Browser selbst aufklappen würde, zeichnet das Dashboard.

const phoneWide = matchMedia("(max-width: 680px)");
let sheet;
// Ein Fenster am Feld, auf dem Handy am unteren Rand. Es liegt im offenen Dialog, sonst wäre es gesperrt.
function openSheet(field, content, kind, focus) {
  closeSheet();
  const box = make("div", "sheet " + kind, ...content),
    home = field.closest("dialog") || document.body;
  box.popover = "manual";
  home.append(box);
  box.showPopover();
  sheet = { box, field };
  field.setAttribute("aria-expanded", "true");
  placeSheet();
  (focus || box).focus({ preventScroll: true });
  return box;
}
function placeSheet() {
  if (!sheet) return;
  const { box, field } = sheet;
  if (!field.isConnected) return closeSheet();
  if (phoneWide.matches) return Object.assign(box.style, { left: "", top: "", minWidth: "", maxHeight: "" });
  const at = field.getBoundingClientRect(),
    below = innerHeight - at.bottom - 14,
    above = at.top - 14,
    up = below < Math.min(box.scrollHeight, 260) && above > below;
  Object.assign(box.style, { minWidth: at.width + "px", maxHeight: Math.min(380, up ? above : below) + "px" });
  // Ohne die Verkleinerung, mit der das Feld aufgeht.
  const { offsetWidth: width, offsetHeight: height } = box;
  box.style.left = Math.max(8, Math.min(at.left, document.documentElement.clientWidth - width - 8)) + "px";
  box.style.top = (up ? at.top - height - 6 : at.bottom + 6) + "px";
}
function closeSheet(back) {
  if (!sheet) return;
  const { box, field } = sheet;
  sheet = null;
  box.remove();
  field.removeAttribute("aria-expanded");
  if (back) field.focus({ preventScroll: true });
}
addEventListener("resize", placeSheet);
addEventListener("scroll", (event) => sheet && !sheet.box.contains(event.target) && placeSheet(), true);
addEventListener("pointerdown", (event) => sheet && !sheet.box.contains(event.target) && event.target !== sheet.field && closeSheet(), true);
addEventListener("focusin", (event) => sheet && !sheet.box.contains(event.target) && event.target !== sheet.field && closeSheet());
addEventListener(
  "keydown",
  (event) => {
    if (event.key !== "Escape" || !sheet) return;
    // Nur die Liste schließen, nicht das Fenster darunter.
    event.preventDefault();
    event.stopPropagation();
    closeSheet(true);
  },
  true,
);
function changed(field) {
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new Event("change", { bubbles: true }));
}

// Auswahllisten
let typed = "",
  typedAt = 0;
function openList(select) {
  if (select.disabled) return;
  if (sheet?.field === select) return closeSheet(true);
  const list = make("div", "choices"),
    rows = [],
    add = (option) => {
      if (option.hidden) return;
      const row = button("", option.label || option.text || " ", () => {
        const fresh = select.selectedIndex !== option.index;
        select.selectedIndex = option.index;
        closeSheet(true);
        if (fresh) changed(select);
      }, "choice");
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", option.selected);
      row.disabled = option.disabled;
      row.tabIndex = -1;
      rows.push(row);
      list.append(row);
    };
  list.setAttribute("role", "listbox");
  list.setAttribute("aria-label", select.getAttribute("aria-label") || select.labels?.[0]?.firstChild?.textContent?.trim() || "Auswahl");
  for (const child of select.children) {
    if (child.tagName !== "OPTGROUP") add(child);
    else {
      list.append(make("div", "choiceGroup", child.label));
      Array.from(child.children).forEach(add);
    }
  }
  const parts = [list],
    visible = () => rows.filter((row) => !row.hidden && !row.disabled);
  let search;
  if (rows.length > 12) {
    search = Object.assign(document.createElement("input"), { type: "text", placeholder: "Suchen …", autocomplete: "off", className: "choiceSearch" });
    search.setAttribute("aria-label", "In der Liste suchen");
    const none = make("p", "hint", "Nichts gefunden.");
    none.hidden = true;
    search.oninput = () => {
      const wanted = search.value.toLowerCase().trim();
      for (const row of rows) row.hidden = !row.textContent.toLowerCase().includes(wanted);
      for (const group of list.querySelectorAll(".choiceGroup")) group.hidden = !!wanted;
      none.hidden = rows.some((row) => !row.hidden);
      placeSheet();
    };
    parts.unshift(search);
    parts.push(none);
  }
  const chosen = rows.find((row) => row.getAttribute("aria-selected") === "true");
  const box = openSheet(select, parts, "list", phoneWide.matches ? chosen || rows[0] : search || chosen || rows[0]);
  chosen?.scrollIntoView({ block: "center" });
  box.onkeydown = (event) => {
    const usable = visible(),
      at = usable.indexOf(document.activeElement),
      to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: usable.length - 1, PageDown: at + 8, PageUp: at - 8 }[event.key];
    if (event.key === "Tab") {
      event.preventDefault();
      return closeSheet(true);
    }
    if (event.key === "Enter" && document.activeElement === search) {
      event.preventDefault();
      return usable[0]?.click();
    }
    if (to !== undefined && !(document.activeElement === search && ["Home", "End"].includes(event.key))) {
      event.preventDefault();
      return usable[Math.max(0, Math.min(usable.length - 1, to))]?.focus();
    }
    // Tippen springt zum Eintrag, wie man es kennt.
    if (event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.metaKey && document.activeElement !== search) {
      if (search) return search.focus();
      typed = Date.now() - typedAt > 700 ? event.key : typed + event.key;
      typedAt = Date.now();
      usable.find((row) => row.textContent.toLowerCase().startsWith(typed.toLowerCase()))?.focus();
    }
  };
}

// Kalender für Datum und Uhrzeit
const two = (n) => String(n).padStart(2, "0");
const dayText = (date) => date.getFullYear() + "-" + two(date.getMonth() + 1) + "-" + two(date.getDate());
function openCalendar(input) {
  if (input.disabled || input.readOnly) return;
  if (sheet?.field === input) return closeSheet(true);
  const withTime = input.type === "datetime-local",
    [day, time = ""] = input.value.split("T"),
    now = new Date(),
    [low, high] = [input.min.slice(0, 10), input.max.slice(0, 10)];
  let chosen = day,
    [hour, minute] = time ? time.split(":") : [two(now.getHours()), "00"],
    shown = day ? new Date(day + "T12:00") : now;
  shown = new Date(shown.getFullYear(), shown.getMonth(), 1, 12);
  const title = make("strong"),
    days = make("div", "days7"),
    put = (close) => {
      input.value = chosen && (withTime ? chosen + "T" + hour + ":" + minute : chosen);
      changed(input);
      if (close) closeSheet(true);
    },
    turn = (months) => {
      shown.setMonth(shown.getMonth() + months);
      draw();
    };
  function draw(focus) {
    title.textContent = shown.toLocaleDateString("de-DE", { month: "long", year: "numeric" });
    const start = new Date(shown);
    start.setDate(1 - ((shown.getDay() + 6) % 7));
    days.replaceChildren(...["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].map((name) => make("span", "", name)));
    for (let n = 0; n < 42; n++) {
      const date = new Date(start);
      date.setDate(start.getDate() + n);
      const text = dayText(date),
        cell = button("", String(date.getDate()), () => ((chosen = text), put(!withTime), withTime && draw(text)), "day");
      cell.classList.toggle("other", date.getMonth() !== shown.getMonth());
      cell.classList.toggle("today", text === dayText(now));
      cell.setAttribute("aria-pressed", text === chosen);
      cell.setAttribute("aria-label", date.toLocaleDateString("de-DE", { dateStyle: "full" }));
      cell.disabled = (low && text < low) || (high && text > high);
      cell.dataset.day = text;
      cell.tabIndex = text === (focus || chosen || dayText(now)) ? 0 : -1;
      days.append(cell);
    }
    if (focus) days.querySelector(`[data-day="${focus}"]`)?.focus();
  }
  days.onkeydown = (event) => {
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[event.key],
      from = document.activeElement.dataset.day;
    if (!step || !from) return;
    event.preventDefault();
    const to = new Date(from + "T12:00");
    to.setDate(to.getDate() + step);
    shown = new Date(to.getFullYear(), to.getMonth(), 1, 12);
    draw(dayText(to));
  };
  const step = (symbol, months, name) => {
    const el = button(symbol, "", () => turn(months), "icon");
    el.setAttribute("aria-label", name);
    return el;
  };
  const back = step("arrow", -1, "Voriger Monat");
  back.classList.add("back");
  const parts = [make("div", "calendarHead", back, title, step("arrow", 1, "Nächster Monat")), days];
  if (withTime) {
    const part = (name, value, most, save) => {
      const field = Object.assign(document.createElement("input"), { type: "text", inputMode: "numeric", maxLength: 2, value });
      field.setAttribute("aria-label", name);
      field.onchange = () => {
        field.value = two(Math.min(most, Math.max(0, parseInt(field.value, 10) || 0)));
        save(field.value);
        if (chosen) put();
      };
      return field;
    };
    parts.push(make("div", "clockLine", "Uhrzeit", part("Stunde", hour, 23, (v) => (hour = v)), ":", part("Minute", minute, 59, (v) => (minute = v))));
  }
  const end = make("div", "calendarEnd");
  if (!input.required) end.append(button("", "Löschen", () => ((chosen = ""), put(true)), "text"));
  end.append(
    button("", "Heute", () => {
      chosen = dayText(now);
      if ((low && chosen < low) || (high && chosen > high)) return;
      put(!withTime);
      shown = new Date(now.getFullYear(), now.getMonth(), 1, 12);
      if (withTime) draw(chosen);
    }, "text"),
  );
  if (withTime) end.append(button("", "Fertig", () => closeSheet(true), "primary"));
  parts.push(end);
  draw();
  openSheet(input, parts, "calendar", days.querySelector("[tabindex='0']"));
}

// Farben
const swatches = ["#5865f2", "#2469ce", "#0f9fb8", "#12845e", "#57f287", "#fee75c", "#e6a23c", "#e67e22", "#ed4245", "#c42743", "#eb459e", "#9b59b6", "#ffffff", "#95a5a6", "#546e7a", "#23272a"];
function openColors(input) {
  if (input.disabled) return;
  if (sheet?.field === input) return closeSheet(true);
  const set = (color, close) => {
      input.value = color;
      changed(input);
      if (close) closeSheet(true);
    },
    grid = make("div", "swatches"),
    code = Object.assign(document.createElement("input"), { type: "text", value: input.value, maxLength: 7, spellcheck: false });
  for (const color of swatches) {
    const dot = button("", "", () => set(color, true), "swatch");
    dot.style.background = color;
    dot.setAttribute("aria-label", color);
    dot.setAttribute("aria-pressed", color === input.value);
    grid.append(dot);
  }
  code.setAttribute("aria-label", "Farbe als Code");
  code.oninput = () => {
    const text = "#" + code.value.replace(/[^0-9a-f]/gi, "");
    if (text.length === 7) set(text.toLowerCase());
  };
  openSheet(input, [grid, make("label", "codeLine", "Code", code)], "colors", grid.querySelector("[aria-pressed=true]") || grid.firstElementChild);
}

// Vorschläge beim Tippen, statt der Liste des Browsers
function suggest(input) {
  const wanted = input.value.toLowerCase().trim(),
    all = Array.from($("#" + input.dataset.list)?.options || [], (option) => option.value),
    found = all.filter((name) => name.toLowerCase().includes(wanted) && name !== input.value).slice(0, 8);
  if (!found.length) return sheet?.field === input && closeSheet();
  const list = make("div", "choices");
  list.append(
    ...found.map((name) =>
      button("", name, () => {
        input.value = name;
        closeSheet(true);
        changed(input);
        closeSheet();
      }, "choice"),
    ),
  );
  openSheet(input, [list], "list", input).onkeydown = (event) => {
    const step = { ArrowDown: "nextElementSibling", ArrowUp: "previousElementSibling" }[event.key];
    if (!step) return;
    event.preventDefault();
    (document.activeElement[step] || input).focus();
  };
}

const opener = (field) =>
  field?.matches?.("select:not([multiple])")
    ? openList
    : field?.matches?.("input[type=date], input[type=datetime-local]")
      ? openCalendar
      : field?.matches?.("input[type=color]")
        ? openColors
        : null;
// Am Rand rechts steht beim Datum das Symbol, links davon lässt es sich weiter tippen.
const onSymbol = (field, x) => !field.matches("input[type^=date]") || x > field.getBoundingClientRect().right - 42;
addEventListener("mousedown", (event) => {
  const open = opener(event.target);
  if (!open || event.button || !onSymbol(event.target, event.clientX)) return;
  event.preventDefault();
  event.target.focus({ preventScroll: true });
  open(event.target);
});
let touched;
addEventListener("touchstart", (event) => (touched = opener(event.target) && [event.touches[0].clientX, event.touches[0].clientY]), { passive: true });
addEventListener(
  "touchend",
  (event) => {
    const open = opener(event.target),
      { clientX, clientY } = event.changedTouches[0];
    // Wer nur darüber wischt, will rollen.
    if (!open || !touched || Math.hypot(clientX - touched[0], clientY - touched[1]) > 10) return;
    event.preventDefault();
    open(event.target);
  },
  { passive: false },
);
addEventListener("click", (event) => {
  if (event.target.matches?.("input[type=color], input[type^=date]")) event.preventDefault();
});
addEventListener("keydown", (event) => {
  const field = event.target,
    open = opener(field);
  if (!open || event.ctrlKey || event.metaKey) return;
  const date = field.type?.startsWith("date"),
    wants = date ? event.altKey && event.key === "ArrowDown" : ["Enter", " ", "ArrowDown", "ArrowUp"].includes(event.key) || (field.tagName === "SELECT" && event.key.length === 1);
  if (!wants) return;
  event.preventDefault();
  open(field);
});

// Was sich erst mit etwas Hilfe gestalten lässt: Regler, Dateien und Vorschläge.
const builtin = (type) => Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, type);
function showLevel(range) {
  const low = Number(range.min) || 0,
    high = range.max === "" ? 100 : Number(range.max);
  range.style.setProperty("--at", (high > low ? ((builtin("value").get.call(range) - low) / (high - low)) * 100 : 0) + "%");
}
function dressRange(range) {
  if (range.dressed) return;
  range.dressed = true;
  const { get, set } = builtin("value");
  // Auch Werte, die das Programm setzt, sollen die Füllung bewegen.
  Object.defineProperty(range, "value", {
    configurable: true,
    get: () => get.call(range),
    set(value) {
      set.call(range, value);
      showLevel(range);
    },
  });
  range.addEventListener("input", () => showLevel(range));
  new MutationObserver(() => showLevel(range)).observe(range, { attributeFilter: ["max", "min", "value"] });
  showLevel(range);
}
function dressFile(input) {
  if (input.dressed) return;
  input.dressed = true;
  const name = make("span", "fileName", "Keine Datei gewählt"),
    pick = make("span", "filePick", make("span", "outline", "Datei wählen"), name),
    show = () => (name.textContent = Array.from(input.files, (file) => file.name).join(", ") || "Keine Datei gewählt");
  input.before(pick);
  pick.append(input);
  input.addEventListener("change", show);
  input.addEventListener("cleared", show);
  input.form?.addEventListener("reset", () => setTimeout(show));
}
function dress(root) {
  const all = (selector) => [...(root.matches?.(selector) ? [root] : []), ...root.querySelectorAll(selector)];
  all("input[type=range]").forEach(dressRange);
  all("input[type=file]").forEach(dressFile);
  for (const input of all("input[list]")) {
    input.dataset.list = input.getAttribute("list");
    input.removeAttribute("list");
    input.addEventListener("input", () => suggest(input));
    input.addEventListener("click", () => sheet?.field !== input && suggest(input));
  }
}
dress(document);
new MutationObserver((all) => {
  for (const { addedNodes } of all) for (const node of addedNodes) if (node.nodeType === 1) dress(node);
}).observe(document.body, { childList: true, subtree: true });

// Hinweise zu falschen Eingaben am Feld
const faults = {
  valueMissing: (f) => (f.type === "checkbox" ? "Setz hier ein Häkchen." : f.tagName === "SELECT" || f.type === "file" ? "Wähle etwas aus." : "Füll dieses Feld aus."),
  typeMismatch: (f) => (f.type === "email" ? "Das ist keine E-Mail-Adresse." : "Das ist keine vollständige Adresse. Sie beginnt mit https://."),
  tooShort: (f) => "Das sind zu wenige Zeichen, mindestens " + f.minLength + ".",
  tooLong: (f) => "Das sind zu viele Zeichen, höchstens " + f.maxLength + ".",
  rangeUnderflow: (f) => "Der kleinste Wert ist " + (f.type.startsWith("date") ? new Date(f.min).toLocaleString("de-DE") : f.min) + ".",
  rangeOverflow: (f) => "Der größte Wert ist " + (f.type.startsWith("date") ? new Date(f.max).toLocaleString("de-DE") : f.max) + ".",
  stepMismatch: () => "Dieser Wert passt nicht.",
  badInput: () => "Das ist keine gültige Angabe.",
  patternMismatch: (f) => f.dataset.rule || f.title || "Das Format stimmt nicht.",
};
let faulty;
function clearFault() {
  if (!faulty) return;
  faulty.note.remove();
  faulty.field.removeAttribute("aria-invalid");
  faulty = null;
}
addEventListener(
  "invalid",
  (event) => {
    event.preventDefault();
    const field = event.target;
    // Nur das erste Feld, die anderen kommen danach.
    if (faulty) return;
    const kind = Object.keys(faults).find((key) => field.validity[key]),
      note = make("p", "fault", kind ? faults[kind](field) : field.validationMessage);
    note.setAttribute("role", "alert");
    (field.closest(".filePick, .line, .nameLine") || field).after(note);
    faulty = { field, note };
    field.setAttribute("aria-invalid", "true");
    field.focus();
    note.scrollIntoView({ block: "nearest" });
    setTimeout(() => addEventListener("input", clearFault, { once: true }));
  },
  true,
);
addEventListener("submit", clearFault, true);
addEventListener("click", (event) => event.target.closest?.("[type=submit], .close") && clearFault(), true);

// Erklärungen beim Zeigen und bei Tastaturbedienung
let hinting, hintTimer;
function dropHint() {
  clearTimeout(hintTimer);
  hinting?.box.remove();
  if (hinting) hinting.on.title = hinting.text;
  hinting = null;
}
function showHint(on, wait) {
  dropHint();
  const text = on.title;
  if (!text) return;
  // Solange der eigene Hinweis steht, zeigt der Browser keinen zweiten.
  on.title = "";
  if (!on.getAttribute("aria-label") && !on.textContent.trim()) on.setAttribute("aria-label", text);
  const box = make("div", "bubble", text);
  hinting = { on, text, box };
  hintTimer = setTimeout(() => {
    if (!on.isConnected) return dropHint();
    box.popover = "manual";
    (on.closest("dialog") || document.body).append(box);
    box.showPopover();
    const at = on.getBoundingClientRect(),
      { width, height } = box.getBoundingClientRect(),
      side = on.closest("body.slim #rail");
    box.style.left = (side ? at.right + 10 : Math.max(8, Math.min(at.left + at.width / 2 - width / 2, innerWidth - width - 8))) + "px";
    box.style.top = (side ? at.top + at.height / 2 - height / 2 : at.top - height - 8 < 8 ? at.bottom + 8 : at.top - height - 8) + "px";
  }, wait);
}
addEventListener("pointerover", (event) => {
  if (event.pointerType === "touch") return;
  const on = event.target.closest?.("[title]");
  if (on && on !== hinting?.on && on.title) showHint(on, 350);
  else if (hinting && !hinting.on.contains(event.target)) dropHint();
});
addEventListener("focusin", (event) => (event.target.title && event.target.matches(":focus-visible") ? showHint(event.target, 350) : dropHint()));
for (const name of ["pointerdown", "scroll", "keydown"]) addEventListener(name, () => hinting && dropHint(), true);

// Einträge mit dem Zeiger umsortieren. `lists` sind die Behälter, zwischen denen das geht, `item` ist
// der Selektor für das, was sich bewegt. Die anderen gleiten zur Seite.
function sortable(root, lists, item, grips, done) {
  const settle = (change) => {
    const all = [...root.querySelectorAll(item)],
      before = new Map(all.map((el) => [el, el.getBoundingClientRect()]));
    change();
    if (calm.matches) return;
    for (const el of all) {
      const from = before.get(el),
        to = el.getBoundingClientRect(),
        [dx, dy] = [from.left - to.left, from.top - to.top];
      if (dx || dy) el.animate([{ transform: `translate(${dx}px,${dy}px)` }, { transform: "none" }], { duration: 220, easing: "cubic-bezier(.22,.8,.26,1)" });
    }
  };
  root.addEventListener("pointerdown", (event) => {
    const grip = event.target.closest(grips),
      el = grip?.closest(item);
    if (!el || event.button) return;
    const start = el.getBoundingClientRect(),
      grab = [event.clientX - start.left, event.clientY - start.top];
    let copy,
      pointer = [event.clientX, event.clientY],
      quiet = 0,
      frame = 0;
    const step = () => {
      frame = requestAnimationFrame(step);
      const [x, y] = pointer,
        edge = y < 90 ? (y - 90) / 6 : y > innerHeight - 70 ? (y - innerHeight + 70) / 6 : 0;
      if (edge) scrollBy(0, edge);
      copy.style.transform = `translate(${x - grab[0]}px,${y - grab[1]}px)`;
      if (performance.now() < quiet) return;
      const under = document.elementFromPoint(x, y),
        list = under?.closest(lists);
      if (!list || !root.contains(list) || el.contains(list)) return;
      const other = under.closest(item);
      if (other === el) return;
      if (!other || !list.contains(other)) {
        // Leere Stelle: ans Ende, wenn dort noch nichts liegt.
        const last = [...list.children].filter((child) => child.matches(item)).at(-1);
        if (last === el || (last && last.getBoundingClientRect().bottom > y)) return;
        settle(() => list.append(el));
      } else {
        const box = other.getBoundingClientRect(),
          after = el.parentElement === other.parentElement ? !!(el.compareDocumentPosition(other) & 4) : y > box.top + box.height / 2;
        settle(() => (after ? other.after(el) : other.before(el)));
      }
      // Während die anderen noch gleiten, träfe der Zeiger sonst schon das nächste.
      quiet = performance.now() + 140;
    };
    follow(
      event,
      grip,
      (now) => {
        pointer = [now.clientX, now.clientY];
        if (copy || Math.hypot(now.clientX - event.clientX, now.clientY - event.clientY) < 4) return;
        copy = el.cloneNode(true);
        copy.classList.add("sortCopy");
        copy.inert = true;
        copy.style.width = start.width + "px";
        document.body.append(copy);
        el.classList.add("sortGap");
        document.body.classList.add("dragging");
        step();
      },
      () => {
        cancelAnimationFrame(frame);
        document.body.classList.remove("dragging");
        if (!copy) return;
        const to = el.getBoundingClientRect(),
          duration = calm.matches ? 0 : 180;
        copy.animate([{ transform: `translate(${to.left}px,${to.top}px)` }], { duration, easing: "ease-out", fill: "forwards" });
        // Nicht am Ende der Bewegung: In einem verdeckten Fenster käme das nie.
        setTimeout(() => {
          copy.remove();
          el.classList.remove("sortGap");
          done();
        }, duration);
      },
    );
  });
  root.addEventListener("keydown", (event) => {
    const grip = event.target.closest(grips),
      el = grip?.closest(item),
      step = { ArrowUp: -1, ArrowLeft: -1, ArrowDown: 1, ArrowRight: 1 }[event.key];
    if (!el || !step) return;
    event.preventDefault();
    const all = [...root.querySelectorAll(lists)],
      at = all.indexOf(el.parentElement),
      near = step < 0 ? el.previousElementSibling : el.nextElementSibling;
    settle(() => {
      if (near?.matches(item)) step < 0 ? near.before(el) : near.after(el);
      // Am Ende eines Bereichs geht es im nächsten weiter.
      else if (all[at + step]) step < 0 ? all[at - 1].append(el) : all[at + 1].prepend(el);
    });
    grip.focus();
    done();
  });
}
