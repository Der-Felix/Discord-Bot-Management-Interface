"use strict";
document.documentElement.classList.add("js");

// Reiter der Installation. Ohne JavaScript stehen alle Anleitungen untereinander.
const tabs = Array.from(document.querySelectorAll(".tabs button"));
const panels = tabs.map((tab) => document.getElementById(tab.getAttribute("aria-controls")));
function openTab(index, focus) {
  tabs.forEach((tab, i) => {
    tab.setAttribute("aria-selected", i === index);
    tab.tabIndex = i === index ? 0 : -1;
    panels[i].hidden = i !== index;
  });
  if (focus) tabs[index].focus();
}
document.querySelector(".tabs").hidden = false;
tabs.forEach((tab, i) => {
  tab.onclick = () => openTab(i);
  tab.onkeydown = (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (step) openTab((i + step + tabs.length) % tabs.length, true);
  };
});
// Ein Link wie #docker öffnet den passenden Reiter.
function openFromLink() {
  const index = panels.findIndex((panel) => "#" + panel.id === location.hash);
  if (index >= 0) {
    openTab(index);
    document.getElementById("installation").scrollIntoView();
  }
}
openTab(0);
openFromLink();
addEventListener("hashchange", openFromLink);

for (const block of document.querySelectorAll(".code")) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "copy";
  button.textContent = "Kopieren";
  button.onclick = async () => {
    try {
      await navigator.clipboard.writeText(block.querySelector("pre").textContent.trim());
      button.textContent = "Kopiert";
    } catch {
      button.textContent = "Geht nicht";
    }
    setTimeout(() => (button.textContent = "Kopieren"), 1800);
  };
  block.append(button);
}

// Bilder groß ansehen
const lens = document.getElementById("lupe");
const large = lens.querySelector("img");
for (const shot of document.querySelectorAll(".shot")) {
  shot.onclick = () => {
    const image = Array.from(shot.querySelectorAll("img")).find((img) => img.offsetWidth);
    large.src = image.currentSrc || image.src;
    large.alt = image.alt;
    lens.showModal();
  };
}
lens.onclick = () => lens.close();

// Videos laufen nur, solange man sie sieht. Wer weniger Bewegung möchte, startet sie selbst.
// Ohne JavaScript haben sie die Leiste des Browsers.
const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
const stopped = new Set();
const watch = new IntersectionObserver(
  (entries) => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) target.pause();
      else if (!stopped.has(target)) target.play().catch(() => {});
    }
  },
  { threshold: 0.35 },
);
for (const video of document.querySelectorAll(".film video")) {
  const button = document.createElement("button");
  button.type = "button";
  const show = () => {
    button.setAttribute("aria-label", video.paused ? "Video abspielen" : "Video anhalten");
    const path = video.paused ? "M7 4l13 8-13 8z" : "M7 4h4v16H7zM14 4h4v16h-4z";
    button.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="${path}"/></svg>`;
  };
  button.onclick = video.onclick = () => {
    if (video.paused) {
      stopped.delete(video);
      video.play().catch(() => {});
    } else {
      stopped.add(video);
      video.pause();
    }
  };
  video.onplay = video.onpause = show;
  video.controls = false;
  video.muted = true;
  if (calm) stopped.add(video);
  show();
  video.after(button);
  watch.observe(video);
}

// Aktuellen Abschnitt in der Leiste markieren
const links = Array.from(document.querySelectorAll("nav a"));
const sections = links.map((link) => document.querySelector(link.hash));
const place = document.getElementById("ort");
function mark() {
  const end = innerHeight + scrollY >= document.documentElement.scrollHeight - 4;
  let current = end ? sections.length - 1 : 0;
  if (!end) sections.forEach((section, i) => section.getBoundingClientRect().top < 170 && (current = i));
  links.forEach((link, i) => {
    if (i !== current) return link.removeAttribute("aria-current");
    if (link.hasAttribute("aria-current")) return;
    link.setAttribute("aria-current", "true");
    place.textContent = link.textContent.trim();
    const bar = link.parentElement;
    if (bar.scrollWidth > bar.clientWidth) bar.scrollLeft = link.offsetLeft - 60;
  });
}
addEventListener("scroll", mark, { passive: true });
addEventListener("resize", mark);
mark();

// Zeichnet beim Laden die Umrisse der Seite nach, wie im Dashboard.
if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
  requestAnimationFrame(() => {
    const layer = document.createElement("div");
    layer.id = "blueprint";
    layer.setAttribute("aria-hidden", "true");
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    for (const item of document.querySelectorAll("header,.brand,nav a,.bar,.hero h1,.hero .lead,.hero .actions a,.hero .shot")) {
      const r = item.getBoundingClientRect();
      if (!r.width || r.top > innerHeight || r.bottom < 0) continue;
      const rect = document.createElementNS(svg.namespaceURI, "rect");
      const attrs = { x: r.x + 1, y: r.y + 1, width: r.width - 2, height: r.height - 2, rx: 7, pathLength: 1 };
      for (const [key, value] of Object.entries(attrs)) rect.setAttribute(key, value);
      rect.style.animationDelay = (r.top / innerHeight) * 0.38 + "s";
      svg.append(rect);
    }
    layer.append(svg);
    document.body.append(layer);
    setTimeout(() => layer.remove(), 1200);
  });
}
