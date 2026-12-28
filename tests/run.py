"""Prüft eine gebaute App gegen die Funktionsliste in der README.
   python3 -I tests/run.py "/pfad/OpenCode Eigenbau.app" <zielordner> [name ...]

Startet die App je Prüfung unsichtbar mit erfundenen Sitzungen, spielt Tasten und Klicks ein und liest danach,
was auf dem Bildschirm steht. Im Zielordner bleibt je Prüfung ein Bild zum Ansehen. Echte Daten berührt sie nicht.
Rechtsklick-Menüs, Dateilinks, Videos und Webansichten lassen sich so nicht prüfen.
Bilder im Chat zeichnet das eigene Plugin. EIGENBAU_PLUGIN nennt dessen Ordner, wenn er woanders liegt."""
import json
import os
import pathlib
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

sys.dont_write_bytecode = True
sys.path.insert(0, str(pathlib.Path(__file__).parent))
import fixture  # noqa: E402

LIST = "new-navigation-busy"
MAIN = "nav-row-" + fixture.MAIN


class Screen:
    """Was die App am Ende zeigt."""

    def __init__(self, path):
        self.elements = json.loads(path.read_text())["elements"]
        self.texts = [re.sub(r"[\u2066-\u2069]", "", e["text"]) for e in self.elements if e.get("text")]
        self.keys = {e["key"]: e for e in self.elements if e.get("key")}

    def shows(self, *texts):
        return [f"„{t}“ fehlt" for t in texts if t not in self.texts]

    def lacks(self, *texts):
        return [f"„{t}“ steht da" for t in texts if t in self.texts]

    def has(self, *keys):
        return [f"Element {k} fehlt" for k in keys if k not in self.keys]

    def order(self, *texts):
        at = [self.texts.index(t) if t in self.texts else -1 for t in texts]
        return [] if -1 not in at and at == sorted(at) else [f"Reihenfolge {texts} stimmt nicht: {at}"]

    def label(self, key, part):
        label = (self.keys.get(key) or {}).get("label") or ""
        return [] if part in label else [f"{key} heißt „{label}“ statt „{part}“"]

    def picked(self, text, like=None):
        """Die offene Zeile hebt nur ihr Hintergrund hervor: Ihre Schrift ist nicht weiß, sondern wie in der Zeile `like`."""
        def ink(title):
            return next((e["color"] for e in self.elements if e.get("text") == title and "/nav-sessions-body/" in e["path"]), None)
        fills = [e["fill"] for e in self.elements if e.get("itemSelected") and "/nav-sessions-body/" in e["path"]]
        color, full = ink(text), (self.keys.get("prompt") or {}).get("color")
        wrong = [f"Schrift der offenen Zeile: {color}"] if color in (None, full) or (like and color != ink(like)) else []
        return wrong + ([] if fills and fills[0][7:] != "00" else [f"Hintergrund der offenen Zeile: {fills}"])

    def prompt(self, *lines):
        text = (self.keys.get("prompt") or {}).get("text") or ""
        found = [" ".join(line.split()) for line in text.split("\n")]
        # Der Einzug steht als Abstand vor dem Listenpunkt: gezählt wird, wie tief er ist.
        found = [("> " if re.match(r"\s{2,}", line) else "") + f for line, f in zip(text.split("\n"), found)]
        return [] if found == list(lines) else [f"Eingabefeld: {found}"]

    def title(self, text):
        at = self.texts.index("/") if "/" in self.texts else -2
        return [] if self.texts[at + 1] == text else [f"Offen ist „{self.texts[at + 1]}“ statt „{text}“"]


def key(name, **mods):
    return dict(type="key", name=name, **mods)


def write(text):
    return dict(type="type", text=text, every=0.01)


def tap(target):
    return dict(type="tap", key=target)


CMD, SHIFT, CTRL = dict(cmd=True), dict(shift=True), dict(ctrl=True)
BREAK = key("Enter", **SHIFT)
FOUR = [tap("prompt"), write("1. eins"), BREAK, write("zwei"), BREAK, write("drei"), BREAK, write("vier"), key("Up"), key("Tab")]
GROUPS = [tap("tab-filter-groups")]
FORKS = ("Idle fork", "Waiting fork", "Profile scroll jank in long transcripts")

