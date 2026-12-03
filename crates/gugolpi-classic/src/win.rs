//! Envoltorio seguro sobre la API de Win32 que usa el modo clásico.
//!
//! Es el único módulo del modo clásico con `unsafe` (ADR-0010). Cada función comprueba el
//! resultado de la llamada y no deja punteros ni manejadores a la vista del resto del crate.

use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_ALL, GetLastError, HANDLE, HWND, LPARAM, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQueryEx,
};
use windows_sys::Win32::System::ProcessStatus::GetMappedFileNameW;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, GetThreadDesktop, HDESK, SetThreadDesktop,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetCurrentThreadId,
    GetExitCodeProcess, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW, TerminateProcess,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetDlgCtrlID, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW,
};
use windows_sys::core::BOOL;

use crate::Error;

/// Milisegundos que se espera la respuesta de una ventana a un mensaje.
const SEND_TIMEOUT_MS: u32 = 2_000;

/// Milisegundos que se espera a que el proceso muera tras terminarlo.
const EXIT_WAIT_MS: u32 = 5_000;

/// Región de imagen más grande que se lee de un proceso.
const MAX_REGION: usize = 64 << 20;

pub const WM_SETTEXT: u32 = 0x000C;
pub const WM_GETTEXT: u32 = 0x000D;
pub const WM_GETTEXTLENGTH: u32 = 0x000E;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_COMMAND: u32 = 0x0111;
pub const CB_GETLBTEXT: u32 = 0x0148;
pub const CB_GETLBTEXTLEN: u32 = 0x0149;
pub const CB_SETCURSEL: u32 = 0x014E;
pub const VK_RETURN: usize = 0x0D;

/// `lparam` de pulsar y de soltar la tecla Intro, como los manda el teclado: código de
/// exploración 0x1C y una repetición; al soltar, además, los bits 30 y 31 (0xC01C0001).
pub const RETURN_DOWN: isize = 0x001C_0001;
pub const RETURN_UP: isize = -0x3FE3_FFFF;

/// Error de la última llamada de este hilo.
fn last_error(call: &'static str) -> Error {
    // SAFETY: GetLastError sólo lee el estado del hilo actual.
    let code = unsafe { GetLastError() };
    Error::Windows { call, code }
}

/// Texto en UTF-16 terminado en nulo.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// Escritorio de Windows aparte, sin mostrar, al que queda unido el hilo que lo crea. Lo que se
/// lance en él tiene ventanas reales, pero no aparecen en la pantalla del usuario.
pub struct Desktop {
    handle: HDESK,
    previous: HDESK,
    name: String,
}

impl Desktop {
    /// Crea el escritorio y une a él el hilo actual, que no debe tener ventanas todavía.
    pub fn attach() -> Result<Self, Error> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "gugolpi-classic-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let name_w = wide(&name);
        // SAFETY: sin argumentos con punteros; devuelve un manejador que no hay que cerrar.
        let previous = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
        // SAFETY: el nombre es un búfer UTF-16 terminado en nulo que vive durante la llamada;
        // el resto de punteros son nulos, que la función admite.
        let handle =
            unsafe { CreateDesktopW(name_w.as_ptr(), null(), null(), 0, GENERIC_ALL, null()) };
        if handle.is_null() {
            return Err(last_error("CreateDesktopW"));
        }
        // SAFETY: `handle` es un escritorio recién creado y válido.
        if unsafe { SetThreadDesktop(handle) } == 0 {
            let error = last_error("SetThreadDesktop");
            // SAFETY: `handle` es válido y nadie más lo usa.
            unsafe { CloseDesktop(handle) };
            return Err(error);
        }
        Ok(Self {
            handle,
            previous,
            name,
        })
    }

    /// Nombre del escritorio, para lanzar procesos en él.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // Si alguna de las dos llamadas falla no hay nada más que hacer: el escritorio
        // desaparece cuando el proceso termina.
        // SAFETY: los dos manejadores son válidos; el hilo vuelve a su escritorio de origen
        // antes de cerrar el que creó.
        unsafe {
            if !self.previous.is_null() {
                SetThreadDesktop(self.previous);
            }
            CloseDesktop(self.handle);
        }
    }
}

