# cubbyhole

**Desktop widgets from one small file of code, on Windows and Linux.** Save the file and the widget changes. There is no web browser inside, and a widget has to ask before it reads anything.

[![test](https://github.com/theparkoursim-wq/cubbyhole/actions/workflows/test.yml/badge.svg)](https://github.com/theparkoursim-wq/cubbyhole/actions/workflows/test.yml) · [Español](#español)

![A pegboard with ten widgets: a red clock, a call counter, a world clock for offices, computer meters, the weather, a calendar, notes, stars of a project, network traffic and a break timer. Two cards from the program itself sit beside them: one asks whether Weather may connect to api.open-meteo.com, the other says that Clock has a mistake on line 2](docs/shelf.png)

*The ten widgets that come with it, and two cards from the program, with invented readings.*

**[Download for Windows or Linux](https://github.com/theparkoursim-wq/cubbyhole/releases/latest)**

## A whole widget

```rust
//! needs: memory
//! every: 2s

fn draw() {
    let m = memory();
    column(#{fill: "#c3cbc8", round: 10, pad: 14, gap: 6}, [
        text("MEMORY", #{label: true, weight: 700, size: 20}),
        bar(m.percent, #{width: 180, height: 9, color: "#d8412f"}),
        text(fixed(m.used, 1) + " of " + fixed(m.total, 0) + " GB"),
    ])
}
```

Save it as `Memory.widget` in the `cubbyhole` folder of your home. It appears within a second. If the code has a mistake, the widget says which line.

## Start

Unzip it and open `cubbyhole`. The first time, it puts a clock, a calendar and a computer meter on your desktop. Drag a widget to move it. Right-click it to edit its code, put it away or close the program.

```
cubbyhole add              the widgets that come with it
cubbyhole add Weather      take one of them
cubbyhole new Mine         start a widget of your own
cubbyhole check a.widget   what it needs, and any mistake
cubbyhole show Mine        bring back one that you put away
```

`cubbyhole help` has the rest. Set `CUBBYHOLE_EDITOR` to open the code in your editor, and `CUBBYHOLE_HOME` to keep the widgets in another folder. It never starts with your computer unless you set that up yourself.

## It asks first

A widget says what it needs in its first lines. You see that list in plain words before it runs, and anything not on the list is refused.

| The file says | You are asked if it may |
|---|---|
| `cpu` `memory` `disk` `battery` `network` | see that reading |
| `web api.github.com` | connect to that site, over https, and no other |
| `file ~/notes.txt` | read that one file |
| `run git status -s` | run exactly that command |

If the list changes later, it asks again. The code cannot open other files or load more code. A widget that works or draws for too long is stopped, and so is one that grows too big.

Two things to know. A widget allowed both a file and a site could send one to the other, so look twice when it asks for both. And a command can do whatever that command does, so read it before you allow it.

## The language

Widgets are written in [Rhai](https://rhai.rs), a small language that looks like Rust and JavaScript.

| Part | |
|---|---|
| `row` `column` `stack` | hold other parts, side by side, one below another, or one over another |
| `text` | words or numbers |
| `bar(percent)` `ring(percent)` | how much, from 0 to 100 |
| `line(list)` | a chart of numbers |
| `space()` | pushes the others apart |

**Looks**, for any part: `fill` `color` `track` `border` `round` `thick` `pad` `gap` `width` `height` `most` `grow` `align` `across`, and for text `size` `weight` `bold` `label` `wrap`. A name that does not exist is an error that lists the ones that do.

| Reading | What you get |
|---|---|
| `time()` `time("Asia/Manila")` | `hour` `minute` `second` `day` `month` `year` `weekday` (Monday is 0) `weekday_name` `month_name` `days_in_month` `offset` `unix` |
| `cpu()` | a number from 0 to 100 |
| `memory()` | `used` `total` in GB, `percent` used |
| `disk()` | `free` `total` in GB, `percent` free |
| `battery()` | `percent` `charging`, or nothing when there is no battery |
| `network()` | `down` `up` in bytes a second |
| `file(path)` | the text |
| `run(command, seconds)` | what it printed, asked again after that time |
| `web(address, minutes)` | the answer, already taken apart when it is JSON |

The last two give nothing, `()`, until the first answer arrives. `fixed(3.14159, 2)` writes 3.14, and `two(7)` writes 07.

**Clicks:** give a part `click: "name"` and write `fn click(name)`. What you keep in `this` is still there after a restart. [Tally](gallery/Tally.widget) does all of it in 24 lines.

## What we checked

- **The same file gives the same picture.** Every test run draws the ten widgets on Windows and on Linux and compares them with the pictures here, point by point.
- **It costs little.** On a laptop with an i7-13620H, six widgets used between 0.1% and 1.1% of one core and about 24 MB of memory, in runs of 20 seconds. It repaints a widget only when its picture changes.
- **The limits hold.** Tests ask for a file, a site and a command that were not agreed, try to leave by another way, loop forever and draw something enormous.
- **The windows work.** Every test run opens the real program on Windows and on an X11 screen in Linux. It allows a widget, clicks, drags one, makes a mistake, puts one away and closes from the menu.

![A Linux desktop with six widgets in the top right corner. Two of them are still asking for permission](docs/linux.png)

*The real program on the Linux screen of a test run.*

**Seen once in those tests:** picom, which draws see-through windows on Linux, left a strip of one widget unpainted until it was restarted. The widget's own window was complete.

**Not tried yet:** Wayland (it needs XWayland), an X11 desktop without a compositor (corners may be black), screens scaled above 100% or several at once, typing the commands in a Windows terminal, and months of use. It does not run on macOS.

## Others worth a look

[Rainmeter](https://www.rainmeter.net) has thousands of skins and is Windows only. [eww](https://github.com/elkowar/eww) is the favourite on Linux. [Deskulpt](https://github.com/CSCI-SHU-410-SE-Project/Deskulpt) runs React widgets on Windows, macOS and Linux. [widgine](https://github.com/rom5n/widgine) is a fine one in Rust for Windows 11. Pick cubbyhole if you want one file, both systems, no browser and a question first.

## Build it

```
cargo build --release
cargo test
```

The type is [Big Shoulders](https://github.com/xotypeco/big_shoulders) and [Atkinson Hyperlegible Next](https://github.com/googlefonts/atkinson-hyperlegible-next), both under the Open Font License. The code is under the [MIT License](LICENSE).

## Español

**Widgets de escritorio hechos con un solo archivo de código, en Windows y Linux.** Guarda el archivo y el widget cambia al instante. No lleva un navegador adentro, y cada widget tiene que pedir permiso antes de leer algo.

1. [Descárgalo](https://github.com/theparkoursim-wq/cubbyhole/releases/latest), descomprímelo y abre `cubbyhole`.
2. Arrastra un widget para moverlo. Con clic derecho editas su código, lo guardas o cierras el programa.
3. `cubbyhole add` muestra los diez que trae, y `cubbyhole new Mio` empieza uno tuyo.

Las primeras líneas de cada widget dicen qué necesita: ver la memoria, conectarse a un sitio, leer un archivo. Lo ves en una tarjeta y decides. Los textos del programa están en inglés; los de tus widgets los escribes tú.
