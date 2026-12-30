"use strict";
// Bot-Map: eine Fläche zum Schieben und Zoomen. Ohne Auswahl zeigt sie, welcher Bot auf welchem
// Server ist. Mit einem Bot zeigt sie links seine Bereiche und Module, rechts seine Server.
// Alles bewegt sich auf ein Ziel zu, deshalb gleitet auch, was sich durch neue Daten verschiebt.

const mapStage = $("#mapStage"),
  mapWorld = $("#mapWorld"),
  mapEdges = $("#mapEdges"),
  mapSide = $("#mapSide");
const MOST_NODES = 120;
const nodes = new Map(),
  links = new Map(),
  picked = new Set();
// Wo die Karte gerade steht und wohin sie gleitet.
const camera = { x: 0, y: 0, k: 1, tx: 0, ty: 0, tk: 1 };
let openArea = "",
  mapView = "",
  // Wer selbst schiebt oder zoomt, behält seinen Ausschnitt.
  steered = false,
  mapFrame = 0,
  mapThen = 0,
  mapSaving,
  mapHeld = false;
const cardSizes = { bot: [230, 68], hub: [250, 86], area: [216, 60], module: [204, 44], server: [226, 60], more: [226, 44] };

// Eigene Plätze, gespeichert als Abstand zum üblichen Platz.
// Die Tilde trennt sie von den Plätzen der alten Karte, die anders gerechnet hat.
const placesOf = (view) => ((me.tastes ||= {}).map ||= {})["~" + view] || {};
function setPlace(key, x, y) {
  const all = { ...placesOf(mapView), [key]: [Math.round(x), Math.round(y)] };
  if (!all[key][0] && !all[key][1]) delete all[key];
  me.tastes.map["~" + mapView] = all;
}
function savePlaces() {
  clearTimeout(mapSaving);
  mapSaving = setTimeout(async () => {
    // Was zu gelöschten Bots gehört, muss niemand aufheben.
    const known = Object.entries(me.tastes.map).filter(([id, all]) => (id === "~all" || bots.some((bot) => "~" + bot.id === id)) && Object.keys(all).length);
    try {
      await saveTaste("map", Object.fromEntries(known));
    } catch (e) {
      message(e.message);
    }
  }, 600);
}
function showMap(id, serverId = "") {
  selectedBot = id;
  selectedServer = serverId;
  if (location.hash !== "#map") history.pushState(null, "", "#map");
  navigate();
}

