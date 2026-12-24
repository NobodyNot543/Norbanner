# External widgets

[Español](WIDGETS.es.md)

An external widget is a folder with a program of yours. The program prints a
"card" (one line of JSON) and Norbanner draws it on the desktop in your theme,
your colour and your background. Any language that can print text will do:
PowerShell, Python, Rust, Node…

> An external widget runs with your permissions, like any other program. Only
> put in the folder the ones you trust.

## The first one, in two minutes

The example counts the day's glasses of water. Copy
[`widgets/example`](../widgets/example) to the widgets folder, from the root of
the repository:

```powershell
Copy-Item -Recurse widgets\example "$(New-Item -ItemType Directory -Force "$env:APPDATA\Norbanner\widgets")\water"
```

Then right-click the desktop → **Add widget** → **Water glasses**. *More
widgets…*, in that same menu, opens the folder.

*Edit desktop* offers them too, as extras over its toolbar. Settings → **Plugins
and external widgets** lists the ones there are, and can use another folder.

## What the folder holds

```
%APPDATA%\Norbanner\widgets\
└─ water\              the name is up to you
   ├─ widget.json      which program it is and what can be chosen
   └─ water.ps1        the program
```

### `widget.json`

| Field | What it is |
|---|---|
| `program` | **Required.** A file in the folder (`clock.exe`) or a program Windows finds by its name (`powershell.exe`, `python.exe`). |
| `name` | The name in the menu. The folder's, if missing. |
| `description` | What it does, in a few words. Settings shows it. |
| `args` | A list of arguments for the program. |
| `size` | Its size when added: `[width, height]`. It can be changed later. |
| `styles` | Ways to look: `[{"id": "quote", "name": "Quote", "size": [400, 200]}]`. The first is the initial one; `size` is optional. They show in the **Style** menu when there is more than one. |
| `options` | Things to turn on and off: `[{"id": "goal", "name": "Show the goal", "on": true}]`. They show in the **Show** menu; `on` says whether it starts on. |
| `stay` | `true` if the program stays open (see below). |

## What the program receives

Norbanner opens it in its own folder, without a window, with these environment
variables:

| Variable | Content |
|---|---|
| `NORBANNER_STYLE` | The `id` of the chosen style. |
| `NORBANNER_OPTIONS` | The `id`s of the options that are on, separated by commas; `none` if none is. |
| `NORBANNER_ACTION` | The `action` of what was clicked. Empty when it was opened because it was time. |

## What it prints: the card

A card is **a single line** of JSON in UTF-8 on standard output:

```json
{"again": 15, "rows": [{"text": "Hello", "size": "big"}, {"text": "world", "color": "soft"}]}
```

- `rows`: the rows, from top to bottom (32 at most).
- `again`: in how many minutes to open the program again. If missing, it only
  opens when something is clicked or when Norbanner starts.

The program can print several cards: each replaces the one before. So it can
show what it has saved first, and what it brings from the network later.

### Text rows

| Field | Values |
|---|---|
| `text` | The text. |
| `size` | `small`: one small line. `normal` (the default) and `big`: a paragraph. `huge`: one line as large as fits. The last three share the room the other rows leave, and shrink until they fit. |
| `color` | `normal` (the default), `soft` (dimmed), `accent` (the widget's colour) or `error`. |
| `center`, `bold` | `true` to centre it or make it bold. |
| `lang` | `ja`, `ko`, `zh` or `zh-Hans`, so that Chinese characters are drawn the way that language does. |

### List rows

A row with `on`, `detail` or `action` is an item of a list:

```json
{"text": "Headphones", "on": true, "detail": "85 %", "action": "connect:1"}
```

- `on`: a dot before it, lit or not.
- `detail`: a text on the right.
- `action`: what the program receives when the row is clicked.

### Buttons

```json
{"buttons": [{"text": "Later", "action": "later"}, {"text": "Done", "action": "done", "main": true}]}
```

`main` fills the button with the widget's colour.

If not everything fits, the last items of the list are left out; the buttons
under it stay. Put what matters first.

## When it opens and closes

- **When something is clicked**, the program is opened again with
  `NORBANNER_ACTION`, and the card it prints replaces the one there was. Until
  it ends, that widget takes no more clicks.
- **With the desktop covered** on every screen (a game, a maximised window)
  nothing is opened. What is due opens when the desktop shows again.
- **It has a minute** to end, unless it has `stay`. Then it is closed.
- **If it fails**, the widget says why and tries again in 10 minutes.
- **With Norbanner**, its programs close too, and whatever they opened.
- In **Maximum performance**, `again` is never under 5 minutes.

### Programs that stay open (`"stay": true`)

For what changes without saying when, like a device that connects. The program
prints a card each time something changes. Keep in mind that:

- It is closed without notice once the desktop has been covered for 30 seconds,
  and opened again when it shows. Save what matters as soon as it changes.
- Clicks go to **another** copy of the program, opened just for them.
- Wait for the system's notices; do not ask in a loop. While it waits, it
  should use no CPU.
- Flush the output after each card, or it will not arrive until the end.
- Norbanner reads 5 cards per second at most.

## Keeping it light

At rest, an external widget costs Norbanner nothing. What costs is your
program:

- Ask for `again` as late as you can. If something changes at midnight, work
  out the minutes left.
- A small `.exe` takes about 20 ms of CPU to open. PowerShell and Python take
  quite a bit more: for something every minute, an `.exe` is better.
- If you use the network, save the answer and show it before asking again.

## Trying it without Norbanner

From the widget's folder:

```powershell
$env:NORBANNER_OPTIONS = 'goal'; $env:NORBANNER_ACTION = 'more'; powershell -NoProfile -ExecutionPolicy Bypass -File water.ps1
```

One line of JSON should come out. On the desktop, right-clicking the widget
has **Refresh**, which reads `widget.json` again and opens the program once
more, and **Open its folder**.

| If you see… | Check… |
|---|---|
| The widget is not in the menu | That `widget.json` is in its folder and is valid JSON. |
| `The program ended without printing a card` | That the program prints something when `NORBANNER_ACTION` is empty. |
| `expected value at line 1` | That it only prints cards; messages go to the error output. |
| `EOF while parsing` | That the card is on a single line. |
| Odd accents or `invalid unicode` | That it prints UTF-8. |
