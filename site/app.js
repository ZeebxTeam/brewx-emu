// The page reads the same release the updater reads, so the download buttons and the build shown
// here never drift from what was published. The GitHub API sends CORS headers; release asset URLs
// do not always, hence the API for the metadata and direct links only for the clicks.
//
// Without JavaScript (or with GitHub unreachable) the buttons still open the release page.

const API = "https://api.github.com/repos/ZeebxTeam/brewx-emu/releases/tags/nightly";
const RELEASE = "https://github.com/ZeebxTeam/brewx-emu/releases/tag/nightly";

async function release() {
  const cached = sessionStorage.getItem("brewx-nightly");
  if (cached) return JSON.parse(cached);
  const response = await fetch(API, { headers: { Accept: "application/vnd.github+json" } });
  if (!response.ok) throw new Error("HTTP " + response.status);
  const data = await response.json();
  sessionStorage.setItem("brewx-nightly", JSON.stringify(data));
  return data;
}

function assetFor(data, suffix) {
  return (data.assets || []).find((asset) => asset.name.endsWith(suffix));
}

async function load() {
  const line = document.getElementById("release-line");
  let data;
  try {
    data = await release();
  } catch (error) {
    line.textContent = "não consegui consultar o release agora (" + error.message + "); " +
      "as builds continuam na página de releases.";
    return;
  }

  const name = data.name || "Nightly";
  const day = (name.match(/\d{4}-\d{2}-\d{2}/) || [""])[0];
  const when = data.published_at ? new Date(data.published_at).toLocaleString("pt-BR") : "—";
  line.textContent = name + " · publicada em " + when;

  for (const [suffix, id] of [["windows-x64.zip", "download-windows"],
                              ["linux-x64.zip", "download-linux"]]) {
    const asset = assetFor(data, suffix);
    if (asset) document.getElementById(id).href = asset.browser_download_url;
  }
  if (day) {
    document.getElementById("windows-build").textContent = "nightly " + day;
    document.getElementById("linux-build").textContent = "nightly " + day;
  }

  const link = document.getElementById("release-card-link");
  if (link) link.href = data.html_url || RELEASE;
}

load();
