//! Keeps the widgets on the desktop: draws them on time, reads changed files and asks.

use crate::{
    Result,
    code::{Runner, Widget},
    desk::{Desk, Event, Id},
    look::{Pixmap, Spot},
    read::RETRY,
    shelf::{Kept, Shelf},
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime},
};

/// How often files are looked at.
const SCAN: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq)]
enum Face {
    Widget,
    Ask,
    Menu,
    Broken(String),
}

struct Slot {
    name: String,
    path: PathBuf,
    changed: SystemTime,
    kept: Kept,
    /// Nothing when the code has a mistake.
    widget: Option<Widget>,
    face: Face,
    window: Option<Id>,
    picture: Option<Pixmap>,
    spots: Vec<Spot>,
    due: Instant,
}

pub struct App {
    shelf: Shelf,
    runner: Runner,
    card: Widget,
    desk: Desk,
    scale: f32,
    slots: Vec<Slot>,
}

pub fn edit(path: &Path) {
    let editor = std::env::var("CUBBYHOLE_EDITOR").unwrap_or(if cfg!(windows) { "notepad" } else { "xdg-open" }.into());
    if let Ok(mut child) = Command::new(&editor).arg(path).spawn() {
        std::thread::spawn(move || child.wait());
    } else {
        println!("{editor} did not open. Set CUBBYHOLE_EDITOR to your editor");
    }
}

impl App {
    pub fn open(shelf: Shelf) -> Result<App> {
        let desk = Desk::open()?;
        let runner = Runner::new()?;
        let card = runner.read(include_str!("card.widget"))?;
        Ok(App {
            scale: desk.scale(),
            shelf,
            card,
            desk,
            runner,
            slots: vec![],
        })
    }

    pub fn run(&mut self) -> Result<()> {
        let mut scan = Instant::now();
        loop {
            let now = Instant::now();
            if now >= scan {
                self.scan();
                scan = now + SCAN;
            }
            if self.runner.desk.borrow_mut().readings.collect() {
                for s in &mut self.slots {
                    if s.widget.as_ref().is_some_and(|w| w.header.needs.iter().any(|n| n.is_strong())) {
                        s.due = now;
                    }
                }
            }
            for i in 0..self.slots.len() {
                if !self.slots[i].kept.away && self.slots[i].due <= now {
                    self.draw(i)?;
                }
            }
            let next = self.slots.iter().filter(|s| !s.kept.away).map(|s| s.due).fold(scan, Instant::min);
            let mut rest = next.saturating_duration_since(Instant::now());
            if self.runner.desk.borrow().readings.waiting() {
                rest = rest.min(Duration::from_millis(100));
            }
            match self.desk.wait(rest)? {
                Some(Event::Quit) => return Ok(()),
                Some(e) if self.answer(e)? => return Ok(()),
                _ => {}
            }
        }
    }

    /// Reads the folder again, and takes in what is new, changed or gone.
    fn scan(&mut self) {
        let files = self.shelf.widgets();
        let desk = &mut self.desk;
        self.slots.retain(|s| {
            let stays = files.contains_key(&s.name);
            if !stays && let Some(w) = s.window {
                desk.remove(w);
            }
            stays
        });
        for (name, (path, changed)) in files {
            match self.slots.iter_mut().find(|s| s.name == name) {
                Some(s) if s.changed != changed => {
                    s.changed = changed;
                    let memory = s.widget.as_ref().map(|w| w.memory.clone());
                    load(&self.runner, s);
                    // After a mistake there is no widget, and what was kept is used.
                    if let (Some(w), Some(m)) = (&mut s.widget, memory) {
                        w.memory = m;
                    }
                }
                // `cubbyhole show` brings back a widget that was put away.
                Some(s) if s.kept.away && !self.shelf.kept(&name).away => {
                    s.kept.away = false;
                    s.due = Instant::now();
                }
                Some(_) => {}
                None => {
                    let kept = self.shelf.kept(&name);
                    let mut s = Slot {
                        name,
                        path,
                        changed,
                        kept,
                        widget: None,
                        face: Face::Widget,
                        window: None,
                        picture: None,
                        spots: vec![],
                        due: Instant::now(),
                    };
                    load(&self.runner, &mut s);
                    self.slots.push(s);
                }
            }
        }
    }

