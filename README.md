# OpenCode Eigenbau

Baut OpenCode Desktop für den Mac aus dem offiziellen Quellcode und spielt dabei eigene kleine Änderungen ein. Das Ergebnis ist die App **OpenCode Eigenbau**. Die offizielle App bleibt daneben installiert und unverändert.

## Aufbau

- `patches/`: die eigenen Änderungen als Patch-Dateien, in Namensreihenfolge eingespielt.
- `.github/workflows/build.yml`: prüft täglich, ob es eine neue OpenCode-Version gibt, spielt die Patches ein, prüft und baut die Mac-App und legt sie als Release ab.
- `scripts/install.sh`: installiert die neueste gebaute App nach `/Applications`.

## Ablauf bei einer neuen OpenCode-Version

1. Der tägliche Lauf findet die neue Version.
2. Die Patches werden eingespielt und der Code wird auf Linux geprüft. Das ist günstig und fängt die meisten Fehler ab.
3. Erst danach wird die Mac-App gebaut und als Release `<version>-p<patchstand>` abgelegt.
4. Passt ein Patch nicht mehr, bricht der Lauf ab und legt ein Issue an. Die installierte App bleibt, wie sie ist.

Vor dem Anpassen eines Patches prüfen, ob OpenCode die Funktion inzwischen selbst mitbringt. Dann den Patch entfernen statt nachziehen.

## Von Hand

```sh
gh workflow run build.yml -f stage=check   # nur prüfen
gh workflow run build.yml                  # bauen und ablegen
scripts/install.sh                         # neueste Ausgabe installieren
```

## Festlegungen

- Kanal `stable`: Die App nutzt dieselben Sitzungen, Tabs und Einstellungen wie die offizielle App. Beide nicht gleichzeitig laufen lassen.
- Kennung `ai.opencode.desktop.nix`: schaltet den eingebauten Updater ab. Aktualisiert wird nur über dieses Repo.
- Signiert ist die App nur lokal (ad hoc). Sie ist für diesen Mac gedacht, nicht zum Weitergeben.

## Patches

