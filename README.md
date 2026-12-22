# OpenCode Eigenbau

Baut OpenCode Desktop für den Mac und auf Wunsch für Windows aus dem offiziellen Quellcode und spielt dabei eigene kleine Änderungen ein. Das Ergebnis ist die App **OpenCode Eigenbau**. Die offizielle App bleibt daneben installiert und unverändert.

## Aufbau

- `patches/`: die eigenen Änderungen als Patch-Dateien, in Namensreihenfolge eingespielt.
- `.github/workflows/build.yml`: prüft täglich, ob es eine neue OpenCode-Version gibt, spielt die Patches ein, prüft und baut die Mac-App und legt sie als Release ab. Die Windows-App baut er im täglichen Lauf mit und von Hand über die Stufen `windows` und `all`.
- `scripts/install.sh`: installiert die neueste gebaute App nach `/Applications`.
- `scripts/install.ps1`: installiert die neueste gebaute Windows-App für den angemeldeten Benutzer.
- `scripts/publish.sh`: hängt die gebauten Dateien an die Ausgabe, ohne die Dateien der anderen Plattform zu entfernen.

## Ablauf bei einer neuen OpenCode-Version

1. Der tägliche Lauf findet die neue Version.
2. Die Patches werden eingespielt und der Code wird auf Linux geprüft. Das ist günstig und fängt die meisten Fehler ab.
3. Erst danach werden die Mac-App und die Windows-App gebaut und als Release `<version>-p<patchstand>` abgelegt. Beide Bauten laufen unabhängig: scheitert einer, legt der andere seine Datei trotzdem ab.
4. Passt ein Patch nicht mehr oder bricht ein Bau ab, legt der Lauf ein Issue an. Die installierte App bleibt, wie sie ist. Fehlt danach nur die Windows-Datei, lässt sie sich mit `stage=windows` nachbauen. Der tägliche Lauf holt sie nicht von selbst nach, solange die Ausgabe besteht.

Vor dem Anpassen eines Patches prüfen, ob OpenCode die Funktion inzwischen selbst mitbringt. Dann den Patch entfernen statt nachziehen.

## Von Hand

```sh
gh workflow run build.yml -f stage=check   # nur prüfen
gh workflow run build.yml                  # Mac-App bauen und ablegen
gh workflow run build.yml -f stage=windows # nur die Windows-App bauen und an die Ausgabe hängen
gh workflow run build.yml -f stage=all     # prüfen, Mac- und Windows-App bauen
scripts/install.sh                         # neueste Ausgabe installieren
```

Ein Lauf auf einem anderen Zweig als `main` legt eine Vorabversion mit dem Zweignamen am Ende ab, zum Beispiel `v2.6.6-p8a34703-windows`. Die Ausgaben von `main` bleiben dabei unberührt.

## Windows

Die Windows-Fassung (x64) hängt als `opencode-eigenbau-windows-x64.zip` mit Prüfsumme an derselben Ausgabe wie die Mac-App.

Installieren oder aktualisieren, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/fwgag/opencode-eigenbau-public/main/scripts/install.ps1 | iex
```

Das Skript lädt die neueste Ausgabe, prüft die Prüfsumme, entpackt nach `%LOCALAPPDATA%\Programs\OpenCode Eigenbau` und legt einen Eintrag im Startmenü an. Die App vorher beenden. Eine bestimmte Ausgabe, auch eine Vorabversion: Skript herunterladen und mit `powershell -ExecutionPolicy Bypass -File install.ps1 -Release <ausgabe>` starten.

Von Hand: ZIP-Datei aus der Ausgabe laden, in einen eigenen Ordner entpacken und `opencode-desktop.exe` starten. Entfernen: Ordner und Startmenü-Eintrag löschen. In der Registrierung steht nichts.

Die App ist nicht signiert. Nach dem Laden über den Browser zeigt Windows beim ersten Start „Der Computer wurde durch Windows geschützt“. Dann „Weitere Informationen“ und „Trotzdem ausführen“ wählen, oder vor dem Entpacken in den Eigenschaften der ZIP-Datei „Zulassen“ ankreuzen. Mit dem Installationsskript entfällt die Meldung in der Regel. Ist unter Windows 11 „Smart App Control“ aktiv, startet die App nicht. Virenscanner können eine unsignierte App beim ersten Start länger prüfen.

## Festlegungen

- Kanal `stable`: Die App nutzt dieselben Sitzungen, Tabs und Einstellungen wie die offizielle App. Beide nicht gleichzeitig laufen lassen.
- Kennung `ai.opencode.desktop.nix`: schaltet den eingebauten Updater ab. Aktualisiert wird nur über dieses Repo.
- Signiert ist die Mac-App nur lokal (ad hoc). Sie ist für diesen Mac gedacht, nicht zum Weitergeben.
- Windows: Name `OpenCode Eigenbau`, Kennung `ai.opencode.desktop.eigenbau` und URL-Schema `opencode-eigenbau`. Die App hat damit ein eigenes Fenster in der Taskleiste und nimmt der offiziellen App `opencode://` nicht weg. Der eingebaute Updater schaltet sich ab, weil er nur von OpenCode signierte Programme aktualisiert. Wie auf dem Mac nutzt die App dieselben Sitzungen und Einstellungen wie die offizielle App.
- Die Windows-Fassung ist auf GitHub gebaut und dort nur bis zur Versionsabfrage gestartet. Im Fenster ausprobiert ist sie nicht.

