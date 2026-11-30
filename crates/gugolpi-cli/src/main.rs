//! `gugolpi`: la CLI de GugolPi.
//!
//! Capa fina sobre `gugolpi-core`: interpreta argumentos, muestra progreso y escribe
//! resultados. No contiene lógica de cálculo ni de medición.

#![allow(clippy::print_stdout, clippy::print_stderr)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod cli;
mod commands;
mod debug;
mod exit;
mod output;

use clap::Parser;

use crate::cli::{Cli, Command};
use crate::exit::ExitCode;

fn main() {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            // clap imprime ayuda y versión por stdout con código 0; los errores de uso van a
            // stderr con nuestro código 1.
            let is_error = err.use_stderr();
            let _ = err.print();
            std::process::exit(if is_error {
                ExitCode::Usage.code()
            } else {
                ExitCode::Ok.code()
            });
        }
    };

    debug::init(cli.global.debug);
    let started = std::time::Instant::now();
    debug!(
        "gugolpi {} · {} {} · score_version {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        gugolpi_core::score::SCORE_VERSION
    );
    debug!(
        "argumentos: {:?}",
        std::env::args().skip(1).collect::<Vec<_>>()
    );
    debug!(
        "directorio: {} · ejecutable: {}",
        std::env::current_dir().map_or_else(|e| format!("({e})"), |p| p.display().to_string()),
        std::env::current_exe().map_or_else(|e| format!("({e})"), |p| p.display().to_string())
    );

    let outcome = match &cli.command {
        Command::Pi(args) => commands::pi::run(&cli.global, args),
        Command::Radical(args) => commands::radical::run(&cli.global, args),
        Command::Zeta(args) => commands::zeta::run(&cli.global, args),
        Command::Suite(args) => commands::suite::run(&cli.global, args),
        Command::Sysinfo(args) => commands::sysinfo::run(&cli.global, args),
        Command::Compare(args) => commands::compare::run(&cli.global, args),
        Command::Classic(args) => commands::classic::run(&cli.global, args),
        Command::Native(args) => commands::native::run(&cli.global, args),
    };

    match outcome {
        Ok(code) => {
            debug!(
                "fin: código {} ({code:?}) en {:.3} s",
                code.code(),
                started.elapsed().as_secs_f64()
            );
            std::process::exit(code.code())
        }
        Err(err) => {
            eprintln!("error: {err:#}");
            let code = ExitCode::from_error(&err);
            debug!(
                "fin con error: código {} ({code:?}) en {:.3} s · {err:?}",
                code.code(),
                started.elapsed().as_secs_f64()
            );
            std::process::exit(code.code());
        }
    }
}
