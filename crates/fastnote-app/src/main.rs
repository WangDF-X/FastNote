mod clock;
mod controller;
mod desktop;
mod journal;
mod logging;
mod notes;
mod reminders;
mod routing;
mod startup;
mod tasks;
mod update_version;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = startup::Startup::parse(std::env::args().skip(1))?;
    if let Some(parent) = options.parent {
        if let Some(readiness) = &options.readiness {
            fastnote_platform::wait_for_restore_parent(parent, readiness)?;
        } else {
            fastnote_platform::wait_for_parent_exit(parent)?;
        }
    }
    let _logs = logging::start();
    desktop::run(options)
}
