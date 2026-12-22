#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use fefw_app::model::config::Args;

fn main() {
    match Args::parse(std::env::args().skip(1)) {
        Ok(args) => fefw_app::ui::run(args),
        Err(usage) => {
            eprintln!("{usage}");
            std::process::exit(2);
        }
    }
}