# Name: (Sections-Datei oder None, Szene, Eingaben, Prüfung)
CASES = {
    "liste-eingeklappt": ("closed", LIST, [], lambda s: s.has(
        MAIN, "tab-filter-projects", "tab-filter-groups",
        "own-settings-foot", "own-walk-foot", "own-sleep-foot", "own-usage-foot",
    ) + s.order("Angeheftet", "Reconnect", "Toolchain", "Fork in another group", "Folded away", "Empty group", "Ohne Gruppe") + s.lacks(
        *FORKS, "11 Unteragenten", "Write a benchmark for the merge step") + s.shows("6 T.")),
    "liste-aufgeklappt": ("subagents", LIST, [], lambda s: s.order(
        *FORKS, "Fix footnote numbering in exported PDFs", "1 Unteragent", "11 Unteragenten",
        "Waiting subagent", "Working subagent 1", "Failed subagent") + s.shows("9 Min.")),
    "farben": ("subagents", LIST, [], lambda s: levels(s)),
    "auswahl-ruhend": ("open", LIST, [key("ArrowDown", **CMD)], lambda s: s.picked("Idle fork", "Fork in another group")),
    "auswahl-angeheftet": ("closed", LIST, [tap("pin-sidecar\0" + fixture.sid("0003"))], lambda s: s.picked(
        "Sidebar shows stale session titles", "Migrate config loader to the new schema")),
    "auswahl-entwurf": ("closed", LIST, [tap("nav-new"), write("Nachfrage")], lambda s: s.picked("Nachfrage")),
    "aufklappen": ("closed", LIST, [key("ArrowRight", **CMD)], lambda s: s.shows(*FORKS, "11 Unteragenten")),
    "einklappen": ("open", LIST, [key("ArrowLeft", **CMD)], lambda s: s.lacks(*FORKS, "11 Unteragenten")),
    "naechste-sitzung": ("closed", LIST, [key("ArrowDown", **CMD)], lambda s: s.title("Upgrade the build to the 2026 toolchain")),
    "naechster-fork": ("open", LIST, [key("ArrowDown", **CMD)], lambda s: s.title("Idle fork")),
    "archiv-kuerzel": ("closed", LIST, [key("A", **CTRL)], lambda s: s.shows("Es wurde nichts gesendet.")),
    "projekte": ("closed", LIST, [tap("tab-filter-projects")], lambda s: s.shows("Alle Sitzungen") + s.lacks("Wartet auf dich", "Eigene Projekte")),
    "gruppen": ("closed", LIST, [tap("tab-filter-groups")], lambda s: s.order(
        "Alle Sitzungen", "Wartet auf dich", "Neue Gruppe")),
    "gruppe-filtern": ("closed", LIST, [*GROUPS, write("toolch"), key("Enter")], lambda s: s.label(
        "tab-filter-groups", "Gruppen: Toolchain") + s.shows("Fork in another group") + s.lacks("Reconnect", "Empty group", "Ohne Gruppe", "Angeheftet")),
    "filter-aufheben": ("closed", LIST, [*GROUPS, write("toolch"), key("Enter"), tap("clear")], lambda s: s.shows(
        "Gruppen", "Reconnect", "Empty group", "Ohne Gruppe")),
    "wartet-filter": ("closed", LIST, [*GROUPS, key("Down"), key("Down"), key("Enter")], lambda s: s.label(
        "tab-filter-groups", "Gruppen: Wartet auf dich") + s.has(MAIN) + s.lacks("Fork in another group", "Empty group")),
    "gruppe-anlegen": ("closed", LIST, [*GROUPS, write("Angebote"), key("Enter")], lambda s: s.order(
        "Empty group", "Angebote", "Ohne Gruppe")),
    "neue-sitzung-ohne-gruppe": ("closed", LIST, [tap("nav-new"), write("Nachfrage")], lambda s: s.order(
        "Nachfrage", "Reconnect", "Toolchain")),
    "neue-sitzung-mit-gruppenfilter": ("closed", LIST, [*GROUPS, write("toolch"), key("Enter"), key("n", **CMD), write("Nachfrage")],
        lambda s: s.picked("Nachfrage") + s.order("Nachfrage", "Reconnect", "Toolchain")),
    "tabs": ("closed", LIST, [tap("sidebar-toggle")], lambda s: s.shows("↳ Profile scroll jank in long transcripts") + s.lacks("Angeheftet")),
    "antwort-knoepfe": ("closed", LIST, [], lambda s: s.has("fork", "sidechat") + s.shows("Opus 5.5 High", "vor 15 Minuten")),
    "modellwahl": ("closed", LIST, [], lambda s: s.has("model", "model-name", "preset-variant") + s.label("model", "Claude Opus 5.5 High")),
    "palette": ("closed", LIST, [key("k", **CMD)], lambda s: s.shows("Vorherige Sitzung", "↑", "Nächste Sitzung", "↓")),
    "liste-einruecken": (None, "draft", FOUR, lambda s: s.prompt("1. eins", "2. zwei", "> 1. drei", "3. vier")),
    "liste-ausruecken": (None, "draft", [*FOUR, key("Tab", **SHIFT)], lambda s: s.prompt("1. eins", "2. zwei", "3. drei", "4. vier")),
    "liste-widerrufen": (None, "draft", [*FOUR, key("z", **CMD), write("X")], lambda s: s.prompt("1. eins", "2. zwei", "3. dreiX", "4. vier")),
}

