//! Reads a widget's code and lets it ask only for what the user agreed to.

use crate::{
    Result,
    look::{Kind, LONGEST, Node, Pixmap, Spot, Style},
    needs::{Header, Need, header},
    read::{self, Readings, Slow},
};
use chrono::{DateTime, Datelike, FixedOffset, Local, TimeZone, Timelike, Utc};
use rhai::{AST, Array, CallFnOptions, Dynamic, Engine, EvalAltResult, FLOAT, INT, Map, Position, Scope, module_resolvers::DummyModuleResolver};
use std::{cell::RefCell, rc::Rc, time::Duration, time::Instant};

type Say<T> = std::result::Result<T, Box<EvalAltResult>>;

/// What the running widget may do, and where the readings come from.
pub struct Desk {
    pub readings: Readings,
    needs: Vec<Need>,
    end: Option<Instant>,
}

/// Runs the code of every widget, one at a time.
pub struct Runner {
    engine: Engine,
    pub desk: Rc<RefCell<Desk>>,
}

pub struct Widget {
    pub header: Header,
    code: AST,
    /// What the widget remembers, as `this`.
    pub memory: Dynamic,
}

/// The longest one drawing may take.
const TIME: Duration = Duration::from_millis(300);

fn no<T>(e: impl ToString) -> Say<T> {
    Err(e.to_string().into())
}

fn part(kind: Kind, style: &Map, kids: Array) -> Say<Node> {
    let style = Style::read(style).or_else(no)?;
    let mut node = Node::new(kind, style);
    for k in kids {
        if k.is_unit() {
            continue; // so `if` can leave a part out
        }
        let name = k.type_name();
        match k.try_cast::<Node>() {
            Some(k) => node.add(k).or_else(no)?,
            None => return no(format!("a list of parts holds only parts, not {name}. For words, use text(\"...\")")),
        }
    }
    Ok(node)
}

fn words(t: &Dynamic, style: &Map) -> Say<Node> {
    let t = t.to_string();
    if t.chars().nth(LONGEST).is_some() {
        return no(format!("a text has at most {LONGEST} letters"));
    }
    part(Kind::Text(t), style, vec![])
}

fn float(v: &Dynamic) -> Say<f32> {
    v.as_float()
        .map(|f| f as f32)
        .or_else(|_| v.as_int().map(|i| i as f32))
        .or_else(|t| no(format!("a number was needed, not {t}")))
}

fn share(v: &Dynamic) -> Say<f32> {
    float(v).map(|v| if v.is_finite() { (v / 100.0).clamp(0.0, 1.0) } else { 0.0 })
}

fn moment(t: DateTime<FixedOffset>) -> Map {
    let n = |v: u32| Dynamic::from(v as INT);
    Map::from([
        ("hour".into(), n(t.hour())),
        ("minute".into(), n(t.minute())),
        ("second".into(), n(t.second())),
        ("day".into(), n(t.day())),
        ("month".into(), n(t.month())),
        ("year".into(), Dynamic::from(t.year() as INT)),
        ("weekday".into(), n(t.weekday().num_days_from_monday())),
        ("days_in_month".into(), n(days_in(t.year(), t.month()))),
        ("weekday_name".into(), t.format("%A").to_string().into()),
        ("month_name".into(), t.format("%B").to_string().into()),
        ("offset".into(), Dynamic::from((t.offset().local_minus_utc() / 60) as INT)),
        ("unix".into(), Dynamic::from(t.timestamp() as INT)),
    ])
}

fn days_in(year: i32, month: u32) -> u32 {
    let (y, m) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    chrono::NaiveDate::from_ymd_opt(y, m, 1).and_then(|d| d.pred_opt()).map_or(30, |d| d.day())
}

impl Desk {
    fn allow(&self, need: Need, word: &str) -> Say<()> {
        if self.needs.contains(&need) {
            Ok(())
        } else {
            no(format!("this widget did not ask for it. Add this line at the top:  //! needs: {word}"))
        }
    }

    /// Asks for a reading. The computer's own slowness is not the widget's fault.
    fn ask<T>(&mut self, f: impl FnOnce(&mut Readings) -> T) -> T {
        let start = Instant::now();
        let r = f(&mut self.readings);
        self.end = self.end.map(|e| e + start.elapsed());
        r
    }

    fn now(&self) -> DateTime<Utc> {
        // Pictures are always taken at the same moment.
        if self.readings.pretend {
            Utc.timestamp_opt(1_789_481_340, 0).unwrap()
        } else {
            Utc::now()
        }
    }
}

