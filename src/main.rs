use ferrum_app::{App, AppConfig};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--selftest") {
        ferrum_craft::selftest::run_selftest();
        println!("selftest OK");
        return Ok(());
    }
    let frames = ferrum_app::parse_target_frames();
    if args.iter().any(|a| a == "--bench") {
        ferrum_craft::game::bench(frames.max(10));
        return Ok(());
    }
    let scale = ferrum_app::render_scale_from_env().unwrap_or(0.55);
    let config = AppConfig::new("Ferrum Craft", 960, 600)
        .with_software_renderer()
        .with_render_scale(scale)
        .with_frames(frames);
    let mut game = ferrum_craft::game::Game::new(1337);
    let summary = App::new(config, move |frame| game.frame(frame)).run()?;
    if let Some(summary) = summary {
        println!(
            "ferrum-craft: OK frames={} renderer={:?} cpu_ms_avg={:.2}",
            summary.frames, summary.renderer, summary.metrics.cpu_ms_avg
        );
    }
    Ok(())
}
