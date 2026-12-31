# OpenCode Eigenbau

Eigene Fassung von OpenCode Desktop für den Mac und Windows. Das Ergebnis ist die App **OpenCode Eigenbau**. Die offizielle App bleibt daneben installiert und unverändert.

## Aufbau

| Ort | Inhalt |
|---|---|
| Zweig `upstream` | Je OpenCode-Version ein unveränderter Schnappschuss von `.gitignore`, `LICENSE` und `packages/desktop`. `OPENCODE-VERSION` nennt Version und Commit. Hier ändert niemand etwas von Hand. |
| Zweig `main` | Der eigene Stand. Was eigen ist, zeigt `git diff upstream...main -- packages/desktop`. |
| `scripts/update.sh` | Holt eine OpenCode-Version und führt sie auf dem Zweig `opencode-<version>` mit dem eigenen Stand zusammen. |
| `.github/workflows/build.yml` | Prüft und baut bei GitHub, von Hand oder vom wöchentlichen Lauf gestartet. |
| `tests/run.py` | Prüft eine gebaute App gegen die Funktionsliste. |
| `scripts/update-on-quit.sh` | Legt eine Ausgabe bereit und tauscht die App beim Beenden. |
| `scripts/install.ps1` | Installiert die Windows-App. |

Der letzte Stand mit einzelnen Patch-Dateien liegt unter dem Tag `patch-stapel`.

## Neue OpenCode-Version

Dienstags um 9 Uhr prüft eine OpenCode-Automatisierung, ob es eine neue Version gibt. Dann öffnet sie eine neue Sitzung, in der ein Agent diese Schritte durchgeht. Von Hand gelten dieselben.

1. `scripts/update.sh`. Konflikte lösen nach der Regel unten, dann `git add` und `git commit`.
2. Durchsehen, was die Version neu mitbringt: `git log -1 upstream` und `git diff upstream~ upstream --stat -- packages/desktop`, dazu die Versionshinweise von OpenCode.
3. Zweig hochladen, `gh workflow run build.yml --ref opencode-<version> -f stage=check`. Fehler beheben, bis die Prüfung grün ist.
4. `gh workflow run build.yml --ref opencode-<version> -f stage=all` baut Mac und Windows und legt eine Vorabversion ab. Ihr Name endet auf den Inhalt des Codes, zum Beispiel `v2.6.7-e1ab97d1`. Derselbe Stand ergibt auf jedem Zweig denselben Namen, ein zweiter Bau für `main` entfällt. Meldet ein Lauf, dass keine Maschine frei war („not acquired by Runner“), genügt `gh run rerun <lauf> --failed`.
5. Die Mac-App laden und `python3 -I tests/run.py <app> <zielordner>` ausführen. Die Bilder ansehen.
6. `main` per Fast-Forward nachziehen, `main` und `upstream` hochladen, die Ausgabe freigeben: `gh release edit <ausgabe> --prerelease=false --latest`.
7. `scripts/update-on-quit.sh <ausgabe>`. Die App wechselt beim nächsten Beenden und öffnet sich wieder.

Fällt für den Nutzer etwas sichtbar weg oder sieht etwas anders aus, vor Schritt 6 fragen.

Zurück zur vorigen App: `scripts/update-on-quit.sh --back`.

### Regel für Konflikte

Bricht eine Stelle, in dieser Reihenfolge prüfen:

1. Hat OpenCode die Funktion inzwischen selbst? Dann die eigene streichen.
2. Kann sie bei gleichem Aussehen und Verhalten ins Plugin `opencode-modellwahl`? Die Plugin-Schnittstelle bietet unter anderem die Plätze `sidebar.footer`, `titlebar.end`, `session.message.footer` und `composer.toolbar`, Einträge in den Menüs `session.row` und `session.message` und Befehle mit eigenem Kürzel.
3. Lässt sie sich auf einen Aufruf in eine eigene Datei verkürzen? Dann den Rest dorthin verschieben.

Erst danach die Stelle im OpenCode-Code nachziehen. Eigene Stellen dort tragen den Kommentar `Personal patch`, wo der Grund nicht offensichtlich ist.

## Funktionen

Pfade stehen ab `packages/desktop/`, `shell/` steht für `apps/desktop/src/shell/`, `view/` für `crates/session-view/src/`. Die Spalte Prüfung nennt den Namen in `tests/run.py`. „Hand“ heißt: in der App ansehen.

