const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { getCurrentWebview } = window.__TAURI__.webview;

// ------------------------------------------------------------ i18n
const STRINGS = {
  en: {
    tagline: "Squeezes videos under a size limit and shrinks images. Free and offline.",
    custom: "Custom",
    email: "Email",
    videoLabel: "Video",
    imageLabel: "Images",
    modes: {
      visual: { name: "No visible difference", gain: "−50–80%" },
      lossless: { name: "Strictly lossless", gain: "pixels untouched" },
    },
    imgWorking: { visual: "Compressing with no visible difference", lossless: "Compressing losslessly" },
    imgDone: { visual: "No visible difference", lossless: "Lossless" },
    imgQueued: (res, mode) => `Image ${res}. ${mode}`,
    imgOptimal: "Already optimal, can't make it smaller without visible loss.",
    imgOptimalLossless: "Already optimal, can't make it smaller without losing quality.",
    saved: (was, pct) => `Was ${was}, −${pct}%.`,
    privacy: "Files are compressed on this computer and never uploaded.",
    clearDone: "Clear finished",
    noFfmpegTitle: "FFmpeg isn't installed",
    noFfmpegText: "FitClip needs FFmpeg to encode video. Install it with this command, then restart FitClip:",
    idleTitle: "Drop videos or images into the press",
    idleNote: "or click to choose files. The result is saved next to the original.",
    dropNow: "Let go to load the press",
    analyze: "Measuring the clip",
    pass1: "Pass 1 of 2, reading the motion",
    pass2: "Pass 2 of 2, encoding",
    retry: "Came out a bit big, pressing again",
    done: "Fits",
    was: (a) => `Was ${a}.`,
    over: (a) => `Came out at ${a}, a little over the limit. Try a smaller limit.`,
    fits: (mb) => `Already under ${mb} MB. Nothing to compress.`,
    cancelled: "Stopped",
    cancel: "Stop",
    reveal: "Show in folder",
    another: "Compress another",
    queued: "Waiting",
    willBe: (res, q) => `Will be ${res}, ${q}`,
    quality: { great: "great quality", good: "good quality", fair: "fair quality", low: "low quality, consider trimming" },
    original: "already under the limit",
    tooLong: (mb) => `too long for ${mb} MB`,
    errors: {
      too_long: (mb) => `Too long to fit in ${mb} MB. Pick a bigger limit or trim the video first.`,
      not_video: () => "This file isn't a video FitClip can read.",
      not_image: () => "This file isn't an image FitClip can read.",
      unsupported_image: () => "FitClip compresses JPEG, PNG, BMP and TIFF images.",
      no_ffmpeg: () => "FFmpeg isn't installed. Install it and restart FitClip.",
    },
    kb: "KB",
    mb: "MB",
    gb: "GB",
  },
  ru: {
    tagline: "Сжимает видео под лимит и картинки без потерь. Бесплатно и оффлайн.",
    custom: "Своё",
    email: "Почта",
    videoLabel: "Видео",
    imageLabel: "Картинки",
    modes: {
      visual: { name: "Без видимой разницы", gain: "−50–80%" },
      lossless: { name: "Строго без потерь", gain: "пиксели не меняются" },
    },
    imgWorking: { visual: "Сжимаю без видимой разницы", lossless: "Сжимаю без потерь" },
    imgDone: { visual: "Без видимой разницы", lossless: "Без потерь" },
    imgQueued: (res, mode) => `Картинка ${res}. ${mode}`,
    imgOptimal: "Уже оптимально, меньше без видимых потерь не сделать.",
    imgOptimalLossless: "Уже оптимально, меньше без потери качества не сделать.",
    saved: (was, pct) => `Было ${was}, −${pct}%.`,
    privacy: "Файлы сжимаются на этом компьютере и никуда не загружаются.",
    clearDone: "Убрать готовые",
    noFfmpegTitle: "Не установлен FFmpeg",
    noFfmpegText: "FitClip сжимает видео через FFmpeg. Установи его этой командой и перезапусти FitClip:",
    idleTitle: "Кинь видео или картинки в пресс",
    idleNote: "или нажми, чтобы выбрать файлы. Результат сохранится рядом с оригиналом.",
    dropNow: "Отпускай, пресс готов",
    analyze: "Измеряю клип",
    pass1: "Проход 1 из 2, анализ движения",
    pass2: "Проход 2 из 2, сжатие",
    retry: "Вышло чуть больше, дожимаю",
    done: "Влезло",
    was: (a) => `Было ${a}.`,
    over: (a) => `Вышло ${a}, чуть больше лимита. Попробуй лимит поменьше.`,
    fits: (mb) => `Уже меньше ${mb} МБ. Сжимать нечего.`,
    cancelled: "Остановлено",
    cancel: "Остановить",
    reveal: "Показать в папке",
    another: "Сжать ещё",
    queued: "Ждёт",
    willBe: (res, q) => `Выйдет ${res}, ${q}`,
    quality: { great: "отличное качество", good: "хорошее качество", fair: "среднее качество", low: "низкое качество, лучше обрезать" },
    original: "уже меньше лимита",
    tooLong: (mb) => `слишком длинное для ${mb} МБ`,
    errors: {
      too_long: (mb) => `Не влезет в ${mb} МБ. Выбери лимит побольше или сначала обрежь видео.`,
      not_video: () => "FitClip не может прочитать этот файл как видео.",
      not_image: () => "FitClip не может прочитать этот файл как картинку.",
      unsupported_image: () => "FitClip сжимает картинки JPEG, PNG, BMP и TIFF.",
      no_ffmpeg: () => "Не установлен FFmpeg. Установи его и перезапусти FitClip.",
    },
    kb: "КБ",
    mb: "МБ",
    gb: "ГБ",
  },
};
const isRu = navigator.language?.toLowerCase().startsWith("ru");
const L = isRu ? STRINGS.ru : STRINGS.en;
document.documentElement.lang = isRu ? "ru" : "en";
document.querySelectorAll("[data-i18n]").forEach((el) => (el.textContent = L[el.dataset.i18n]));