# Bilder im Chat: eigene Testdaten, dazu nur die visuals.js des eigenen Plugins.
PLUGIN = pathlib.Path(os.environ.get("EIGENBAU_PLUGIN") or pathlib.Path.home() / "AI/System/opencode/modellwahl/plugin")
PICTURE = "inline-image-picture"
PICTURES = {
    "bild-oeffnen": (None, LIST, [tap(PICTURE)], lambda s: s.has("image-viewer") + s.label("image-viewer", "test.png")),
    "bild-schliessen": (None, LIST, [tap(PICTURE), key("Escape")], lambda s: s.has(PICTURE) + [
        "Der Bildbetrachter ist noch offen"] * ("image-viewer" in s.keys)),
}
CASES.update(PICTURES)


def levels(s):
    """Wartende Zeilen sind am hellsten, arbeitende gedämpft, ruhende am dunkelsten."""
    def light(title):
        color = next((e["color"] for e in s.elements if e.get("text") == title and e.get("color")), "#000000ff")
        return int(color[1:3], 16)
    waiting, working, idle = light("Waiting fork"), light("Working subagent 1"), light("Idle fork")
    return [] if waiting > working > idle > 0 else [f"Helligkeit wartend {waiting}, arbeitend {working}, ruhend {idle}"]


def run(app, out, name):
    sections, scene, events, check = CASES[name]
    at, script = 1.0, []
    for event in events:
        script.append(dict(event, t=round(at, 2)))
        at += 0.4 + 0.01 * len(event.get("text", ""))
    script.append({"t": at + 1.5, "type": "mark", "name": "end"})
    (out / f"{name}.script.json").write_text(json.dumps({"events": script}))
    tree, root = out / f"{name}.json", out / "root" / name
    root.mkdir(parents=True, exist_ok=True)
    tree.unlink(missing_ok=True)
    args = ["--language", "de", "--size", "1260x900", "--theme", "dark", "--scale", "2", "--scene", scene,
            "--fixture", out / "fixture.json", "--script", out / f"{name}.script.json",
            "--snap", out / f"{name}.png", "--tree", tree]
    if sections:
        args += ["--sections", out / f"sections-{sections}.json"]
    if name in PICTURES:
        if not (PLUGIN / "visuals.js").exists():
            return [f"Plugin fehlt in {PLUGIN}"]
        args[args.index("--fixture") + 1] = fixture.picture(out / name, PLUGIN)
        args += ["--plugin-dir", out / name / "plugin"]
    env = dict(os.environ, HOME=str(root), RUNE_DIRS_ROOT=str(root))
    try:
        done = subprocess.run([app / "Contents/MacOS/OpenCode", *args], cwd=out, env=env, capture_output=True, text=True, timeout=120)
    except subprocess.TimeoutExpired:
        return ["App antwortet nicht"]
    if not tree.exists():
        return [f"App endet mit {done.returncode}: {done.stderr.strip()[-300:]}"]
    return check(Screen(tree))


def main():
    app, out = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
    names = sys.argv[3:] or list(CASES)
    out.mkdir(parents=True, exist_ok=True)
    fixture.build(out)
    with ThreadPoolExecutor(4) as pool:
        results = dict(zip(names, pool.map(lambda n: run(app, out, n), names)))
    for name, problems in results.items():
        print("ok    " if not problems else "FEHLER", name, *problems, sep="  ")
    bad = sum(bool(p) for p in results.values())
    print(f"{len(results) - bad} von {len(results)} Prüfungen bestanden. Bilder: {out}")
    sys.exit(bool(bad))


main()