// Was zu sehen ist, mit dem üblichen Platz jedes Symbols.
function mapModel() {
  const all = [],
    lines = [],
    tall = mapStage.clientWidth < 720,
    bot = bots.find((b) => b.id === selectedBot);
  const add = (key, kind, x, y, more) => all.push({ key, kind, x, y, w: cardSizes[kind][0], h: cardSizes[kind][1], ...more });
  // Reiht Symbole in Spalten auf, um die Mitte herum. `side`: -1 nach links, 1 nach rechts.
  const stack = (items, side, start, gap, rows) => {
    const columns = Math.max(1, Math.ceil(items.length / rows)),
      each = Math.ceil(items.length / columns);
    items.forEach((item, n) => {
      const column = Math.floor(n / each),
        count = Math.min(each, items.length - column * each),
        [w, h] = cardSizes[item.kind];
      item.x = side * (start + column * (w + 26) + w / 2);
      item.y = ((n % each) - (count - 1) / 2) * (h + gap);
      all.push({ w, h, ...item });
    });
  };
  // Hochkant stehen dieselben Symbole über und unter dem Bot.
  const shelf = (items, from, down) => {
    items.forEach((item, n) => {
      const [w, h] = cardSizes[item.kind],
        row = Math.floor(n / 2),
        alone = n === items.length - 1 && n % 2 === 0;
      item.x = alone ? 0 : (n % 2 ? 0.5 : -0.5) * (w + 14);
      item.y = from + (down ? 1 : -1) * (row * (h + 14) + h / 2);
      all.push({ w, h, ...item });
    });
  };
  const serverItem = (server, live, state) => ({
    key: "server:" + server.id,
    kind: "server",
    symbol: "server",
    title: server.name || server.id,
    note: state,
    live,
    server,
  });
  if (bot) {
    const online = bot.status === "online";
    add("hub", "hub", 0, 0, { symbol: "bot", title: bot.name, note: bot.has_token ? labels[bot.status] : "Entwurf", live: online, status: bot.status, bot, picture: bot.avatar });
    const left = [];
    const shelves = myAreas().filter((area) => area.modules.length);
    for (const area of shelves) {
      const on = area.modules.filter((key) => bot.modules.includes(key)).length;
      left.push({ key: "area:" + area.key, kind: "area", symbol: area.symbol, title: area.name, note: on + " von " + area.modules.length + " Modulen an", live: on > 0, area, open: openArea === area.key });
      lines.push(["area:" + area.key, "hub", on > 0 && online]);
    }
    const right = bot.servers.slice(0, MOST_NODES).map((server) => {
      const live = online && server.available;
      lines.push(["hub", "server:" + server.id, live]);
      return serverItem(server, live, live ? "Verbunden" : online ? "Nicht erreichbar" : "Zuletzt bekannt");
    });
    if (bot.servers.length > MOST_NODES) right.push({ key: "more", kind: "more", symbol: "server", title: bot.servers.length - MOST_NODES + " weitere Server" });
    if (!right.length) {
      right.push({ key: "more", kind: "more", symbol: "plus", title: online ? "Bot auf einen Server einladen" : "Noch kein Server", ghost: true });
      lines.push(["hub", "more", false]);
    }
    const inner = shelves.find((area) => area.key === openArea)?.modules.map((key) => ({
      key: "module:" + key,
      kind: "module",
      symbol: key,
      title: presets[key][0],
      live: bot.modules.includes(key),
      module: key,
      from: "area:" + openArea,
    }));
    if (tall) {
      const rows = Math.ceil(left.length / 2) * 74;
      shelf(left.slice().reverse(), -90, false);
      if (inner) shelf(inner, -90 - rows - 34, false);
      shelf(right, 90, true);
    } else {
      stack(left, -1, 215, 18, 20);
      if (inner) stack(inner, -1, 215 + 216 + 90, 12, 12);
      stack(right, 1, 215, 18, 9);
    }
    for (const { key, live } of inner || []) lines.push([key, "area:" + openArea, live && online]);
  } else {
    const query = $("#mapQuery").value.toLowerCase().trim(),
      hit = (text) => !query || text.toLowerCase().includes(query),
      shown = bots
        .filter((b) => (!selectedServer || b.servers.some((s) => s.id === selectedServer)) && (hit(b.name) || b.servers.some((s) => hit(s.name || s.id))))
        .slice(0, MOST_NODES),
      found = new Map();
    shown.forEach((b, at) => {
      for (const server of b.servers) {
        if (selectedServer && server.id !== selectedServer) continue;
        if (query && !hit(b.name) && !hit(server.name || server.id)) continue;
        const live = b.status === "online" && server.available,
          entry = found.get(server.id) || { server, live: false, on: 0, all: 0, order: 0 };
        entry.live ||= live;
        entry.on += live ? 1 : 0;
        entry.all++;
        entry.order += at;
        found.set(server.id, entry);
        lines.push(["bot:" + b.id, "server:" + server.id, live]);
      }
    });
    // Server stehen auf der Höhe ihrer Bots, dann kreuzen sich weniger Linien.
    const hosts = [...found.values()].sort((a, b) => a.order / a.all - b.order / b.all).slice(0, MOST_NODES),
      left = shown.map((b) => ({ key: "bot:" + b.id, kind: "bot", symbol: "bot", title: b.name, note: b.has_token ? labels[b.status] : "Entwurf", live: b.status === "online", status: b.status, bot: b, picture: b.avatar })),
      right = hosts.map(({ server, live, on, all: count }) => serverItem(server, live, count === 1 ? (live ? "1 Bot verbunden" : "1 Bot, nicht verbunden") : on + " von " + count + " Bots verbunden"));
    if (tall) {
      shelf(left.reverse(), -60, false);
      shelf(right, 60, true);
    } else {
      stack(left, -1, 130, 22, Math.max(8, Math.ceil(left.length / 4)));
      stack(right, 1, 130, 16, Math.max(9, Math.ceil(right.length / 4)));
    }
    const there = new Set(all.map((node) => node.key));
    for (let n = lines.length - 1; n >= 0; n--) if (!there.has(lines[n][0]) || !there.has(lines[n][1])) lines.splice(n, 1);
  }
  return { all, lines };
}

