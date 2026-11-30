# Phase 7c checkpoint

Things to run yourself, on a real Windows 11 laptop and a real phone. Write what happened on each "Result:" line. Nothing here changes your computer or the repository except item 1, which switches on GitHub Pages.

Before merging, preview the site locally. From the repository root, in PowerShell:

```powershell
node site/scripts/serve.mjs --port 47860 --base /net-lantern/
```

Then open `http://127.0.0.1:47860/net-lantern/`. The `/net-lantern/` part matters: it is the sub-path GitHub Pages uses, so a broken path shows up here too. Stop the server with Ctrl+C. Items 2 to 4 and 7 can be done on this local copy. Items 5, 6 and 8 need the real Pages URL, so they come after item 1.

1. **Enable Pages and deploy.** After merging to `main`: on GitHub open the repository's Settings, Pages, and set Source to **GitHub Actions**. Then open Actions, choose the Pages workflow, and click Run workflow on `main`. When it goes green, the deploy job shows the page URL. Open `https://vighneshhm.github.io/net-lantern/` and check the whole page loads with its fonts and images. Also open `https://vighneshhm.github.io/net-lantern/nothing-here` and check the 404 page shows with its styles. This step is yours: nothing in the repository switches Pages on.

Result:

2. **The hero.** At your usual laptop window size: the lantern graph is on the right of the terminal and does not overlap it or the buttons. The beam sweeps on its own. Move the mouse over the graph and the beam follows it. Move the mouse over the text on the left and the beam does not follow. Aim the beam at the six red problems (the ones that show a label); each one lights up and gets found.

Result:

3. **The same on a real phone.** Open the page on your phone. Drag a finger over the hero graph: the page must scroll, not freeze. The beam follows only while your finger touches the graph. Scroll the whole page: no sideways scrolling, and no label or button is cut off at the screen edge. Open the FAQ and the menu button in the header.

Result:

4. **Reduced motion.** In Windows, open Settings, Accessibility, Visual effects, and turn Animation effects off. Reload the page. The hero shows one still picture, the numbers show their final values, the ticker does not scroll, the demo and the diagnosis show their finished states, and the rings behind "Hit Scan. See everything." do not pulse. Turn Animation effects back on afterwards.

Result:

5. **The download button.** Click "Download for Windows" in the Download section and in the closing section. Both open the latest release page on GitHub. The release page has the installer and `SHA256SUMS.txt`, and the SmartScreen text on the site matches what you see in the release notes.

Result:

6. **Speed on a phone over mobile data.** Turn off Wi-Fi on your phone and load the Pages URL. The text and hero appear in a couple of seconds and nothing looks broken while the rest loads. Write down roughly how long it took.

Result:

7. **The text reads true to you.** Read the page top to bottom, including the FAQ answers. Every claim must match what Net Lantern really does: no admin rights needed to install or scan, the SmartScreen warning, scanning only networks you may scan, nothing uploaded except the diagnosis addresses and the optional update check. Write down any sentence that is not true or sounds wrong.

Result:

8. **The link preview.** Paste the Pages URL into a chat app (the message box is enough; you do not have to send it). The preview shows the title, the description and the picture of the lantern graph. Some apps cache previews for a while; if it is blank, try a different app.

Result:

9. **The learning check.** Explain in your own words, in a few sentences each: what GitHub Pages serves (which files, from where, and what the Pages workflow copies and leaves out); why every path on the site is relative (and why `404.html` is the one exception); and what `prefers-reduced-motion` is for and how the site honours it.

Result:

10. **The scan story on a short laptop window.** Make your browser window about 1366 by 650 pixels (or use a short laptop screen) and scroll through the "scan story" section. The pinned panel fits in the window and nothing is cut off at the top or bottom while it steps through. Then make the window shorter than 600 pixels high and reload: the story shows stacked, one step after another, instead of pinned.

Result:
