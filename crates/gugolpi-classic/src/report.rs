//! Resultado de un run clásico y lectura de lo que escriben los originales.
//!
//! Aquí no hay nada de Windows: son funciones puras sobre los bytes y el texto que el lanzador
//! saca de cada programa, para poder probarlas en cualquier sistema.

// Fuera de Windows sólo las usan los tests.
#![cfg_attr(not(windows), allow(dead_code))]

use gugolpi_core::classic::HostSupport;
use serde::Serialize;

/// Cómo quedó la comprobación de un run clásico.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verification {
    /// El resultado es correcto: los decimales de Pi coinciden con la referencia (Super PI) o
    /// el programa terminó sin errores (wPrime).
    Passed,
    /// El resultado no es correcto.
    Failed,
    /// No se pudo comprobar.
    Unverified,
}

/// Un paso que Super PI deja en pantalla, con el tiempo acumulado que marca.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClassicLoop {
    /// Número de iteración; 0 es «The initial value finished».
    pub index: u32,
    /// Tiempo acumulado al terminar el paso, en segundos.
    pub cumulative_seconds: f64,
}

/// Resultado de ejecutar un test de un programa original.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClassicRun {
    /// Identificador del programa (`superpi`, `wprime`).
    pub program: String,
    /// Nombre del programa.
    pub name: String,
    /// Versión del programa.
    pub version: String,
    /// Test ejecutado, con el nombre del original.
    pub test: String,
    /// Tiempo que da el programa, en segundos.
    pub seconds: f64,
    /// El tiempo tal como lo escribe el programa (`0h 00m 09.446s`, `6.59 seconds`).
    pub time_text: String,
    /// Hilos de cálculo.
    pub threads: u32,
    /// Pasos de Super PI que siguen en su ventana al acabar (los primeros de un test largo ya
    /// se han desplazado fuera). Vacío en wPrime.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub loops: Vec<ClassicLoop>,
    /// Checksum que muestra Super PI Mod para validar el resultado.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
    /// Errores de cálculo que cuenta wPrime entre todos sus hilos.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<u64>,
    /// Comprobación del resultado.
    pub verification: Verification,
    /// En qué se basa la comprobación.
    pub verification_detail: String,
    /// Si la ventana del programa estuvo oculta en otro escritorio.
    pub hidden: bool,
    /// Si el programa corrió de forma nativa o emulada.
    pub host_support: HostSupport,
    /// SHA-256 del binario ejecutado.
    pub sha256: String,
    /// Segundos de reloj desde que se lanzó el proceso hasta tener el resultado; incluye el
    /// arranque del programa y no es una medida del benchmark.
    pub launcher_seconds: f64,
}

/// Decimales que calcula un test de Super PI (`16K` son 2¹⁴; cada tamaño dobla al anterior) y
/// su posición en la lista de tamaños del programa.
pub(crate) fn superpi_size(tests: &[String], test: &str) -> Option<(usize, u64)> {
    let index = tests.iter().position(|t| t == test)?;
    let (number, unit) = test.split_at(test.len().checked_sub(1)?);
    let number: u64 = number.parse().ok()?;
    let digits = match unit {
        "K" => number.checked_mul(1 << 10)?,
        "M" => number.checked_mul(1 << 20)?,
        _ => return None,
    };
    Some((index, digits))
}

/// Número que wPrime da a un test en su orden `st`: «log2(raíces / 1024) − 9», es decir, 6 para
/// 32M y 11 para 1024M.
pub(crate) fn wprime_test_number(test: &str) -> Option<u32> {
    let millions: u32 = test.strip_suffix('M')?.parse().ok()?;
    millions
        .is_power_of_two()
        .then(|| millions.trailing_zeros() + 1)
}

/// Lo que Super PI tiene escrito en su ventana al terminar.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct SuperPiReport {
    /// Tiempo final (línea «PI value output -> pi_data.txt») y su texto original.
    pub total: Option<(f64, String)>,
    /// Pasos con su tiempo acumulado, en orden.
    pub loops: Vec<ClassicLoop>,
    /// Checksum del mod.
    pub checksum: Option<String>,
}

