//! Ordenar y filtrar listados (puro: la interfaz solo muestra el resultado).

use std::cmp::Ordering;

use crate::node::Node;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortOrder {
    pub key: SortKey,
    pub ascending: bool,
}

impl Default for SortOrder {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            ascending: true,
        }
    }
}

/// Carpetas primero (como en cualquier explorador) y después por la clave
/// elegida; los nombres se comparan sin distinguir mayúsculas y con los números
/// en orden natural («foto 2» antes que «foto 10»).
pub fn sort(nodes: &mut [Node], order: SortOrder) {
    nodes.sort_by(|a, b| {
        let folders_first = b.kind.is_container().cmp(&a.kind.is_container());
        folders_first.then_with(|| {
            let by_key = match order.key {
                SortKey::Name => natural_cmp(a.display_name(), b.display_name()),
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Modified => a.modified.cmp(&b.modified),
            }
            .then_with(|| natural_cmp(a.display_name(), b.display_name()));
            if order.ascending {
                by_key
            } else {
                by_key.reverse()
            }
        })
    });
}

/// Elementos cuyo nombre contiene `query` (sin mayúsculas ni tildes).
pub fn filter<'a>(nodes: &'a [Node], query: &str) -> Vec<&'a Node> {
    let q = Query::new(query);
    nodes.iter().filter(|n| q.matches(n)).collect()
}

/// Búsqueda preparada una vez y aplicada a muchos elementos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query(String);

impl Query {
    pub fn new(text: &str) -> Self {
        Self(fold(text.trim()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn matches(&self, node: &Node) -> bool {
        self.is_empty() || fold(node.display_name()).contains(&self.0)
    }
}

/// Minúsculas y sin tildes, para buscar «cancion» y encontrar «Canción».
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            other => other,
        })
        .collect()
}

/// Comparación natural: trozos numéricos por su valor, el resto sin mayúsculas.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let n = take_number(&mut x);
                let m = take_number(&mut y);
                match n.cmp(&m) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u128 {
    let mut n: u128 = 0;
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        n = n
            .saturating_mul(10)
            .saturating_add(u128::from(c as u8 - b'0'));
        it.next();
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::NodeKind;
    use crate::node::tests::node;

    fn names(nodes: &[Node]) -> Vec<&str> {
        nodes.iter().map(Node::display_name).collect()
    }

    #[test]
    fn folders_first_then_natural_names() {
        let mut v = vec![
            node("foto 10.jpg", NodeKind::File),
            node("Zeta", NodeKind::Folder),
            node("foto 2.jpg", NodeKind::File),
            node("alfa", NodeKind::Folder),
        ];
        sort(&mut v, SortOrder::default());
        assert_eq!(names(&v), ["alfa", "Zeta", "foto 2.jpg", "foto 10.jpg"]);
        sort(
            &mut v,
            SortOrder {
                key: SortKey::Name,
                ascending: false,
            },
        );
        assert_eq!(names(&v), ["Zeta", "alfa", "foto 10.jpg", "foto 2.jpg"]);
    }

    #[test]
    fn sort_by_size_keeps_folders_on_top() {
        let mut big = node("grande", NodeKind::File);
        big.size = Some(10);
        let mut small = node("pequeño", NodeKind::File);
        small.size = Some(1);
        let mut v = vec![big, node("carpeta", NodeKind::Folder), small];
        sort(
            &mut v,
            SortOrder {
                key: SortKey::Size,
                ascending: true,
            },
        );
        assert_eq!(names(&v), ["carpeta", "pequeño", "grande"]);
    }

    #[test]
    fn filter_ignores_case_and_accents() {
        let v = vec![
            node("Canción.mp3", NodeKind::File),
            node("otra", NodeKind::File),
        ];
        assert_eq!(filter(&v, "CANCION").len(), 1);
        assert_eq!(filter(&v, "  ").len(), 2);
    }
}
