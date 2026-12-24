//! Cola de reproducción.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::Track;

/// `tracks` conserva el orden original y `order` dice en cuál suenan, así quitar el modo
/// aleatorio devuelve la lista como estaba.
#[derive(Debug, Default)]
pub struct Queue {
    tracks: Vec<Arc<Track>>,
    order: Vec<u32>,
    pos: usize,
    shuffled: bool,
    /// Cambia con cada lista nueva: lo que se pidió para la anterior ya no vale.
    pub stamp: u32,
    /// Cambia con cualquier cambio en las canciones o en su orden.
    pub version: u32,
}

impl Queue {
    pub fn new(shuffled: bool) -> Self {
        Self { shuffled, ..Self::default() }
    }

    /// Sustituye la cola y empieza por `start`.
    pub fn replace(&mut self, tracks: Vec<Arc<Track>>, start: usize) {
        self.order = (0..tracks.len() as u32).collect();
        self.tracks = tracks;
        self.stamp = self.stamp.wrapping_add(1);
        self.version = self.version.wrapping_add(1);
        self.pos = start.min(self.tracks.len().saturating_sub(1));
        if self.shuffled {
            self.shuffle();
        }
    }

    /// Deja la cola como estaba al cerrar la aplicación. Si `order` no es el de estas canciones, suenan
    /// en el suyo.
    pub fn restore(&mut self, tracks: Vec<Arc<Track>>, order: Vec<u32>, at: usize, shuffled: bool) {
        self.replace(tracks, 0);
        let mut seen = vec![false; self.tracks.len()];
        let once = |i: &u32| seen.get_mut(*i as usize).is_some_and(|seen| !std::mem::replace(seen, true));
        if shuffled && order.len() == self.tracks.len() && order.iter().all(once) {
            self.order = order;
        }
        self.shuffled = shuffled;
        self.jump(at);
    }

    /// Las canciones, en el orden en que se añadieron, y en cuál suenan si no es el mismo.
    pub fn parts(&self) -> (&[Arc<Track>], &[u32]) {
        (&self.tracks, if self.shuffled { &self.order } else { &[] })
    }

    pub fn push(&mut self, track: Arc<Track>) {
        self.version = self.version.wrapping_add(1);
        self.order.push(self.tracks.len() as u32);
        self.tracks.push(track);
    }

    /// Añade más canciones de la misma lista. En modo aleatorio se mezclan con las que faltan por sonar.
    pub fn extend(&mut self, tracks: impl IntoIterator<Item = Arc<Track>>) {
        let before = self.len();
        tracks.into_iter().for_each(|track| self.push(track));
        if self.shuffled && self.len() > before {
            self.mix(self.pos + 1);
        }
    }

    /// Quita la canción en la posición `at` del orden de reproducción. Si era la actual,
    /// la siguiente ocupa su lugar; devuelve si lo era.
    pub fn remove(&mut self, at: usize) -> bool {
        if at >= self.order.len() {
            return false;
        }
        self.version = self.version.wrapping_add(1);
        let gone = self.order.remove(at);
        self.tracks.remove(gone as usize);
        for i in &mut self.order {
            if *i > gone {
                *i -= 1;
            }
        }
        let current = at == self.pos;
        if at < self.pos || (current && self.pos == self.order.len()) {
            self.pos = self.pos.saturating_sub(1);
        }
        current
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn get(&self, at: usize) -> Option<&Arc<Track>> {
        self.order.get(at).map(|&i| &self.tracks[i as usize])
    }

    pub fn current(&self) -> Option<&Arc<Track>> {
        self.get(self.pos)
    }

    pub fn jump(&mut self, at: usize) {
        if at < self.order.len() {
            self.pos = at;
        }
    }

    /// Dónde está la siguiente; al final, vuelve al principio solo con `wrap`.
    fn following(&self, wrap: bool) -> Option<usize> {
        let at = self.pos + 1;
        if at < self.order.len() { Some(at) } else { (wrap && !self.is_empty()).then_some(0) }
    }

    pub fn after(&self, wrap: bool) -> Option<&Arc<Track>> {
        self.get(self.following(wrap)?)
    }

    /// Pasa a la siguiente, si hay.
    pub fn advance(&mut self, wrap: bool) -> bool {
        let next = self.following(wrap);
        self.pos = next.unwrap_or(self.pos);
        next.is_some()
    }

    pub fn go_back(&mut self, wrap: bool) -> bool {
        if self.pos > 0 {
            self.pos -= 1;
        } else if wrap && !self.order.is_empty() {
            self.pos = self.order.len() - 1;
        } else {
            return false;
        }
        true
    }

    pub fn is_shuffled(&self) -> bool {
        self.shuffled
    }

    /// Cambia el modo aleatorio sin cambiar la canción que suena.
    pub fn set_shuffled(&mut self, on: bool) {
        self.shuffled = on;
        self.version = self.version.wrapping_add(1);
        if on {
            self.shuffle();
        } else if let Some(&current) = self.order.get(self.pos) {
            self.order.sort_unstable();
            self.pos = current as usize;
        }
    }

    /// La actual queda la primera y el resto, mezclado (Fisher-Yates).
    fn shuffle(&mut self) {
        if self.order.is_empty() {
            return;
        }
        self.order.swap(0, self.pos);
        self.pos = 0;
        self.mix(1);
    }

    /// Mezcla desde la posición `first` hasta el final.
    fn mix(&mut self, first: usize) {
        let mut seed = seed();
        for i in (first + 1..self.order.len()).rev() {
            // xorshift64: de sobra para barajar canciones, y evita la dependencia `rand`.
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            self.order.swap(i, first + (seed % (i - first + 1) as u64) as usize);
        }
    }
}

fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1
}

