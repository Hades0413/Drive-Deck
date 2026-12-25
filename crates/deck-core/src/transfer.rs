//! Subidas y descargas: qué hacer si ya existe y cómo fue.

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
}
