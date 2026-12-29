"use strict";

// Apply the saved palette before the stylesheet and the wireframe appear.
(() => {
  const key = "bmi.theme",
    darkKey = "bmi.dark",
    lookKey = "bmi.look";
  const root = document.documentElement;
  // Links from invitations and mails carry their token behind the #, which the server never sees.
  if ("enter" in root.dataset && location.hash.length > 1) location.replace("/anmelden" + location.hash);
  // The hardest background on which the accent colour still has to be readable.
  const grounds = { light: "#e1e8f2", dark: "#2b313d", amoled: "#1f222a", nord: "#46546a" };
  let choice = "dark",
    look = {};

  function read(name) {
    try {
      return localStorage.getItem(name);
    } catch {
      return null;
    }
  }
  function keep(name, value) {
    try {
      if (value === null) localStorage.removeItem(name);
      else localStorage.setItem(name, value);
    } catch {
      // Private browsing may disable storage. Switching still works in this tab.
    }
  }

  // Colours as [red, green, blue]
  const parts = (hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
  const toHex = (rgb) => "#" + rgb.map((n) => Math.round(n).toString(16).padStart(2, "0")).join("");
  const mix = (rgb, other, share) => rgb.map((n) => n + (other - n) * share);
  function light(rgb) {
    const [r, g, b] = rgb.map((n) => (n / 255 <= 0.04045 ? n / 255 / 12.92 : ((n / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  function contrast(a, b) {
    const [low, high] = [light(a), light(b)].sort((x, y) => x - y);
    return (high + 0.05) / (low + 0.05);
  }
  // Moves a colour towards black (0) or white (255) until `done` agrees.
  function shift(rgb, other, done) {
    for (let share = 0; share < 1; share += 0.04) if (done(mix(rgb, other, share))) return mix(rgb, other, share);
    return mix(rgb, other, 1);
  }

  // Any colour works as an accent, because text and buttons get their own readable shade of it.
  function paint(next) {
    if (next) look = next;
    const { style, dataset } = root;
    if (look.density === "compact") dataset.density = "compact";
    else delete dataset.density;
    if (!/^#[0-9a-f]{6}$/.test(look.accent)) {
      delete dataset.accent;
      for (const name of ["accent", "fill", "press"]) style.removeProperty("--own-" + name);
      return;
    }
    const colour = parts(look.accent),
      ground = parts(grounds[choice]),
      white = [255, 255, 255],
      text = shift(colour, choice === "light" ? 0 : 255, (c) => contrast(c, ground) >= 4.6);
    let fill = shift(colour, 0, (c) => contrast(c, white) >= 4.6);
    // Very dark colours would vanish on a dark page.
    const lighter = (c) => (light(c) + 0.05) / (light(ground) + 0.05);
    if (choice !== "light") fill = shift(fill, 255, (c) => lighter(c) >= 1.6 || contrast(c, white) < 5.2);
    dataset.accent = "";
    style.setProperty("--own-accent", toHex(text));
    style.setProperty("--own-fill", toHex(fill));
    style.setProperty("--own-press", toHex(mix(fill, 0, 0.16)));
  }

  function apply(value) {
    choice = Object.hasOwn(grounds, value ?? "") ? value : "dark";
    const bright = choice === "light";
    // AMOLED and Nord are variants of the dark theme, so every rule for dark also holds for them.
    root.dataset.theme = bright ? "light" : "dark";
    if (bright || choice === "dark") delete root.dataset.palette;
    else root.dataset.palette = choice;
    paint();
    document.querySelector('meta[name="theme-color"]').content = bright ? "#fbfdff" : "#101217";
    const button = document.getElementById("theme");
    if (button) {
      button.title = bright ? "Dunklen Modus aktivieren" : "Hellen Modus aktivieren";
      button.setAttribute("aria-label", button.title);
    }
    document.dispatchEvent(new Event("bmi:theme"));
  }
  function choose(value) {
    apply(value);
    keep(key, choice);
    if (choice !== "light") keep(darkKey, choice);
  }

  try {
    look = JSON.parse(read(lookKey)) || {};
  } catch {
    // Without a readable copy the page starts in its usual look.
  }
  apply(read(key));
  // How strong the wireframe looks, a copy of what the account has saved.
  const effect = parseFloat(read("bmi.effect"));
  if (effect >= 0 && effect <= 2) root.style.setProperty("--effect", effect);

  document.addEventListener("DOMContentLoaded", () => {
    apply(choice);
    // Back to the dark palette that was used last.
    document.getElementById("theme").addEventListener("click", () => choose(choice === "light" ? read(darkKey) || "dark" : "light"));
  });
  window.addEventListener("storage", (event) => {
    if (event.key === key || event.key === null) apply(event.newValue);
  });
  // For appearance.js, which knows the account.
  window.bmiTheme = Object.freeze({ choose, choice: () => choice, paint, read, keep, lookKey });
})();
