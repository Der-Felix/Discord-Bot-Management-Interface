"use strict";

// Apply the saved palette before the stylesheet and the wireframe appear.
(() => {
  const key = "bmi.theme";
  const root = document.documentElement;
  // Links from invitations and mails carry their token behind the #, which the server never sees.
  if ("enter" in root.dataset && location.hash.length > 1) location.replace("/anmelden" + location.hash);
  function apply(value) {
    const light = value === "light";
    root.dataset.theme = light ? "light" : "dark";
    document.querySelector('meta[name="theme-color"]').content = light ? "#fbfdff" : "#101217";
    const button = document.getElementById("theme");
    if (button) {
      button.title = light ? "Dunklen Modus aktivieren" : "Hellen Modus aktivieren";
      button.setAttribute("aria-label", button.title);
    }
  }
  try {
    apply(localStorage.getItem(key));
    // How strong the wireframe looks, a copy of what the account has saved.
    const effect = parseFloat(localStorage.getItem("bmi.effect"));
    if (effect >= 0 && effect <= 2) root.style.setProperty("--effect", effect);
  } catch {
    apply("dark");
  }
  document.addEventListener("DOMContentLoaded", () => {
    apply(root.dataset.theme);
    document.getElementById("theme").addEventListener("click", () => {
      apply(root.dataset.theme === "light" ? "dark" : "light");
      try {
        localStorage.setItem(key, root.dataset.theme);
      } catch {
        // Private browsing may disable storage. Switching still works in this tab.
      }
    });
  });
  window.addEventListener("storage", (event) => {
    if (event.key === key || event.key === null) apply(event.newValue);
  });
})();