// ------------------------------------------------------------ helpers
const VIDEO_EXT = /\.(mp4|mov|mkv|webm|avi|m4v|wmv|flv|ts|mts|m2ts|3gp|mpe?g)$/i;
const IMAGE_EXT = /\.(jpe?g|jfif|png|bmp|tiff?)$/i;
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
const baseName = (p) => p.split(/[\\/]/).pop();
const num = (x, d = 1) => x.toLocaleString(isRu ? "ru-RU" : "en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
const mbOf = (bytes) => bytes / 1048576;
/** [number, unit] for the big readout; images are often under a megabyte. */
const sizeParts = (b) => {
  const mb = mbOf(b);
  if (mb >= 1024) return [num(mb / 1024, 2), L.gb];
  if (mb >= 1) return [num(mb, mb >= 100 ? 0 : 1), L.mb];
  return [num(b / 1024, 0), L.kb];
};
const fmtSize = (b) => sizeParts(b).join(" ");
const savedPct = (from, to) => Math.max(0, Math.round((1 - to / from) * 100));
const fmtTime = (s) => {
  s = Math.round(s);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
};
const fmtRes = (w, h, fps) => {
  const short = Math.min(w, h);
  const res = [2160, 1440, 1080, 720, 480, 360].includes(short) ? `${short}p` : `${w}×${h}`;
  return fps ? `${res} ${Math.round(fps)} fps` : res;
};

// ------------------------------------------------------------ limits
const PRESETS = [
  { id: "discord", who: "Discord", mb: 10 },
  { id: "whatsapp", who: "WhatsApp", mb: 16 },
  { id: "email", who: L.email, mb: 25 },
  { id: "nitro", who: "Nitro Basic", mb: 50 },
];
let selected = localStorage.getItem("target") || "discord";
let customMb = Number(localStorage.getItem("customMb")) || 8;

const targetMb = () => (selected === "custom" ? Math.max(1, customMb) : (PRESETS.find((p) => p.id === selected) || PRESETS[0]).mb);

function renderLimits() {
  const box = $("#limits");
  box.innerHTML = "";
  for (const p of PRESETS) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "limit";
    b.setAttribute("role", "radio");
    b.setAttribute("aria-checked", String(selected === p.id));
    b.innerHTML = `<span class="who">${esc(p.who)}</span><span class="mb">${p.mb}<small>${L.mb}</small></span>`;
    b.onclick = () => selectLimit(p.id);
    box.append(b);
  }
  const c = document.createElement("label");
  c.className = "limit";
  c.setAttribute("role", "radio");
  c.setAttribute("aria-checked", String(selected === "custom"));
  c.innerHTML = `<span class="who">${L.custom}</span><span class="mb"><input type="number" min="1" max="4000" value="${customMb}" aria-label="${L.custom}"><small>${L.mb}</small></span>`;
  const input = c.querySelector("input");
  input.onfocus = () => selected !== "custom" && selectLimit("custom", false);
  input.onchange = () => {
    customMb = Math.max(1, Math.round(Number(input.value) || 1));
    localStorage.setItem("customMb", customMb);
    retarget();
  };
  box.append(c);
}