function drawNode(node) {
  const { el, data } = node;
  el.className = "mapNode " + data.kind + (data.live ? " live" : "") + (data.ghost ? " ghost" : "") + (data.open ? " open" : "") + (data.status ? " " + data.status : "");
  el.style.width = data.w + "px";
  el.style.height = data.h + "px";
  const text = JSON.stringify([data.title, data.note, data.symbol, data.picture, data.kind]);
  if (node.text !== text) {
    node.text = text;
    const face = make("span", "face"),
      words = make("span", "words", make("strong", "", data.title));
    face.innerHTML = icon(data.symbol, data.kind === "module" ? 17 : 21);
    if (data.picture) showPicture(face, data.picture, 21);
    if (data.note) words.append(make("small", "", data.note));
    el.replaceChildren(face, words);
    if (data.kind !== "more") el.append(make("i", "lamp"));
  }
  el.setAttribute("aria-label", [data.title, data.note, data.kind === "module" ? (data.live ? "an" : "aus") : ""].filter(Boolean).join(", "));
}
function renderMaps() {
  // Wer gerade etwas verschiebt, verliert es nicht durch frische Daten.
  if (mapHeld || $("#maps").hidden) return;
  const known = new Map();
  for (const bot of bots) for (const server of bot.servers) known.set(server.id, server.name || server.id);
  if (!bots.some((bot) => bot.id === selectedBot)) selectedBot = "";
  if (!known.has(selectedServer)) selectedServer = "";
  fillFilter($("#mapBot"), "Alle Bots", bots.map((b) => [b.id, b.name]), selectedBot);
  fillFilter($("#mapServer"), "Alle Server", Array.from(known), selectedServer);
  $("#mapQuery").closest("label").hidden = !!selectedBot || bots.length < 8;
  const blank = $("#mapBlank");
  blank.hidden = connected && !!bots.length;
  if (!blank.hidden) {
    if (!connected) blank.replaceChildren(connected === false ? emptyBox("server", "Keine Verbindung zum Server", "Sie wird von selbst wiederhergestellt.") : skeleton("Bot-Map wird geladen …"));
    else {
      const box = emptyBox("network", canCreate() ? "Deine erste Bot-Map" : "Noch nichts freigegeben", canCreate() ? "Leg einen Bot an, dann siehst du hier, was er kann und wo er läuft." : "Sobald dir jemand Zugriff auf einen Bot gibt, erscheint er hier.");
      if (canCreate()) box.append(button("plus", "Einrichtung starten", () => openBmiSetup(), "primary"));
      blank.replaceChildren(box);
    }
  }
  const view = selectedBot || "all",
    fresh = view !== mapView;
  if (fresh) {
    mapView = view;
    picked.clear();
    steered = false;
    if (selectedBot) picked.add("hub");
  }
  const { all, lines } = connected ? mapModel() : { all: [], lines: [] },
    // Beim Laden steht alles sofort am eigenen Platz, sonst zeichnet der Seitenaufbau es woanders.
    first = !camera.used,
    places = placesOf(view),
    there = new Set(all.map((data) => data.key));
  for (const [key, node] of nodes)
    if (!there.has(key)) {
      node.el.remove();
      nodes.delete(key);
      picked.delete(key);
    }
  for (const data of all) {
    const [dx, dy] = mapStage.clientWidth < 720 ? [0, 0] : places[data.key] || [0, 0];
    let node = nodes.get(data.key);
    if (!node) {
      // Neues wächst aus dem heraus, wozu es gehört.
      const parent = nodes.get(data.from) || nodes.get("hub"),
        el = document.createElement("button");
      el.type = "button";
      node = first
        ? { el, x: data.x + dx, y: data.y + dy, shown: 1 }
        : { el, x: parent?.x ?? data.x * 0.86, y: parent?.y ?? data.y * 0.86, shown: calm.matches ? 1 : 0 };
      el.dataset.key = data.key;
      nodes.set(data.key, node);
      mapWorld.append(el);
    }
    Object.assign(node, { data, home: [data.x, data.y], tx: data.x + dx, ty: data.y + dy });
    drawNode(node);
  }
  const wanted = new Set();
  for (const [from, to, live] of lines) {
    const key = from + ">" + to;
    wanted.add(key);
    let link = links.get(key);
    if (!link) {
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      link = { from, to, path };
      links.set(key, link);
      mapEdges.append(path);
    }
    link.live = live;
  }
  for (const [key, link] of links)
    if (!wanted.has(key)) {
      link.path.remove();
      links.delete(key);
    }
  $("#mapTidy").hidden = !Object.keys(places).length || mapStage.clientWidth < 720;
  $("#mapBack").hidden = !selectedBot && !selectedServer;
  if (!steered) fitMap(first);
  showPicked();
  moveMap();
}