impl Runner {
    pub fn new() -> Result<Runner> {
        let desk = Rc::new(RefCell::new(Desk {
            readings: Readings::new()?,
            needs: vec![],
            end: None,
        }));
        let mut e = Engine::new();
        // Nothing gets in from outside, and nothing runs forever.
        e.set_module_resolver(DummyModuleResolver::new());
        e.disable_symbol("eval").disable_symbol("sleep");
        e.set_max_operations(3_000_000).set_max_call_levels(32).set_max_expr_depths(64, 64);
        e.set_max_string_size(2 << 20)
            .set_max_array_size(20_000)
            .set_max_map_size(5_000)
            .set_max_variables(200);
        let d = desk.clone();
        e.on_progress(move |_| {
            d.try_borrow()
                .ok()
                .and_then(|d| d.end)
                .filter(|end| Instant::now() > *end)
                .map(|_| "it took too long".into())
        });

        e.register_type_with_name::<Node>("part");
        for (name, kind) in [("row", Kind::Row), ("column", Kind::Column), ("stack", Kind::Stack)] {
            let k = kind.clone();
            e.register_fn(name, move |s: Map, kids: Array| part(k.clone(), &s, kids));
            e.register_fn(name, move |kids: Array| part(kind.clone(), &Map::new(), kids));
        }
        e.register_fn("text", |t: Dynamic, s: Map| words(&t, &s));
        e.register_fn("text", |t: Dynamic| words(&t, &Map::new()));
        e.register_fn("space", || part(Kind::Space, &Map::from([("grow".into(), Dynamic::from(1 as INT))]), vec![]));
        e.register_fn("space", |s: Map| part(Kind::Space, &s, vec![]));
        e.register_fn("bar", |v: Dynamic, s: Map| part(Kind::Bar(share(&v)?), &s, vec![]));
        e.register_fn("ring", |v: Dynamic, s: Map| part(Kind::Ring(share(&v)?), &s, vec![]));
        e.register_fn("line", |v: Array, s: Map| {
            part(Kind::Line(v.iter().map(float).collect::<Say<_>>()?), &s, vec![])
        });

        e.register_fn("two", |n: INT| format!("{n:02}"));
        e.register_fn("fixed", |n: FLOAT, places: INT| format!("{n:.*}", places.clamp(0, 9) as usize));
        e.register_fn("fixed", |n: INT, places: INT| format!("{:.*}", places.clamp(0, 9) as usize, n as f64));

        let d = desk.clone();
        e.register_fn("time", move || {
            let d = d.borrow();
            moment(if d.readings.pretend {
                d.now().fixed_offset()
            } else {
                Local::now().fixed_offset()
            })
        });
        let d = desk.clone();
        e.register_fn("time", move |zone: &str| -> Say<Map> {
            let z: chrono_tz::Tz = zone
                .parse()
                .or_else(|_| no(format!("there is no time zone \"{zone}\". Write it like \"America/New_York\"")))?;
            Ok(moment(d.borrow().now().with_timezone(&z).fixed_offset()))
        });

        let d = desk.clone();
        e.register_fn("cpu", move || -> Say<FLOAT> {
            let mut d = d.borrow_mut();
            d.allow(Need::Cpu, "cpu")?;
            Ok(d.ask(|r| r.cpu()))
        });
        let d = desk.clone();
        e.register_fn("memory", move || -> Say<Map> {
            let mut d = d.borrow_mut();
            d.allow(Need::Memory, "memory")?;
            let [used, total] = d.ask(|r| r.memory());
            Ok(amounts("used", used, total, 1_073_741_824.0))
        });
        let d = desk.clone();
        e.register_fn("disk", move || -> Say<Map> {
            let mut d = d.borrow_mut();
            d.allow(Need::Disk, "disk")?;
            let [free, total] = d.ask(|r| r.disk());
            Ok(amounts("free", free, total, 1e9))
        });
        let d = desk.clone();
        e.register_fn("network", move || -> Say<Map> {
            let mut d = d.borrow_mut();
            d.allow(Need::Network, "network")?;
            let [down, up] = d.ask(|r| r.network());
            Ok(Map::from([("down".into(), down.into()), ("up".into(), up.into())]))
        });
        let d = desk.clone();
        e.register_fn("battery", move || -> Say<Dynamic> {
            let mut d = d.borrow_mut();
            d.allow(Need::Battery, "battery")?;
            Ok(d.ask(|r| r.battery()).map_or(Dynamic::UNIT, |(p, c)| {
                Map::from([("percent".into(), p.into()), ("charging".into(), c.into())]).into()
            }))
        });
        let d = desk.clone();
        e.register_fn("file", move |path: &str| -> Say<String> {
            d.borrow().allow(Need::File(path.into()), &format!("file {path}"))?;
            if d.borrow().readings.pretend {
                return Ok("Call the dentist\nReturn the ladder\nBuy lamp oil".into());
            }
            d.borrow_mut().ask(|_| read::file(path)).or_else(no)
        });
        let d = desk.clone();
        e.register_fn("run", move |command: &str, seconds: INT| -> Say<Dynamic> {
            let mut d = d.borrow_mut();
            d.allow(Need::Run(command.into()), &format!("run {command}"))?;
            Ok(d.readings
                .slow(Slow::Run(command.into()), Duration::from_secs(seconds.max(2) as u64))
                .map_or(Dynamic::UNIT, Dynamic::from))
        });
        for with in [true, false] {
            let d = desk.clone();
            let ask = move |url: &str, minutes: INT| -> Say<Dynamic> {
                let mut d = d.borrow_mut();
                if !read::may_visit(&d.needs, url) {
                    let site = read::host(url);
                    return match site {
                        Some(h) => no(format!("this widget did not ask for it. Add this line at the top:  //! needs: web {h}")),
                        None => no("an address starts with https:// and has no user name or port"),
                    };
                }
                let got = d
                    .readings
                    .slow(Slow::Web(url.into()), Duration::from_secs(minutes.clamp(1, 10_000) as u64 * 60));
                Ok(got.map_or(Dynamic::UNIT, |t| match serde_json::from_str::<serde_json::Value>(&t) {
                    Ok(v) => rhai::serde::to_dynamic(v).unwrap_or(Dynamic::UNIT),
                    Err(_) => t.into(),
                }))
            };
            if with {
                e.register_fn("web", ask);
            } else {
                e.register_fn("web", move |url: &str| ask(url, 15));
            }
        }
        Ok(Runner { engine: e, desk })
    }
}