/// Bloque de entorno para `CreateProcessW`: el de este proceso con las variables de `extra`
/// añadidas o sustituidas.
fn environment(extra: &[(&str, &str)]) -> Vec<u16> {
    let mut block = Vec::new();
    let mut push = |key: &OsStr, value: &OsStr| {
        block.extend(key.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    };
    for (key, value) in std::env::vars_os() {
        if !extra.iter().any(|(name, _)| key.eq_ignore_ascii_case(name)) {
            push(&key, &value);
        }
    }
    for (key, value) in extra {
        push(OsStr::new(key), OsStr::new(value));
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

/// Proceso lanzado por el modo clásico. Al soltarlo se termina, junto con los que haya creado.
pub struct Process {
    handle: HANDLE,
    job: HANDLE,
    pid: u32,
}

impl Process {
    /// Lanza `exe` con `cwd` como directorio de trabajo, en el escritorio `desktop` (o en el
    /// del usuario si es `None`) y con las variables de entorno de `extra` añadidas.
    pub fn spawn(
        exe: &Path,
        cwd: &Path,
        desktop: Option<&str>,
        extra: &[(&str, &str)],
    ) -> Result<Self, Error> {
        let application = wide(exe);
        let mut command: Vec<u16> = Some(u16::from(b'"'))
            .into_iter()
            .chain(exe.as_os_str().encode_wide())
            .chain([u16::from(b'"'), 0])
            .collect();
        let directory = wide(cwd);
        let mut desktop_w = desktop.map(wide);
        let block = environment(extra);

        // SAFETY: STARTUPINFOW y PROCESS_INFORMATION son estructuras de datos planas para las
        // que todos los bytes a cero son un valor válido.
        let (mut startup, mut created) = unsafe {
            (
                std::mem::zeroed::<STARTUPINFOW>(),
                std::mem::zeroed::<PROCESS_INFORMATION>(),
            )
        };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        startup.lpDesktop = desktop_w.as_mut().map_or(null_mut(), Vec::as_mut_ptr);
        // SAFETY: todos los punteros apuntan a búferes terminados en nulo o a estructuras que
        // viven hasta el final de la llamada; la línea de órdenes es modificable, como exige
        // la función, y el bloque de entorno es UTF-16 con doble nulo final.
        let ok = unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                block.as_ptr().cast(),
                directory.as_ptr(),
                &raw const startup,
                &raw mut created,
            )
        };
        if ok == 0 {
            return Err(last_error("CreateProcessW"));
        }
        let job = kill_on_close_job(created.hProcess);
        // SAFETY: `hThread` es el hilo principal, suspendido, del proceso recién creado; tras
        // reanudarlo ya no se necesita su manejador.
        unsafe {
            ResumeThread(created.hThread);
            CloseHandle(created.hThread);
        }
        Ok(Self {
            handle: created.hProcess,
            job,
            pid: created.dwProcessId,
        })
    }

    /// Identificador del proceso.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Código de salida, si el proceso ya terminó.
    pub fn exit_code(&self) -> Option<u32> {
        // SAFETY: `handle` es un manejador válido mientras exista `self`.
        if unsafe { WaitForSingleObject(self.handle, 0) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0;
        // SAFETY: `handle` es válido y `code` es un entero donde escribir.
        unsafe { GetExitCodeProcess(self.handle, &raw mut code) };
        Some(code)
    }

    /// Si la región que empieza en `base` es parte de la imagen del fichero `file_name`.
    fn mapped_from(&self, base: usize, file_name: &str) -> bool {
        let mut buffer = [0u16; 1024];
        // SAFETY: el búfer tiene la longitud que se declara y `handle` es válido; `base` sólo
        // se usa como dirección dentro del otro proceso.
        let length = unsafe {
            GetMappedFileNameW(
                self.handle,
                base as *const c_void,
                buffer.as_mut_ptr(),
                u32::try_from(buffer.len()).unwrap_or(u32::MAX),
            )
        } as usize;
        let path = OsString::from_wide(&buffer[..length.min(buffer.len())]);
        let path = path.to_string_lossy();
        path.rsplit(['\\', '/'])
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case(file_name))
    }

    /// Lee de la memoria del proceso las páginas legibles de la imagen de su ejecutable
    /// `file_name`, una tras otra. Ahí guarda Super PI el texto que dibuja en su ventana.
    pub fn read_image(&self, file_name: &str) -> Vec<u8> {
        let mut image = Vec::new();
        let mut address = 0usize;
        loop {
            // SAFETY: estructura de datos plana; todos los bytes a cero son válidos.
            let mut info = unsafe { std::mem::zeroed::<MEMORY_BASIC_INFORMATION>() };
            // SAFETY: `info` tiene el tamaño que se declara y `handle` es válido; `address`
            // es una dirección del otro proceso que no se desreferencia aquí.
            let written = unsafe {
                VirtualQueryEx(
                    self.handle,
                    address as *const c_void,
                    &raw mut info,
                    size_of::<MEMORY_BASIC_INFORMATION>(),
                )
            };
            let (base, size) = (info.BaseAddress as usize, info.RegionSize);
            if written == 0 || size == 0 {
                break;
            }
            let readable = info.State == MEM_COMMIT
                && info.Type == MEM_IMAGE
                && info.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0;
            if readable && size <= MAX_REGION && self.mapped_from(base, file_name) {
                let start = image.len();
                image.resize(start + size, 0);
                let mut read = 0usize;
                // SAFETY: el destino son `size` bytes recién reservados de `image`; el origen
                // es memoria del otro proceso, que la función valida.
                let ok = unsafe {
                    ReadProcessMemory(
                        self.handle,
                        base as *const c_void,
                        image[start..].as_mut_ptr().cast(),
                        size,
                        &raw mut read,
                    )
                };
                image.truncate(start + if ok == 0 { 0 } else { read.min(size) });
            }
            let Some(next) = base.checked_add(size) else {
                break;
            };
            address = next;
        }
        image
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: los manejadores son válidos y sólo se cierran aquí. Terminar un proceso que
        // ya acabó falla sin más consecuencias.
        unsafe {
            TerminateProcess(self.handle, 1);
            WaitForSingleObject(self.handle, EXIT_WAIT_MS);
            CloseHandle(self.handle);
            if !self.job.is_null() {
                CloseHandle(self.job);
            }
        }
    }
}

/// Mete el proceso en un trabajo de Windows que mata a todos sus miembros cuando se cierra su
/// manejador, para que no quede nada vivo si GugolPi termina de golpe. Si no se puede, devuelve
/// nulo y se sigue sin esa red.
fn kill_on_close_job(process: HANDLE) -> HANDLE {
    // SAFETY: los punteros nulos piden un trabajo sin nombre con seguridad por defecto.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return job;
    }
    // SAFETY: estructura de datos plana; todos los bytes a cero son válidos.
    let mut limits = unsafe { std::mem::zeroed::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `limits` tiene el tipo y el tamaño que corresponden a la clase de información
    // indicada, y los dos manejadores son válidos.
    let ok = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) != 0
            && AssignProcessToJobObject(job, process) != 0
    };
    if ok {
        return job;
    }
    // SAFETY: `job` es válido y no se ha entregado a nadie.
    unsafe { CloseHandle(job) };
    null_mut()
}