// Bewegung
function moveMap() {
  if (mapFrame) return;
  mapThen = performance.now();
  mapFrame = requestAnimationFrame(stepMap);
}
function stepMap(now) {
  // Auch bei wenigen Bildern je Sekunde dauert der Weg gleich lang.
  const gone = Math.min(400, Math.max(1, now - mapThen)),
    part = (time) => (calm.matches ? 1 : 1 - Math.exp(-gone / time));
  mapThen = now;
  let busy = false;
  const near = (value, goal, share, close) => {
    const next = value + (goal - value) * share;
    if (Math.abs(goal - next) < close) return goal;
    busy = true;
    return next;
  };
  for (const node of nodes.values()) {
    const share = part(node.held ? 24 : 95);
    node.x = near(node.x, node.tx, share, 0.2);
    node.y = near(node.y, node.ty, share, 0.2);
    node.shown = near(node.shown, 1, part(110), 0.01);
    node.el.style.transform = `translate(${node.x - node.data.w / 2}px,${node.y - node.data.h / 2}px)`;
    node.el.style.opacity = node.shown === 1 ? "" : node.shown;
  }
  const share = part(70);
  camera.x = near(camera.x, camera.tx, share, 0.2);
  camera.y = near(camera.y, camera.ty, share, 0.2);
  camera.k = near(camera.k, camera.tk, share, 0.0005);
  mapWorld.style.transform = `translate(${camera.x}px,${camera.y}px) scale(${camera.k})`;
  mapStage.style.backgroundPosition = `${camera.x}px ${camera.y}px`;
  mapStage.style.backgroundSize = 26 * camera.k + "px " + 26 * camera.k + "px";
  for (const { from, to, path, live } of links.values()) {
    const a = nodes.get(from),
      b = nodes.get(to);
    if (!a || !b) continue;
    path.setAttribute("d", curve(a, b));
    const near = picked.has(from) || picked.has(to);
    path.setAttribute("class", (live ? "live" : "") + (near ? " near" : ""));
    path.style.opacity = Math.min(a.shown, b.shown) * (picked.size && !near && !picked.has("hub") ? 0.35 : 1);
  }
  mapFrame = busy && !$("#maps").hidden ? requestAnimationFrame(stepMap) : 0;
}
// Die Linie verlässt ein Symbol an der Seite, die dem anderen zugewandt ist.
function curve(a, b) {
  const dx = b.x - a.x,
    dy = b.y - a.y,
    gapX = Math.abs(dx) - (a.data.w + b.data.w) / 2;
  // Zur Seite, sobald dort Platz ist: Nach oben oder unten liefe die Linie hinter die Nachbarn.
  if (gapX >= 24) {
    const way = Math.sign(dx) || 1,
      x = a.x + (way * a.data.w) / 2,
      u = b.x - (way * b.data.w) / 2,
      bend = Math.max(24, Math.abs(u - x) / 2) * way;
    return `M${x},${a.y}C${x + bend},${a.y} ${u - bend},${b.y} ${u},${b.y}`;
  }
  const way = Math.sign(dy) || 1,
    y = a.y + (way * a.data.h) / 2,
    v = b.y - (way * b.data.h) / 2,
    bend = Math.max(18, Math.abs(v - y) / 2) * way;
  return `M${a.x},${y}C${a.x},${y + bend} ${b.x},${v - bend} ${b.x},${v}`;
}
const zoomLimit = (k) => Math.min(2, Math.max(0.2, k));
function zoomMap(factor, x = mapStage.clientWidth / 2, y = mapStage.clientHeight / 2) {
  const k = zoomLimit(camera.tk * factor),
    share = k / camera.tk;
  camera.tx = x - (x - camera.tx) * share;
  camera.ty = y - (y - camera.ty) * share;
  camera.tk = k;
  steered = true;
  moveMap();
}
// Zeigt alles auf einmal, ohne die Schrift unnötig klein zu machen.
function fitMap(jump) {
  const all = [...nodes.values()];
  if (!all.length || !mapStage.clientWidth) return;
  const left = Math.min(...all.map((n) => n.tx - n.data.w / 2)),
    right = Math.max(...all.map((n) => n.tx + n.data.w / 2)),
    top = Math.min(...all.map((n) => n.ty - n.data.h / 2)),
    bottom = Math.max(...all.map((n) => n.ty + n.data.h / 2)),
    width = mapStage.clientWidth,
    height = mapStage.clientHeight,
    // Auf dem Handy liegt das Feld mit den Angaben über dem unteren Rand.
    edge = width < 720 ? 14 : 46,
    k = zoomLimit(Math.min(1.25, (width - 2 * edge) / (right - left), (height - 2 * edge) / (bottom - top)));
  camera.tk = k;
  camera.tx = width / 2 - (k * (left + right)) / 2;
  camera.ty = height / 2 - (k * (top + bottom)) / 2;
  if (jump) Object.assign(camera, { x: camera.tx, y: camera.ty, k, used: true });
}