| Patch | Zweck |
|---|---|
| `0001-tab-filter.patch` | Zwei Knöpfe rechts neben Automatisierungen: Projekte und Gruppen. Sie filtern die Tab-Leiste nach eigenem Projekt, nach OpenCode-Gruppe oder nach „Wartet auf dich“. Tabs außerhalb des Filters bleiben stehen und sind ausgegraut. Der Filter gilt bis zum Beenden der App. |
| `0002-own-projects.patch` | Eigene Projekte: selbst benannte Sammlungen von Sitzungen, unabhängig vom Arbeitsordner. Anlegen über das Suchfeld im Projekte-Menü, zuordnen per Rechtsklick auf Tab oder Sitzung unter „Projekt“. Gespeichert unter `navigation.ownProjects`. Ein Projekt ohne Sitzungen verschwindet. |
| `0003-forks-and-lists.patch` | Forks stehen direkt hinter ihrer Ursprungssitzung und tragen „↳“ vor dem Titel, in der Tab-Leiste und in der Sitzungsliste. Die Sitzungsliste zeigt eigene Projekte als Abschnitte. Die Startseite sortiert innerhalb eines Tages nach eigenem Projekt. |
| `0004-home-rows-menu-width.patch` | Die Startseite zeigt je Zeile das eigene Projekt vor dem Ordnernamen und „↳“ bei Forks. Das Projekte-Menü ist breiter. |
| `0005-side-filter-buttons.patch` | Die Knöpfe Projekte und Gruppen stehen auch in der Seitenleiste unter Automatisierungen. |
| `0006-own-plugin-dir.patch` | Lädt die eigenen Plugins aus `~/AI/Claude/opencode-modellwahl/plugin` bei jedem Start, so als wäre `--plugin-dir` angegeben. |
| `0007-sidebar-row-head.patch` | Sitzungsliste links: jede Zeile hat oben das Ordner-Kürzel und den Gruppennamen (sonst eigenes Projekt, sonst Ordner) mit Marken für Fork und Worktree, darunter den Titel mit dem Symbol des KI-Anbieters. Oben rechts steht der Status als Wort in seiner Farbe. Zeilen und Tabs ohne Handlungsbedarf (nicht wartend, ungelesen oder fehlgeschlagen) sind leicht ausgegraut. |
| `0008-pending-and-one-status-logic.patch` | Handlungsbedarf bleibt: Eine fertige Sitzung behält ihre Markierung auch nach dem Ansehen, bis du in ihr antwortest oder sie per Rechtsklick als gelesen markierst. Gespeichert unter `navigation.ownPending`. Tabs und Liste nutzen dieselbe Logik und dieselben Farben; „Wartet auf dich“ umfasst wartend, fertig und fehlgeschlagen. |
| `0009-titlebar-settings-usage.patch` | Mit Tabs oben stehen Einstellungen und Nutzung rechts neben Projekte und Gruppen. |
| `0010-provider-brand-ink.patch` | In der Sitzungsliste erscheint Anthropic in seiner Markenfarbe. |
| `0011-sidebar-footer-working-ink.patch` | Die Seitenleiste zeigt unten links das Einstellungsrad und drei Balken für die Nutzung. Das Plugin Modellwahl liefert die Übersicht beim Klick. „Arbeitet“ erscheint in gedecktem Braun. |
| `0012-session-family.patch` | Die Seitenleiste ordnet geladene Forks und Subsessions unter ihrer Stammsitzung ein. Jede Ebene rückt weiter ein. Untereinträge zeigen Titel und Status oder Alter in einer Zeile. Pins und Archiv behalten eigene Bereiche. |
| `0013-pin-context-menu.patch` | Anpinnen und Lösen bleiben im Kontextmenü. Beim Überfahren der Zeile erscheint kein Pin. |
| `0014-model-stack.patch` | Neben dem Titel einer Stammsitzung stehen bis zu drei Modelle aus den geladenen Antworten. Das zuletzt verwendete steht rechts vorn. Ohne geladene Antworten erscheint das gespeicherte Modell. |
| `0015-composer-model.patch` | Am Eingabefeld zeigt die Modellwahl das Anbieterlogo, den Kurznamen, die Denkstufe und bei Fast oder Ultrafast einen Blitz. |
| `0016-round-settings-gear.patch` | Rundes Zahnrad für beide Navigationsansichten. |
| `0017-sidebar-spacing.patch` | Sechs Punkte Abstand zwischen Status und Modelllogo. |
| `0018-clean-nesting.patch` | Kompakte Liste ohne Führungslinien. Ein kleines Verzweigungssymbol markiert Forks im Einzug. |
| `0019-session-control.patch` | Control in der geöffneten Sitzung auf dem Mac: A archiviert oder stellt wieder her, D öffnet die Löschbestätigung, M schaltet stumm oder wieder laut, P pinnt oder löst, F öffnet die Fork-Auswahl. Im Eingabefeld haben diese Kürzel Vorrang vor den macOS-Tasten für die Textbearbeitung. |
| `0020-family-badges.patch` | Ordnerkürzel und Kennzeichnungen „Sub“ und „Fork“ klappen vorhandene Untereinträge links auf und zu. Der rechte Rand bleibt für Status und Modelllogos frei. |
| `0021-one-model-trigger.patch` | Logo, Name, Denkstufe und Blitz öffnen als eine Schaltfläche die Modellwahl. |
| `0022-reply-actions.patch` | Unter Antworten stehen Kopieren, Fork bis einschließlich dieser Antwort, temporärer Seitenchat, Modell mit Denkstufe und Fast-Blitz, Dauer und relatives Alter. Der Seitenchat benötigt das Modellwahl-Plugin. |
| `0023-project-filter.patch` | Der Projektfilter zeigt erkannte Projekte und persönliche Zuordnungen getrennt an. |
| `0024-list-input.patch` | Ein Zeilenumbruch im Eingabefeld setzt Markdown-Listen fort. Ein leerer Eintrag beendet die Liste. |
| `0025-title-toggle.patch` | Der Pfeil zum Aufklappen steht direkt vor dem Sitzungstitel. |
| `0026-layout-and-modes.patch` | Der Seitenleistenknopf wechselt zwischen Liste und Tabs. Walk und Sleep rufen Befehle des lokalen Plugins auf. |

Einen Patch ändern: OpenCode-Quellcode der Zielversion auschecken, Patches einspielen, Code anpassen, `git diff` zurück nach `patches/` schreiben.
