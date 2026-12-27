"use strict";

// Apply the saved palette before the stylesheet and the wireframe appear.
(() => {
  const key = "botdeck.theme";
  const root = document.documentElement;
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
