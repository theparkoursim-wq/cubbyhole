//! The widgets that come with the program.

macro_rules! widgets {
    ($($name:literal),*) => {
        pub const ALL: &[(&str, &str)] = &[$(($name, include_str!(concat!("../gallery/", $name, ".widget")))),*];
    };
}

widgets!(
    "Clock", "Calendar", "Computer", "Traffic", "Weather", "Offices", "Tally", "Break", "Stars", "Notes"
);

/// What `cubbyhole new` writes.
pub const FIRST: &str = r##"//! My first widget. Save this file and look at the desktop.
//! every: 1s

fn draw() {
    let t = time();
    row(#{fill: "#eeb932", round: 10, pad: 16, gap: 12, across: "center"}, [
        ring(t.second * 100 / 60, #{width: 40, height: 40, thick: 7}),
        text("Hello", #{label: true, weight: 800, size: 40}),
    ])
}
"##;

pub fn find(name: &str) -> Option<&'static (&'static str, &'static str)> {
    ALL.iter().find(|w| w.0.eq_ignore_ascii_case(name))
}

/// The first line, which says what a widget is for.
pub fn about(code: &str) -> &str {
    code.lines().next().unwrap_or("").trim_start_matches("//!").trim()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{code::Runner, read::Slow};
    use tiny_skia::Pixmap;

    /// The same file gives the same picture, point by point, on every system.
    /// `CUBBYHOLE_PICTURES=1 cargo test` takes the pictures again.
    #[test]
    fn every_widget_looks_the_same_everywhere() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("gallery");
        let mut wrong = vec![];
        for (name, code) in ALL {
            let runner = Runner::new().unwrap();
            runner.desk.borrow_mut().readings.pretend = true;
            if let Ok(sample) = std::fs::read_to_string(folder.join(format!("samples/{name}.json"))) {
                let from = code.find("https://").unwrap();
                let url = match *name {
                    "Stars" => "https://api.github.com/repos/rhaiscript/rhai".to_string(),
                    _ => format!(
                        "{}latitude=51.51&longitude=-0.13&current=temperature_2m,weather_code,wind_speed_10m",
                        &code[from..code.find('?').unwrap() + 1]
                    ),
                };
                runner.desk.borrow_mut().readings.put(Slow::Web(url), sample);
            }
            let mut w = runner.read(code).unwrap_or_else(|e| panic!("{name}: {e}"));
            if *name == "Traffic" {
                w.memory = rhai::serde::to_dynamic(serde_json::json!({"past": (0..59).map(|i| ((i * i * 7) % 23) * 160_000).collect::<Vec<i64>>()})).unwrap();
            }
            for _ in 0..if *name == "Tally" { 24 } else { 0 } {
                runner.draw(&mut w, 1.0).unwrap();
                runner.click(&mut w, "more").unwrap();
            }
            let (picture, _) = runner.draw(&mut w, 2.0).unwrap_or_else(|e| panic!("{name}: {e}"));
            let file = folder.join(format!("pictures/{name}.png"));
            if std::env::var_os("CUBBYHOLE_PICTURES").is_some() {
                picture.save_png(&file).unwrap();
            }
            let before = Pixmap::load_png(&file).unwrap();
            // PNG keeps colors another way, so both make the same trip.
            let now = Pixmap::decode_png(&picture.encode_png().unwrap()).unwrap();
            if now != before {
                wrong.push(*name);
            }
        }
        assert!(wrong.is_empty(), "these look different: {wrong:?}");
    }

    #[test]
    fn the_first_widget_works() {
        let r = Runner::new().unwrap();
        r.draw(&mut r.read(FIRST).unwrap(), 1.0).unwrap();
    }
}
