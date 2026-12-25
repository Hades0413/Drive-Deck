//! Subidas y descargas: qué hacer si ya existe, cómo seguirlas y cómo fue.

use std::sync::Arc;

use crate::error::DriveError;

/// Qué hacer si el destino ya tiene un elemento con el mismo nombre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictPolicy {
    /// Conservar el existente y saltar este (lo más seguro).
    #[default]
    Skip,
    /// Guardar con otro nombre.
    Rename,
    /// Sustituir el existente (al subir: crea una versión nueva; nada se pierde).
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TransferFailure {
    pub name: String,
    pub error: String,
}

/// Resultado de una transferencia (aunque haya fallos parciales).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TransferSummary {
    pub transferred_items: u64,
    pub transferred_bytes: u64,
    pub skipped_items: u64,
    pub failed_items: u64,
    pub failures: Vec<TransferFailure>,
}

impl TransferSummary {
    pub fn is_success(&self) -> bool {
        self.failed_items == 0
    }

    /// Frase corta para una notificación: «3 subidos · 1 omitido · 1 con error».
    pub fn describe(&self, verb_plural: &str) -> String {
        let mut parts = vec![format!("{} {verb_plural}", self.transferred_items)];
        if self.skipped_items > 0 {
            parts.push(format!(
                "{} omitido{} (ya existía{})",
                self.skipped_items,
                plural(self.skipped_items),
                plural_n(self.skipped_items)
            ));
        }
        if self.failed_items > 0 {
            parts.push(format!("{} con error", self.failed_items));
        }
        parts.join(" · ")
    }
}

/// Recibe los bytes transferidos hasta ahora mientras dura la transferencia.
pub type ProgressFn = Arc<dyn Fn(u64) + Send + Sync>;

/// Seguimiento opcional de una transferencia en curso.
#[derive(Clone, Default)]
pub struct TransferWatch {
    /// Bytes transferidos hasta ahora.
    pub on_bytes: Option<ProgressFn>,
    /// Total previsto, cuando se conoce tarde (p. ej. tras copiar lo protegido).
    pub on_total: Option<ProgressFn>,
}

impl TransferWatch {
    pub fn new(on_bytes: impl Fn(u64) + Send + Sync + 'static) -> Self {
        Self {
            on_bytes: Some(Arc::new(on_bytes)),
            on_total: None,
        }
    }

    pub fn with_total(mut self, on_total: impl Fn(u64) + Send + Sync + 'static) -> Self {
        self.on_total = Some(Arc::new(on_total));
        self
    }

    pub fn report(&self, bytes: u64) {
        if let Some(f) = &self.on_bytes {
            f(bytes);
        }
    }

    pub fn set_total(&self, total: u64) {
        if let Some(f) = &self.on_total {
            f(total);
        }
    }
}

impl std::fmt::Debug for TransferWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransferWatch")
            .field("on_bytes", &self.on_bytes.is_some())
            .field("on_total", &self.on_total.is_some())
            .finish()
    }
}

/// Velocidad media móvil y tiempo restante a partir de muestras de bytes.
/// Pura (recibe el instante en segundos) para poder probarla sin relojes.
#[derive(Debug, Clone, Default)]
pub struct Throughput {
    last: Option<(f64, u64)>,
    /// Bytes por segundo, suavizado.
    rate: f64,
}

impl Throughput {
    /// Peso de la muestra nueva: estable sin tardar en reaccionar.
    const SMOOTHING: f64 = 0.3;

    /// Registra que en el instante `t` (s) iban `bytes`; devuelve la velocidad.
    pub fn sample(&mut self, t: f64, bytes: u64) -> f64 {
        if let Some((t0, b0)) = self.last {
            let dt = t - t0;
            if dt > 0.0 && bytes >= b0 {
                let now = (bytes - b0) as f64 / dt;
                self.rate = if self.rate == 0.0 {
                    now
                } else {
                    Self::SMOOTHING * now + (1.0 - Self::SMOOTHING) * self.rate
                };
            }
        }
        self.last = Some((t, bytes));
        self.rate
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Segundos que faltan para `total`, si hay velocidad.
    pub fn eta(&self, done: u64, total: u64) -> Option<u64> {
        (self.rate > 1.0 && total > done).then(|| ((total - done) as f64 / self.rate).ceil() as u64)
    }
}

/// ¿Merece la pena reintentar? Solo cortes de red o del proceso, nunca
/// errores de datos (no existe, sin permiso, cuota…).
pub fn is_transient(error: &DriveError) -> bool {
    const NETWORK: [&str; 9] = [
        "network",
        "econnreset",
        "econnrefused",
        "etimedout",
        "enotfound",
        "eai_again",
        "socket hang up",
        "fetch failed",
        "503",
    ];
    match error {
        DriveError::Io(_) => true,
        DriveError::Engine(msg) => {
            let msg = msg.to_lowercase();
            NETWORK.iter().any(|n| msg.contains(n))
        }
        _ => false,
    }
}

/// Reintentar es seguro salvo con «guardar con otro nombre»: repetiría copias
/// de lo que ya se transfirió (con las demás, el CLI salta lo idéntico).
pub fn retry_is_safe(policy: ConflictPolicy) -> bool {
    policy != ConflictPolicy::Rename
}

fn plural(n: u64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn plural_n(n: u64) -> &'static str {
    if n == 1 { "" } else { "n" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_results() {
        let s = TransferSummary {
            transferred_items: 3,
            skipped_items: 1,
            failed_items: 1,
            ..Default::default()
        };
        assert_eq!(
            s.describe("subidos"),
            "3 subidos · 1 omitido (ya existía) · 1 con error"
        );
        assert!(!s.is_success());
        assert!(TransferSummary::default().is_success());
    }

    #[test]
    fn transient_errors() {
        assert!(is_transient(&DriveError::Io("broken pipe".into())));
        assert!(is_transient(&DriveError::Engine(
            "TypeError: fetch failed".into()
        )));
        assert!(is_transient(&DriveError::Engine(
            "connect ECONNRESET".into()
        )));
        assert!(!is_transient(&DriveError::Engine("Quota exceeded".into())));
        assert!(!is_transient(&DriveError::NotFound("x".into())));
        assert!(!is_transient(&DriveError::Timeout));
        assert!(!retry_is_safe(ConflictPolicy::Rename));
        assert!(retry_is_safe(ConflictPolicy::Skip));
    }

    #[test]
    fn throughput() {
        let mut t = Throughput::default();
        assert_eq!(t.sample(0.0, 0), 0.0);
        assert_eq!(t.sample(1.0, 1000), 1000.0);
        let r = t.sample(2.0, 3000);
        assert!((r - 1300.0).abs() < 1e-6, "{r}");
        assert_eq!(t.eta(3000, 3000 + 13_000), Some(10));
        assert_eq!(Throughput::default().eta(0, 10), None);
    }

    #[test]
    fn watch_reports() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let seen = Arc::new(AtomicU64::new(0));
        let s = Arc::clone(&seen);
        let w = TransferWatch::new(move |b| s.store(b, Ordering::Relaxed));
        w.report(42);
        TransferWatch::default().report(7);
        assert_eq!(seen.load(Ordering::Relaxed), 42);
    }
}