### Sitzungsliste

| Funktion | Code | Prüfung |
|---|---|---|
| Eine Zeile je Sitzung: Titel, Logos der zuletzt genutzten Modelle (jeder Anbieter einmal), rechts Status als Symbol oder Alter der eigenen letzten Aktivität. In der ungegliederten Liste steht das Projektkürzel davor. | `shell/navigation/row.rs`, `shell/navigation/row_actions.rs` | `liste-eingeklappt` |
| Forks und Unteragenten stehen als Baum unter ihrer Hauptsitzung. Eingeklappt übernimmt sie deren dringendsten Status. Die Unteragenten stecken in einer Zeile „N Unteragenten“. | `shell/navigation/view_model/family.rs`, `subagents.rs`, `forks.rs` | `liste-aufgeklappt` |
| Wartende Zeilen sind am hellsten, arbeitende gedämpft, ruhende grau. „Fertig“ ist grün. Die ausgewählte Zeile hebt nur ihr Hintergrund hervor, ihre Schrift zeigt weiter den Zustand. | `shell/navigation/row.rs`, `shell/navigation/row/marks.rs`, `shell/view/sidebar/pinned_area/split.rs` | `farben`, `auswahl-ruhend`, `auswahl-angeheftet`, `auswahl-entwurf` |
| Handlungsbedarf bleibt: Eine fertige Sitzung behält ihre Marke, bis eine Antwort folgt oder sie als gelesen markiert wird. | `shell/navigation/own_pending.rs` | Hand |
| Zwei Ordnungen: Ein Projekt ist der Ordner einer Sitzung und entsteht von selbst. Eine Gruppe legt man selbst an. Im Code von OpenCode heißen Gruppen `sections`. | `shell/navigation/tab_filter.rs`, `shell/tabs/sections/` | `projekte`, `gruppen` |
| Gruppen mit kleiner Überschrift, „+“ für eine neue Sitzung und „Ohne Gruppe“ am Ende. Eine leere Gruppe bleibt, bis man sie entfernt. Der Einklappzustand bleibt über Neustarts. | `shell/navigation/folds.rs`, `list/section.rs`, `shell/view/sidebar/` | `liste-eingeklappt` |
| Neue Gruppe über den Knopf Gruppen oder per Rechtsklick auf eine Sitzung oder einen Tab. | `shell/tabs/sections/sessions.rs`, `shell/view/sidebar/sections/menu.rs` | `gruppe-anlegen` |
| „Neue Sitzung“ und ⌘N starten ohne Gruppe. Ein aktiver Gruppenfilter wird aufgehoben. Das Plus an einer Gruppe startet die Sitzung dort. Forks und Sitzungen, die ein Agent startet, übernehmen die Gruppe der Ausgangssitzung. | `shell/tabs/sections/sessions.rs` | `neue-sitzung-ohne-gruppe`, `neue-sitzung-mit-gruppenfilter`, sonst Hand |
| Sitzungen zwischen Gruppen ziehen und darin umordnen. Ihre Forks aus derselben Gruppe gehen mit. Ein Fork in einer anderen Gruppe steht dort als eigene Zeile. | `shell/navigation/section_drag.rs`, `view_model.rs` | Hand |
| Knöpfe Projekte und Gruppen filtern nach Projekt, Gruppe oder „Wartet auf dich“. Der Knopf nennt den aktiven Filter, ein ✕ hebt ihn auf. Zwei Projekte mit demselben Ordner sind eines. Gezählt werden Hauptsitzungen. | `shell/navigation/tab_filter.rs` | `gruppe-filtern`, `wartet-filter`, `filter-aufheben` |
| Fuß der Seitenleiste mit Einstellungen, Walk, Sleep und Nutzung. Walk, Sleep und Nutzung kommen aus dem Plugin. | `shell/view/sidebar.rs` | `liste-eingeklappt` |
| Knopf der Seitenleiste wechselt zwischen Liste und Tabs. Forks tragen dort „↳“. Einstellungen und Nutzung stehen oben rechts. | `shell/nav/layout_state.rs`, `shell/view/titlebar.rs`, `tab_strip/` | `tabs` |
| Startseite: „↳“ bei Forks. | `shell/view/home/` | Hand |

### Tasten und Menüs

