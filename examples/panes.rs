//! Two see-through panes, to see that the desktop shows through them.
use cubbyhole::desk::Desk;
use std::time::{Duration, Instant};
use tiny_skia::*;

fn main() -> cubbyhole::Result<()> {
    let mut desk = Desk::open()?;
    println!("scale {} room {:?}", desk.scale(), desk.room());
    for (i, alpha) in [110, 255].into_iter().enumerate() {
        let id = desk.add("pane", 120 + 260 * i as i32, 120)?;
        let mut p = Pixmap::new(220, 160).unwrap();
        let mut paint = Paint {
            anti_alias: true,
            ..Default::default()
        };
        paint.set_color_rgba8(217, 57, 30, alpha);
        p.fill_path(
            &PathBuilder::from_circle(110.0, 80.0, 76.0).unwrap(),
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        desk.show(id, &p)?;
    }
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        if let Some(e) = desk.wait(Duration::from_millis(500))? {
            println!("{e:?}");
        }
    }
    Ok(())
}
