//! Presentación de datos (en español): tamaños, duraciones y fechas.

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

/// Tiempo restante aproximado: `45 s`, `3 min`, `1 h 5 min`.
pub fn duration(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs.div_ceil(60)),
        _ => {
            let (h, m) = (secs / 3600, (secs % 3600) / 60);
            if m == 0 {
                format!("{h} h")
            } else {
                format!("{h} h {m} min")
            }
        }
    }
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
    fn durations() {
        assert_eq!(duration(45), "45 s");
        assert_eq!(duration(61), "2 min");
        assert_eq!(duration(3600), "1 h");
        assert_eq!(duration(3900), "1 h 5 min");
    }

    #[test]
    fn dates() {
        assert_eq!(short_date("2026-11-02T09:14:00.000Z"), "2026-11-02 09:14");
        assert_eq!(short_date("2026-11-02"), "2026-11-02");
    }
}
