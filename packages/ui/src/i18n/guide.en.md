## First steps

1. On the start screen, open the sample case. Everything in it is made up, so you can try things without harm.
2. Click a node. On the right you see what is known about it. "Evidence" shows who said it, when, and the reply it was read from.
3. Right-click a node to look something up. Sources that add results come first. Those under "Open a page" open in your browser.
4. After you opened a page, press "Add result" to keep what you read there.
5. Something wrong? "Undo" takes back the last step, also a whole lookup.

To see how two things are connected, click one, hold `Ctrl`, click the other, and press "How are they connected?" on the right. With nothing selected, "How the case hangs together" shows separate groups and what holds them together.

"View" on the graph gives nodes a colour for their tag, source or confidence, and a size for their number of links. A large node is one that much was collected about, not one that matters more. Click a line of the legend to select what belongs to it. "Layout" sorts the graph, and "More…" selects what leads to something or follows from it.

"Timeline" above the graph shows when things happened. Drag over it to see only what was true in that time. What has no date stays, but faded. If you know only the month or year of something, enter just that, such as `2019-03` or `2019`: no day is made up, and the timeline draws it pale.

"Map" beside "Graph" shows where things are. A dashed pin with a shaded area is only a rough place: the location of an IP address says where its block is mostly used, not where somebody lives. Add a location with coordinates such as `50.4501, 30.5234`, link things to it, and say on the right how exact it is.

"Worth checking" lists patterns, such as several domains with one registrant. A pattern is a hint, not a proof. Dismiss a false alarm with a reason, or change the rule under "Rules".

To look into a company, add it by name and run a register such as GLEIF on it. You get a list and pick the right one; nothing else is added. Compare the country and the number first, because many companies have similar names. UK Companies House shows directors and owners with dates, and what else a person runs, and needs a free key. Wikidata needs none, but anybody can edit it. "Subsidiary of" in GLEIF means that the parent company includes it in its accounts, not who owns the shares.

"Owners" beside "Graph" shows who owns whom, with owners above what they own. A share such as 25–50% stands on the line as the source states it, and "? %" means that no source says how much. The app does not work out what an owner holds over several steps, because ranges and votes make that a guess. ↻ marks companies that own each other in a circle. Past owners are hidden until you ask for them. Click a share to see who says so.

To see whether a person or company may be on a sanctions list, run the list of the US, the UN Security Council or the EU on it. The app downloads the whole list and searches it on your computer, so nobody learns the name. Other spellings and other names are found too. Every result is only a possible match: read why it matched, add a birth date or country to your entity if you know it, and compare the official entry. This is not a compliance check, and "nothing found" does not clear anybody.

To see where a username is in use, add it and choose "Check username". The app asks each site whether it has a page with that name. A few sites are on from the start; "Choose more sites…" shows the rest, and you switch on what you need. Each site learns the name and your internet address. A hit only says that somebody uses the name there. It need not be the same person, least of all with a short or common name.

The sources "GitHub profile", "Bluesky profile" and "Mastodon profile" show what an account says about itself: a name, a text, and the pages and other accounts it lists. They take a username or an account that is already in the graph. The owner wrote all of this, so it is a lead and no proof. "Linked both ways" is stronger: a Mastodon server saw a link back from that page. For Mastodon write the name with its server, such as name@mastodon.example. That server is asked directly and may belong to the person, so the app asks you first.

If two profiles point to each other, "Who may be the same?" suggests that they have one owner. That is likely, not certain: friends do it too. Only you can confirm it, and the accounts stay separate. The app also warns you if a username is short or common, because many people then share it.

"Phone number" says which country a number belongs to and what kind it is, such as mobile. The app works this out on your computer, so nobody learns about it. It says nothing about who has the number or where the phone is. Write numbers with + and the code of the country.

"Gravatar profile" shows the public profile that somebody made for an email address, often with a name and other accounts. Gravatar gets a fingerprint of the address, and can recognise it if it already knows the address. Many people have no such profile, so "nothing found" says little.

Drop a photo, a PDF or an Office file on the window to see what it says about itself: the place, the time, the camera, the author. Pick what you need, and only that goes into the case, not the file. Anybody can change these details, so they are only possible. Many files say nothing, because most websites and messengers leave the details out. The time of a camera often has no time zone and can be hours off.

A graph from Maltego comes in the same way: drop a .mtgx or .graphml file. You see what it holds before anything is saved. The file says what somebody drew, not how they know it, so everything is only possible and marked "Imported, no evidence". For a .mtgl file, export the graph in Maltego first; the app shows how.

