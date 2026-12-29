document.addEventListener("click", (e) => {
  const menu = e.target.closest("a")?.closest("[popover]");
  if (menu) menu.hidePopover();
});

function make(tag, text, parent) {
  const el = document.createElement(tag);
  el.textContent = text;
  parent?.append(el);
  return el;
}

for (const list of document.querySelectorAll("[data-search], [data-filters], [data-per]")) {
  const items = [...list.children];
  const tags = (item) => (item.dataset.tags || "").split(", ").filter(Boolean);
  const per = Number(list.dataset.per) || 0;
  let words = "";
  let tag = "";
  let page = 0;
  const tools = make("div", "");
  tools.className = "list-tools";
  const pages = make("nav", "");
  pages.className = "list-pages";
  pages.setAttribute("aria-label", "Pages");
  const show = () => {
    const found = items.filter((i) => i.textContent.toLowerCase().includes(words) && (!tag || tags(i).includes(tag)));
    const count = per ? Math.max(1, Math.ceil(found.length / per)) : 1;
    page = Math.min(page, count - 1);
    const seen = per ? found.slice(page * per, (page + 1) * per) : found;
    for (const i of items) i.hidden = !seen.includes(i);
    pages.textContent = "";
    for (let n = 0; count > 1 && n < count; n++) {
      const b = make("button", String(n + 1), pages);
      b.type = "button";
      if (n === page) b.setAttribute("aria-current", "page");
      b.onclick = () => { page = n; show(); };
    }
  };
  if ("search" in list.dataset) {
    const box = make("input", "", tools);
    box.type = "search";
    box.placeholder = "Search";
    box.setAttribute("aria-label", "Search");
    box.oninput = () => { words = box.value.trim().toLowerCase(); page = 0; show(); };
  }
  if ("filters" in list.dataset) {
    const all = ["", ...new Set(items.flatMap(tags))];
    const buttons = all.map((name) => {
      const b = make("button", name || "All", tools);
      b.type = "button";
      b.setAttribute("aria-pressed", String(name === ""));
      b.onclick = () => {
        tag = name;
        page = 0;
        for (const other of buttons) other.setAttribute("aria-pressed", String(other === b));
        show();
      };
      return b;
    });
  }
  if (tools.children.length) list.before(tools);
  list.after(pages);
  show();
}

for (const el of document.querySelectorAll("[data-zoom]")) {
  const open = () => {
    const picture = el.tagName === "IMG" ? el : el.querySelector("img");
    const fill = getComputedStyle(el).backgroundImage.match(/url\("(.*)"\)/);
    const from = picture ? picture.getAttribute("src") : fill?.[1];
    if (!from) return;
    const box = make("dialog", "", document.body);
    box.className = "lightbox";
    const large = make("img", "", box);
    large.src = from;
    large.alt = picture?.alt || "";
    box.onclick = () => box.close();
    box.onclose = () => box.remove();
    box.showModal();
  };
  el.tabIndex = 0;
  el.setAttribute("role", "button");
  el.addEventListener("click", open);
  el.addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      open();
    }
  });
}
