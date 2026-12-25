//! Presentación de datos (en español): tamaños y fechas.

/// Tamaño legible con unidades binarias y coma decimal: `1,5 MB`.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let text = if value >= 100.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    format!("{} {}", text.replace('.', ","), UNITS[unit])
}

/// `2026-11-02T09:14:00.000Z` → `2026-11-02 09:14` (UTC). La interfaz puede
/// pasarlo a la hora local; esto es el respaldo sin dependencias.
pub fn short_date(iso: &str) -> String {
    let (date, rest) = iso.split_once('T').unwrap_or((iso, ""));
    let time: String = rest.chars().take(5).collect();
    if time.len() == 5 {
        format!("{date} {time}")
    } else {
        date.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1536), "1,5 KB");
        assert_eq!(size(482_133), "471 KB");
        assert_eq!(size(5 * 1024 * 1024 * 1024), "5,0 GB");
    }

    #[test]
    fn dates() {
        assert_eq!(short_date("2026-11-02T09:14:00.000Z"), "2026-11-02 09:14");
        assert_eq!(short_date("2026-11-02"), "2026-11-02");
    }
}