    fn draw(&mut self, i: usize) -> Result<()> {
        let s = &mut self.slots[i];
        // Perhaps the computer was busy, or the file was not there yet.
        if s.widget.is_some() && matches!(s.face, Face::Broken(_)) {
            s.face = usual(s);
        }
        let mut drawn = None;
        if s.face == Face::Widget
            && let Some(w) = &mut s.widget
        {
            match self.runner.draw(w, self.scale) {
                Ok(d) => {
                    let mut every = Duration::from_secs_f64(w.header.every);
                    if w.header.needs.iter().any(|n| n.is_strong()) && self.runner.desk.borrow().readings.failed() {
                        every = every.min(RETRY + Duration::from_secs(1));
                    }
                    s.due = Instant::now() + every;
                    drawn = Some(d);
                }
                Err(e) => s.face = Face::Broken(e.to_string()),
            }
        }
        let (picture, spots) = match drawn {
            Some(d) => d,
            None => {
                // A card only changes when something happens to it.
                let retry = s.widget.is_some() && matches!(s.face, Face::Broken(_));
                s.due = Instant::now() + Duration::from_secs(if retry { 20 } else { 3600 });
                self.card.memory = rhai::serde::to_dynamic(words(s)).map_err(|e| e.to_string())?;
                self.runner.draw(&mut self.card, self.scale)?
            }
        };
        s.spots = spots;
        if s.picture.as_ref() == Some(&picture) {
            return Ok(());
        }
        let window = match s.window {
            Some(w) => w,
            None => {
                let at = s.kept.at.unwrap_or_else(|| self.free(&picture));
                let s = &mut self.slots[i];
                s.kept.at = Some(at);
                let w = self.desk.add(&s.name, at.0, at.1)?;
                s.window = Some(w);
                w
            }
        };
        self.desk.show(window, &picture)?;
        self.slots[i].picture = Some(picture);
        Ok(())
    }

    /// A free place: down the right side, then the next column to the left.
    fn free(&self, p: &Pixmap) -> (i32, i32) {
        let [rx, ry, rw, rh] = self.desk.room();
        let gap = (16.0 * self.scale) as i32;
        let (w, h) = (p.width() as i32, p.height() as i32);
        let taken: Vec<[i32; 4]> = self
            .slots
            .iter()
            .filter(|s| !s.kept.away)
            .filter_map(|s| Some((s.kept.at?, s.picture.as_ref()?)))
            .map(|((x, y), p)| [x, y, p.width() as i32, p.height() as i32])
            .collect();
        let mut x = rx + rw - w - gap;
        while x >= rx {
            let mut y = ry + gap;
            while y + h <= ry + rh {
                match taken
                    .iter()
                    .find(|t| x < t[0] + t[2] + gap && t[0] < x + w + gap && y < t[1] + t[3] + gap && t[1] < y + h + gap)
                {
                    Some(t) => y = t[1] + t[3] + gap,
                    None => return (x, y),
                }
            }
            x -= gap * 2;
        }
        (rx + gap, ry + gap)
    }

    /// True when the program should close.
    fn answer(&mut self, e: Event) -> Result<bool> {
        let (Event::Click(id, ..) | Event::Menu(id, ..) | Event::Moved(id, ..) | Event::Lost(id)) = e else {
            return Ok(false);
        };
        let Some(i) = self.slots.iter().position(|s| s.window == Some(id)) else {
            return Ok(false);
        };
        let s = &mut self.slots[i];
        match e {
            Event::Lost(_) => {
                if let Some(p) = &s.picture {
                    self.desk.show(id, p)?;
                }
            }
            Event::Moved(_, x, y) => {
                s.kept.at = Some((x, y));
                self.shelf.keep(&s.name, &s.kept)?;
            }
            Event::Menu(..) => {
                s.face = if s.face == Face::Menu { usual(s) } else { Face::Menu };
                s.due = Instant::now();
            }
            Event::Click(_, x, y) => {
                let (x, y) = (x as f32, y as f32);
                // The last one drawn is on top.
                let name = s
                    .spots
                    .iter()
                    .rev()
                    .find(|(r, _)| x >= r.left() && x < r.right() && y >= r.top() && y < r.bottom())
                    .map(|s| s.1.clone());
                let Some(name) = name else { return Ok(false) };
                s.due = Instant::now();
                if s.face == Face::Widget {
                    let Some(w) = &mut s.widget else { return Ok(false) };
                    match self.runner.click(w, &name) {
                        Ok(true) => {
                            s.kept.memory = rhai::serde::from_dynamic(&w.memory).unwrap_or_default();
                            self.shelf.keep(&s.name, &s.kept)?;
                        }
                        Ok(false) => {}
                        Err(e) => {
                            // Leaves the card on screen: drawing alone would hide the mistake.
                            s.widget = None;
                            s.face = Face::Broken(e.to_string());
                        }
                    }
                    return Ok(false);
                }
                return self.command(i, &name);
            }
            Event::Quit => {}
        }
        Ok(false)
    }

