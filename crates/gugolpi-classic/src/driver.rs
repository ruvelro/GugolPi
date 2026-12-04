//! Maneja cada programa original: lo lanza, le pide el test y lee su resultado.
//!
//! Los identificadores de menú y de control son los de los binarios cuyo SHA-256 se comprueba
//! antes de lanzar; se sacaron explorando sus ventanas (`tools/probe_classic.ps1`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gugolpi_core::CancelToken;
use gugolpi_core::classic::{BinaryStatus, HostSupport};
use gugolpi_core::pi_prefix::{self, PrefixCheck};

use crate::report::{self, ClassicLoop, ClassicRun, SuperPiReport, Verification, WPrimeReport};
use crate::win::{self, Desktop, Process, Window};
use crate::{Error, Request, Result, SUPERPI};

/// Función de traza que recibe el lanzador.
type Trace<'a> = &'a mut (dyn FnMut(&str) + Send);

/// Espera máxima a que el programa abra su ventana o responda a una orden.
const STEP_TIMEOUT: Duration = Duration::from_secs(30);

/// Espera máxima al arranque de wPrime, que mide la CPU durante varios segundos.
const WPRIME_STARTUP: Duration = Duration::from_secs(120);

/// Cada cuánto se mira si el programa ha avanzado mientras se le maneja.
const STEP_POLL: Duration = Duration::from_millis(50);

/// Cada cuánto se mira si el cálculo ha terminado. El tiempo lo cronometra el propio programa,
/// así que este intervalo no entra en el resultado; es largo para no molestarle.
const RUN_POLL: Duration = Duration::from_millis(250);

/// Orden «Calculate» del menú de Super PI.
const SUPERPI_CALCULATE: usize = 503;

/// Lista de tamaños del diálogo «Setting» de Super PI.
const SUPERPI_SIZES: i32 = 108;

/// Cuadro de órdenes y cuadro de salida de la consola de wPrime.
const WPRIME_INPUT: i32 = 1;
const WPRIME_OUTPUT: i32 = 2;

/// Directorio temporal con la copia del programa; se borra al soltarlo.
struct WorkDir(PathBuf);

impl WorkDir {
    fn create() -> Result<Self> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let path =
            std::env::temp_dir().join(format!("gugolpi-classic-{}-{stamp:09}", std::process::id()));
        std::fs::create_dir_all(&path).map_err(|source| io_error(&path, source))?;
        Ok(Self(path))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        // Si no se puede borrar queda en el directorio temporal del sistema.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn io_error(path: &Path, source: std::io::Error) -> Error {
    Error::Io {
        path: path.display().to_string(),
        source,
    }
}

/// El programa en marcha y la señal con la que se puede cancelar. Al soltarlo, el proceso se
/// termina.
struct Running<'a> {
    process: Process,
    cancel: &'a CancelToken,
}

impl std::ops::Deref for Running<'_> {
    type Target = Process;

    fn deref(&self) -> &Process {
        &self.process
    }
}

/// Espera a que `probe` devuelva algo, a que se cancele, a que el proceso termine o a que
/// venza el plazo.
fn wait_for<T>(
    process: &Running<'_>,
    what: &'static str,
    timeout: Duration,
    poll: Duration,
    mut probe: impl FnMut() -> Result<Option<T>>,
) -> Result<T> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = probe()? {
            return Ok(value);
        }
        if process.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Some(code) = process.exit_code() {
            return Err(Error::Exited { what, code });
        }
        if Instant::now() >= deadline {
            return Err(Error::Timeout {
                what,
                seconds: timeout.as_secs(),
            });
        }
        std::thread::sleep(poll);
    }
}

/// Lo que cada programa aporta al resultado común.
struct Outcome {
    seconds: f64,
    time_text: String,
    threads: u32,
    loops: Vec<ClassicLoop>,
    checksum: Option<String>,
    errors: Option<u64>,
    verification: Verification,
    verification_detail: String,
}