/// Interpreta una línea de Super PI de la forma `  0h 00m 09.446s Loop 19 finished`. Devuelve
/// los segundos, el texto del tiempo y el resto de la línea.
fn superpi_time_line(line: &str) -> Option<(f64, &str, &str)> {
    let line = line.trim_start();
    let (hours, rest) = line.split_once("h ")?;
    let (minutes, rest) = rest.split_once("m ")?;
    let (seconds, tail) = rest.split_once("s ")?;
    let digits = |text: &str, max: usize| {
        (1..=max).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
    };
    let (whole, fraction) = seconds.split_once('.')?;
    if !digits(hours, 4) || !digits(minutes, 2) || !digits(whole, 2) || !digits(fraction, 6) {
        return None;
    }
    let total = hours.parse::<f64>().ok()? * 3600.0
        + minutes.parse::<f64>().ok()? * 60.0
        + seconds.parse::<f64>().ok()?;
    let time_text = line.get(..line.len() - tail.len() - 1)?;
    Some((total, time_text, tail))
}

/// Lee de la imagen en memoria de Super PI las líneas que tiene en pantalla. El programa las
/// dibuja él mismo (no son controles con texto), así que se buscan en su memoria: son cadenas
/// ASCII separadas por un byte no imprimible.
pub(crate) fn parse_superpi_image(image: &[u8]) -> SuperPiReport {
    let mut report = SuperPiReport::default();
    for run in image.split(|byte| !(0x20..0x7f).contains(byte)) {
        let Ok(line) = std::str::from_utf8(run) else {
            continue;
        };
        if let Some(value) = line.strip_prefix("Checksum: ") {
            if value.len() == 8 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
                report.checksum = Some(value.to_owned());
            }
            continue;
        }
        let Some((seconds, time_text, tail)) = superpi_time_line(line) else {
            continue;
        };
        let step = |index: u32| ClassicLoop {
            index,
            cumulative_seconds: seconds,
        };
        if tail.starts_with("PI value output") {
            report.total = Some((seconds, time_text.to_owned()));
        } else if tail == "The initial value finished" {
            report.loops.push(step(0));
        } else if let Some(index) = tail
            .strip_prefix("Loop ")
            .and_then(|t| t.strip_suffix(" finished"))
            .and_then(|n| n.parse().ok())
        {
            report.loops.push(step(index));
        }
    }
    report.loops.sort_by_key(|step| step.index);
    report.loops.dedup_by_key(|step| step.index);
    report
}

/// Saca los decimales de `pi_data.txt`: tras la cabecera `PI=3.` vienen en grupos de diez,
/// separados por espacios y saltos de línea.
pub(crate) fn superpi_decimals(pi_data: &str) -> Option<String> {
    let body = pi_data.trim_start().strip_prefix("PI=3.")?;
    Some(body.chars().filter(char::is_ascii_digit).collect())
}

/// Lo que wPrime escribe en su consola al ejecutar un test.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct WPrimeReport {
    /// Tiempo total («Process completed in … seconds.») y su texto original.
    pub total: Option<(f64, String)>,
    /// Hilos que han terminado.
    pub threads_done: u32,
    /// Suma de los errores que declara cada hilo.
    pub errors: u64,
    /// Si aparece «Test completed successfully.».
    pub success: bool,
}