## Patches

| Patch | Zweck |
|---|---|
| `0001-tab-filter.patch` | Zwei Knöpfe rechts neben Automatisierungen: Projekte und Gruppen. Sie filtern die Tab-Leiste nach eigenem Projekt, nach OpenCode-Gruppe oder nach „Wartet auf dich“. Tabs außerhalb des Filters bleiben stehen und sind ausgegraut. Der Filter gilt bis zum Beenden der App. |
| `0002-own-projects.patch` | Eigene Projekte: selbst benannte Sammlungen von Sitzungen, unabhängig vom Arbeitsordner. Anlegen über das Suchfeld im Projekte-Menü, zuordnen per Rechtsklick auf Tab oder Sitzung unter „Projekt“. Gespeichert unter `navigation.ownProjects`. Ein Projekt ohne Sitzungen verschwindet. |
| `0003-forks-and-lists.patch` | Forks stehen direkt hinter ihrer Ursprungssitzung und tragen „↳“ vor dem Titel, in der Tab-Leiste und in der Sitzungsliste. Die Sitzungsliste zeigt eigene Projekte als Abschnitte. Die Startseite sortiert innerhalb eines Tages nach eigenem Projekt. |
| `0004-home-rows-menu-width.patch` | Die Startseite zeigt je Zeile das eigene Projekt vor dem Ordnernamen und „↳“ bei Forks. Das Projekte-Menü ist breiter. |
| `0005-side-filter-buttons.patch` | Die Knöpfe Projekte und Gruppen stehen auch in der Seitenleiste unter Automatisierungen. |
| `0006-own-plugin-dir.patch` | Lädt die eigenen Plugins aus `~/AI/System/opencode/modellwahl/plugin` bei jedem Start, so als wäre `--plugin-dir` angegeben. |
| `0007-sidebar-row-head.patch` | Sitzungsliste links: jede Zeile hat oben das Ordner-Kürzel und den Gruppennamen (sonst eigenes Projekt, sonst Ordner) mit Marken für Fork und Worktree, darunter den Titel mit dem Symbol des KI-Anbieters. Oben rechts steht der Status als Wort in seiner Farbe. Zeilen und Tabs ohne Handlungsbedarf (nicht wartend, ungelesen oder fehlgeschlagen) sind leicht ausgegraut. |
| `0008-pending-and-one-status-logic.patch` | Handlungsbedarf bleibt: Eine fertige Sitzung behält ihre Markierung auch nach dem Ansehen, bis du in ihr antwortest oder sie per Rechtsklick als gelesen markierst. Gespeichert unter `navigation.ownPending`. Tabs und Liste nutzen dieselbe Logik und dieselben Farben; „Wartet auf dich“ umfasst wartend, fertig und fehlgeschlagen. |
| `0009-titlebar-settings-usage.patch` | Mit Tabs oben stehen Einstellungen und Nutzung rechts neben Projekte und Gruppen. |
| `0011-sidebar-footer-working-ink.patch` | Die Seitenleiste zeigt unten links das Einstellungsrad und drei Balken für die Nutzung. Das Plugin Modellwahl liefert die Übersicht beim Klick. „Arbeitet“ erscheint in gedecktem Braun. |
| `0012-session-family.patch` | Die Seitenleiste ordnet geladene Forks und Subsessions unter ihrer Stammsitzung ein. Jede Ebene rückt weiter ein. Untereinträge zeigen Titel und Status oder Alter in einer Zeile. Pins und Archiv behalten eigene Bereiche. |
| `0013-pin-context-menu.patch` | Anpinnen und Lösen bleiben im Kontextmenü. Beim Überfahren der Zeile erscheint kein Pin. |
| `0014-model-stack.patch` | Neben dem Titel einer Stammsitzung stehen bis zu drei Modelle aus den geladenen Antworten. Das zuletzt verwendete steht rechts vorn. Ohne geladene Antworten erscheint das gespeicherte Modell. |
| `0015-composer-model.patch` | Am Eingabefeld zeigt die Modellwahl das Anbieterlogo, den Kurznamen, die Denkstufe und bei Fast oder Ultrafast einen Blitz. |
| `0016-round-settings-gear.patch` | Rundes Zahnrad für beide Navigationsansichten. |
| `0019-session-control.patch` | Control in der geöffneten Sitzung auf dem Mac: A archiviert oder stellt wieder her, D öffnet die Löschbestätigung, M schaltet stumm oder wieder laut, P pinnt oder löst, F öffnet die Fork-Auswahl. Im Eingabefeld haben diese Kürzel Vorrang vor den macOS-Tasten für die Textbearbeitung. |
| `0021-one-model-trigger.patch` | Logo, Name, Denkstufe und Blitz öffnen als eine Schaltfläche die Modellwahl. |
| `0022-reply-actions.patch` | Unter Antworten stehen Kopieren, Fork bis einschließlich dieser Antwort, temporärer Seitenchat, Modell mit Denkstufe und Fast-Blitz, Dauer und relatives Alter. Der Seitenchat benötigt das Modellwahl-Plugin. |
| `0023-project-filter.patch` | Der Projektfilter zeigt erkannte Projekte und persönliche Zuordnungen getrennt an. |
| `0024-list-input.patch` | Ein Zeilenumbruch im Eingabefeld setzt Markdown-Listen fort. Ein leerer Eintrag beendet die Liste. |
| `0026-layout-and-modes.patch` | Der Seitenleistenknopf wechselt zwischen Liste und Tabs. Walk und Sleep rufen Befehle des lokalen Plugins auf. |
| `0031-row-age.patch` | Jede Zeile der Sitzungsliste zeigt als Alter ihre eigene letzte Aktivität. Die Reihenfolge der Liste bleibt unverändert. |
| `0032-plain-shortcuts.patch` | Tastenkürzel erscheinen überall als gedämpfte graue Schrift ohne Kästchen. Rechtsklick-Menüs zeigen die Kürzel ihrer Einträge aus der aktuellen Tastenzuordnung. |
| `0033-session-keys.patch` | ⌘↑ und ⌘↓ wechseln in der Reihenfolge der Sitzungsliste zwischen Sessions mit Eingabefeld. Unteragenten werden übersprungen, Forks zählen nur bei ausgeklappter Gruppe. |
| `0034-plugin-code-blocks.patch` | Ein Plugin darf 32 statt 16 Webansichten gleichzeitig halten. |
| `0035-done-green.patch` | Der Status „Fertig“ erscheint grün wie abgeschlossene Schritte im Chat. Eingerückte Zeilen zeigen ihren Status nur als Symbol. |
| `0036-active-child-rows.patch` | Unteragenten und Forks, die arbeiten oder warten, stehen immer unter ihrer Hauptsession, höchstens drei einzeln, wartende zuerst. Der Rest steckt in der Sammelzeile. |
| `0037-title-levels.patch` | Arbeitende Sessions erscheinen in Sitzungsliste und Tabs heller als ruhende und dunkler als wartende. |
| `0038-one-line-row.patch` | Die Sitzungszeile hat eine Zeile: Titel, Modelllogo, rechts Status oder Alter. Das Projektkürzel steht nur in der ungegliederten Liste. Sammelzeilen sind kleiner und dunkler. |
| `0039-section-heads.patch` | Sections in der Sitzungsliste: kleine graue Überschrift mit dünnem Pfeil und „+“ für eine neue Session in der Section, „Ohne Section“ am Ende, Einklappzustand bleibt über Neustarts. |
| `0040-section-drag.patch` | Sessions lassen sich in der Sitzungsliste zwischen Sections ziehen und innerhalb einer Section umordnen. Forks und Unteragenten wandern mit. |
| `0041-chart-scroll.patch` | Vertikales Scrollen über einem Diagramm bewegt den Chat. Horizontale Gesten und Zoom mit Modifikatortaste bleiben beim Diagramm. |
| `0042-row-room.patch` | Die Sitzungszeile gibt dem Titel mehr Platz: kein leerer Abstand neben dem freien Raum, schmalerer Platz für den Statuspunkt. Testläufe können arbeitende Sessions per Startparameter setzen. |
| `0043-status-mark-only.patch` | Auch Hauptzeilen zeigen den Status nur als Symbol, das Wort steht im Hilfetext. Symbol und Alter enden an derselben Kante, auch bei angepinnten Zeilen. |
| `0044-archive-and-keys.patch` | „Archivieren“ steht im Menü der Session neben „Löschen“ und zeigt den Hinweis mit „Rückgängig“. Archivieren, Löschen, Stummschalten und Anheften haben auf dem Mac eigene, änderbare Kürzel (⌃A, ⌃D, ⌃M, ⌃P), die im Menü stehen und das Tippen nicht stören. |
| `0045-list-tab.patch` | Im Eingabefeld rückt ⇥ den Listenpunkt am Cursor eine Ebene ein und ⇧⇥ wieder aus. Andere Zeilen, Codeblöcke und der Shell-Modus behalten ⇥ für den Fokus. |
| `0046-german-texts.patch` | Deutsche Fassung für alle Texte, die OpenCode nur englisch mitbringt. Bringt OpenCode einen Text selbst auf Deutsch mit, gilt dessen Fassung. Eigen bleiben die Altersangaben („3 Std.“). |
| `0047-logo-once.patch` | Der Logo-Stapel neben dem Titel zeigt jedes Anbieterlogo höchstens einmal. |
| `0048-list-wrap-indent.patch` | Bricht ein Listenpunkt im Eingabefeld um, beginnen die Folgezeilen unter seinem Text. |
| `0049-family-rows.patch` | Forks und Unteragenten einer Session stehen je hinter einer eigenen Sammelzeile mit Anzahl und Status. Beide sind anfangs eingeklappt, nur die offene Session bleibt einzeln sichtbar. |
| `0050-fold-keys.patch` | ⌘→ klappt die Unterzeilen der aktuellen Session auf, ⌘← klappt sie ein. Auf einer fokussierten Überschrift gilt das für deren Abschnitt. Beide Kürzel sind änderbar. |
| `0051-list-renumber.patch` | ⇥ und ⇧⇥ zählen nummerierte Listen neu: Der verschobene Punkt bekommt die nächste Nummer seiner neuen Ebene, die Geschwister danach rücken lückenlos nach. ⌘Z stellt alles in einem Schritt wieder her. |
| `0052-family-tree.patch` | Löst die Sammelzeile „N Forks“ aus `0049` ab: Eine eingeklappte Session zeigt keine Unterzeilen und übernimmt den dringendsten Status ihrer Forks und Unteragenten. Aufgeklappt stehen die Forks direkt darunter, zuletzt eine Zeile „N Unteragenten“. Eine geöffnete Session klappt die Zeilen über sich auf. Statusmarken der Seitenleiste sind Quadrate. |
| `0053-tool-file-links.patch` | Nennt eine Antwort eine Datei nur beim Namen und liegt sie nicht im Sitzungsordner, wird sie über die Pfade aus den Werkzeugaufrufen der Sitzung gefunden und zum Dateilink. Das Dateimenü am Link bekommt „Pfad kopieren“. |
| `0054-reply-video-player.patch` | Der Videoplayer im Chat bekommt eine neue Bedienung: statt der schwebenden Leiste ein weicher Verlauf am unteren Rand, darüber eine dünne Zeitleiste und eine Zeile mit Abspielen, Ton, Zeit, Geschwindigkeit und Vollbild. Die Knöpfe für 15 Sekunden vor und zurück entfallen. |
| `0055-embed-scroll.patch` | Verallgemeinert `0041`: Über jedem Embed, das ein Codeblock im Chat zeichnet (Diagramm, Bild, HTML-Vorschau), scrollt das Mausrad den Chat. Seitwärts oder mit ⇧, ⌘ oder ⌃ geht die Geste an das Embed. |
| `0056-reply-video-poster.patch` | Videos im Chat zeigen vor dem Abspielen ihr erstes Bild, den runden Abspielknopf und die Länge, auch der Videolink im Fließtext wird zur Kachel. Die Upstream-Regel bleibt: Der App-Prozess dekodiert vor dem Klick kein Video. Das Bild entsteht in der abgeschotteten Browser-Engine, in einem unsichtbaren privaten Tab. Ihm gibt ein lokaler Mini-Server (nur `127.0.0.1`, Zufalls-Token je Datei, nur lesend, endet mit dem Tab) genau diese eine Datei, geprüft wie beim Klick. Zurück kommt ein kleines JPEG mit Format und Länge. Höchstens zwei Tabs gleichzeitig, Zeitlimit 20 s, Ergebnisse bleiben je Datei im Speicher. |

Die früheren Patches 0010, 0017, 0018, 0020 und 0025 änderten nur die Sitzungszeile. Seit der Umstellung auf OpenCode v2.6.6 steckt ihr Endstand in `0007-sidebar-row-head.patch`. Patch 0029 (Codeblöcke jeder Sprache an Plugins geben) entfällt seit v2.6.7, weil OpenCode das selbst kann.

Einen Patch ändern: OpenCode-Quellcode der Zielversion auschecken, Patches einspielen, Code anpassen, `git diff` zurück nach `patches/` schreiben.