function selectLimit(id, focus = true) {
  selected = id;
  localStorage.setItem("target", id);
  renderLimits();
  if (id === "custom" && focus) $("#limits input").focus();
  retarget();
}

// ------------------------------------------------------------ image mode
let imageMode = localStorage.getItem("imageMode") === "lossless" ? "lossless" : "visual";

function renderModes() {
  const box = $("#modes");
  box.innerHTML = "";
  for (const id of ["visual", "lossless"]) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "mode";
    b.setAttribute("role", "radio");
    b.setAttribute("aria-checked", String(imageMode === id));
    b.innerHTML = `<span class="name">${L.modes[id].name}</span><span class="gain">${L.modes[id].gain}</span>`;
    b.onclick = () => {
      imageMode = id;
      localStorage.setItem("imageMode", id);
      renderModes();
      retarget();
    };
    box.append(b);
  }
}

/** Waiting files follow the selectors: clips get a fresh quality estimate. */
function retarget() {
  for (const item of items) {
    if (item.status !== "queued") continue;
    if (item.kind === "image") {
      item.mode = imageMode;
      renderRow(item);
    } else {
      item.target = targetMb();
      inspect(item);
    }
  }
  renderChamber();
}

// ------------------------------------------------------------ queue
let nextId = 1;
let running = false;
let shown = null; // the item the press is showing (running or last finished)
const items = [];

function inspect(item) {
  if (item.kind === "image") {
    invoke("inspect_image", { path: item.path })
      .then((info) => { item.info = info; renderRow(item); })
      .catch(() => {});
    return;
  }
  const target = item.target;
  invoke("inspect_video", { path: item.path, targetMb: target })
    .then(({ info, estimate }) => {
      if (item.target !== target) return;
      item.info = info;
      item.estimate = estimate;
      renderRow(item);
      if (shown === item) renderChamber();
    })
    .catch(() => {});
}

function addFiles(paths) {
  for (const path of paths) {
    const kind = VIDEO_EXT.test(path) ? "video" : IMAGE_EXT.test(path) ? "image" : null;
    if (!kind) continue;
    if (items.some((i) => i.path === path && (i.status === "queued" || i.status === "working"))) continue;
    const item = { id: nextId++, kind, path, name: baseName(path), target: targetMb(), mode: imageMode, status: "queued", stage: "analyze", percent: 0 };
    items.push(item);
    renderRow(item);
    inspect(item);
  }
  pump();
}

async function pump() {
  if (running) return;
  const item = items.find((i) => i.status === "queued");
  if (!item) return;
  running = true;
  item.status = "working";
  item.stage = "analyze";
  item.percent = 0;
  shown = item;
  renderRow(item);
  renderChamber();
  try {
    if (item.kind === "image") {
      item.result = await invoke("compress_image", { path: item.path, mode: item.mode });
      item.status = item.result.alreadyOptimal ? "fits" : "done";
    } else {
      item.result = await invoke("compress_video", { id: item.id, path: item.path, targetMb: item.target });
      item.status = item.result.alreadyFits ? "fits" : "done";
    }
  } catch (e) {
    item.error = String(e);
    item.status = item.error === "cancelled" ? "cancelled" : "error";
  }
  running = false;
  renderRow(item);
  renderChamber(true);
  pump();
}

// ------------------------------------------------------------ the press
const press = $("#press");
const chamber = $("#chamber");

function liveMb(item) {
  const from = mbOf(item.info?.sizeBytes ?? 0);
  if (!from) return null;
  const to = Math.min(from, item.target * 0.97);
  return from - (from - to) * (item.percent / 100);
}

function readout(value, unit) {
  return `<div class="readout"><span class="num">${value}</span><span class="unit">${unit}</span></div>`;
}

