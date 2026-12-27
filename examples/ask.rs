//! Asks a site the way a widget does, and says how long the readings take.
use cubbyhole::read::{Readings, Slow};
use std::time::{Duration, Instant};
fn main() -> cubbyhole::Result<()> {
    let mut r = Readings::new()?;
    let url = std::env::args()
        .nth(1)
        .unwrap_or("https://api.open-meteo.com/v1/forecast?latitude=51.51&longitude=-0.13&current=temperature_2m,weather_code,wind_speed_10m".into());
    for (name, f) in [
        (
            "cpu",
            (|r: &mut Readings| {
                let _ = r.cpu();
            }) as fn(&mut Readings),
        ),
        ("memory", |r| {
            let _ = r.memory();
        }),
        ("disk", |r| {
            let _ = r.disk();
        }),
        ("network", |r| {
            let _ = r.network();
        }),
        ("battery", |r| {
            let _ = r.battery();
        }),
    ] {
        let t = Instant::now();
        f(&mut r);
        println!("{name}: {:?}", t.elapsed());
    }
    let t = Instant::now();
    r.slow(Slow::Web(url.clone()), Duration::from_secs(60));
    while r.waiting() && t.elapsed().as_secs() < 25 {
        r.collect();
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("{:?}: {:?}", t.elapsed(), r.slow(Slow::Web(url), Duration::from_secs(60)));
    Ok(())
}