// Zeiger: Symbol ziehen, Fläche schieben, mit zwei Fingern zoomen
const pointers = new Map();
let gesture, lastTap;
mapStage.addEventListener("pointerdown", (event) => {
  if (event.button || event.target.closest(".mapTools, #mapBlank")) return;
  pointers.set(event.pointerId, [event.clientX, event.clientY]);
  const el = event.target.closest("[data-key]"),
    key = el?.dataset.key,
    more = event.ctrlKey || event.metaKey || event.shiftKey;
  if (pointers.size === 2) {
    if (gesture?.moving) for (const { node } of gesture.moving) node.held = false;
    const [a, b] = [...pointers.values()];
    gesture = { kind: "pinch", far: Math.hypot(a[0] - b[0], a[1] - b[1]) };
    return;
  }
  gesture = { kind: key ? "node" : event.shiftKey ? "frame" : "pan", key, more, x: event.clientX, y: event.clientY, from: [camera.tx, camera.ty], before: more ? new Set(picked) : new Set() };
});
addEventListener("pointermove", (event) => {
  if (!pointers.has(event.pointerId) || !gesture) return;
  pointers.set(event.pointerId, [event.clientX, event.clientY]);
  const room = mapStage.getBoundingClientRect();
  if (gesture.kind === "pinch") {
    if (pointers.size < 2) return;
    const [a, b] = [...pointers.values()],
      far = Math.hypot(a[0] - b[0], a[1] - b[1]),
      middle = [(a[0] + b[0]) / 2 - room.left, (a[1] + b[1]) / 2 - room.top];
    if (gesture.middle) {
      camera.tx += middle[0] - gesture.middle[0];
      camera.ty += middle[1] - gesture.middle[1];
    }
    zoomMap(far / gesture.far, ...middle);
    Object.assign(gesture, { far, middle });
    return;
  }
  const dx = event.clientX - gesture.x,
    dy = event.clientY - gesture.y;
  if (!gesture.started) {
    if (Math.hypot(dx, dy) < 5) return;
    gesture.started = true;
    mapStage.setPointerCapture(event.pointerId);
    if (gesture.kind === "node") {
      // Hochkant ordnet sich alles selbst, dort schiebt der Finger die Fläche.
      if (mapStage.clientWidth < 720) gesture.kind = "pan";
      else {
        const keys = picked.has(gesture.key) ? picked : new Set([gesture.key]);
        mapHeld = true;
        gesture.moving = [...keys].filter((key) => nodes.has(key)).map((key) => ({ key, node: nodes.get(key), at: [nodes.get(key).tx, nodes.get(key).ty] }));
        for (const { node } of gesture.moving) {
          node.held = true;
          node.el.classList.add("moving");
        }
      }
    }
    if (gesture.kind === "pan") mapStage.classList.add("panning");
    if (gesture.kind === "frame") mapStage.append((gesture.box = make("i", "marquee")));
  }
  if (gesture.kind === "node") {
    for (const { node, at } of gesture.moving) {
      node.tx = at[0] + dx / camera.k;
      node.ty = at[1] + dy / camera.k;
    }
  } else if (gesture.kind === "pan") {
    camera.tx = gesture.from[0] + dx;
    camera.ty = gesture.from[1] + dy;
    steered = true;
  } else {
    const box = {
      left: Math.min(gesture.x, event.clientX) - room.left,
      top: Math.min(gesture.y, event.clientY) - room.top,
      width: Math.abs(dx),
      height: Math.abs(dy),
    };
    for (const side in box) gesture.box.style[side] = box[side] + "px";
    picked.clear();
    gesture.before.forEach((key) => picked.add(key));
    for (const [key, { x, y, data }] of nodes) {
      const left = camera.x + (x - data.w / 2) * camera.k,
        top = camera.y + (y - data.h / 2) * camera.k;
      if (left < box.left + box.width && left + data.w * camera.k > box.left && top < box.top + box.height && top + data.h * camera.k > box.top) picked.add(key);
    }
    markPicked();
  }
  moveMap();
});
function endPointer(event) {
  if (!pointers.delete(event.pointerId) || !gesture) return;
  const done = gesture;
  if (done.kind === "pinch") {
    if (!pointers.size) gesture = null;
    return;
  }
  gesture = null;
  mapStage.classList.remove("panning");
  done.box?.remove();
  if (done.moving) {
    mapHeld = false;
    for (const { key, node } of done.moving) {
      node.held = false;
      node.el.classList.remove("moving");
      setPlace(key, node.tx - node.home[0], node.ty - node.home[1]);
    }
    savePlaces();
    return renderMaps();
  }
  if (done.started) return showPicked();
  if (event.type !== "pointerup") return;
  const { key, more } = done;
  if (!key) {
    picked.clear();
    return showPicked(true);
  }
  // Zweimal kurz hintereinander öffnet.
  if (!more && lastTap?.key === key && performance.now() - lastTap.at < 380) {
    lastTap = null;
    return openNode(key);
  }
  lastTap = { key, at: performance.now() };
  pickNode(key, more);
}
addEventListener("pointerup", endPointer);
addEventListener("pointercancel", endPointer);
mapStage.addEventListener(
  "wheel",
  (event) => {
    if (event.target.closest(".mapTools")) return;
    event.preventDefault();
    const room = mapStage.getBoundingClientRect(),
      unit = event.deltaMode ? 24 : 1;
    // Zwei Finger auf dem Touchpad schieben, das Rad und die Spreizgeste zoomen.
    if (!event.ctrlKey && (event.deltaX || (!event.deltaMode && Math.abs(event.deltaY) < 40))) {
      camera.tx -= event.deltaX;
      camera.ty -= event.deltaY;
      steered = true;
      return moveMap();
    }
    zoomMap(Math.exp(-Math.max(-120, Math.min(120, event.deltaY * unit)) * (event.ctrlKey ? 0.01 : 0.0022)), event.clientX - room.left, event.clientY - room.top);
  },
  { passive: false },
);

