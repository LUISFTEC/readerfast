const READERFAST_URL = "http://127.0.0.1:47831";

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: "readerfast-read",
      title: "Leer con ReaderFast",
      contexts: ["selection"],
    });
    chrome.contextMenus.create({
      id: "readerfast-stop",
      title: "Detener lectura (ReaderFast)",
      contexts: ["all"],
    });
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === "readerfast-read" && info.selectionText) {
    try {
      const resp = await fetch(`${READERFAST_URL}/read`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          text: info.selectionText,
          source: tab?.title ? `Web: ${tab.title}` : "Navegador",
        }),
      });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    } catch (_err) {
      chrome.notifications.create({
        type: "basic",
        iconUrl: "icon.png",
        title: "ReaderFast no está abierto",
        message: "Abre ReaderFast en tu equipo para leer el texto seleccionado.",
      });
    }
  } else if (info.menuItemId === "readerfast-stop") {
    try {
      await fetch(`${READERFAST_URL}/control`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "stop" }),
      });
    } catch (_err) {
      // Ignorar si no está abierto
    }
  }
});