/// Comprueba el binario, lo copia a un directorio temporal, lo ejecuta y recoge su resultado.
/// Debe llamarse desde un hilo recién creado: lo une al escritorio oculto.
pub(crate) fn run(request: &Request<'_>, trace: Trace<'_>) -> Result<ClassicRun> {
    let program = request.program;
    let source = program.executable_path(request.dir);
    let bytes = std::fs::read(&source).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Error::Binary {
                path: source.display().to_string(),
                reason: "no está".to_owned(),
            }
        } else {
            io_error(&source, error)
        }
    })?;
    if let BinaryStatus::Modified { found } = program.check_bytes(&bytes) {
        return Err(Error::Binary {
            path: source.display().to_string(),
            reason: format!("su SHA-256 es {found}"),
        });
    }

    // Se ejecuta una copia: los originales escriben en su directorio y el del repositorio no
    // debe cambiar. Los bytes copiados son los mismos cuyo hash se acaba de comprobar.
    let work = WorkDir::create()?;
    let exe = work.0.join(&program.executable);
    std::fs::write(&exe, &bytes).map_err(|source| io_error(&exe, source))?;
    trace(&format!(
        "{} {} · test {} · copia en {}",
        program.name,
        program.version,
        request.test,
        exe.display()
    ));

    let desktop = if request.show {
        None
    } else {
        Some(Desktop::attach()?)
    };
    match &desktop {
        Some(desktop) => trace(&format!("escritorio oculto «{}»", desktop.name())),
        None => trace("ventana visible en el escritorio del usuario"),
    }
    let desktop_name = desktop.as_ref().map(Desktop::name);

    let started = Instant::now();
    let outcome = if program.id == SUPERPI {
        superpi(request, &exe, &work.0, desktop_name, trace)?
    } else {
        wprime(request, &exe, &work.0, desktop_name, trace)?
    };
    Ok(ClassicRun {
        program: program.id.clone(),
        name: program.name.clone(),
        version: program.version.clone(),
        test: request.test.to_owned(),
        seconds: outcome.seconds,
        time_text: outcome.time_text,
        threads: outcome.threads,
        loops: outcome.loops,
        checksum: outcome.checksum,
        errors: outcome.errors,
        verification: outcome.verification,
        verification_detail: outcome.verification_detail,
        hidden: desktop.is_some(),
        host_support: HostSupport::current(),
        sha256: program.sha256.clone(),
        launcher_seconds: started.elapsed().as_secs_f64(),
    })
}

/// Diálogos visibles del proceso.
fn dialogs(pid: u32) -> Vec<Window> {
    win::top_windows(pid)
        .into_iter()
        .filter(|window| window.visible() && window.class() == "#32770")
        .collect()
}