| Funktion | Code | Prüfung |
|---|---|---|
| ⌘↑ und ⌘↓ wechseln in der Reihenfolge der Liste, ohne Unteragenten. | `shell/tabs/navigation.rs` | `naechste-sitzung`, `naechster-fork` |
| ⌘→ klappt die Unterzeilen auf, ⌘← klappt sie ein. | `shell/navigation/subagents.rs`, `shell/commands/mod.rs` | `aufklappen`, `einklappen` |
| ⌃A archiviert, ⌃D löscht, ⌃M schaltet stumm, ⌃P heftet an, ⌃F öffnet die Fork-Auswahl. Die ersten vier sind in den Einstellungen änderbar. | `shell/commands/mod.rs`, `crates/opencode-ui/src/keymap/mod.rs` | `archiv-kuerzel` |
| „Archivieren“ steht neben „Löschen“, Anpinnen nur im Menü. Menüs zeigen die Kürzel ihrer Einträge. Löschen kann Forks einschließen. | `features/session-menu/`, `apps/desktop/src/session/menu.rs` | Hand |
| Kürzel erscheinen als graue Schrift ohne Kästchen. | `crates/opencode-ui/src/keycap.rs` | `palette`, Bild ansehen |

### Eingabefeld

| Funktion | Code | Prüfung |
|---|---|---|
| Markdown-Listen laufen beim Zeilenumbruch weiter, ein leerer Punkt beendet sie. ⇥ und ⇧⇥ rücken ein und aus, Nummern zählen neu, ⌘Z nimmt alles in einem Schritt zurück. | `shell/view/composer/lists.rs` | `liste-einruecken`, `liste-ausruecken`, `liste-widerrufen` |
| Umbrochene Listenpunkte beginnen unter ihrem Text. | `view/composer/list_marks.rs` | Bild `liste-einruecken` ansehen |
| Das ✕ am Screenshot entfernt auch die zugehörigen Verweise im Eingabefeld. Nach dem Laden eines Entwurfs und beim Wiedereinfügen von Text werden eindeutige Bildverweise wieder zugeordnet. ⌘Z stellt Bild und Verweise zusammen wieder her. | `apps/desktop/src/session/composer/attachments/pasted.rs`, `undo.rs` | Hand |
| Modellwahl als eine Schaltfläche: Anbieterlogo, Kurzname, Denkstufe, Blitz bei Fast. | `shell/view/composer/toolbar.rs`, `crates/opencode-pickers/src/presets/view.rs` | `modellwahl` |

### Chat

| Funktion | Code | Prüfung |
|---|---|---|
| Unter Antworten: Kopieren, Fork bis zu dieser Antwort, Seitenchat (Plugin), Modell mit Denkstufe, Dauer, relatives Alter. | `apps/desktop/src/session/timeline/fork.rs`, `view/timeline/parts_ui.rs` | `antwort-knoepfe` |
| In langen Codeblöcken bleibt der Kopierknopf beim Scrollen oben rechts erreichbar, solange die Maus über dem Block steht. | `view/style/wrap.rs` | Hand |
| Nennt eine Antwort eine Datei nur beim Namen, wird sie über die Werkzeugaufrufe der Sitzung gefunden und verlinkt. Bei geprüften lokalen Dateien bietet das Rechtsklickmenü neben „Pfad kopieren“ auch „Datei kopieren“ an. | `apps/desktop/src/surfaces/files/tool_paths.rs`, `apps/desktop/src/surfaces/files/reply.rs`, `features/files/src/code_paths/` | Hand |
| Videos zeigen vor dem Abspielen ihr erstes Bild, den Abspielknopf und die Länge. Der App-Prozess dekodiert vor dem Klick kein Video: Das Bild entsteht in der abgeschotteten Browser-Engine, die über einen lokalen Mini-Server genau diese eine Datei lesen darf. | `apps/desktop/src/surfaces/files/poster/` | Hand |
| Videoplayer mit Verlauf statt schwebender Leiste: Abspielen, Ton, Zeit, Geschwindigkeit, Vollbild. | `view/video/` | Hand |
| Der Audioplayer zeigt ab dem ersten Moment Dateinamen, Fortschrittsbalken und Zeit. Größe und Schrift bleiben beim Starten und Pausieren gleich. Der Pfad steht im Tooltip des Abspielknopfs. Bei aktivierten „Medien in der Zeitleiste“ erkennt die App Pfade ohne Leerzeichen in einfachen Backticks. | `view/media/parse.rs`, `view/media/audio.rs` | Hand: MP3 oder WAV starten und pausieren, Positionen vergleichen |
| Bilder aus `inline-image`-Blöcken zeichnet das eigene Plugin. Ein Klick öffnet sie im Bildbetrachter der App, Esc schließt ihn. | `visuals.js` im Plugin | `bild-oeffnen`, `bild-schliessen` |
| Über Diagrammen und HTML-Vorschauen scrollt das Mausrad den Chat. Seitwärts oder mit ⇧, ⌘ oder ⌃ geht die Geste an die Vorschau. | `apps/desktop/src/plugin_host/native/embeds/view.rs` | Hand |

