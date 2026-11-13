//! Hilos de trabajo: creación, afinidad y prioridad, compartidos por los tres módulos.
//!
//! Lo que el sistema operativo concede (fijar un hilo a un núcleo, subir su prioridad) se
//! devuelve al llamador para que el resultado diga lo que ocurrió de verdad, no lo que se pidió:
//! en macOS, por ejemplo, la afinidad por núcleo no existe y la petición se ignora.

use std::thread;

use crate::config::RunConfig;
use crate::error::{Error, Result};

/// Qué pedir al sistema para cada hilo de trabajo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ThreadSetup {
    /// Fijar cada hilo a un núcleo distinto.
    pub affinity: bool,
    /// Elevar la prioridad de planificación del hilo.
    pub high_priority: bool,
}

impl ThreadSetup {
    /// Peticiones que declara una configuración.
    pub(crate) fn from_config(config: &RunConfig) -> Self {
        Self {
            affinity: config.affinity,
            high_priority: config.high_priority,
        }
    }
}

/// Salida de un grupo de hilos de trabajo.
#[derive(Debug)]
pub(crate) struct Workers<T> {
    /// Lo que devolvió cada hilo, en orden de índice.
    pub outputs: Vec<T>,
    /// `true` si se pidió afinidad y el sistema fijó todos los hilos.
    pub affinity_applied: bool,
    /// `true` si se pidió prioridad alta y el sistema la concedió a todos los hilos.
    pub priority_applied: bool,
}

/// Lanza `threads` hilos con ámbito, aplica afinidad y prioridad según `setup` y recoge lo que
/// devuelve `work(índice)`. Un hilo caído se convierte en [`Error::Internal`]; el primer error
/// de cualquier hilo se propaga.
pub(crate) fn run_workers<T, F>(threads: usize, setup: ThreadSetup, work: F) -> Result<Workers<T>>
where
    T: Send,
    F: Fn(usize) -> Result<T> + Sync,
{
    let threads = threads.max(1);
    let work = &work;
    let joined: Vec<Result<(T, bool, bool)>> = thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|index| {
                scope.spawn(move || {
                    let pinned = setup.affinity && pin_to_core(index);
                    let raised = setup.high_priority && raise_priority();
                    work(index).map(|out| (out, pinned, raised))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(Error::Internal("un hilo de trabajo falló".to_owned())))
            })
            .collect()
    });

    let mut outputs = Vec::with_capacity(threads);
    let mut affinity_applied = setup.affinity;
    let mut priority_applied = setup.high_priority;
    for item in joined {
        let (out, pinned, raised) = item?;
        outputs.push(out);
        affinity_applied &= pinned;
        priority_applied &= raised;
    }
    Ok(Workers {
        outputs,
        affinity_applied,
        priority_applied,
    })
}

/// Fija el hilo actual al núcleo `index` (módulo los disponibles). `false` si el sistema no lo
/// permite o no expone núcleos.
fn pin_to_core(index: usize) -> bool {
    core_affinity::get_core_ids()
        .filter(|ids| !ids.is_empty())
        .and_then(|ids| ids.get(index % ids.len()).copied())
        .is_some_and(core_affinity::set_for_current)
}

/// Eleva la prioridad del hilo actual al máximo que permite el sistema sin privilegios.
fn raise_priority() -> bool {
    thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Max).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_outputs_in_index_order() {
        let workers = run_workers(4, ThreadSetup::default(), |i| Ok(i * 10)).expect("workers");
        assert_eq!(workers.outputs, vec![0, 10, 20, 30]);
        assert!(!workers.affinity_applied);
        assert!(!workers.priority_applied);
    }

    #[test]
    fn first_error_wins() {
        let err = run_workers(3, ThreadSetup::default(), |i| {
            if i == 1 { Err(Error::Cancelled) } else { Ok(i) }
        })
        .expect_err("debe fallar");
        assert!(matches!(err, Error::Cancelled));
    }

    #[test]
    fn affinity_flag_reflects_what_the_system_granted() {
        let setup = ThreadSetup {
            affinity: true,
            high_priority: true,
        };
        let workers = run_workers(2, setup, |_| Ok(())).expect("workers");
        // No sabemos qué concede esta máquina; sólo que la respuesta es coherente con la petición.
        assert_eq!(workers.outputs.len(), 2);
        if cfg!(target_os = "macos") {
            assert!(!workers.affinity_applied, "macOS no fija hilos a núcleos");
        }
    }
}