/// Una ventana o un control. Es sólo su identificador: si la ventana ya no existe, las
/// consultas devuelven vacío y los envíos fallan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(usize);

/// Apunta cada ventana que enumera Windows en el `Vec<Window>` que llega en `list`.
unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` es el puntero a un `Vec<Window>` vivo que pasa `enumerate`, y Windows
    // llama a esta función sólo durante esa llamada y en su mismo hilo.
    let list = unsafe { &mut *(list as *mut Vec<Window>) };
    list.push(Window(window as usize));
    1
}

/// Ventanas de nivel superior del proceso `pid` en el escritorio de este hilo.
pub fn top_windows(pid: u32) -> Vec<Window> {
    let mut list: Vec<Window> = Vec::new();
    // SAFETY: `collect` recibe el puntero a `list`, que vive hasta que la llamada vuelve.
    unsafe { EnumWindows(Some(collect), (&raw mut list) as LPARAM) };
    list.retain(|window| window.pid() == pid);
    list
}

impl Window {
    fn handle(self) -> HWND {
        self.0 as HWND
    }

    /// Valor del identificador, para pasarlo en un mensaje.
    pub fn raw(self) -> isize {
        self.0.cast_signed()
    }

    /// Proceso al que pertenece.
    pub fn pid(self) -> u32 {
        let mut pid = 0;
        // SAFETY: `pid` es un entero donde escribir; un identificador de ventana no válido
        // sólo hace que la función devuelva cero.
        unsafe { GetWindowThreadProcessId(self.handle(), &raw mut pid) };
        pid
    }

    /// Todos los controles que contiene, a cualquier profundidad.
    pub fn children(self) -> Vec<Window> {
        let mut list: Vec<Window> = Vec::new();
        // SAFETY: como en `top_windows`.
        unsafe { EnumChildWindows(self.handle(), Some(collect), (&raw mut list) as LPARAM) };
        list
    }

    /// El control de esa clase y ese identificador de control.
    pub fn child(self, class: &str, id: i32) -> Option<Window> {
        self.children()
            .into_iter()
            .find(|child| child.id() == id && child.class() == class)
    }

    /// Clase de la ventana.
    pub fn class(self) -> String {
        let mut buffer = [0u16; 256];
        // SAFETY: el búfer tiene la longitud que se declara.
        let length = unsafe {
            GetClassNameW(
                self.handle(),
                buffer.as_mut_ptr(),
                i32::try_from(buffer.len()).unwrap_or(i32::MAX),
            )
        };
        String::from_utf16_lossy(&buffer[..(length.max(0) as usize).min(buffer.len())])
    }

    /// Identificador de control dentro de su ventana.
    pub fn id(self) -> i32 {
        // SAFETY: sin punteros; un identificador no válido devuelve cero.
        unsafe { GetDlgCtrlID(self.handle()) }
    }

    /// Si es visible en su escritorio.
    pub fn visible(self) -> bool {
        // SAFETY: sin punteros; un identificador no válido devuelve cero.
        unsafe { IsWindowVisible(self.handle()) != 0 }
    }

    /// Título de una ventana de nivel superior. No envía ningún mensaje, así que no molesta a
    /// un programa ocupado calculando.
    pub fn title(self) -> String {
        // SAFETY: sin punteros.
        let length = unsafe { GetWindowTextLengthW(self.handle()) }.max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        // SAFETY: el búfer tiene la longitud que se declara.
        let copied = unsafe {
            GetWindowTextW(
                self.handle(),
                buffer.as_mut_ptr(),
                i32::try_from(buffer.len()).unwrap_or(i32::MAX),
            )
        };
        String::from_utf16_lossy(&buffer[..(copied.max(0) as usize).min(length)])
    }

    /// Envía un mensaje y espera la respuesta un tiempo limitado.
    pub fn send(self, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
        let mut result = 0usize;
        // SAFETY: `result` es un entero donde escribir. Cuando `lparam` lleva un puntero, quien
        // llama garantiza que apunta a un búfer vivo del tamaño que el mensaje espera.
        let ok = unsafe {
            SendMessageTimeoutW(
                self.handle(),
                message,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                SEND_TIMEOUT_MS,
                &raw mut result,
            )
        };
        (ok != 0).then_some(result.cast_signed())
    }

    /// Deja un mensaje en la cola de la ventana sin esperar a que lo atienda.
    pub fn post(self, message: u32, wparam: usize, lparam: isize) -> Result<(), Error> {
        // SAFETY: ninguno de los mensajes que se publican lleva punteros.
        if unsafe { PostMessageW(self.handle(), message, wparam, lparam) } == 0 {
            return Err(last_error("PostMessageW"));
        }
        Ok(())
    }

    /// Longitud del texto de un control.
    pub fn text_len(self) -> usize {
        self.send(WM_GETTEXTLENGTH, 0, 0).unwrap_or(0).max(0) as usize
    }

    /// Texto de un control.
    pub fn text(self) -> String {
        let length = self.text_len();
        let mut buffer = vec![0u16; length + 1];
        // El puntero cumple lo que pide `send`: `buffer` vive hasta el final de la llamada y
        // WM_GETTEXT escribe como mucho los caracteres que se le indican en `wparam`.
        let copied = self
            .send(WM_GETTEXT, buffer.len(), buffer.as_mut_ptr() as isize)
            .unwrap_or(0)
            .max(0) as usize;
        String::from_utf16_lossy(&buffer[..copied.min(length)])
    }

    /// Cambia el texto de un control.
    pub fn set_text(self, text: &str) -> bool {
        let text = wide(text);
        // El puntero cumple lo que pide `send`: `text` termina en nulo y vive hasta el final.
        self.send(WM_SETTEXT, 0, text.as_ptr() as isize) == Some(1)
    }

    /// Selecciona el elemento `index` de una lista desplegable.
    pub fn combo_select(self, index: usize) -> bool {
        self.send(CB_SETCURSEL, index, 0) == Some(index.cast_signed())
    }

    /// Texto del elemento `index` de una lista desplegable.
    pub fn combo_item(self, index: usize) -> String {
        let Some(length) = self
            .send(CB_GETLBTEXTLEN, index, 0)
            .and_then(|n| usize::try_from(n).ok())
        else {
            return String::new();
        };
        let mut buffer = vec![0u16; length + 1];
        // El puntero cumple lo que pide `send`: el búfer cabe el elemento y su nulo final,
        // según acaba de decir CB_GETLBTEXTLEN.
        let copied = self
            .send(CB_GETLBTEXT, index, buffer.as_mut_ptr() as isize)
            .unwrap_or(0)
            .max(0) as usize;
        String::from_utf16_lossy(&buffer[..copied.min(length)])
    }
}