    /// A button on one of the program's own cards.
    fn command(&mut self, i: usize, name: &str) -> Result<bool> {
        let s = &mut self.slots[i];
        match name {
            "allow" => {
                s.kept.agreed = s.widget.iter().flat_map(|w| &w.header.needs).map(|n| n.to_string()).collect();
                s.face = Face::Widget;
                self.shelf.keep(&s.name, &s.kept)?;
            }
            "away" => {
                s.kept.away = true;
                s.face = usual(s);
                s.picture = None;
                if let Some(w) = s.window.take() {
                    self.desk.remove(w);
                }
                self.shelf.keep(&s.name, &s.kept)?;
            }
            "edit" => edit(&s.path),
            "back" => s.face = usual(s),
            "quit" => return Ok(true),
            _ => {}
        }
        Ok(false)
    }
}

/// The face a widget has when nobody opened its menu.
fn usual(s: &Slot) -> Face {
    match &s.widget {
        Some(w) if !s.kept.agrees(&w.header.needs) => Face::Ask,
        _ => Face::Widget,
    }
}

fn load(runner: &Runner, s: &mut Slot) {
    let read = std::fs::read_to_string(&s.path).map_err(Into::into).and_then(|c| runner.read(&c));
    s.due = Instant::now();
    match read {
        Ok(mut w) => {
            if let Ok(m) = rhai::serde::to_dynamic(&s.kept.memory)
                && m.is_map()
            {
                w.memory = m;
            }
            s.widget = Some(w);
            s.face = usual(s);
        }
        Err(e) => {
            s.widget = None;
            s.face = Face::Broken(e.to_string());
        }
    }
}

/// What a card says.
fn words(s: &Slot) -> serde_json::Value {
    let plain = |t: String| json!({"words": t, "strong": null});
    match &s.face {
        Face::Menu => json!({"title": s.name, "lines": [], "buttons": [
            ["edit", "Edit the code", false], ["away", "Put away", false], ["quit", "Close cubbyhole", false], ["back", "Back", true]]}),
        Face::Ask => {
            let needs = s.widget.iter().flat_map(|w| &w.header.needs);
            let lines: Vec<_> = needs.map(|n| json!({"words": n.to_string(), "strong": n.is_strong()})).collect();
            json!({"title": format!("{} wants to", s.name), "lines": lines, "buttons": [["allow", "Allow", true], ["edit", "Read the code", false], ["away", "No, put it away", false]]})
        }
        Face::Broken(e) => {
            json!({"title": format!("{} has a mistake", s.name), "lines": [plain(e.clone())], "buttons": [["edit", "Edit the code", true], ["away", "Put away", false]]})
        }
        Face::Widget => json!({"title": s.name, "lines": [], "buttons": []}),
    }
}

/// Draws one of the cards, for the README.
pub fn sample_card(name: &str, code: &str, menu: bool, scale: f32) -> Result<Pixmap> {
    let runner = Runner::new()?;
    let mut s = Slot {
        name: name.into(),
        path: PathBuf::new(),
        changed: SystemTime::now(),
        kept: Kept::default(),
        widget: None,
        face: Face::Widget,
        window: None,
        picture: None,
        spots: vec![],
        due: Instant::now(),
    };
    match runner.read(code) {
        Ok(mut w) => match w.header.needs.is_empty().then(|| runner.draw(&mut w, scale)) {
            Some(Err(e)) => s.face = Face::Broken(e.to_string()),
            _ => s.widget = Some(w),
        },
        Err(e) => s.face = Face::Broken(e.to_string()),
    }
    if s.widget.is_some() {
        s.face = if menu { Face::Menu } else { usual(&s) };
    }
    let mut card = runner.read(include_str!("card.widget"))?;
    card.memory = rhai::serde::to_dynamic(words(&s)).map_err(|e| e.to_string())?;
    Ok(runner.draw(&mut card, scale)?.0)
}