"Export" saves the open graph as a picture (PNG), or as GraphML for programs such as Gephi. To move a case to another computer, choose JSON.

The same person or company often comes from two sources. "Who may be the same?" on the right lists such pairs, with what speaks for and against each. "Compare…" shows them side by side. If you say that they are the same, both keep their evidence, and "Separate again" takes it back. If they are not, say so, and the pair is not suggested again.

Looked something up a while ago? "What changed?" in its details compares the last two answers of each source, and "Look again" gets a new one. It says "no longer named" only after a complete answer. If a source is down, nothing counts as gone.

**Saving a page:** pages change and disappear. Under "Evidence" of an entity, "Save a page" keeps a screenshot, the text, the address and the time inside the case. When you open it, the app checks that nothing was altered since. With the add-on for Chrome or Edge one click takes the page you are looking at: connect your browser in Settings, under "Pages from your browser". The page then waits in the app until you say what it is about.

**Writing a report:** "Report" above the graph. Write one statement per conclusion, say how likely it is, and attach what it rests on. What has no evidence is marked. Under "Personal data" you see what a reader would learn about people, and choose what to leave out. Look at the preview, then save the report as one HTML file. For a PDF, open that file in a browser and print it.

Do not run lookups on the sample case: its names do not exist, so nothing will be found. Start a case of your own for that.

**Scripts:** a program of your own can be a source too. Choose "Run a program of your own" for a new source. It runs only after you allow it, and any change to its files asks you again. For Python there is a helper with examples: see `docs/scripts-python.md` of the project. Other languages are in `docs/scripts.md`.

`Ctrl K` finds any entity, source or action.

## How sure is it?

- **A solid line** is confirmed, a dashed one is likely, a dotted one is only possible.
- **"2 sources, 1 origin"** means that two sources repeat the same data. That is no second proof.
- **"Nothing found" never means safe.** It only says that this source knows nothing.
- **"Could not check"** means that there was no answer. Try again later.
- **A connection over several links** is only as sure as its weakest link.
- **"Used by many"** marks addresses that serve many websites. Two sites behind such an address need not have anything in common.

## Your privacy

- The app has no account and sends us nothing. It does not count how you use it.
- **Almost every lookup goes out to the internet.** Only phone numbers and downloaded lists are read on your computer. The source sees your IP address and what you ask about. Before a lookup that others can see, the app asks you.
- **Files that you drop on the window stay on your computer.** The case then holds a fingerprint of the file. If you look that up, the source learns that somebody has this file.
- Pages open in your own browser, with its cookies and logins.
- A proxy in "Settings" covers the lookups of the app, but not pages in your browser and not scripts.
- **A script can do everything that you can do on this computer.** The app cannot limit that. Allow only what you wrote yourself or fully trust.
- Cases are files in the folder "OSINT Graph" in your documents. Without a password, anybody who can open the file can read it.
- The map comes with the app, so nobody learns which area you look at. This changes if you turn on "Detailed map": then the map service sees the area.
- Keys are kept by your operating system, never in a case or an export.
- Removing the app leaves your cases and your keys. Delete them in the app first if you want them gone.

## Use it responsibly

- Look at public information only. Do not use the app to get into accounts or systems.
- Have a reason before you look into a person, and write it into the details of the case. Collect no more than it needs.
- Never use it to stalk, threaten or expose anybody.
- Before you pass on a report, leave out everybody who does not matter for it, and read it once as a stranger would. A nickname or several harmless details together can still show who is meant.
- A photo can show where somebody lives. Do not keep a place that your case does not need.
- The same name is not the same person. Check twice before you accuse somebody or pass something on.
- Laws on personal data can apply to you. Delete cases that you no longer need.
- Every source has its own terms. Many of the free ones forbid commercial use. Where we know it, the editor of the source and the "Keys" page say so.

## Known limits

- This is an early test version. Keep a copy of important cases with "Export".
- It is tested on Windows 11 only.
- The app is not signed yet, so Windows may warn before you install it.
- VirusTotal, AbuseIPDB, URLhaus, ThreatFox and MalwareBazaar were tested only with made-up replies.
- Office files up to 2003, files with a password, video and sound are not read.
- Graphs from Maltego were tried only with made-up files.
- About 900 sources only open a page. We asked each page once in December 2026 and removed what was gone. Some gave no clear answer, and others will close later. Edit or switch off those that do not work.
- The map shows countries and towns. For streets, turn on "Detailed map". The borders of the built-in map come from Natural Earth and are no statement about disputed areas.
- Free services are sometimes slow or down, crt.sh and the Wayback Machine above all.
- **A lost case password cannot be recovered.**