function pickNode(key, more) {
  const had = picked.has(key),
    { data } = nodes.get(key);
  if (!more) picked.clear();
  if (more && had) picked.delete(key);
  else picked.add(key);
  if (!more && data.kind === "area") {
    openArea = openArea === data.area.key && had ? "" : data.area.key;
    return renderMaps();
  }
  showPicked(true);
}
function openNode(key) {
  const { data } = nodes.get(key) || {};
  if (!data) return;
  if (data.kind === "bot") showMap(data.bot.id);
  else if (data.kind === "hub") selectBot(data.bot.id);
  else if (data.kind === "server") showMap("", data.server.id);
  else if (data.kind === "module") openModule(focusBot(), data.module);
  else if (data.kind === "area") showArea(focusBot(), data.area.key);
  else inviteBot(focusBot());
}
const focusBot = () => bots.find((bot) => bot.id === selectedBot);
function openModule(bot, key) {
  if (mayAdjust(bot) && bot.modules.includes(key) && adjustable.includes(key)) openSettings(bot, key);
  else lesson(bot, key);
}
function inviteLink(bot) {
  return /^\d+$/.test(bot.application_id || "")
    ? "https://discord.com/oauth2/authorize?client_id=" + bot.application_id + "&scope=bot%20applications.commands&permissions=" + permissionBits(bot.modules)
    : "https://discord.com/developers/applications";
}
function inviteBot(bot) {
  if (bot) window.open(inviteLink(bot), "_blank", "noopener,noreferrer");
}
mapStage.addEventListener("keydown", (event) => {
  const key = event.target.dataset?.key;
  if (event.target.closest(".mapTools")) return;
  const zoom = { "+": 1.25, "-": 0.8 }[event.key];
  if (zoom) return zoomMap(zoom);
  if (event.key === "0") {
    steered = false;
    fitMap();
    return moveMap();
  }
  if (event.key === "Escape") {
    picked.clear();
    return showPicked();
  }
  if (!key) return;
  if (["Enter", " "].includes(event.key)) {
    event.preventDefault();
    const again = picked.has(key) && picked.size === 1 && event.key === "Enter";
    return again && nodes.get(key).data.kind !== "area" ? openNode(key) : pickNode(key, event.ctrlKey);
  }
  const step = event.shiftKey ? 2 : 13,
    [dx, dy] = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[event.key] || [];
  if (dx === undefined || mapStage.clientWidth < 720) return;
  event.preventDefault();
  if (!picked.has(key)) {
    picked.clear();
    picked.add(key);
  }
  for (const other of picked) {
    const node = nodes.get(other);
    setPlace(other, node.tx + dx - node.home[0], node.ty + dy - node.home[1]);
  }
  savePlaces();
  renderMaps();
});