/// Memory is sold in gigabytes of 1024³ bytes, and disks in gigabytes of 1000³.
fn amounts(name: &str, part: u64, total: u64, size: f64) -> Map {
    let gb = |b: u64| Dynamic::from(b as f64 / size);
    Map::from([
        (name.into(), gb(part)),
        ("total".into(), gb(total)),
        ("percent".into(), (part as f64 / total.max(1) as f64 * 100.0).into()),
    ])
}

/// The mistake in words, with its line first.
fn explain(e: &EvalAltResult) -> String {
    let mut inner = e;
    while let EvalAltResult::ErrorInFunctionCall(_, _, next, at) = inner {
        // The deepest place that has a line is the most useful.
        if next.position() == Position::NONE && *at != Position::NONE {
            break;
        }
        inner = next;
    }
    let line = inner.position().line().or(e.position().line());
    let what = match inner {
        EvalAltResult::ErrorTooManyOperations(_) | EvalAltResult::ErrorTerminated(..) => "it works too long. Is there a loop that never ends?".into(),
        EvalAltResult::ErrorRuntime(v, _) => v.to_string(),
        EvalAltResult::ErrorInFunctionCall(_, _, next, _) => match &**next {
            EvalAltResult::ErrorRuntime(v, _) => v.to_string(),
            other => other.to_string(),
        },
        other => {
            let t = other.to_string();
            t.rfind(" (line ").map_or(t.clone(), |i| t[..i].to_string())
        }
    };
    line.map_or(what.clone(), |l| format!("line {l}: {what}"))
}

impl Runner {
    pub fn read(&self, code: &str) -> Result<Widget> {
        // Some editors on Windows start a file with an invisible mark.
        let code = code.trim_start_matches('\u{feff}');
        let header = header(code)?;
        let code = self.engine.compile(code).map_err(|e| {
            let line = e.position().line().map(|l| format!("line {l}: ")).unwrap_or_default();
            format!("{line}{}", e.err_type())
        })?;
        if !code.iter_functions().any(|f| f.name == "draw" && f.params.is_empty()) {
            return Err("a widget needs a `fn draw()` that gives back a part, like `text(\"Hello\")`".into());
        }
        Ok(Widget {
            header,
            code,
            memory: Map::new().into(),
        })
    }

    fn call(&self, w: &mut Widget, name: &str, args: impl rhai::FuncArgs) -> Result<Dynamic> {
        {
            let mut d = self.desk.borrow_mut();
            d.needs = w.header.needs.clone();
            d.end = Some(Instant::now() + TIME);
        }
        let options = CallFnOptions::new().bind_this_ptr(&mut w.memory);
        let r = self.engine.call_fn_with_options::<Dynamic>(options, &mut Scope::new(), &w.code, name, args);
        let mut d = self.desk.borrow_mut();
        d.needs.clear();
        d.end = None;
        r.map_err(|e| explain(&e).into())
    }

