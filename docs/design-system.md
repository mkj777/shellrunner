# Design-System

wmux sieht aus wie ein dunkles macOS-Fenster mit Windows-Fenstersteuerung: ruhige Grautöne,
eine Akzentfarbe, feine 1-px-Linien statt Kästen. Alles Sichtbare baut auf drei Dateien auf:

| Datei | Inhalt |
| --- | --- |
| `src/styles/tokens.css` | Tokens: Farben, Abstände, Radien, Schrift, Maße, Tiefe, Bewegung, Ebenen |
| `src/styles/components.css` | Wiederverwendbare Bausteine |
| `src/styles.css` | Layout der App, nur mit Tokens und Bausteinen |

Neue Werte kommen zuerst als Token dazu. Im Layout stehen keine festen Farben.

## Grundsätze

- **Flach:** Bereiche werden durch 1-px-Linien getrennt, nicht durch Abstände oder Karten.
  Karten gibt es nur für die Limits in der Seitenleiste.
- **Eine Akzentfarbe:** Blau für Auswahl, Fokus und eingeschaltete Schalter. Grün, Gelb und Rot
  für Limits, Rot zusätzlich für die Zahl wartender Terminals, Orange nur für „Claude arbeitet“.
- **Fenster:** 12 px Radius, 1 px Rand. Maximiert ohne Rundung und Rand.
- **Icons:** nur [Lucide](https://lucide.dev) über `src/icons.ts`. Strichstärke wird in echten
  Pixeln angegeben, damit kleine Icons scharf bleiben. Keine selbst gezeichneten Icons.

## Tokens

### Farben

| Token | Wert | Verwendung |
| --- | --- | --- |
| `--color-bg-canvas` | `#1e1e1e` | Terminal, Hauptfläche |
| `--color-bg-sidebar` | `#232325` | Seitenleiste, aktiver Tab, Browserleiste |
| `--color-bg-raised` | `#2b2b2e` | Karten |
| `--color-bg-overlay` | `#2c2c2f` | Menüs, Dialoge |
| `--color-bg-input` | `#1b1b1d` | Eingabefelder |
| `--color-bg-hover` | `#2e2e31` | Hover in Listen und auf Knöpfen |
| `--color-bg-selected` | `#353538` | Aktiver Workspace, Menüpunkt unter dem Zeiger |
| `--color-border-subtle` | `#333336` | Linien zwischen Leisten |
| `--color-border-overlay` | `#424246` | Rand und Trenner in Menüs und Dialogen |
| `--color-divider` | `rgba(255,255,255,.1)` | Linie zwischen geteilten Bereichen |
| `--color-text` | `#e6e6e8` | Text |
| `--color-text-secondary` | `#b9b9be` | Icons in Ruhe |
| `--color-text-muted` | `#8e8e93` | Pfade, Zeiten, inaktive Tabs |
| `--color-text-faint` | `#5a5a5f` | Deaktiviert, Tastenkürzel im Menü |
| `--color-accent` | `#3d8bfd` | Auswahl, Fokus, ungelesen |
| `--color-success` / `-warning` / `-danger` | `#3fb950` / `#f0b232` / `#f0605a` | Limits unter 50 %, 50–84 %, ab 85 %; danger auch für Schließen im Menü |
| `--color-claude` | `#d97757` | Claude arbeitet (✳, pulsierender Punkt) |

### Abstände, Radien, Schrift, Maße

- **Abstände:** 2-px-Raster, `--space-1` (2 px) bis `--space-8` (20 px).
- **Radien:** `--radius-xs` 4 px (Zähler, Kürzel), `-sm` 6 px (Knöpfe, Eingaben, Menüpunkte),
  `-md` 8 px (Listeneinträge, Menüs), `-lg` 10 px (Karten), `-window` 12 px.
- **Schrift:** `--font-ui` Segoe UI Variable, `--font-mono` Cascadia Mono.
  Größen von `--text-2xs` (10,5 px) bis `--text-xl` (15 px), Grundgröße `--text-md` 13 px.
- **Maße:** Titelleiste 36 px, Tab-Leiste 30 px, Icon-Knopf 28 px bzw. 24 px klein, Menüpunkt 28 px.
- **Tiefe:** nur `--shadow-overlay`, für Menüs und Dialoge.
- **Bewegung:** `--duration-fast` 120 ms (Menü, Abdunkeln), `--duration-base` 200 ms.

## Bausteine

| Klasse | Zweck |
| --- | --- |
| `.ib`, `.ib.sm`, `.ib.narrow` | Icon-Knopf ohne Hintergrund, Hover hellt auf |
| `.btn`, `.btn.primary` | Textknopf in Dialogen; primary = Akzentfarbe, höchstens einer pro Dialog |
| `.dialog-actions` | Knopfleiste rechts unten im Dialog |
| `.xb` | Kleiner Schließen-Knopf in Listen und Tabs |
| `.input` | Eingabefeld, Fokus mit Akzentrand |
| `.kbd` | Tastenkürzel |
| `.badge.danger` | Rote Zahl am Workspace: so viele Terminals sind fertig oder brauchen eine Antwort |
| `.count` | Kleine Zahl im Text (Anzahl Bereiche im Tab) |
| `.dot` + `green`/`amber`/`red`/`grey`/`unread`/`busy` | Statuspunkt |
| `.card` | Karte, nur für Limits |
| `.menu`, `.menu-item`, `.menu-sep` | Kontextmenü, siehe unten |
| `.overlay`, `.dialog`, `.dialog-head` | Abgedunkelter Hintergrund mit Dialog und Kopfzeile mit Schließen |
| `.section-title` | Abschnittsüberschrift im Dialog, Großbuchstaben, gedämpft |
| `.field` | Zeile aus Beschriftung links und Bedienelement rechts |
| `.select-trigger` | Auswahl: Knopf mit Wert und Chevron; die Liste ist das Kontextmenü mit Häkchen am gewählten Wert. Kein natives `<select>`. |
| `.toggle` | Schalter (Checkbox), an = Akzentfarbe |
| `.input-group` | Eingabe mit angesetztem Knopf in einem Rahmen, z. B. Pfad und „Ordner wählen“ |
| `.tooltip` | Tooltip im Stil der Menüs. Elemente bekommen einfach ein `title`; `src/tooltip.ts` zeigt es nach 450 ms unter dem Element (über eingebetteten Browsern darüber). Keine nativen Tooltips. |
| `.update-bar` | Hinweis auf ein Update unten in der Seitenleiste, mit `.btn.primary.sm` |

### Kontextmenü

`openMenu(items, { x, y })` aus `src/menu.ts`. Ein Eintrag hat Text, optional ein
Lucide-Icon (15 px), einen Hinweis rechts (Tastenkürzel), `enabled` und `danger`.
`"-"` ist ein Trenner. Das Menü bleibt im Fenster, geht per Pfeiltasten, Enter und Esc
und schließt bei Klick daneben oder wenn das Fenster den Fokus verliert.

Reihenfolge der Einträge: Bearbeiten (Umbenennen, Kopieren …) → Anordnen (Teilen, Browser)
→ Schließen. Zerstörende Einträge stehen unten und sind `danger`.

Eingebettete Browser sind native Fenster über dem HTML. Solange ein Menü offen ist,
werden die Browser ausgeblendet, die es überdeckt.
