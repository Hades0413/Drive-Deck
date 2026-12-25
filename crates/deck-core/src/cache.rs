//! Caché LRU de listados: volver a una carpeta es instantáneo y se refresca en
//! segundo plano. Acotada en número de carpetas para no crecer sin límite.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::node::Node;
use crate::path::RemotePath;

#[derive(Debug)]
pub struct ListingCache {
    capacity: usize,
    /// Más reciente al final. Pocas entradas: una búsqueda lineal es lo más rápido.
    entries: VecDeque<(RemotePath, Arc<[Node]>)>,
}

impl ListingCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::new(),
        }
    }

    fn position(&self, path: &RemotePath) -> Option<usize> {
        self.entries.iter().position(|(p, _)| p == path)
    }

    /// Listado guardado (y lo marca como reciente).
    pub fn get(&mut self, path: &RemotePath) -> Option<Arc<[Node]>> {
        let i = self.position(path)?;
        let entry = self.entries.remove(i)?;
        let nodes = Arc::clone(&entry.1);
        self.entries.push_back(entry);
        Some(nodes)
    }

    pub fn put(&mut self, path: RemotePath, nodes: Arc<[Node]>) {
        if let Some(i) = self.position(&path) {
            self.entries.remove(i);
        }
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((path, nodes));
    }

    /// Copia de las entradas, de la menos a la más reciente (para guardarlas).
    pub fn snapshot(&self) -> Vec<(RemotePath, Arc<[Node]>)> {
        self.entries.iter().cloned().collect()
    }

    /// Carga entradas guardadas (en el mismo orden que [`Self::snapshot`]).
    pub fn restore(&mut self, entries: impl IntoIterator<Item = (RemotePath, Arc<[Node]>)>) {
        for (path, nodes) in entries {
            self.put(path, nodes);
        }
    }

    /// ¿Está esta carpeta en la caché? (sin marcarla como reciente).
    pub fn contains(&self, path: &RemotePath) -> bool {
        self.position(path).is_some()
    }

    /// Listado guardado sin marcarlo como reciente.
    pub fn peek(&self, path: &RemotePath) -> Option<&Arc<[Node]>> {
        self.position(path).map(|i| &self.entries[i].1)
    }

    /// Olvida una carpeta (tras cambiar su contenido).
    pub fn invalidate(&mut self, path: &RemotePath) {
        if let Some(i) = self.position(path) {
            self.entries.remove(i);
        }
    }

    /// Olvida todo (tras operaciones que afectan a varias carpetas).
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::Section;

    fn p(name: &str) -> RemotePath {
        RemotePath::root(Section::MyFiles).child(name).unwrap()
    }

    #[test]
    fn evicts_least_recently_used() {
        let mut c = ListingCache::new(2);
        c.put(p("a"), Arc::from(vec![]));
        c.put(p("b"), Arc::from(vec![]));
        assert!(c.get(&p("a")).is_some(), "a pasa a ser la más reciente");
        c.put(p("c"), Arc::from(vec![]));
        assert!(c.get(&p("b")).is_none(), "b era la menos usada");
        assert!(c.get(&p("a")).is_some());
        c.invalidate(&p("a"));
        assert_eq!(c.len(), 1);
        c.clear();
        assert!(c.is_empty());
    }
}