function renderChamber(landed = false) {
  const item = shown;
  let squeeze = 0;
  let state = "idle";
  let html;

  if (!item || item.status === "cancelled") {
    html = `${readout(targetMb(), L.mb)}
      <div class="title">${L.idleTitle}</div>
      <div class="note">${L.idleNote}</div>`;
  } else if ((item.status === "working" || item.status === "queued") && item.kind === "image") {
    // images take a second or two and report no progress: plates half-closed
    state = "working";
    squeeze = 0.45;
    const [n, unit] = item.info ? sizeParts(item.info.sizeBytes) : ["…", ""];
    html = `${readout(n, unit)}
      <div class="title" title="${esc(item.path)}">${esc(item.name)}</div>
      <div class="note">${esc(L.imgWorking[item.mode])}…</div>`;
  } else if (item.status === "working" || item.status === "queued") {
    state = "working";
    squeeze = 0.08 + (item.percent / 100) * 0.72;
    const live = liveMb(item);
    html = `${readout(live == null ? "…" : num(live), L.mb)}
      <div class="title" title="${esc(item.path)}">${esc(item.name)}</div>
      <div class="note">${esc(stageText(item))}</div>
      <div class="actions"><button class="btn quiet" type="button" data-act="cancel">${L.cancel}</button></div>`;
  } else if (item.status === "done") {
    state = "done";
    squeeze = 0.62; // leave room for the result and its two buttons
    const r = item.result;
    let note;
    if (item.kind === "image") {
      const label = r.lossless ? L.imgDone.lossless : L.imgDone.visual;
      note = `<b>${label}.</b> ${L.saved(fmtSize(r.originalBytes), savedPct(r.originalBytes, r.sizeBytes))}`;
    } else {
      const was = item.info ? L.was(fmtSize(item.info.sizeBytes)) : "";
      note = r.fits ? `<b>${L.done}.</b> ${was}` : L.over(fmtSize(r.sizeBytes));
    }
    const [n, unit] = sizeParts(r.sizeBytes);
    html = `${readout(n, unit)}
      <div class="note">${note}</div>
      <div class="actions">
        <button class="btn" type="button" data-act="reveal">${L.reveal}</button>
        <button class="btn quiet" type="button" data-act="pick">${L.another}</button>
      </div>`;
  } else if (item.status === "fits") {
    state = "done";
    const [n, unit] = sizeParts(item.result.sizeBytes);
    html = `${readout(n, unit)}
      <div class="note">${esc(fitsText(item))}</div>`;
  } else {
    state = "error";
    squeeze = 0.3;
    const fn = L.errors[item.error];
    html = `${readout("✕", "")}
      <div class="title">${esc(item.name)}</div>
      <div class="note">${esc(fn ? fn(item.target) : item.error.split("\n")[0])}</div>`;
  }

  chamber.className = `chamber ${state}`;
  chamber.innerHTML = html;
  press.style.setProperty("--squeeze", squeeze);
  if (landed && state === "done" && squeeze > 0) {
    press.classList.remove("landed");
    void press.offsetWidth;
    press.classList.add("landed");
  }
}

function fitsText(item) {
  if (item.kind !== "image") return L.fits(item.target);
  return item.mode === "lossless" ? L.imgOptimalLossless : L.imgOptimal;
}

function stageText(item) {
  if (item.kind === "image") return `${L.imgWorking[item.mode]}…`;
  if (item.stage === "analyze") return L.analyze;
  return `${L[item.stage] || L.pass2}, ${Math.floor(item.percent)}%`;
}

chamber.addEventListener("click", (e) => {
  const act = e.target.closest("[data-act]")?.dataset.act;
  if (!act) return;
  e.stopPropagation();
  if (act === "cancel") invoke("cancel_job");
  if (act === "reveal") invoke("reveal", { path: shown.result.output });
  if (act === "pick") pickFiles();
});

async function pickFiles() {
  addFiles(await invoke("pick_files"));
}
press.addEventListener("click", pickFiles);
press.addEventListener("keydown", (e) => {
  if (e.target === press && (e.key === "Enter" || e.key === " ")) {
    e.preventDefault();
    pickFiles();
  }
});

// ------------------------------------------------------------ manifest rows
function imageRowSub(item) {
  const i = item.info, r = item.result;
  switch (item.status) {
    case "queued": return L.imgQueued(i ? `${i.width}×${i.height}` : "", L.modes[item.mode].name.toLowerCase());
    case "working": return stageText(item);
    case "done": return `${r.lossless ? L.imgDone.lossless : L.imgDone.visual}. ${L.saved(fmtSize(r.originalBytes), savedPct(r.originalBytes, r.sizeBytes))}`;
    case "fits": return fitsText(item);
    case "cancelled": return L.cancelled;
    case "error": {
      const fn = L.errors[item.error];
      return fn ? fn() : item.error.split("\n")[0];
    }
  }
}