/// Interpreta la parte de la consola de wPrime que sigue a la orden `st`.
pub(crate) fn parse_wprime_log(log: &str) -> WPrimeReport {
    let mut report = WPrimeReport::default();
    for line in log.lines().map(str::trim) {
        if let Some(text) = line
            .strip_prefix("Process completed in ")
            .and_then(|t| t.strip_suffix('.'))
        {
            let seconds = text.strip_suffix(" seconds").and_then(|n| n.parse().ok());
            if let Some(seconds) = seconds {
                report.total = Some((seconds, text.to_owned()));
            }
        } else if let Some(errors) = line
            .strip_prefix("Thread ")
            .and_then(|t| t.split_once(" complete with "))
            .and_then(|(_, t)| t.strip_suffix(" errors!"))
            .and_then(|n| n.parse::<u64>().ok())
        {
            report.threads_done += 1;
            report.errors += errors;
        } else if line == "Test completed successfully." {
            report.success = true;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use gugolpi_core::classic;

    #[test]
    fn superpi_sizes_follow_the_original_list() {
        let tests = &classic::program(crate::SUPERPI).expect("superpi").tests;
        assert_eq!(superpi_size(tests, "16K"), Some((0, 16_384)));
        assert_eq!(superpi_size(tests, "1M"), Some((6, 1_048_576)));
        assert_eq!(superpi_size(tests, "32M"), Some((11, 33_554_432)));
        assert_eq!(superpi_size(tests, "3M"), None);
    }

    #[test]
    fn wprime_test_numbers_match_its_help() {
        assert_eq!(wprime_test_number("32M"), Some(6));
        assert_eq!(wprime_test_number("1024M"), Some(11));
        assert_eq!(wprime_test_number("1M"), Some(1));
        assert_eq!(wprime_test_number("3M"), None);
        assert_eq!(wprime_test_number("32K"), None);
    }

    /// Como lo guarda Super PI Mod 1.5 XS al acabar 1M: cada línea termina en un byte nulo y
    /// alrededor hay plantillas de formato y otros datos.
    fn superpi_image() -> Vec<u8> {
        let lines = [
            " Calculation Start.  %d iterations.",
            "+ 000h 00m 09.446s   [   1M]",
            "  0h 00m 00.171s The initial value finished",
            "  0h 00m 00.655s Loop 1 finished",
            "  0h 00m 08.605s Loop 18 finished",
            "  0h 00m 09.016s Loop 19 finished",
            "  0h 00m 09.446s PI value output -> pi_data.txt",
            "Checksum: 0684C916",
            "The checksum can be validated at",
            "Checksum: %08X",
        ];
        let mut image = vec![0x90, 0x00, 0xff];
        for line in lines {
            image.extend_from_slice(line.as_bytes());
            image.push(0);
        }
        image.extend_from_slice(&[0xff, 0xfe]);
        image
    }

    #[test]
    fn superpi_screen_is_read_from_its_memory() {
        let report = parse_superpi_image(&superpi_image());
        assert_eq!(report.total, Some((9.446, "0h 00m 09.446s".to_owned())));
        assert_eq!(report.checksum.as_deref(), Some("0684C916"));
        let steps: Vec<(u32, f64)> = report
            .loops
            .iter()
            .map(|s| (s.index, s.cumulative_seconds))
            .collect();
        assert_eq!(
            steps,
            [(0, 0.171), (1, 0.655), (18, 8.605), (19, 9.016)],
            "la línea de récords, que empieza por «+», no es un paso"
        );
        assert_eq!(parse_superpi_image(b"nada"), SuperPiReport::default());
    }

    #[test]
    fn superpi_times_over_a_minute_and_an_hour_add_up() {
        let (seconds, text, tail) =
            superpi_time_line("  1h 02m 03.500s Loop 24 finished").expect("línea");
        assert_eq!(seconds, 3723.5);
        assert_eq!(text, "1h 02m 03.500s");
        assert_eq!(tail, "Loop 24 finished");
        assert!(superpi_time_line("0h 0xm 03.500s Loop 1 finished").is_none());
        assert!(superpi_time_line("Loop 1 finished").is_none());
    }

    #[test]
    fn superpi_decimals_drop_the_layout() {
        let text = "PI=3.\r\n\r\n1415926535 8979323846\r\n2643383279\r\n";
        assert_eq!(
            superpi_decimals(text).as_deref(),
            Some("141592653589793238462643383279")
        );
        assert_eq!(superpi_decimals("3.1415"), None);
    }

    #[test]
    fn wprime_console_is_parsed() {
        let log = "Calculating sqrts of first 1048575 numbers.\r\n\
            Thread 1 calculating from 0 to 524288 in THREAD#F68.\r\n\
            Thread 2 is 50% complete @ 0.2 seconds\r\n\
            Thread 1 complete with 0 errors!\r\nTime taken: 0.437 seconds\r\n\
            Thread 2 complete with 0 errors!\r\nTime taken: 0.59 seconds\r\n\
            Process completed in 0.659 seconds.\r\nTest completed successfully.\r\n>";
        let report = parse_wprime_log(log);
        assert_eq!(report.total, Some((0.659, "0.659 seconds".to_owned())));
        assert_eq!((report.threads_done, report.errors), (2, 0));
        assert!(report.success);

        let failing = "Thread 1 complete with 3 errors!\r\nProcess completed in 12 seconds.\r\n";
        let report = parse_wprime_log(failing);
        assert_eq!(report.total, Some((12.0, "12 seconds".to_owned())));
        assert_eq!(report.errors, 3);
        assert!(!report.success);
        assert_eq!(
            parse_wprime_log("Thread 1 is 3% complete"),
            WPrimeReport::default()
        );
    }
}