// Das Feld daneben erklärt, was ausgewählt ist, und bietet an, was damit geht.
function markPicked() {
  for (const [key, { el }] of nodes) {
    el.classList.toggle("picked", picked.has(key));
    el.setAttribute("aria-pressed", picked.has(key));
  }
}
function showPicked(byHand) {
  markPicked();
  const chosen = [...picked].map((key) => nodes.get(key)?.data).filter(Boolean),
    held = mapSide.contains(document.activeElement) && document.activeElement.dataset.name;
  let parts;
  if (chosen.length > 1) {
    parts = [
      make("h3", "", chosen.length + " ausgewählt"),
      make("p", "hint", "Zieh eines davon, dann bewegen sich alle. Mit den Pfeiltasten geht es genau."),
      button("", "Auswahl aufheben", () => (picked.clear(), showPicked())),
    ];
  } else if (chosen.length) parts = { bot: botSide, hub: botSide, area: areaSide, module: moduleSide, server: serverSide, more: moreSide }[chosen[0].kind](chosen[0]);
  else parts = plainSide();
  mapSide.replaceChildren(...parts.filter(Boolean));
  if (held) mapSide.querySelector(`[data-name="${CSS.escape(held)}"]`)?.focus({ preventScroll: true });
  $("#maps").classList.toggle("hasPick", !!chosen.length && (byHand || $("#maps").classList.contains("hasPick")));
  moveMap();
}
function sideHead(symbol, title, note, kind = "") {
  const face = make("span", "sideFace " + kind);
  face.innerHTML = icon(symbol, 22);
  const shut = button("x", "", () => (picked.clear(), showPicked()), "icon sideShut");
  shut.setAttribute("aria-label", "Auswahl aufheben");
  return make("div", "sideHead", face, make("div", "", make("h3", "", title), note || ""), shut);
}
function sideButton(symbol, text, action, kind) {
  const el = button(symbol, text, action, kind);
  el.dataset.name = text;
  return el;
}
function plainSide() {
  const online = bots.filter((bot) => bot.status === "online").length,
    servers = new Set(bots.flatMap((bot) => bot.servers.map((server) => server.id))).size,
    list = make("dl", "facts");
  facts(list, [
    ["Bots online", online + " von " + bots.length],
    ["Discord-Server", String(servers)],
  ]);
  const legend = make("ul", "mapLegend");
  for (const [kind, text] of [
    ["live", "Verbunden oder eingeschaltet"],
    ["", "Gestoppt oder ausgeschaltet"],
    ["error", "Fehler"],
  ])
    legend.append(make("li", "", make("i", "lamp " + kind), text));
  return [
    make("h3", "", "Alle Bots im Blick"),
    make("p", "hint", "Links stehen deine Bots, rechts die Discord-Server. Eine Linie heißt: Der Bot ist dort."),
    list,
    legend,
    make("h4", "", "So geht’s"),
    make("p", "hint", "Ein Klick zeigt hier die Details, ein Doppelklick öffnet. Zieh die Fläche zum Verschieben, zoom mit dem Rad oder zwei Fingern. Mit Umschalt ziehst du einen Rahmen um mehrere Symbole."),
  ];
}
function botSide({ bot, kind }) {
  const running = !["error", "stopped"].includes(bot.status),
    edits = may(bot, "edit"),
    owns = may(bot, "owner"),
    online = bot.status === "online",
    list = make("dl", "facts"),
    tools = make("div", "sideTools"),
    busy = pending.has(bot.id);
  facts(list, [
    ["Name in Discord", bot.username || "–"],
    ["Module", bot.modules.length + " von " + moduleKeys.length + " an"],
    ["Server", String(online && bot.guilds != null ? bot.guilds : bot.servers.length)],
    ...(bot.pulse && online && bot.pulse.since ? [["Online seit", lasting(bot.pulse.since)]] : []),
  ]);
  if (bot.has_token && edits) tools.append(sideButton(running ? "stop" : "play", running ? "Stoppen" : "Starten", () => change(bot.id, running ? "stop" : "start"), "primary"));
  if (kind === "bot") tools.append(sideButton("network", "Bereiche und Server zeigen", () => showMap(bot.id)));
  tools.append(sideButton("arrow", "Bot öffnen", () => selectBot(bot.id)));
  if (edits) tools.append(sideButton("sliders", "Module auswählen", () => openWizard(null, bot)));
  if (online && edits) tools.append(sideButton("plus", "Auf einen Server einladen", () => inviteBot(bot)));
  if (owns && !running) tools.append(sideButton("key", bot.has_token ? "Token ändern" : "Token hinzufügen", () => editToken(bot), bot.has_token ? "outline" : "primary"));
  for (const el of tools.children) el.disabled = busy;
  return [sideHead("bot", bot.name, statusLine(bot), bot.status), bot.error && make("p", "err", bot.error), edits && setupSteps(bot), list, tools];
}
// Die nächsten Schritte, solange der Bot noch nicht fertig eingerichtet ist.
function setupSteps(bot) {
  const box = onboarding(bot);
  if (!box) return null;
  // „Server verbinden“ führte sonst nur wieder hierher.
  const last = box.querySelector(".task:last-child");
  last.onclick = () => inviteBot(bot);
  return box;
}
function areaSide({ area }) {
  const bot = focusBot(),
    list = make("div", "sideModules");
  for (const key of area.modules) list.append(moduleSwitch(bot, key));
  return [
    sideHead(area.symbol, area.name, make("p", "hint", area.text)),
    list,
    make("p", "hint", may(bot, "edit") ? "Ein Schalter gilt auf allen Servern dieses Bots. Beim Ändern verbindet er sich kurz neu." : "Du kannst diesen Bot ansehen, aber nicht ändern."),
  ];
}
function moduleSwitch(bot, key) {
  const on = bot.modules.includes(key),
    box = Object.assign(document.createElement("input"), { type: "checkbox", checked: on, className: "switch", disabled: !may(bot, "edit") || pending.has(bot.id) }),
    more = sideButton("", on && adjustable.includes(key) && mayAdjust(bot) ? "Einstellen" : "Anleitung", () => openModule(bot, key), "text");
  box.dataset.name = "switch " + key;
  more.dataset.name = "more " + key;
  box.onchange = () => setModule(bot, key, box.checked);
  const line = make("div", "sideModule", make("label", "", box, make("span", "", make("strong", "", presets[key][0]), make("small", "", presets[key][1]))), more);
  return line;
}
async function setModule(bot, key, on) {
  if (pending.has(bot.id)) return;
  pending.add(bot.id);
  showPicked();
  try {
    // Den neuesten Stand nehmen, falls jemand anderes gerade etwas geändert hat.
    const now = (await request()).find((other) => other.id === bot.id);
    if (!now) throw Error("Diesen Bot gibt es nicht mehr.");
    const modules = moduleKeys.filter((name) => (name === key ? on : now.modules.includes(name)));
    await request("/" + bot.id, "PUT", { name: now.name, modules, rules: now.rules });
    message(presets[key][0] + (on ? " ist an." : " ist aus."));
  } catch (e) {
    message(e.message);
  } finally {
    pending.delete(bot.id);
    await refresh();
    renderMaps();
  }
}
function moduleSide({ module: key }) {
  const bot = focusBot();
  return [
    sideHead(key, presets[key][0], make("p", "hint", presets[key][1])),
    make("div", "sideModules", moduleSwitch(bot, key)),
    commands[key] && make("p", "sideCommands", commands[key]),
  ];
}
function serverSide({ server }) {
  const here = bots.filter((bot) => bot.servers.some((other) => other.id === server.id)),
    list = make("div", "tileList");
  for (const bot of here) {
    const row = button("bot", "", () => showMap(bot.id), "tileRow");
    row.append(make("strong", "", bot.name), statusLine(bot));
    list.append(row);
  }
  const tools = make("div", "sideTools"),
    bot = focusBot() || (here.length === 1 ? here[0] : null);
  if (bot && mayAdjust(bot)) {
    const keys = make("div", "quickKeys", ...actionKeys(bot, server.id, 4));
    for (const el of keys.children) el.dataset.name = el.textContent;
    tools.append(keys);
    if (bot.modules.includes("music") && bot.status === "online") tools.append(sideButton("music", "Musik steuern", () => openPlayer(bot, server.id)));
  }
  if (selectedServer !== server.id) tools.append(sideButton("network", "Alle Bots auf diesem Server", () => showMap("", server.id)));
  return [sideHead("server", server.name || server.id, make("p", "hint", "Discord-Server")), make("h4", "", here.length === 1 ? "Bot auf diesem Server" : "Bots auf diesem Server"), list, tools];
}
function moreSide(data) {
  const bot = focusBot();
  return [
    sideHead("server", data.title),
    make("p", "hint", data.ghost ? "Ein Bot erscheint hier, sobald er auf einem Discord-Server ist. Beim Einladen bittet Discord dich, seine Rechte zu bestätigen." : "Wähle oben einen Server aus, um ihn zu sehen."),
    data.ghost && bot && bot.status === "online" && sideButton("plus", "Auf einen Server einladen", () => inviteBot(bot), "primary"),
  ];
}