function rowSub(item) {
  if (item.kind === "image") return imageRowSub(item);
  const i = item.info, est = item.estimate;
  const src = i ? `${fmtRes(i.width, i.height)}, ${fmtTime(i.duration)}` : "";
  switch (item.status) {
    case "queued": {
      if (!est) return src;
      let what;
      if (est.quality === "original") what = L.original;
      else if (est.quality === "too_long") what = L.tooLong(item.target);
      else {
        const fpsChanged = i && Math.round(est.fps) !== Math.round(i.fps);
        what = L.willBe(fmtRes(est.width, est.height, fpsChanged ? est.fps : 0), L.quality[est.quality]);
      }
      return `${src}. ${what.charAt(0).toUpperCase()}${what.slice(1)}`;
    }
    case "working": return stageText(item);
    case "done": return item.result.fits ? `${L.done}. ${L.was(fmtSize(i?.sizeBytes ?? 0))}` : L.over(fmtSize(item.result.sizeBytes));
    case "fits": return L.fits(item.target);
    case "cancelled": return L.cancelled;
    case "error": {
      const fn = L.errors[item.error];
      return fn ? fn(item.target) : item.error.split("\n")[0];
    }
  }
}

function rowSize(item) {
  if (item.status === "done") return fmtSize(item.result.sizeBytes);
  if (item.kind === "image") return item.info ? fmtSize(item.info.sizeBytes) : "";
  if (item.info) return `${fmtSize(item.info.sizeBytes)} → ${item.target}`;
  return `→ ${item.target} ${L.mb}`;
}

function renderRow(item) {
  let el = document.getElementById(`row-${item.id}`);
  if (!el) {
    el = document.createElement("li");
    el.id = `row-${item.id}`;
    $("#queue").append(el);
  }
  const doomed = item.status === "queued" && item.estimate?.quality === "too_long";
  el.className = `row ${item.status}${doomed ? " doomed" : ""}`;
  const working = item.status === "working";
  el.innerHTML = `
    <span class="pip" aria-hidden="true"></span>
    <span class="name" title="${esc(item.path)}">${esc(item.name)}<span class="sub">${esc(rowSub(item))}</span></span>
    <span class="size">${esc(rowSize(item))}</span>
    <button class="x" type="button" aria-label="${working ? L.cancel : "✕"}">×</button>`;
  el.querySelector(".x").onclick = () => (working ? invoke("cancel_job") : removeItem(item));
  if (item.status === "done") {
    el.querySelector(".name").style.cursor = "pointer";
    el.querySelector(".name").onclick = () => invoke("reveal", { path: item.result.output });
  }
  $("#clearDone").hidden = !items.some(isFinished);
}

const isFinished = (i) => i.status !== "queued" && i.status !== "working";

function removeItem(item) {
  items.splice(items.indexOf(item), 1);
  document.getElementById(`row-${item.id}`)?.remove();
  if (shown === item) { shown = null; renderChamber(); }
  $("#clearDone").hidden = !items.some(isFinished);
}

$("#clearDone").onclick = () => items.filter(isFinished).forEach(removeItem);

// ------------------------------------------------------------ wiring
listen("progress", ({ payload }) => {
  const item = items.find((i) => i.id === payload.id);
  if (!item || item.status !== "working") return;
  item.stage = payload.stage;
  item.percent = payload.percent;
  if (shown === item) {
    const live = liveMb(item);
    if (live != null) chamber.querySelector(".num").textContent = num(live);
    chamber.querySelector(".note").textContent = stageText(item);
    press.style.setProperty("--squeeze", 0.08 + (item.percent / 100) * 0.72);
  }
  const sub = document.querySelector(`#row-${item.id} .sub`);
  if (sub) sub.textContent = stageText(item);
});

getCurrentWebview().onDragDropEvent(({ payload }) => {
  const entering = payload.type === "enter" || payload.type === "over";
  if (entering && !press.classList.contains("over")) {
    press.classList.add("over");
    if (!running) {
      shown = null;
      renderChamber();
      chamber.querySelector(".title").textContent = L.dropNow;
      press.style.setProperty("--squeeze", -0.2); // plates open wide to take the clip
    }
  }
  if (!entering) {
    press.classList.remove("over");
    if (!running) renderChamber();
  }
  if (payload.type === "drop") addFiles(payload.paths);
});

(async () => {
  renderLimits();
  renderModes();
  renderChamber();
  if (!(await invoke("has_ffmpeg"))) $("#noFfmpeg").hidden = false;
  addFiles(await invoke("initial_files"));
})();
