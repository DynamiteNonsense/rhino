use serde::{Deserialize, Serialize};

/// Идентификатор чего угодно в проекте: типа объекта, сцены, экземпляра, события.
///
/// Номера выдаёт сам проект и никогда не использует их повторно,
/// поэтому ссылки в событиях не ломаются после удаления и вставки.
/// Ноль зарезервирован под «ещё не назначен».
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Id(pub u64);

impl Id {
    pub const NONE: Id = Id(0);

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
