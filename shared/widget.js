// Shows the derivation of a word below its row, with the widget that the Vidyut demo hosts.
// Cmd-click, Ctrl-click and middle-click follow the link to the demo, as does a plain click if the
// widget cannot be loaded.
(async () => {
  const words = document.querySelector("table.words");
  if (!words) return;

  const { VidyutWidget } = await import("https://ambuda-org.github.io/vidyullekha/static/vidyut-widget.js");

  let open = null; // { row, panel, widget }

  function close() {
    open?.widget.destroy();
    open?.panel.remove();
    open?.row.classList.remove("open");
    open = null;
  }

  // mdBook names its theme in a class of <html>.
  const scheme = () =>
    ["coal", "navy", "ayu"].some((t) => document.documentElement.classList.contains(t)) ? "dark" : "light";

  words.addEventListener("click", (event) => {
    const link = event.target.closest("a.word");
    if (!link || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const lispz = new URL(link.href).searchParams.get("lispz");
    if (!lispz) return;
    event.preventDefault();

    const row = link.closest("tr");
    const again = open?.row === row;
    const top = row.getBoundingClientRect().top;
    close();
    if (!again) {
      const panel = document.createElement("tr");
      panel.className = "panel";
      const cell = panel.appendChild(document.createElement("td"));
      cell.colSpan = row.cells.length;
      const bar = cell.appendChild(document.createElement("div"));
      bar.className = "bar";
      const button = bar.appendChild(document.createElement("button"));
      button.type = "button";
      button.className = "close";
      button.textContent = "Close ×";
      button.addEventListener("click", () => {
        close();
        // The button may be far below its row.
        row.scrollIntoView({ block: "nearest" });
      });
      const div = cell.appendChild(document.createElement("div"));
      div.className = "prakriya";
      row.classList.add("open");
      row.after(panel);
      open = { row, panel, widget: VidyutWidget.render(div, { lispz, scheme: scheme() }) };
    }
    // Closing a panel above this row would move the row. Keep it where it was.
    window.scrollBy(0, row.getBoundingClientRect().top - top);
  });
})();
