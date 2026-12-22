"""Baut die Testdaten aus OpenCodes eigener Beispieldatei: dieselben erfundenen Sitzungen, ergänzt um Forks,
Unteragenten in jedem Zustand und Sections. Übernimmt damit Formatänderungen einer neuen Version von selbst."""
import copy
import json
import pathlib
import struct
import zlib

SOURCE = pathlib.Path(__file__).parent.parent / "packages/desktop/apps/desktop/assets/fixture.json"


def sid(name):
    return "ses_fx" + name + "a" * 18


MAIN, FORK, NESTED = sid("0001"), sid("0005"), sid("0010")


def build(dest):
    """Schreibt fixture.json und die Sections-Dateien nach `dest`."""
    d = json.loads(SOURCE.read_text())
    now = d["now"]
    by_id = {s["id"]: s for s in d["sessions"]}
    by_id[FORK]["fork"] = {"sessionID": MAIN}
    by_id[NESTED]["fork"] = {"sessionID": FORK}
    subagent = next(s for s in d["sessions"] if s.get("parentID") == MAIN)

    def add(base, name, title, outcome=None, age=60, **extra):
        s = copy.deepcopy(base)
        s.update(id=sid(name), title=title, time={"created": now - 600_000, "updated": now - age * 1000}, **extra)
        s.pop("outcome", None)
        if outcome:
            s["outcome"] = outcome
        d["sessions"].append(s)
        return s["id"]

    working = [add(subagent, f"a00{n}", f"Working subagent {n}", age=60 - n) for n in range(1, 6)]
    waiting = add(subagent, "a006", "Waiting subagent")
    add(subagent, "a007", "Failed subagent", "failed")
    for n in range(8, 11):
        add(subagent, f"a{n:03}", f"Finished subagent {n}", "succeeded")
    add(by_id[FORK], "b001", "Idle fork", age=50)
    fork_waiting = add(by_id[FORK], "b002", "Waiting fork", age=50)
    add(by_id[FORK], "b004", "Fork in another group", age=50)
    under = add(subagent, "b003", "Working subagent of a fork", age=50, parentID=FORK)
    d["requests"] += [{"sessionID": waiting, "id": "per_fxa001"}, {"sessionID": fork_waiting, "id": "per_fxb001"}]
    (dest / "fixture.json").write_text(json.dumps(d))
    (dest / "fixture-fork.json").write_text(json.dumps(dict(d, open=NESTED)))

    def section(name, title, *tabs):
        return {"id": name, "name": title, "collapsed": False, "tabs": [sid(t) for t in tabs]}

    sections = {
        "v": 2,
        "sections": [
            section("secA", "Reconnect", "0001", "0003", "0006", "0005", "0010", "b001", "b002"),
            section("secB", "Toolchain", "0012", "0013", "b004"),
            section("secC", "Folded away", "0009", "0011"),
            section("secD", "Empty group"),
        ],
        "folded": ["section:secC"],
        "running": [*working, FORK, under],
    }
    for name, family, subagents in (("closed", [], []), ("open", [MAIN], []), ("subagents", [MAIN, FORK], [MAIN])):
        content = dict(sections, familyOpen=family, subagentsOpen=subagents)
        (dest / f"sections-{name}.json").write_text(json.dumps(content))


def picture(dest, plugin):
    """Eine Sitzung, deren Antwort ein Bild aus ihrem Ordner zeigt, und ein Plugin nur aus der visuals.js in `plugin`."""
    (dest / "projekt/bilder").mkdir(parents=True, exist_ok=True)
    (dest / "plugin").mkdir(exist_ok=True)
    for name in ("visuals.js", "visuals-page.js"):
        (dest / "plugin" / name).write_bytes((plugin / name).read_bytes())
    (dest / "plugin/init.js").write_text(
        'module.exports = require("@opencode/plugin").defineWindow((ctx) => require("./visuals").register(ctx));\n')
    contract = next(line for line in (plugin / "plugin.toml").read_text().splitlines() if line.startswith("contract"))
    (dest / "plugin/plugin.toml").write_text(
        f'id = "bilder"\nname = "Bilder"\nversion = "0.1.0"\n{contract}\ndescription = "Test"\nlicense = "MIT"\ncapabilities = ["embeds"]\n')

    width, height = 1200, 800
    rows = b"".join(b"\0" + bytes(v for x in range(width) for v in (255 * x // width, 255 * y // height, 120)) for y in range(height))
    parts = ((b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)), (b"IDAT", zlib.compress(rows)), (b"IEND", b""))
    (dest / "projekt/bilder/test.png").write_bytes(b"\x89PNG\r\n\x1a\n" + b"".join(
        struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data)) for kind, data in parts))

    d = json.loads(SOURCE.read_text())
    d["open"] = sid("0003")
    next(s for s in d["sessions"] if s["id"] == d["open"])["location"]["directory"] = str(dest / "projekt")
    messages = d["messages"][d["open"]]
    answer = messages[-1]
    answer["content"] = [{"type": "text", "text": "Das Bild:\n\n```inline-image\nbilder/test.png\n```\n\nEnde."}]
    # Die Szene lässt den letzten Auftrag laufen. Eine weitere Nachricht hält die Antwort mit dem Bild fertig.
    messages.append(dict(copy.deepcopy(messages[0]), id="msg_001a162a9fixture0099", text="Danke.",
                         time={"created": answer["time"]["completed"] + 1000}))
    (dest / "fixture.json").write_text(json.dumps(d))
    return dest / "fixture.json"
