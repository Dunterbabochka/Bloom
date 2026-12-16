"use strict";

const byId = id => document.getElementById(id);
const scale = byId("scale");
const sample = byId("sample");
const flower = byId("flower");
const presets = byId("presets");
const indicator = byId("status");
const storageKey = "bloom.preview.scale";
const pixels = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 1 });

function updateScale() {
  const percent = scale.valueAsNumber;
  const ratio = percent / 100;
  scale.style.setProperty("--fill", ((percent - 75) / 75) * 100 + "%");
  sample.style.setProperty("--scale", ratio);
  byId("value").value = percent + "%";
  scale.setAttribute("aria-valuetext", percent + "%");
  byId("diameter").textContent = pixels.format(210 * ratio) + " px";
  byId("indicator").textContent = pixels.format(48 * ratio) + " px";
}

function saveScale() {
  try {
    localStorage.setItem(storageKey, scale.value);
  } catch {
    // При запрете локального хранилища ползунок работает до закрытия страницы.
  }
}

try {
  const stored = Number(localStorage.getItem(storageKey));
  if (stored >= 75 && stored <= 150 && stored % 5 === 0) scale.value = stored;
} catch {
  scale.value = 100;
}
updateScale();
scale.addEventListener("input", updateScale);
scale.addEventListener("change", saveScale);
byId("reset").addEventListener("click", () => {
  scale.value = 100;
  updateScale();
  saveScale();
});

byId("background").addEventListener("click", event => {
  const light = document.querySelector(".preview").classList.toggle("light");
  event.currentTarget.setAttribute("aria-pressed", String(light));
});

let active;
let openTimer;
let closeTimer;
let format = "PNG";

function clearSelection() {
  clearTimeout(openTimer);
  clearTimeout(closeTimer);
  active?.classList.remove("active");
  if (active?.value === "PNG") active.setAttribute("aria-expanded", "false");
  active = null;
  presets.hidden = true;
}

function selectFormat(button, immediate) {
  clearSelection();
  active = button;
  active.classList.add("active");
  format = button.value;
  if (format !== "PNG") return;
  function openPresets() {
    presets.hidden = false;
    button.setAttribute("aria-expanded", "true");
  }
  if (immediate) openPresets();
  else openTimer = setTimeout(openPresets, 350);
}

function scheduleClose() {
  clearTimeout(openTimer);
  clearTimeout(closeTimer);
  // Даём указателю пересечь зазор между лепестком и вторым уровнем.
  closeTimer = setTimeout(clearSelection, presets.hidden ? 80 : 380);
}

for (const [index, name] of ["PNG", "WEBP", "AVIF", "BMP", "ICO", "TIFF"].entries()) {
  const button = document.createElement("button");
  button.className = "format";
  button.value = name;
  button.style.setProperty("--angle", (index * 60 - 60) + "deg");
  button.innerHTML = `
    <svg class="shape" viewBox="0 0 84 80" aria-hidden="true"><use href="#petal"/></svg>
    <span class="content">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
        <use href="#${name === "ICO" ? "tiles" : "picture"}"/>
      </svg>${name}
    </span>`;
  if (name === "PNG") {
    button.setAttribute("aria-controls", "presets");
    button.setAttribute("aria-expanded", "false");
  }
  button.addEventListener("pointerenter", () => selectFormat(button, false));
  button.addEventListener("pointerleave", scheduleClose);
  button.addEventListener("click", () => selectFormat(button, true));
  flower.insertBefore(button, presets);
}

function selectPreset(button) {
  for (const option of presets.children) {
    option.setAttribute("aria-pressed", String(option === button));
  }
}
selectPreset(presets.children[1]);
for (const option of presets.children) {
  option.addEventListener("pointerenter", () => clearTimeout(closeTimer));
  option.addEventListener("pointerleave", scheduleClose);
  option.addEventListener("focus", () => clearTimeout(closeTimer));
  option.addEventListener("click", () => selectPreset(option));
}
flower.addEventListener("keydown", event => {
  if (event.key === "Escape") {
    active?.focus();
    clearSelection();
  }
});
flower.addEventListener("focusout", event => {
  if (!flower.contains(event.relatedTarget)) clearSelection();
});

const switches = document.querySelectorAll("[data-state]");
for (const button of switches) {
  button.addEventListener("click", () => {
    clearSelection();
    const state = button.dataset.state;
    for (const item of switches) item.setAttribute("aria-pressed", String(item === button));
    flower.hidden = state !== "menu";
    indicator.hidden = state === "menu";
    indicator.classList.toggle("done", state === "done");
    byId("caption").textContent = state === "done"
      ? "Фото." + format.toLowerCase()
      : "JPG → " + format;
  });
}