/// Texto de las etiquetas de un diálogo.
fn dialog_text(dialog: Window) -> String {
    dialog
        .children()
        .into_iter()
        .filter(|child| child.class() == "Static")
        .map(Window::text)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Pulsa el botón de un diálogo como lo haría el teclado: con la orden que el botón envía a
/// su diálogo.
fn press(dialog: Window, button: Window) -> Result<()> {
    dialog.post(win::WM_COMMAND, button.id() as usize, button.raw())
}

/// Espera el diálogo de Super PI con ese título.
fn superpi_dialog(process: &Running<'_>, title: &'static str) -> Result<Window> {
    wait_for(process, title, STEP_TIMEOUT, STEP_POLL, || {
        Ok(dialogs(process.pid())
            .into_iter()
            .find(|dialog| dialog.title() == title))
    })
}

/// Pide a Super PI el test de la posición `index` de su lista y arranca el cálculo: menú
/// «Calculate», diálogo «Setting» con la lista de tamaños y aviso «Start».
fn superpi_start(process: &Running<'_>, size: &str, index: usize, trace: Trace<'_>) -> Result<()> {
    let pid = process.pid();
    let main = wait_for(
        process,
        "la ventana de Super PI",
        STEP_TIMEOUT,
        STEP_POLL,
        || {
            Ok(win::top_windows(pid)
                .into_iter()
                .find(|window| window.visible() && window.class() == "Super PI"))
        },
    )?;
    trace(&format!("ventana principal «{}»", main.title()));

    main.post(win::WM_COMMAND, SUPERPI_CALCULATE, 0)?;
    let setting = superpi_dialog(process, "Setting")?;
    let sizes = setting.child("ComboBox", SUPERPI_SIZES).ok_or_else(|| {
        Error::Unexpected("el diálogo «Setting» no tiene la lista de tamaños".to_owned())
    })?;
    let offered = sizes.combo_item(index);
    if offered.trim() != size || !sizes.combo_select(index) {
        return Err(Error::Unexpected(format!(
            "en la posición {index} de la lista de tamaños hay «{}», no «{size}»",
            offered.trim()
        )));
    }
    let ok = setting
        .child("Button", 1)
        .ok_or_else(|| Error::Unexpected("el diálogo «Setting» no tiene botón OK".to_owned()))?;
    press(setting, ok)?;
    trace(&format!("tamaño «{}» elegido", offered.trim()));

    let start = superpi_dialog(process, "Start")?;
    let announced = dialog_text(start);
    trace(&format!("aviso «Start»: {announced}"));
    if !announced.contains(&format!(" {size} digits")) {
        return Err(Error::Unexpected(format!(
            "Super PI anuncia «{announced}» y se le pidió {size}"
        )));
    }
    let ok = start
        .children()
        .into_iter()
        .find(|child| child.class() == "Button")
        .ok_or_else(|| Error::Unexpected("el aviso «Start» no tiene botón".to_owned()))?;
    press(start, ok)?;
    trace("cálculo en marcha");
    Ok(())
}

/// Super PI Mod 1.5 XS: se le pide el test, se espera su aviso «Finish» y se lee el tiempo, que
/// queda dibujado en su ventana, de la memoria del proceso.
fn superpi(
    request: &Request<'_>,
    exe: &Path,
    work: &Path,
    desktop: Option<&str>,
    trace: Trace<'_>,
) -> Result<Outcome> {
    let program = request.program;
    let (index, digits) =
        report::superpi_size(&program.tests, request.test).ok_or_else(|| Error::UnknownTest {
            program: program.name.clone(),
            test: request.test.to_owned(),
            available: program.tests.join(", "),
        })?;

    let process = Running {
        process: Process::spawn(exe, work, desktop, &[])?,
        cancel: request.cancel,
    };
    let pid = process.pid();
    trace(&format!("proceso {pid} lanzado"));
    superpi_start(&process, request.test, index, trace)?;

    // Mientras calcula no se le envía ningún mensaje: sólo se enumeran sus ventanas.
    wait_for(
        &process,
        "el final del cálculo de Super PI",
        request.timeout,
        RUN_POLL,
        || {
            for dialog in dialogs(pid) {
                match dialog.title().as_str() {
                    "Finish" => return Ok(Some(())),
                    "Start" | "Setting" => {}
                    other => {
                        return Err(Error::Program {
                            title: other.to_owned(),
                            text: dialog_text(dialog),
                        });
                    }
                }
            }
            Ok(None)
        },
    )?;

    let image = process.read_image(&program.executable);
    let screen = report::parse_superpi_image(&image);
    trace(&format!(
        "aviso «Finish» · {} bytes de imagen leídos · {screen:?}",
        image.len()
    ));
    let SuperPiReport {
        total,
        loops,
        checksum,
    } = screen;
    let (seconds, time_text) = total.ok_or_else(|| {
        Error::Unexpected(
            "no se encuentra la línea del tiempo final en la memoria de Super PI".to_owned(),
        )
    })?;

    let (verification, verification_detail) = superpi_verify(&work.join("pi_data.txt"), digits);
    trace(&format!(
        "comprobación: {verification:?} · {verification_detail}"
    ));
    Ok(Outcome {
        seconds,
        time_text,
        threads: 1,
        loops,
        checksum,
        errors: None,
        verification,
        verification_detail,
    })
}

/// Coteja los decimales que Super PI dejó en `pi_data.txt` con la referencia de GugolPi.
fn superpi_verify(pi_data: &Path, digits: u64) -> (Verification, String) {
    let text = match std::fs::read_to_string(pi_data) {
        Ok(text) => text,
        Err(error) => {
            return (
                Verification::Unverified,
                format!("no se pudo leer pi_data.txt: {error}"),
            );
        }
    };
    let Some(decimals) = report::superpi_decimals(&text) else {
        return (
            Verification::Failed,
            "pi_data.txt no empieza por «PI=3.»".to_owned(),
        );
    };
    match pi_prefix::check(&decimals, digits) {
        PrefixCheck::Match => (
            Verification::Passed,
            format!(
                "los {} primeros decimales de pi_data.txt coinciden con la referencia",
                digits as usize - pi_prefix::UNCHECKED_TAIL
            ),
        ),
        PrefixCheck::Mismatch { expected, found } => (
            Verification::Failed,
            format!("los decimales no coinciden: SHA-256 {found}, se esperaba {expected}"),
        ),
        PrefixCheck::TooShort { found, needed } => (
            Verification::Failed,
            format!("pi_data.txt tiene {found} decimales y se cotejan {needed}"),
        ),
        PrefixCheck::NoReference => (
            Verification::Unverified,
            format!("no hay referencia para {digits} decimales"),
        ),
    }
}

/// La consola de wPrime: su cuadro de órdenes y su cuadro de salida. Es un formulario que no
/// se muestra, pero existe desde que el programa arranca.
fn wprime_console(pid: u32) -> Option<(Window, Window)> {
    win::top_windows(pid)
        .into_iter()
        .filter(|window| window.class() == "ThunderRT6FormDC")
        .find_map(|form| {
            let input = form.child("ThunderRT6TextBox", WPRIME_INPUT)?;
            let output = form.child("ThunderRT6TextBox", WPRIME_OUTPUT)?;
            output
                .text()
                .starts_with("Welcome to wPrime")
                .then_some((input, output))
        })
}

/// Escribe una orden en la consola de wPrime y pulsa Intro.
fn wprime_command(input: Window, command: &str) -> Result<()> {
    if !input.set_text(command) {
        return Err(Error::Unexpected(format!(
            "la consola de wPrime no aceptó la orden «{command}»"
        )));
    }
    input.post(win::WM_KEYDOWN, win::VK_RETURN, win::RETURN_DOWN)?;
    input.post(win::WM_CHAR, win::VK_RETURN, win::RETURN_DOWN)?;
    input.post(win::WM_KEYUP, win::VK_RETURN, win::RETURN_UP)
}

/// Pasa a la traza las líneas de la consola de wPrime que aún no se habían mostrado.
struct ConsoleEcho(usize);

impl ConsoleEcho {
    fn show(&mut self, console: &str, trace: Trace<'_>) {
        for line in console.get(self.0..).unwrap_or("").lines() {
            trace(&format!("wPrime> {line}"));
        }
        self.0 = console.len();
    }
}

/// Lanza el test `order` en la consola de wPrime y espera a que escriba su tiempo. Devuelve lo
/// que la consola dice desde esa orden.
fn wprime_test(
    process: &Running<'_>,
    (input, output): (Window, Window),
    order: &str,
    timeout: Duration,
    echo: &mut ConsoleEcho,
    trace: Trace<'_>,
) -> Result<String> {
    wprime_command(input, order)?;
    let prompt = format!(">{order}");
    let since_order = |console: &str| console.rfind(&prompt).map(|at| console[at..].to_owned());
    let mut length = 0;
    wait_for(
        process,
        "el final del cálculo de wPrime",
        timeout,
        RUN_POLL,
        || {
            // Preguntar la longitud es barato; el texto sólo se pide cuando ha cambiado.
            let now = output.text_len();
            if now == length {
                return Ok(None);
            }
            length = now;
            let console = output.text();
            echo.show(&console, trace);
            Ok(since_order(&console)
                .filter(|tail| report::parse_wprime_log(tail).total.is_some())
                .map(|_| ()))
        },
    )?;
    // «Test completed successfully.» llega justo después del tiempo.
    std::thread::sleep(RUN_POLL);
    let console = output.text();
    echo.show(&console, trace);
    since_order(&console).ok_or_else(|| {
        Error::Unexpected("la consola de wPrime perdió la orden del test".to_owned())
    })
}

/// wPrime 1.55: tiene una consola con órdenes. `ft <hilos>` fija los hilos y `st <n>` lanza el
/// test; al acabar escribe «Process completed in … seconds.».
fn wprime(
    request: &Request<'_>,
    exe: &Path,
    work: &Path,
    desktop: Option<&str>,
    trace: Trace<'_>,
) -> Result<Outcome> {
    let number = report::wprime_test_number(request.test).ok_or_else(|| Error::UnknownTest {
        program: request.program.name.clone(),
        test: request.test.to_owned(),
        available: request.program.tests.join(", "),
    })?;
    let threads = request
        .threads
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() as u32));

    // El manifiesto de wPrime pide permisos de administrador sólo para instalar CPU-Z; con
    // RunAsInvoker arranca con los permisos de quien lo lanza y no salta el aviso de UAC.
    let process = Running {
        process: Process::spawn(exe, work, desktop, &[("__COMPAT_LAYER", "RunAsInvoker")])?,
        cancel: request.cancel,
    };
    let pid = process.pid();
    trace(&format!("proceso {pid} lanzado"));
    let (input, output) = wait_for(
        &process,
        "la consola de wPrime",
        WPRIME_STARTUP,
        RUN_POLL,
        || {
            Ok(wprime_console(pid)
                .filter(|(_, output)| output.text().contains("Type help for instructions.")))
        },
    )?;
    let mut echo = ConsoleEcho(0);
    echo.show(&output.text(), trace);

    wprime_command(input, &format!("ft {threads}"))?;
    let confirmation = format!("Thread count set to {threads}");
    wait_for(
        &process,
        "que wPrime fije los hilos",
        STEP_TIMEOUT,
        STEP_POLL,
        || Ok(output.text().contains(&confirmation).then_some(())),
    )?;

    let log = wprime_test(
        &process,
        (input, output),
        &format!("st {number}"),
        request.timeout,
        &mut echo,
        trace,
    )?;
    let WPrimeReport {
        total,
        threads_done,
        errors,
        success,
    } = report::parse_wprime_log(&log);
    let (seconds, time_text) = total
        .ok_or_else(|| Error::Unexpected("wPrime no escribió el tiempo del test".to_owned()))?;
    let (verification, verification_detail) = if success && errors == 0 && threads_done == threads {
        (
            Verification::Passed,
            format!("wPrime terminó el test con sus {threads_done} hilos sin errores"),
        )
    } else {
        (
            Verification::Failed,
            format!(
                "wPrime acabó con {errors} errores, {threads_done} de {threads} hilos terminados y {} su mensaje de éxito",
                if success { "con" } else { "sin" }
            ),
        )
    };
    Ok(Outcome {
        seconds,
        time_text,
        threads,
        loops: Vec::new(),
        checksum: None,
        errors: Some(errors),
        verification,
        verification_detail,
    })
}