/// Una posición cualquiera de una lista con `len` canciones.
pub fn any(len: usize) -> usize {
    // Los últimos dígitos del reloj pueden ser siempre cero.
    (seed().wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as usize % len.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(n: usize) -> Vec<Arc<Track>> {
        (0..n)
            .map(|i| {
                Arc::new(Track {
                    id: i.to_string().into(),
                    title: "".into(),
                    artist: "".into(),
                    album: "".into(),
                    duration: None,
                })
            })
            .collect()
    }

    fn ids(q: &Queue) -> Vec<usize> {
        (0..q.len()).map(|i| q.get(i).unwrap().id.parse().unwrap()).collect()
    }

    #[test]
    fn walks_and_wraps() {
        let mut q = Queue::new(false);
        assert!(!q.advance(true) && !q.go_back(true) && q.current().is_none());
        q.replace(tracks(3), 1);
        assert!(q.advance(false));
        assert!(!q.advance(false));
        assert_eq!(q.position(), 2);
        assert!(q.advance(true));
        assert_eq!(q.position(), 0);
        assert!(!q.go_back(false));
        assert!(q.go_back(true));
        assert_eq!(q.position(), 2);
    }

    #[test]
    fn shuffle_keeps_every_track_and_the_current_one() {
        let mut q = Queue::new(false);
        q.replace(tracks(50), 20);
        q.set_shuffled(true);
        assert_eq!(&*q.current().unwrap().id, "20");
        assert_ne!(ids(&q)[1..], (0..50).filter(|i| *i != 20).collect::<Vec<_>>()[..]);
        let mut sorted = ids(&q);
        sorted.sort_unstable();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        q.set_shuffled(false);
        assert_eq!(ids(&q), (0..50).collect::<Vec<_>>());
        assert_eq!(q.position(), 20);
    }

    #[test]
    fn a_queue_can_be_put_back_as_it_was() {
        let mut q = Queue::new(false);
        q.replace(tracks(20), 3);
        q.set_shuffled(true);
        q.jump(7);
        let again = |tracks: &[Arc<Track>], order: Vec<u32>| {
            let mut new = Queue::new(false);
            new.restore(tracks.to_vec(), order, q.position(), true);
            new
        };
        let (songs, order) = q.parts();
        let mut new = again(songs, order.to_vec());
        assert_eq!((ids(&new), new.position()), (ids(&q), 7));
        let current = ids(&q)[7];
        new.set_shuffled(false);
        assert_eq!((ids(&new), new.position()), ((0..20).collect(), current));
        assert!(new.parts().1.is_empty());
        // Un orden que no es de esta lista no la estropea.
        for wrong in [vec![0; 20], vec![1, 2], (1..21).collect()] {
            assert_eq!(ids(&again(songs, wrong)), (0..20).collect::<Vec<_>>());
        }
    }

    #[test]
    fn removing_keeps_the_place() {
        let mut q = Queue::new(false);
        q.replace(tracks(4), 2);
        assert!(!q.remove(0));
        assert_eq!(&*q.current().unwrap().id, "2");
        assert!(q.remove(1));
        assert_eq!(&*q.current().unwrap().id, "3");
        assert!(q.remove(1));
        assert_eq!(&*q.current().unwrap().id, "1");
        assert!(q.remove(0));
        assert!(q.is_empty() && !q.remove(0));
    }

    #[test]
    fn removing_while_shuffled_keeps_the_original_order() {
        let mut q = Queue::new(true);
        q.replace(tracks(10), 4);
        let gone = ids(&q)[6];
        q.remove(6);
        q.set_shuffled(false);
        assert_eq!(ids(&q), (0..10).filter(|i| *i != gone).collect::<Vec<_>>());
        assert_eq!(&*q.current().unwrap().id, "4");
    }
}