    pub fn draw(&self, w: &mut Widget, scale: f32) -> Result<(Pixmap, Vec<Spot>)> {
        let node = self.call(w, "draw", ())?;
        let name = node.type_name();
        node.try_cast::<Node>()
            .ok_or(format!("draw() must give back a part, like `text(\"Hello\")`, not {name}"))?
            .draw(scale)
    }

    /// Tells the widget which place was clicked. Does it want to know?
    pub fn click(&self, w: &mut Widget, name: &str) -> Result<bool> {
        if !w.code.iter_functions().any(|f| f.name == "click" && f.params.len() == 1) {
            return Ok(false);
        }
        self.call(w, "click", (name.to_string(),)).map(|_| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn try_out(code: &str) -> Result<(Pixmap, Vec<Spot>)> {
        let r = Runner::new().unwrap();
        r.draw(&mut r.read(code)?, 1.0)
    }

    fn error(code: &str) -> String {
        try_out(code).map(|_| ()).unwrap_err().to_string()
    }

    #[test]
    fn a_widget_gets_nothing_it_did_not_ask_for() {
        for (ask, word) in [
            ("cpu()", "cpu"),
            ("memory().used", "memory"),
            ("disk().free", "disk"),
            ("network().down", "network"),
            ("battery()", "battery"),
            ("web(\"https://a.example/x\")", "web a.example"),
            ("file(\"~/.ssh/id_rsa\")", "file ~/.ssh/id_rsa"),
            ("run(\"whoami\", 5)", "run whoami"),
        ] {
            let e = error(&format!("//! needs: web b.example, file ~/notes.txt, run date\nfn draw() {{ text({ask}) }}"));
            assert!(e.starts_with("line 2") && e.ends_with(&format!("needs: {word}")), "{ask}: {e}");
        }
    }

    #[test]
    fn a_widget_cannot_get_out_another_way() {
        for bad in ["import \"other\" as o; text(1)", "eval(\"1\")", "sleep(5)", "open(\"x\")"] {
            assert!(try_out(&format!("fn draw() {{ {bad} }}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_loop_without_end_stops() {
        let t = Instant::now();
        assert!(error("fn draw() { loop { } }").contains("never ends"));
        assert!(try_out("fn draw() { let s = \"ab\"; loop { s += s; } }").is_err());
        assert!(try_out("fn draw() { draw() }").is_err());
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_huge_widget_stops() {
        let t = Instant::now();
        assert!(error("fn draw() { let n = text(1); for i in 0..500 { n = row([n]); } n }").contains("one inside another"));
        assert!(error("fn draw() { text(\"\", #{width: 1e9}) }").contains("between 0 and 4000"));
        assert!(error("fn draw() { let s = \"ab\"; for i in 0..15 { s += s; } text(s) }").contains("at most"));
        let many = "fn draw() { let a = []; for i in 0..19000 { a.push(space(#{width: 4000, height: 4000, fill: \"#d8412f\", round: 50})); } stack(a) }";
        assert!(error(many).contains("too long"));
        assert!(t.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn mistakes_say_their_line() {
        assert!(error("fn draw() {\n  let a = 1\n  text(a)\n}").starts_with("line 3"));
        assert!(error("fn draw() {\n\n  text(nothing)\n}").starts_with("line 3"));
        assert!(error("fn draw() {\n  help()\n}\nfn help() {\n  text(\"a\", #{colour: 1})\n}").starts_with("line 5: there is no `colour`"));
        assert!(error("fn draw() { 3 }").contains("must give back a part"));
        assert!(error("let a = 1;").contains("fn draw()"));
    }

    #[test]
    fn a_file_from_notepad_works() {
        try_out("\u{feff}//! every: 1s\r\nfn draw() {\r\n    text(1)\r\n}\r\n").unwrap();
    }

    #[test]
    fn a_click_changes_what_it_remembers() {
        let r = Runner::new().unwrap();
        let mut w = r
            .read("fn draw() { text(this.n ?? 0, #{click: \"more\", pad: 9}) }\nfn click(name) { if name == \"more\" { this.n = (this.n ?? 0) + 1; } }")
            .unwrap();
        let (_, spots) = r.draw(&mut w, 1.0).unwrap();
        assert_eq!(spots[0].1, "more");
        assert!(r.click(&mut w, "more").unwrap() && r.click(&mut w, "more").unwrap());
        assert_eq!(w.memory.as_map_ref().unwrap()["n"].as_int(), Ok(2));
    }
}