function fillFilter(el, all, items, selected) {
  const text = JSON.stringify([all, items]);
  if (el.known !== text) {
    el.known = text;
    el.replaceChildren(new Option(all, ""), ...items.map(([id, name]) => new Option(name, id)));
  }
  el.value = selected;
}
$("#mapBot").onchange = (event) => showMap(event.target.value);
$("#mapServer").onchange = (event) => showMap("", event.target.value);
$("#mapQuery").oninput = () => {
  steered = false;
  renderMaps();
};
$("#mapBack").onclick = () => showMap("");
$("#mapTidy").onclick = () => {
  me.tastes.map["~" + mapView] = {};
  savePlaces();
  steered = false;
  renderMaps();
};
$("#mapIn").onclick = () => zoomMap(1.3);
$("#mapOut").onclick = () => zoomMap(1 / 1.3);
$("#mapFit").onclick = () => {
  steered = false;
  fitMap();
  moveMap();
};
let stageWidth = 0;
new ResizeObserver(() => {
  const width = mapStage.clientWidth;
  if (!width) return;
  // Zwischen Hochkant und Quer ändert sich die Anordnung.
  if (stageWidth && width < 720 !== stageWidth < 720) steered = false;
  stageWidth = width;
  renderMaps();
}).observe(mapStage);
