#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use cubbyhole::{
    Result,
    app::{App, edit, sample_card},
    code::Runner,
    gallery,
    look::Pixmap,
    needs::Need,
    shelf::Shelf,
};
use std::fs::{self, File};

const HELP: &str = "\
cubbyhole                          put your widgets on the desktop
cubbyhole add                      the widgets that come with it
cubbyhole add <name>               take one of them
cubbyhole new <name>               start a widget of your own
cubbyhole check <file.widget>      what it needs, and any mistake
cubbyhole picture <file> <png>     draw a widget into a picture
cubbyhole card <file> <png>        draw the question it asks
cubbyhole list                     your widgets
cubbyhole show <name>              bring back one that you put away
cubbyhole tidy                     forget where the widgets were";

fn main() {
    #[cfg(windows)]
    attach_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        eprintln!("cubbyhole: {e}");
        std::process::exit(1);
    }
}

/// Lets a window program still print when it is started from a terminal.
#[cfg(windows)]
fn attach_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    // SAFETY: takes no pointers; it fails harmlessly when there is no terminal.
    unsafe { AttachConsole(u32::MAX) };
}

fn good_name(name: &str) -> Result<&str> {
    let good = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || " -_".contains(c)) && name.trim() == name;
    if good {
        Ok(name)
    } else {
        Err("a name has only letters, numbers, spaces, - and _".into())
    }
}

/// Writes a widget, never over another one.
fn place(shelf: &Shelf, name: &str, code: &str) -> Result<()> {
    let path = shelf.folder.join(format!("{}.widget", good_name(name)?));
    let mut f = File::create_new(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("you already have {}", path.display()),
        _ => e.to_string(),
    })?;
    std::io::Write::write_all(&mut f, code.as_bytes())?;
    println!("{}", path.display());
    Ok(())
}

/// Held by the program that has the widgets on the desktop.
fn lock(shelf: &Shelf) -> Result<File> {
    let f = File::create(shelf.folder.join("running"))?;
    f.try_lock()
        .map_err(|_| "cubbyhole is already open. Close it from the menu of any widget (right click)")?;
    Ok(f)
}

fn run(args: &[&str]) -> Result<()> {
    match args {
        [] => {
            let shelf = Shelf::open()?;
            let _held = lock(&shelf)?;
            if shelf.widgets().is_empty() {
                for name in ["Clock", "Computer", "Calendar"] {
                    place(&shelf, name, gallery::find(name).map_or("", |w| w.1))?;
                }
            }
            App::open(shelf)?.run()
        }
        ["add"] => {
            for (name, code) in gallery::ALL {
                println!("{name:<10} {}", gallery::about(code));
            }
            Ok(())
        }
        ["add", name] => {
            let (name, code) = gallery::find(name).ok_or("there is no such widget. `cubbyhole add` shows them all")?;
            place(&Shelf::open()?, name, code)
        }
        ["new", name] => {
            let shelf = Shelf::open()?;
            place(&shelf, name, gallery::FIRST)?;
            edit(&shelf.folder.join(format!("{name}.widget")));
            Ok(())
        }
        ["check", file] => check(file),
        ["picture", file, out] => Ok(picture(file)?.save_png(out)?),
        ["card", file, out] => {
            let name = std::path::Path::new(file).file_stem().and_then(|n| n.to_str()).unwrap_or("This widget");
            Ok(sample_card(name, &fs::read_to_string(file)?, false, 2.0)?.save_png(out)?)
        }
        ["list"] => {
            let shelf = Shelf::open()?;
            println!("{}", shelf.folder.display());
            for name in shelf.widgets().keys() {
                println!("{name}{}", if shelf.kept(name).away { " (put away)" } else { "" });
            }
            Ok(())
        }
        ["show", name] => {
            let shelf = Shelf::open()?;
            if !shelf.widgets().contains_key(*name) {
                return Err(format!("you have no widget called {name}").into());
            }
            let mut k = shelf.kept(name);
            k.away = false;
            shelf.keep(name, &k)
        }
        ["tidy"] => {
            let shelf = Shelf::open()?;
            let _held = lock(&shelf)?;
            for name in shelf.widgets().keys() {
                let mut k = shelf.kept(name);
                k.at = None;
                shelf.keep(name, &k)?;
            }
            Ok(())
        }
        ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(format!("unknown command\n\n{HELP}").into()),
    }
}

fn check(file: &str) -> Result<()> {
    let runner = Runner::new()?;
    let mut w = runner.read(&fs::read_to_string(file)?).map_err(|e| format!("{file}, {e}"))?;
    for n in &w.header.needs {
        println!("It wants to: {n}");
    }
    // Drawing it here would run commands and visit sites that nobody agreed to yet.
    runner.desk.borrow_mut().readings.pretend = true;
    runner.draw(&mut w, 1.0).map_err(|e| format!("{file}, {e}"))?;
    println!("No mistakes. It draws every {} seconds.", w.header.every);
    Ok(())
}

/// With real readings. Nothing that could leave the computer runs from here.
fn picture(file: &str) -> Result<Pixmap> {
    let runner = Runner::new()?;
    let mut w = runner.read(&fs::read_to_string(file)?)?;
    if w.header.needs.iter().any(Need::is_strong) {
        runner.desk.borrow_mut().readings.pretend = true;
    }
    Ok(runner.draw(&mut w, 2.0)?.0)
}
