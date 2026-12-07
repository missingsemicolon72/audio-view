//! AudioView desktop shell. At this stage (M1) it opens the overlay, streams FeatureFrames
//! from the audio engine (system mix) to it, and opens a control window.

mod args;
mod calibrate;
mod control;
mod features;
mod ipc_test;
mod overlay;
mod snapshot;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(args::ArgsError::Help) => {
            println!("{}", args::USAGE);
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("error: {error}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };

    match overlay::run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