### Unterbau

| Funktion | Code | Prüfung |
|---|---|---|
| Lädt die eigenen Plugins aus `~/AI/System/opencode/modellwahl/plugin`, als wäre `--plugin-dir` angegeben. | `apps/desktop/src/plugin_host/runtime/sources.rs` | Hand |
| Ein Plugin darf 32 statt 16 Webansichten gleichzeitig halten. | `apps/desktop/src/plugin_host/native/embeds/machine.rs` | Hand |
| Deutsch für alle Texte, die OpenCode nur englisch mitbringt. Übersetzt OpenCode einen Text selbst, gilt dessen Fassung. Eigen bleiben die Altersangaben („3 Std.“). | `crates/opencode-i18n/locales/rune/de.json`, `fill/de.json` | Bilder ansehen |
| Testläufe können Gruppen und arbeitende Sitzungen vorgeben (`--sections`). | `shell/navigation/folds.rs` | alle |

## Festlegungen

- Kanal `stable`: Die App nutzt dieselben Sitzungen, Tabs und Einstellungen wie die offizielle App. Beide nicht gleichzeitig laufen lassen.
- Kennung `ai.opencode.desktop.nix`: schaltet den eingebauten Updater ab. Aktualisiert wird nur über dieses Repo.
- Das Repo ist öffentlich: keine persönlichen Angaben und keine echten Sitzungen in Code, Testdaten oder Commits.
- Signiert ist die Mac-App nur lokal (ad hoc). Sie ist für diesen Mac gedacht, nicht zum Weitergeben.
- Windows: Name `OpenCode Eigenbau`, Kennung `ai.opencode.desktop.eigenbau` und URL-Schema `opencode-eigenbau`. Die App hat damit ein eigenes Fenster in der Taskleiste und nimmt der offiziellen App `opencode://` nicht weg. Der eingebaute Updater schaltet sich ab, weil er nur von OpenCode signierte Programme aktualisiert. Wie auf dem Mac nutzt die App dieselben Sitzungen und Einstellungen wie die offizielle App.
- Die Windows-Fassung ist auf GitHub gebaut und dort nur bis zur Versionsabfrage gestartet. Im Fenster ausprobiert ist sie nicht.

## Windows

Die Windows-Fassung (x64) hängt als `opencode-eigenbau-windows-x64.zip` mit Prüfsumme an derselben Ausgabe wie die Mac-App.

Installieren oder aktualisieren, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/fwgag/opencode-eigenbau-public/main/scripts/install.ps1 | iex
```

Das Skript lädt die neueste Ausgabe, prüft die Prüfsumme, entpackt nach `%LOCALAPPDATA%\Programs\OpenCode Eigenbau` und legt einen Eintrag im Startmenü an. Die App vorher beenden. Eine bestimmte Ausgabe, auch eine Vorabversion: Skript herunterladen und mit `powershell -ExecutionPolicy Bypass -File install.ps1 -Release <ausgabe>` starten.

Von Hand: ZIP-Datei aus der Ausgabe laden, in einen eigenen Ordner entpacken und `opencode-desktop.exe` starten. Entfernen: Ordner und Startmenü-Eintrag löschen. In der Registrierung steht nichts.

Die App ist nicht signiert. Nach dem Laden über den Browser zeigt Windows beim ersten Start „Der Computer wurde durch Windows geschützt“. Dann „Weitere Informationen“ und „Trotzdem ausführen“ wählen, oder vor dem Entpacken in den Eigenschaften der ZIP-Datei „Zulassen“ ankreuzen. Mit dem Installationsskript entfällt die Meldung in der Regel. Ist unter Windows 11 „Smart App Control“ aktiv, startet die App nicht. Virenscanner können eine unsignierte App beim ersten Start länger prüfen.
